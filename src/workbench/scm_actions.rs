//! The changes list's context menus, VS Code's `scm/resourceState/context`
//! and `scm/resourceGroup/context` with the items Whit has, and the commands
//! only they offer. An item acts on what a row's button acts on: the
//! selection of the row's group when the row is in it.
use std::path::Path;

use gpui_kit::component::{
    WindowExt as _,
    menu::{PopupMenu, PopupMenuItem},
    notification::Notification,
};
use gpui_kit::{prelude::FluentBuilder as _, *};

use super::{
    OpenAs,
    Operation, SideView, Workbench,
    confirm::ask,
    editor_group::{Rev, TabKey},
    file_name, paths_of,
    scm_selection::Row,
};
use crate::git::{self, ChangeGroup, ChangedFile, StatusLetter};

/// A command of the menu, run on the row it was opened for.
type Command = fn(&mut Workbench, &Row, &mut Window, &mut Context<Workbench>);

/// One menu item running `command` on `row` in the workbench.
fn item(label: &'static str, this: &WeakEntity<Workbench>, row: &Row, command: Command) -> PopupMenuItem {
    let this = this.clone();
    let row = row.clone();
    PopupMenuItem::new(label).on_click(move |_, window, cx| {
        if let Some(this) = this.upgrade() {
            this.update(cx, |this, cx| command(this, &row, window, cx));
        }
    })
}

/// The menu of a file row, by its group, the items of each section in the
/// order of their English titles, as VS Code sorts them.
pub(super) fn file_menu(
    menu: PopupMenu,
    this: &WeakEntity<Workbench>,
    row: &Row,
    letter: StatusLetter,
    busy: bool,
) -> PopupMenu {
    let opens_file = letter != StatusLetter::Deleted;
    let item = |label, command| item(label, this, row, command);
    let open = |menu: PopupMenu, group: ChangeGroup| match group {
        ChangeGroup::Merge => menu.item(item("打开文件", Workbench::open_files_of)),
        ChangeGroup::Changes | ChangeGroup::Staged => menu
            .item(item("打开更改", Workbench::open_changes_of))
            .when(opens_file, |menu| {
                menu.item(item("打开文件", Workbench::open_files_of))
            })
            .item(item("打开文件 (HEAD)", Workbench::open_head_of)),
    };
    let group = row.group();
    let menu = open(menu, group).separator();
    let menu = match group {
        ChangeGroup::Changes => menu
            .item(item("放弃更改", Workbench::discard_targets).disabled(busy))
            .item(item("暂存更改", Workbench::stage_targets).disabled(busy))
            .item(item("添加到 .gitignore", Workbench::ignore_targets).disabled(busy)),
        ChangeGroup::Staged => {
            menu.item(item("取消暂存更改", Workbench::unstage_targets).disabled(busy))
        }
        ChangeGroup::Merge => menu.item(item("暂存更改", Workbench::stage_targets).disabled(busy)),
    };
    menu.separator()
        .item(item("在查找器中显示", Workbench::reveal_targets_in_finder))
        .item(item("在资源管理器视图中显示", Workbench::reveal_in_explorer_view))
}

/// The menu of a group header.
pub(super) fn group_menu(menu: PopupMenu, this: &WeakEntity<Workbench>, group: ChangeGroup, busy: bool) -> PopupMenu {
    let row = Row::Group(group);
    let item = |label, command| item(label, this, &row, command).disabled(busy);
    match group {
        ChangeGroup::Changes => menu
            .item(item("放弃所有更改", Workbench::discard_targets))
            .item(item("暂存所有更改", Workbench::stage_targets)),
        ChangeGroup::Staged => menu.item(item("取消暂存所有更改", Workbench::unstage_targets)),
        ChangeGroup::Merge => menu.item(item("暂存所有更改", Workbench::stage_targets)),
    }
}

/// Whether a line opens, splits or closes a conflict, by the expression VS
/// Code's `git.stage` checks: `^<{7}\s|^={7}$|^>{7}\s`.
fn has_conflict_markers(text: &str) -> bool {
    text.split('\n').any(|line| {
        let line = line.strip_suffix('\r').unwrap_or(line);
        let opens_or_closes = |marker: &str| {
            line.strip_prefix(marker)
                .is_some_and(|rest| rest.is_empty() || rest.starts_with(char::is_whitespace))
        };
        line == "=======" || opens_or_closes("<<<<<<<") || opens_or_closes(">>>>>>>")
    })
}

impl Workbench {
    /// The files a menu item acts on: a group's all, or the row's targets.
    fn menu_targets(&self, row: &Row) -> Vec<ChangedFile> {
        match row {
            Row::Group(group) => self.group_files(*group),
            Row::File(..) => self.scm_targets(row),
        }
    }

    /// 「打开更改」: as opening the row for good.
    fn open_changes_of(&mut self, row: &Row, window: &mut Window, cx: &mut Context<Self>) {
        for changed in self.menu_targets(row) {
            self.open_change(&changed, OpenAs::Open, window, cx);
        }
    }

    /// 「打开文件」: the file on disk of each, but deleted ones.
    fn open_files_of(&mut self, row: &Row, window: &mut Window, cx: &mut Context<Self>) {
        for changed in self.menu_targets(row) {
            if changed.letter != StatusLetter::Deleted {
                self.open_changed_file(changed.file.path(), super::OpenFrom::ScmRow, window, cx);
            }
        }
    }

