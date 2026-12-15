//! A tab's context menu as VS Code 1.117 builds `EditorTitleContext`: which
//! items show for which tab, in which section and order, and which are
//! enabled; the window renders it and runs the items.
use super::editor_group::{EditorGroup, TabKey};
use crate::git::ChangeGroup;

/// What a tab's menu item does, on the tab it was opened for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TabCommand {
    Close,
    CloseOthers,
    CloseRight,
    CloseSaved,
    CloseAll,
    CopyPath,
    CopyRelativePath,
    OpenPreview,
    RevealInFinder,
    RevealInExplorer,
    KeepOpen,
    Pin,
    Unpin,
}

impl TabCommand {
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Close => "关闭",
            Self::CloseOthers => "关闭其他",
            Self::CloseRight => "关闭右侧标签页",
            Self::CloseSaved => "关闭已保存",
            Self::CloseAll => "全部关闭",
            Self::CopyPath => "复制路径",
            Self::CopyRelativePath => "复制相对路径",
            Self::OpenPreview => "打开预览",
            Self::RevealInFinder => "在 Finder 中显示",
            Self::RevealInExplorer => "在资源管理器视图中显示",
            Self::KeepOpen => "保持打开状态",
            Self::Pin => "固定",
            Self::Unpin => "取消固定",
        }
    }
}

/// Where VS Code finds a tab's resource: a file on disk, or a file of git's
/// own file system (`git:`), which is a file system resource too but not
/// `file`, and not inside the workspace.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Scheme {
    File,
    Git,
}

/// The scheme of the file a tab shows, VS Code's
/// `EditorResourceAccessor.getOriginalUri(editor, PRIMARY)`: a diff's right
/// side. A staged diff's right side and a stored version are `git:` files;
/// the settings page and a commit show no single file.
pub(super) fn scheme(key: &TabKey) -> Option<Scheme> {
    match key {
        TabKey::File(_) | TabKey::SaveConflict(_) | TabKey::Compare { .. } => Some(Scheme::File),
        TabKey::Diff { group, .. } => Some(match group {
            ChangeGroup::Changes | ChangeGroup::Merge => Scheme::File,
            ChangeGroup::Staged => Scheme::Git,
        }),
        TabKey::Revision { .. } => Some(Scheme::Git),
        TabKey::Commit { .. } | TabKey::Settings | TabKey::Output(_) | TabKey::ReplacePreview(_) => None,
    }
}

