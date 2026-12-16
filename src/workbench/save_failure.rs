//! A save that failed for another reason than a newer file on disk, as VS
//! Code's `textFileSaveErrorHandler` reports it on macOS (`file-editor`
//! 「保存失败的通知」): a read-only file offers to make it writable, refused
//! permissions to write as the superuser, anything else to retry; every one
//! to save elsewhere or revert.
use std::{path::Path, sync::Arc};

use gpui_kit::component::{WindowExt as _, notification::Notification};
use gpui_kit::*;

use super::{
    OpenAs, Workbench,
    editor_group::TabKey,
    file_buffer::{SaveError, SaveOptions},
    file_name,
    notices::{NoticeButton, SaveNotice, with_buttons},
};

/// A button of the notice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SaveAction {
    /// 「覆盖」: the owner's write bit added, then saved.
    Unlock,
    /// 「以超级用户身份覆盖...」, once unlocking failed.
    OverwriteAsSudo,
    /// 「以用户…重试。」, the language pack's words for 「Retry as Sudo...」.
    RetryAsSudo,
    Retry,
    SaveAs,
    Revert,
}

impl SaveAction {
    fn label(self) -> &'static str {
        match self {
            Self::Unlock => "覆盖",
            Self::OverwriteAsSudo => "以超级用户身份覆盖...",
            Self::RetryAsSudo => "以用户…重试。",
            Self::Retry => "重试",
            Self::SaveAs => "另存为...",
            Self::Revert => "还原",
        }
    }

    fn id(self) -> &'static str {
        match self {
            Self::Unlock => "save-unlock",
            Self::OverwriteAsSudo => "save-overwrite-sudo",
            Self::RetryAsSudo => "save-retry-sudo",
            Self::Retry => "save-retry",
            Self::SaveAs => "save-as",
            Self::Revert => "save-revert",
        }
    }
}

/// The notice's message and buttons for `error` on the file `name`.
pub(super) fn notice(name: &str, error: &SaveError) -> (String, Vec<SaveAction>) {
    let (message, first) = match error {
        SaveError::WriteLocked { unlocked: false } => (
            format!("未能保存 \"{name}\": 文件是只读的。可选择 \"覆盖\" 以尝试使其可写。"),
            SaveAction::Unlock,
        ),
        SaveError::WriteLocked { unlocked: true } => (
            format!("保存\"{name}\"失败: 文件为只读。选择“覆盖为Sudo”以用超级用户身份重试。"),
            SaveAction::OverwriteAsSudo,
        ),
        SaveError::PermissionDenied => (
            format!("保存 \"{name}\"失败: 权限不足。选择 \"以超级用户身份重试\" 以超级用户身份重试。"),
            SaveAction::RetryAsSudo,
        ),
        SaveError::Other(reason) => (format!("未能保存“{name}”: {reason}"), SaveAction::Retry),
        SaveError::Conflict => unreachable!("a conflict has its own notice"),
    };
    (message, vec![first, SaveAction::SaveAs, SaveAction::Revert])
}

impl Workbench {
    /// VS Code's notice for a save of `path` with `options` that failed.
    pub(super) fn report_save_failure(
        &mut self,
        path: Arc<Path>,
        error: &SaveError,
        options: SaveOptions,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (message, actions) = notice(&file_name(&path), error);
        let buttons = actions
            .into_iter()
            .map(|action| {
                let path = path.clone();
                NoticeButton::new(action.id(), action.label(), move |this, window, cx| {
                    this.run_save_action(action, path.clone(), options, window, cx)
                })
            })
            .collect();
        let notification = with_buttons(
            Notification::error(message).id1::<SaveNotice>(path.to_string_lossy().into_owned()),
            cx.entity().downgrade(),
            buttons,
        );
        window.push_notification(notification, cx);
    }

    fn run_save_action(
        &mut self,
        action: SaveAction,
        path: Arc<Path>,
        options: SaveOptions,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let options = match action {
            SaveAction::Unlock => SaveOptions { unlock: true, ..options },
            SaveAction::OverwriteAsSudo => SaveOptions { elevated: true, unlock: true, ..options },
            SaveAction::RetryAsSudo => SaveOptions { elevated: true, ..options },
            SaveAction::Retry => options,
            SaveAction::SaveAs => return self.save_file_as(path, window, cx),
            SaveAction::Revert => {
                if let Some(buffer) = self.buffer_of(&path) {
                    buffer.update(cx, |buffer, cx| buffer.revert(window, cx));
                }
                return;
            }
        };
        self.save_file(path, options, window, cx).detach();
    }

    /// 「另存为...」: the text written where the save panel says, and that
    /// file's tab in this one's place; the edits went with it, so this one
    /// closes without asking, as VS Code replaces the editor.
    pub(super) fn save_file_as(&mut self, path: Arc<Path>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(buffer) = self.buffer_of(&path) else {
            return;
        };
        let directory = path.parent().map(Path::to_path_buf).unwrap_or_default();
        let chosen = cx.prompt_for_new_path(&directory, Some(&file_name(&path)));
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(target))) = chosen.await else {
                return;
            };
            let writing = buffer.update(cx, |buffer, cx| buffer.save_as(target.clone(), cx));
            let written = writing.await;
            let shown = this.update_in(cx, |this, window, cx| match written {
                Ok(()) => {
                    let previewed = buffer.read(cx).previews();
                    let target: Arc<Path> = target.into();
                    this.replace_tab(&TabKey::File(path), TabKey::File(target.clone()), window, cx);
                    this.set_previewed(&target, previewed, window, cx);
                }
                Err(error) => {
                    let notice = Notification::error(format!("未能保存“{}”: {error}", file_name(&target)));
                    window.push_notification(notice, cx);
                }
            });
            if let Err(error) = shown {
                log::warn!("view released after saving a file elsewhere: {error:#}");
            }
        })
        .detach();
    }

    /// Opens `new` where `old` is and closes `old`.
    fn replace_tab(&mut self, old: &TabKey, new: TabKey, window: &mut Window, cx: &mut Context<Self>) {
        let index = self.editors.group.tabs().iter().position(|key| key == old);
        self.open_tab(new.clone(), OpenAs::Open, window, cx);
        if let Some(index) = index {
            self.editors.group.move_to(&new, index);
        }
        self.close_tab(old, window, cx);
    }
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    #[test]
    fn each_failure_has_vs_code_s_words_and_buttons() {
        use SaveAction::*;
        assert_eq!(
            notice("a.txt", &SaveError::WriteLocked { unlocked: false }),
            (
                "未能保存 \"a.txt\": 文件是只读的。可选择 \"覆盖\" 以尝试使其可写。".to_owned(),
                vec![Unlock, SaveAs, Revert]
            )
        );
        assert_eq!(
            notice("a.txt", &SaveError::WriteLocked { unlocked: true }).1,
            [OverwriteAsSudo, SaveAs, Revert]
        );
        assert_eq!(
            notice("a.txt", &SaveError::PermissionDenied),
            (
                "保存 \"a.txt\"失败: 权限不足。选择 \"以超级用户身份重试\" 以超级用户身份重试。".to_owned(),
                vec![RetryAsSudo, SaveAs, Revert]
            )
        );
        assert_eq!(
            notice("a.txt", &SaveError::Other("Is a directory (os error 21)".into())),
            (
                "未能保存“a.txt”: Is a directory (os error 21)".to_owned(),
                vec![Retry, SaveAs, Revert]
            )
        );
    }
}