    /// 「打开文件 (HEAD)」, VS Code's `git.openHEADFile`: the change's left
    /// side, titled `(HEAD)` — the index in 更改, HEAD when staged, by the
    /// original path of a rename — for the row clicked; a new file has none.
    fn open_head_of(&mut self, row: &Row, window: &mut Window, cx: &mut Context<Self>) {
        let Row::File(group, path) = row else {
            return;
        };
        let Some(changed) = self
            .repository
            .as_ref()
            .and_then(|repository| repository.file(*group, path))
            .cloned()
        else {
            return;
        };
        if matches!(changed.letter, StatusLetter::Untracked | StatusLetter::Added) {
            let name = file_name(Path::new(path.as_ref()));
            window.push_notification(Notification::warning(format!("“{name}”的 HEAD 版本不可用。")), cx);
            return;
        }
        let rev = match group {
            ChangeGroup::Changes => Rev::Index,
            ChangeGroup::Staged | ChangeGroup::Merge => Rev::Head,
        };
        let path = changed.file.original_path().unwrap_or(path).clone();
        self.open_tab_with_suffix(TabKey::Revision { path, rev }, OpenAs::Open, Some("HEAD"), window, cx);
    }

    fn stage_targets(&mut self, row: &Row, window: &mut Window, cx: &mut Context<Self>) {
        let files = self.menu_targets(row);
        self.stage_changes(files, window, cx);
    }

    fn unstage_targets(&mut self, row: &Row, window: &mut Window, cx: &mut Context<Self>) {
        let files = self.menu_targets(row);
        self.unstage(files.iter().map(paths_of).collect(), window, cx);
    }

    fn discard_targets(&mut self, row: &Row, window: &mut Window, cx: &mut Context<Self>) {
        let files = self.menu_targets(row);
        self.discard(files, window, cx);
    }

    /// 「添加到 .gitignore」, then the file shown, as VS Code opens it.
    fn ignore_targets(&mut self, row: &Row, window: &mut Window, cx: &mut Context<Self>) {
        let paths: Vec<String> = self
            .menu_targets(row)
            .iter()
            .map(|changed| changed.file.path().to_string())
            .collect();
        if paths.is_empty() {
            return;
        }
        self.run_operation(
            Operation::Ignore,
            move |root| git::ignore(root, &paths),
            |this, window, cx| {
                if let Some(key) = this.file_key(".gitignore") {
                    this.open_tab(key, OpenAs::Open, window, cx);
                }
            },
            window,
            cx,
        );
    }

    fn reveal_targets_in_finder(&mut self, row: &Row, _: &mut Window, cx: &mut Context<Self>) {
        let Some(root) = self.repository.as_ref().map(|repository| repository.root.clone()) else {
            return;
        };
        for changed in self.menu_targets(row) {
            super::tab_actions::show_in_finder(&root.join(changed.file.path().as_ref()), cx);
        }
    }

    /// 「在资源管理器视图中显示」: the explorer, with the file selected.
    fn reveal_in_explorer_view(&mut self, row: &Row, window: &mut Window, cx: &mut Context<Self>) {
        let Row::File(_, path) = row else {
            return;
        };
        self.show_side_view(SideView::Explorer, cx);
        window.focus(&self.explorer_focus, cx);
        self.reveal_in_explorer(path.to_string(), cx);
    }

    /// Stages `files`, asking first when a conflicted one still has its
    /// markers, as VS Code's `git.stage` does.
    pub(super) fn stage_changes(&mut self, files: Vec<ChangedFile>, window: &mut Window, cx: &mut Context<Self>) {
        let paths: Vec<Vec<String>> = files.iter().map(paths_of).collect();
        let conflicted: Vec<String> = files
            .iter()
            .filter(|changed| changed.group == ChangeGroup::Merge)
            .map(|changed| changed.file.path().to_string())
            .collect();
        let Some(root) = self.repository.as_ref().map(|repository| repository.root.clone()) else {
            return;
        };
        if conflicted.is_empty() {
            self.stage(paths, window, cx);
            return;
        }
        let check = cx.background_spawn(async move {
            conflicted
                .into_iter()
                .filter(|path| {
                    std::fs::read(root.join(path))
                        .is_ok_and(|bytes| has_conflict_markers(&String::from_utf8_lossy(&bytes)))
                })
                .collect::<Vec<_>>()
        });
        cx.spawn_in(window, async move |this, cx| {
            let unresolved = check.await;
            if !unresolved.is_empty() {
                let message = match unresolved.as_slice() {
                    [only] => format!("确定要暂存含有合并冲突的 {} 吗?", file_name(Path::new(only))),
                    files => format!("确定要暂存含有合并冲突的 {} 个文件吗?", files.len()),
                };
                if ask(&this, cx, PromptLevel::Warning, &message, None, &["是", "取消"])
                    .await
                    .is_none()
                {
                    return;
                }
            }
            let staged = this.update_in(cx, |this, window, cx| this.stage(paths, window, cx));
            if let Err(error) = staged {
                log::warn!("view released before staging: {error:#}");
            }
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::has_conflict_markers;

    #[test]
    fn conflict_markers_are_found_as_vs_code_finds_them() {
        assert!(has_conflict_markers("a\n<<<<<<< HEAD\nb\n=======\nc\n>>>>>>> dev\n"));
        assert!(has_conflict_markers("=======\r\n"));
        assert!(has_conflict_markers("<<<<<<<\n"));
        assert!(!has_conflict_markers("a\n<<<<<<<<< not one\n========\n"));
        assert!(!has_conflict_markers("resolved\n"));
    }
}
