//! The window's side of the user settings: writing a change with VS Code's
//! refusals, telling about a settings file that does not parse, and
//! opening the file in an editor tab (specs `settings`, design 9).
use std::{path::Path, sync::Arc};

use gpui_kit::component::{WindowExt as _, notification::Notification};
use gpui_kit::*;
use serde_json::Value;

use super::{
    file_buffer::{FileBuffer, SaveError, SaveOptions},
    OpenAs,
    OpenSettingsEditor, Workbench,
    editor_group::TabKey,
    notices::{NoticeButton, with_buttons},
    settings_editor::{SettingsEditor, SettingsEditorEvent},
};
use crate::{
    json_file::{self, real_path},
    settings::{self, SettingsStore, WriteError},
};

/// Marks the notification about a settings file that does not parse, so
/// the next one replaces it and a fixed file takes it away.
struct SettingsErrorNotice;

/// VS Code's `configurationEditing` wording.
const DIRTY: &str =
    "由于该文件具有未保存的更改，因此无法写入到用户设置。请先保存该用户设置文件，然后重试。";
const INVALID: &str = "无法写入用户设置。请打开用户设置并清除错误或警告，然后重试。";
const UNREADABLE: &str =
    "无法读取用户设置：settings.json 有语法错误。在修正之前，继续使用上一次读到的设置。";

impl Workbench {
    /// The tab key of `settings.json`.
    pub(super) fn settings_file_key(&self, cx: &App) -> Option<Arc<Path>> {
        let file = SettingsStore::global(cx).file()?;
        Some(real_path(file).into())
    }

    /// Writes `value` for the setting `id` and applies it, as a dialog that
    /// remembers an answer does (VS Code's `donotNotifyError`): refused when
    /// the file is open with unsaved edits or does not parse, nothing
    /// changing and nothing told; the caller decides.
    pub(super) fn try_write_setting(
        &mut self,
        id: &'static str,
        value: Value,
        cx: &mut Context<Self>,
    ) -> Result<(), WriteRefusal> {
        if self.unsaved_settings_file(cx).is_some() {
            return Err(WriteRefusal::Dirty);
        }
        cx.update_global(|store: &mut SettingsStore, _| store.update(id, value))
            .map_err(WriteRefusal::from)
    }

    /// Writes as VS Code does by default (a title bar toggle, a menu): a
    /// refusal is told, the unsaved file's with 「保存并重试」. Returns
    /// whether it was written.
    pub(super) fn write_setting(
        &mut self,
        id: &'static str,
        value: Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        match self.try_write_setting(id, value.clone(), cx) {
            Ok(()) => true,
            Err(WriteRefusal::Dirty) => {
                self.refuse_dirty(id, value, window, cx);
                false
            }
            Err(refusal) => {
                self.tell_refusal(&refusal, window, cx);
                false
            }
        }
    }

    /// Writes as the settings page does (VS Code's `handleDirtyFile:
    /// "save"`): unsaved edits to the file are saved first, unless they do
    /// not parse; a file changed on disk since loses them, as VS Code's
    /// retry with `"revert"` does.
    pub(super) fn write_setting_from_page(
        &mut self,
        id: &'static str,
        value: Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((key, buffer)) = self.unsaved_settings_file(cx) else {
            if let Err(refusal) = self.try_write_setting(id, value, cx) {
                self.tell_refusal(&refusal, window, cx);
            }
            return;
        };
        let text = buffer
            .read(cx)
            .editor()
            .map(|editor| editor.read(cx).value().to_string())
            .unwrap_or_default();
        if !settings::parses(&text) {
            self.tell_refusal(&WriteRefusal::Invalid, window, cx);
            return;
        }
        let Some(saving) = self.save_buffer(&key, SaveOptions::default(), cx) else {
            return;
        };
        cx.spawn_in(window, async move |this, cx| {
            let saved = saving.await;
            let written = this.update_in(cx, |this, window, cx| match saved {
                Ok(()) => this.write_setting_from_page(id, value, window, cx),
                // Written over what is on disk; the editor then shows it.
                Err(SaveError::Conflict) => {
                    let written = cx.update_global(|store: &mut SettingsStore, _| store.update(id, value));
                    buffer.update(cx, |buffer, cx| buffer.revert(window, cx));
                    if let Err(error) = written {
                        this.tell_refusal(&WriteRefusal::from(error), window, cx);
                    }
                }
                Err(error) => this.report_save_failure(key, &error, SaveOptions::default(), window, cx),
            });
            if let Err(error) = written {
                log::warn!("view released before a setting was written: {error:#}");
            }
        })
        .detach();
    }