/// The sections of `key`'s menu, each item with whether it is enabled. The
/// sections sort by VS Code's group names (`1_close`, `1_cutcopypaste`,
/// `1_open`, `2_files`, `3_preview`), the items by their `order`. `can_preview`
/// tells that the tab's file is Markdown on disk, not shown rendered already.
pub(super) fn tab_menu(
    key: &TabKey,
    group: &EditorGroup,
    enable_preview: bool,
    can_preview: bool,
) -> Vec<Vec<(TabCommand, bool)>> {
    let tabs = group.tabs();
    let last = tabs.last() == Some(key);
    let mut sections = vec![vec![
        (TabCommand::Close, true),
        // `groupEditorsCount != 1`.
        (TabCommand::CloseOthers, tabs.len() != 1),
        // `!activeEditorIsLastInGroup`.
        (TabCommand::CloseRight, !last),
        (TabCommand::CloseSaved, true),
        (TabCommand::CloseAll, true),
    ]];
    if let Some(scheme) = scheme(key) {
        // `IsFileSystemResource`.
        sections.push(vec![
            (TabCommand::CopyPath, true),
            (TabCommand::CopyRelativePath, true),
        ]);
        if can_preview {
            sections.push(vec![(TabCommand::OpenPreview, true)]);
        }
        let mut files = Vec::new();
        // `resourceScheme == file`.
        if scheme == Scheme::File {
            files.push((TabCommand::RevealInFinder, true));
        }
        files.push((TabCommand::RevealInExplorer, true));
        sections.push(files);
    }
    let mut preview = Vec::new();
    // `config.workbench.editor.enablePreview`, enabled on a preview tab.
    if enable_preview {
        preview.push((TabCommand::KeepOpen, group.is_preview(key)));
    }
    preview.push(if group.is_sticky(key) {
        (TabCommand::Unpin, true)
    } else {
        (TabCommand::Pin, true)
    });
    sections.push(preview);
    sections
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use core::prelude::v1::test;

    use super::*;
    use crate::workbench::editor_group::Rev;

    fn file(name: &str) -> TabKey {
        TabKey::File(Path::new("/repo").join(name).into())
    }

    fn commands(menu: &[Vec<(TabCommand, bool)>]) -> Vec<Vec<TabCommand>> {
        menu.iter()
            .map(|section| section.iter().map(|(command, _)| *command).collect())
            .collect()
    }

    fn enabled(menu: &[Vec<(TabCommand, bool)>], command: TabCommand) -> bool {
        menu.iter().flatten().find(|(c, _)| *c == command).expect("in the menu").1
    }

    use TabCommand::*;

    const CLOSE: [TabCommand; 5] = [Close, CloseOthers, CloseRight, CloseSaved, CloseAll];

    #[test]
    fn a_file_tab_has_every_section() {
        let mut group = EditorGroup::default();
        group.open(file("a.rs"), false);
        group.open(file("b.rs"), false);
        let menu = tab_menu(&file("b.rs"), &group, false, false);
        assert_eq!(
            commands(&menu),
            [
                CLOSE.to_vec(),
                vec![CopyPath, CopyRelativePath],
                vec![RevealInFinder, RevealInExplorer],
                vec![Pin],
            ]
        );
        assert!(!enabled(&menu, CloseRight), "the last tab");
        assert!(enabled(&menu, CloseOthers));
        assert!(enabled(&tab_menu(&file("a.rs"), &group, false, false), CloseRight));
    }

    #[test]
    fn diffs_and_versions_show_their_right_side() {
        let mut group = EditorGroup::default();
        let changes = TabKey::Diff { group: ChangeGroup::Changes, path: "a.rs".into() };
        let merge = TabKey::Diff { group: ChangeGroup::Merge, path: "m.rs".into() };
        let staged = TabKey::Diff { group: ChangeGroup::Staged, path: "a.rs".into() };
        let head = TabKey::Revision { path: "a.rs".into(), rev: Rev::Head };
        let conflict = TabKey::SaveConflict(Path::new("/repo/a.rs").into());
        for key in [&changes, &merge, &staged, &head, &conflict] {
            group.open(key.clone(), false);
        }
        // A file on disk: 在 Finder 中显示 too.
        for key in [&changes, &merge, &conflict] {
            assert_eq!(commands(&tab_menu(key, &group, false, false))[2], [RevealInFinder, RevealInExplorer]);
        }
        // A `git:` file: not in Finder.
        for key in [&staged, &head] {
            let menu = commands(&tab_menu(key, &group, false, false));
            assert_eq!(menu[1], [CopyPath, CopyRelativePath]);
            assert_eq!(menu[2], [RevealInExplorer]);
        }
    }

    /// `markdown-preview`「从右键菜单打开预览」.
    #[test]
    fn a_markdown_file_can_show_rendered() {
        let mut group = EditorGroup::default();
        let changes = TabKey::Diff { group: ChangeGroup::Changes, path: "a.md".into() };
        for key in [&file("a.md"), &changes] {
            group.open(key.clone(), false);
            let menu = tab_menu(key, &group, false, true);
            assert_eq!(
                commands(&menu)[1..4],
                [
                    vec![CopyPath, CopyRelativePath],
                    vec![OpenPreview],
                    vec![RevealInFinder, RevealInExplorer],
                ]
            );
        }
    }

    #[test]
    fn the_settings_page_has_no_file_items() {
        let mut group = EditorGroup::default();
        group.open(TabKey::Settings, false);
        let menu = tab_menu(&TabKey::Settings, &group, false, false);
        assert_eq!(commands(&menu), [CLOSE.to_vec(), vec![Pin]]);
        assert!(!enabled(&menu, CloseOthers), "the only tab");
        assert!(!enabled(&menu, CloseRight));
        let commit = TabKey::Commit { hash: "945f4be".into() };
        group.open(commit.clone(), false);
        assert_eq!(commands(&tab_menu(&commit, &group, false, false)), [CLOSE.to_vec(), vec![Pin]]);
    }

    #[test]
    fn previews_add_keep_open() {
        let mut group = EditorGroup::default();
        group.open(file("a.rs"), false);
        group.open(file("b.rs"), true);
        let menu = tab_menu(&file("b.rs"), &group, true, false);
        assert_eq!(menu.last().unwrap(), &[(KeepOpen, true), (Pin, true)]);
        // On a tab that is no preview, there but disabled.
        let menu = tab_menu(&file("a.rs"), &group, true, false);
        assert_eq!(menu.last().unwrap(), &[(KeepOpen, false), (Pin, true)]);
        group.stick(&file("a.rs"));
        let menu = tab_menu(&file("a.rs"), &group, true, false);
        assert_eq!(menu.last().unwrap(), &[(KeepOpen, false), (Unpin, true)]);
    }
}
