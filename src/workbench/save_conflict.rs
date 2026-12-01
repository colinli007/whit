//! A save that found the file changed on disk, as VS Code's
//! `textFileSaveErrorHandler` answers it (`file-watching`「保存冲突」「解决保存
//! 冲突标签」): a notice offering to compare or overwrite, and the
//! 「解决保存冲突」 tab, the file on disk against the editor's text, with
//! buttons to keep either.
use std::{fs, path::Path, sync::Arc, time::Duration};

use gpui_kit::component::{WindowExt as _, diff::DiffFile, notification::Notification};
use gpui_kit::*;

use super::{
    OpenAs, Workbench,
    file_buffer::{self, Decoded, FileBuffer, SaveOptions},
    file_name,
    editor_group::TabKey,
    notices::{NoticeButton, SaveNotice, with_buttons},
};
use crate::{APP_NAME, git};

/// Past this a comparison of large files settles for coarser blocks, as a
/// reload does.
const COMPARE_TIMEOUT: Duration = Duration::from_millis(500);

/// A 「解决保存冲突」 tab: the buffer whose text it compares, kept even once
/// the file's own tab closes, as VS Code's diff holds the editor model.
pub(super) struct SaveConflictView {
    buffer: Entity<FileBuffer>,
    /// The file changed on disk since the comparison was made.
    disk_changed: bool,
    /// Replacing it drops a comparison still being made.
    _comparing: Task<()>,
}

impl SaveConflictView {
    pub(super) fn buffer(&self) -> &Entity<FileBuffer> {
        &self.buffer
    }
}

/// The patch from the file on disk to the editor's text, named `name`: every
/// line in one file's hunks, as git's are read with all their context, and
/// lines only, unchanged both sides when they are the same.
pub(super) fn conflict_patch(name: &str, disk: &str, editor: &str) -> String {
    if disk == editor {
        return git::unchanged_patch(name, disk.as_bytes());
    }
    let diff = similar::TextDiff::configure()
        .timeout(COMPARE_TIMEOUT)
        .diff_lines(disk, editor);
    let context = disk.lines().count().max(editor.lines().count());
    let body = diff
        .unified_diff()
        .context_radius(context)
        .header(&format!("a/{name}"), &format!("b/{name}"))
        .to_string();
    format!("diff --git a/{name} b/{name}\n{body}")
}

/// The tab's title, VS Code's `saveConflictDiffLabel`.
pub(super) fn title(path: &Path) -> String {
    let name = file_name(path);
    format!("{name} (在文件中) ↔ {name} (在 {APP_NAME} 中) - 解决保存冲突")
}

impl Workbench {
    /// VS Code's notice for a save that found the file newer on disk.
    pub(super) fn report_save_conflict(&mut self, path: Arc<Path>, window: &mut Window, cx: &mut Context<Self>) {
        let name = file_name(&path);
        let message = format!(
            "无法保存\"{name}\": 文件的内容较新。请将您的版本与文件内容进行比较，或用您的更改覆盖文件内容。"
        );
        let compare = path.clone();
        let overwrite = path.clone();
        let notification = with_buttons(
            Notification::error(message).id1::<SaveNotice>(path.to_string_lossy().into_owned()),
            cx.entity().downgrade(),
            vec![
                NoticeButton::new("save-compare", "比较", move |this, window, cx| {
                    this.compare_save_conflict(compare.clone(), window, cx)
                }),
                NoticeButton::new("save-overwrite", "覆盖", move |this, window, cx| {
                    let options = SaveOptions { overwrite: true, ..SaveOptions::default() };
                    this.save_file(overwrite.clone(), options, window, cx).detach()
                }),
            ],
        );
        window.push_notification(notification, cx);
    }

    /// 「比较」: the 「解决保存冲突」 tab, the notice changed for VS Code's
    /// guide to its buttons.
    pub(super) fn compare_save_conflict(&mut self, path: Arc<Path>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(buffer) = self.buffer_of(&path) else {
            return;
        };
        let guide = Notification::info(
            "通过编辑器工具栏中的操作，可撤消所做的更改，也可使用所做的更改覆盖文件的内容。",
        )
        .id1::<SaveNotice>(path.to_string_lossy().into_owned());
        window.push_notification(guide, cx);
        self.editors
            .conflicts
            .entry(path.clone())
            .or_insert_with(|| SaveConflictView {
                buffer,
                disk_changed: false,
                _comparing: Task::ready(()),
            });
        self.open_tab(TabKey::SaveConflict(path), OpenAs::Open, window, cx);
    }