    /// `settings.json`'s key and buffer, while it is open with unsaved edits.
    fn unsaved_settings_file(&self, cx: &App) -> Option<(Arc<Path>, Entity<FileBuffer>)> {
        let key = self.settings_file_key(cx)?;
        let open = self.editors.buffers.get(&key)?;
        open.buffer.read(cx).is_dirty(cx).then(|| (key, open.buffer.clone()))
    }

    /// The notice of a refused write: VS Code's `onInvalidConfigurationError`
    /// with 「打开设置」, or the error alone.
    fn tell_refusal(&mut self, refusal: &WriteRefusal, window: &mut Window, cx: &mut Context<Self>) {
        let notice = match refusal {
            WriteRefusal::Invalid => {
                with_buttons(Notification::error(INVALID), cx.entity().downgrade(), vec![open_button()])
            }
            refusal => Notification::error(refusal.message()),
        };
        window.push_notification(notice, cx);
    }

    /// VS Code's notice about the unsaved file (`onConfigurationFileDirtyError`):
    /// 「保存并重试」 saves the open file, then writes the change again.
    fn refuse_dirty(
        &mut self,
        id: &'static str,
        value: Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // VS Code's retry is a write with `handleDirtyFile: "save"`.
        let retry = NoticeButton::new("settings-save-and-retry", "保存并重试", move |this, window, cx| {
            this.write_setting_from_page(id, value.clone(), window, cx)
        });
        let notice = with_buttons(
            Notification::error(DIRTY),
            cx.entity().downgrade(),
            vec![retry, open_button()],
        );
        window.push_notification(notice, cx);
    }

    /// ⌘,: the settings page, in its own tab, with the keyboard in its
    /// search box. There is one; opening it again goes to it.
    pub(super) fn open_settings(
        &mut self,
        _: &crate::OpenSettings,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_settings_with(None, window, cx);
    }

    /// The settings page, with `query` in its search box when given, as
    /// VS Code's `workbench.action.openSettings` with a query (the blame
    /// hover's gear, a `whit://settings/` link); without one the search
    /// stays as it was.
    pub(super) fn open_settings_with(&mut self, query: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        let editor = self.show_settings_editor(window, cx);
        editor.update(cx, |editor, cx| {
            if let Some(query) = query {
                editor.set_query(query.to_owned(), window, cx);
            }
            editor.focus_search(window, cx);
        });
    }

    /// Opens a `whit://settings/<id>` link, as VS Code's `handleURL` does
    /// with `vscode://settings/<id>`: the settings page in the frontmost
    /// window (a new one when there is none), searching for the setting
    /// when it is one of Whit's.
    pub fn open_url(url: &str, cx: &mut App) {
        let Some(path) = url.strip_prefix("whit://settings") else {
            log::warn!("not a link Whit opens: {url}");
            return;
        };
        let id = path.trim_start_matches('/').split(['/', '?', '#']).next().unwrap_or_default();
        let query = settings::item(id).map(|item| item.id);
        let workbench_of = |handle: AnyWindowHandle, cx: &App| -> Option<(AnyWindowHandle, Entity<Self>)> {
            let root = handle.downcast::<gpui_kit::base::Root>()?;
            let view = root.read(cx).ok()?.view().clone().downcast::<Self>().ok()?;
            Some((handle, view))
        };
        let frontmost = cx
            .active_window()
            .and_then(|handle| workbench_of(handle, cx))
            .or_else(|| cx.windows().into_iter().rev().find_map(|handle| workbench_of(handle, cx)));
        let (handle, view) = match frontmost {
            Some(found) => found,
            None => match Self::open_window(None, cx) {
                Ok(opened) => opened,
                Err(error) => {
                    log::error!("failed to open a window: {error:#}");
                    return;
                }
            },
        };
        let shown = handle.update(cx, |_, window, cx| {
            window.activate_window();
            view.update(cx, |this, cx| this.open_settings_with(query, window, cx));
        });
        if let Err(error) = shown {
            log::warn!("window gone before a link was opened in it: {error:#}");
        }
        cx.activate(true);
    }

    pub(super) fn show_settings_editor(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<SettingsEditor> {
        let editor = match &self.editors.settings {
            Some(open) => open.editor.clone(),
            None => {
                let editor = cx.new(|cx| SettingsEditor::new(window, cx));
                let subscription = cx.subscribe_in(
                    &editor,
                    window,
                    |this, _, event: &SettingsEditorEvent, window, cx| match event {
                        SettingsEditorEvent::Write { id, value } => {
                            this.write_setting_from_page(id, value.clone(), window, cx);
                        }
                    },
                );
                self.editors.settings = Some(OpenSettingsEditor {
                    editor: editor.clone(),
                    _subscription: subscription,
                });
                editor
            }
        };
        self.open_tab(TabKey::Settings, OpenAs::Open, window, cx);
        editor
    }

    /// Opens `settings.json` in a file tab for good.
    pub(super) fn open_user_settings_json(
        &mut self,
        _: &crate::OpenUserSettingsJson,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(key) = self.settings_file_key(cx) else {
            return;
        };
        // VS Code makes a missing file before opening it
        // (`createIfNotExists`), with an empty object that changes nothing.
        if !key.exists()
            && let Err(error) = json_file::write_text(&key, "{\n}")
        {
            let notice = Notification::error(format!("无法创建用户设置：{error}"));
            window.push_notification(notice, cx);
            return;
        }
        self.open_tab(TabKey::File(key), OpenAs::Open, window, cx);
    }

    /// Follows the store's error: a file that stopped parsing brings up the
    /// notice, one that parses again takes it away.
    pub(super) fn settings_error_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let error = SettingsStore::global(cx).error().is_some();
        if error == self.settings_error_shown {
            return;
        }
        self.settings_error_shown = error;
        if error {
            let notice = with_buttons(
                Notification::error(UNREADABLE).id::<SettingsErrorNotice>(),
                cx.entity().downgrade(),
                vec![open_button()],
            );
            window.push_notification(notice, cx);
        } else {
            window.remove_notification::<SettingsErrorNotice>(cx);
        }
    }
}

/// 「打开设置」 of a settings notice, which opens the file.
fn open_button() -> NoticeButton {
    NoticeButton::new("settings-open", "打开设置", |_, window, cx| {
        window.dispatch_action(Box::new(crate::OpenUserSettingsJson), cx)
    })
}

/// Why a setting was not written, VS Code's `ConfigurationEditingError`s.
#[derive(Debug)]
pub(super) enum WriteRefusal {
    /// The file is open with unsaved edits.
    Dirty,
    /// The file does not parse.
    Invalid,
    Io(String),
}

impl WriteRefusal {
    pub(super) fn message(&self) -> String {
        match self {
            WriteRefusal::Dirty => DIRTY.to_owned(),
            WriteRefusal::Invalid => INVALID.to_owned(),
            WriteRefusal::Io(reason) => format!("无法写入用户设置：{reason}"),
        }
    }
}

impl From<WriteError> for WriteRefusal {
    fn from(error: WriteError) -> Self {
        match error {
            WriteError::Invalid => WriteRefusal::Invalid,
            WriteError::Io(reason) => WriteRefusal::Io(reason),
        }
    }
}