    /// Shows the active 「解决保存冲突」 tab's comparison: made again when the
    /// tab comes to show, or when its file changed on disk while it shows.
    /// Its editor text cannot change meanwhile: the tab is read-only and
    /// the file's own tab is out of sight.
    pub(super) fn show_save_conflict(&mut self, path: &Arc<Path>, cx: &mut Context<Self>) {
        let key = TabKey::SaveConflict(path.clone());
        let shown = self.editors.diff_shown.as_ref().is_some_and(|(shown, _)| *shown == key);
        let Some(view) = self.editors.conflicts.get_mut(path) else {
            return;
        };
        if shown && !view.disk_changed {
            return;
        }
        view.disk_changed = false;
        let editor = view
            .buffer
            .read(cx)
            .editor()
            .map(|editor| editor.read(cx).value().to_string());
        let Some(editor) = editor else {
            return;
        };
        if !shown {
            // Not another tab's diff under this one's title meanwhile.
            self.editors.clear_diff(cx);
        }
        let Some(view) = self.editors.conflicts.get_mut(path) else {
            return;
        };
        let file = path.clone();
        let name = file_name(path);
        let compare = cx.background_spawn(async move {
            let disk = match fs::read(&file).map(file_buffer::decode) {
                Ok(Decoded::Text { text, .. }) => text,
                Ok(Decoded::Unsupported) | Err(_) => String::new(),
            };
            conflict_patch(&name, &disk, &editor)
        });
        view._comparing = cx.spawn(async move |this, cx| {
            let patch: Arc<str> = compare.await.into();
            let shown = this.update(cx, |this, cx| {
                if this.editors.group.active() != Some(&key) {
                    return;
                }
                let files = || DiffFile::parse(&patch).unwrap_or_default();
                if this.editors.show_in_diff(key.clone(), &patch, files, cx) {
                    this.editors.diff.update(cx, |diff, cx| diff.go_to_first_change(cx));
                }
                cx.notify();
            });
            if let Err(error) = shown {
                log::warn!("view released before a save conflict was compared: {error:#}");
            }
        });
    }

    /// Marks the comparisons of the files `changed` picks as stale, and
    /// compares the active one again.
    pub(super) fn save_conflicts_changed(&mut self, changed: impl Fn(&Path) -> bool, cx: &mut Context<Self>) {
        let mut any = false;
        for (path, view) in &mut self.editors.conflicts {
            if changed(path) {
                view.disk_changed = true;
                any = true;
            }
        }
        if any && let Some(TabKey::SaveConflict(path)) = self.editors.group.active().cloned() {
            self.show_save_conflict(&path, cx);
        }
    }

    /// 「使用所做的更改并覆盖文件内容」: the editor's text over the file, then
    /// the file's tab instead of this one.
    pub(super) fn accept_local_changes(&mut self, path: Arc<Path>, window: &mut Window, cx: &mut Context<Self>) {
        let options = SaveOptions { overwrite: true, ..SaveOptions::default() };
        let saving = self.save_file(path.clone(), options, window, cx);
        cx.spawn_in(window, async move |this, cx| {
            if !saving.await {
                return;
            }
            let done = this.update_in(cx, |this, window, cx| this.leave_save_conflict(path, window, cx));
            if let Err(error) = done {
                log::warn!("view released after overwriting a file: {error:#}");
            }
        })
        .detach();
    }

    /// 「放弃所做的更改并恢复到文件内容」: the file read again over the edits,
    /// then the file's tab instead of this one.
    pub(super) fn revert_local_changes(&mut self, path: Arc<Path>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(buffer) = self.buffer_of(&path) {
            buffer.update(cx, |buffer, cx| buffer.revert(window, cx));
        }
        self.leave_save_conflict(path, window, cx);
    }

    /// The file's tab, opened for good, and the comparison closed, as VS
    /// Code's handlers open the resource and close the diff.
    fn leave_save_conflict(&mut self, path: Arc<Path>, window: &mut Window, cx: &mut Context<Self>) {
        self.open_tab(TabKey::File(path.clone()), OpenAs::Open, window, cx);
        self.close_tab(&TabKey::SaveConflict(path), window, cx);
    }
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;
    use gpui_kit::component::diff::DiffFileStatus;

    use super::*;

    fn parsed(patch: &str) -> DiffFile {
        let mut files = DiffFile::parse(patch).expect("a patch the diff reads");
        assert_eq!(files.len(), 1);
        files.remove(0)
    }

    #[test]
    fn a_difference_shows_with_every_line() {
        let disk = "one\ntwo\nx\nfour\nfive\nsix\nseven\neight\n";
        let editor = "one\ntwo\ny\nfour\nfive\nsix\nseven\neight\n";
        let patch = conflict_patch("a.rs", disk, editor);
        assert!(patch.starts_with("diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n"));
        let file = parsed(&patch);
        assert_eq!(file.status(), DiffFileStatus::Modified);
        assert_eq!((file.additions(), file.deletions()), (1, 1));
        // One hunk from the first line to the last, nothing left out.
        assert!(patch.contains("@@ -1,8 +1,8 @@"), "{patch}");
    }

    #[test]
    fn the_same_text_shows_unchanged() {
        let patch = conflict_patch("a.rs", "one\ntwo\n", "one\ntwo\n");
        let file = parsed(&patch);
        assert_eq!((file.additions(), file.deletions()), (0, 0));
        assert!(patch.contains("@@ -1,2 +1,2 @@\n one\n two\n"), "{patch}");
    }

    #[test]
    fn a_last_line_without_a_line_break() {
        let patch = conflict_patch("a.rs", "one\ntwo", "one\nthree");
        assert!(patch.contains("\\ No newline at end of file"), "{patch}");
        let file = parsed(&patch);
        assert_eq!((file.additions(), file.deletions()), (1, 1));
    }

    #[test]
    fn the_title_is_vs_code_s() {
        assert_eq!(
            title(Path::new("/code/a.rs")),
            "a.rs (在文件中) ↔ a.rs (在 Whit 中) - 解决保存冲突"
        );
    }
}
