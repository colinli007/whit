//! What a change opens, and which change row a tab belongs to: VS Code's git
//! extension's `getLeftResource` / `getRightResource` / `getTitle` for
//! `git.openChange`, and the SCM view's `scm.autoReveal`.
use std::path::Path;

use gpui_kit::SharedString;

use super::editor_group::{Rev, TabKey};
use crate::git::{ChangeGroup, ChangedFile, StatusLetter};

/// The words a tab of one side of a change has after its name.
const SUFFIXES: [&str; 4] = ["工作树", "已删除", "未跟踪", "索引"];

/// The suffix `text` names, for a tab restored from the session.
pub(super) fn known_suffix(text: &str) -> Option<&'static str> {
    SUFFIXES.into_iter().find(|suffix| *suffix == text)
}

/// The tab a change opens in, with the words after its name.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct OpenTarget {
    pub key: TabKey,
    /// Only for a tab that shows no diff; a diff tab's title says its side.
    pub suffix: Option<&'static str>,
}

/// What opening `changed` shows. A change with two sides opens a diff; one
/// side only opens that side by itself: the file for an untracked or
/// conflicted one, the stored version for a new staged or deleted one.
pub(super) fn open_target(changed: &ChangedFile, root: &Path) -> OpenTarget {
    let path = changed.file.path().clone();
    let file = || TabKey::File(root.join(path.as_ref()).into());
    let revision = |rev| TabKey::Revision {
        path: path.clone(),
        rev,
    };
    let (key, suffix) = match (changed.group, changed.letter) {
        (ChangeGroup::Merge, _) => (file(), Some("工作树")),
        (_, StatusLetter::Deleted) => (revision(Rev::Head), Some("已删除")),
        (ChangeGroup::Changes, StatusLetter::Untracked) => (file(), Some("未跟踪")),
        (ChangeGroup::Staged, StatusLetter::Added) => (revision(Rev::Index), Some("索引")),
        (group, _) => (TabKey::Diff { group, path }, None),
    };
    OpenTarget { key, suffix }
}

/// The change row `key` reveals, as VS Code's `scm.autoReveal` finds the
/// active editor's file among the resources, the last group first. Only a
/// tab on the file itself has one: a file tab, a diff of 更改 whose right
/// side is the file, or a comparison of a save conflict; a staged diff or a
/// stored version shows a `git:` URI.
pub(super) fn row_of(
    key: &TabKey,
    files: &[ChangedFile],
    root: &Path,
) -> Option<(ChangeGroup, SharedString)> {
    let path: SharedString = match key {
        TabKey::File(abs_path) | TabKey::SaveConflict(abs_path) => {
            let relative = abs_path.strip_prefix(root).ok()?;
            relative
                .components()
                .map(|part| part.as_os_str().to_string_lossy())
                .collect::<Vec<_>>()
                .join("/")
                .into()
        }
        TabKey::Diff {
            group: ChangeGroup::Changes,
            path,
        }
        | TabKey::Compare { right: path, .. } => path.clone(),
        TabKey::Diff { .. }
        | TabKey::Revision { .. }
        | TabKey::Commit { .. }
        | TabKey::Settings
        | TabKey::ReplacePreview(_)
        | TabKey::Output(_) => {
            return None;
        }
    };
    [ChangeGroup::Changes, ChangeGroup::Staged, ChangeGroup::Merge]
        .into_iter()
        .find(|&group| {
            files
                .iter()
                .any(|changed| changed.group == group && changed.file.path() == &path)
        })
        .map(|group| (group, path))
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;
    use gpui_kit::component::diff::DiffFile;

    fn changed(group: ChangeGroup, letter: StatusLetter, path: &str) -> ChangedFile {
        let patch = format!(
            "diff --git a/{path} b/{path}\n--- a/{path}\n+++ b/{path}\n@@ -1 +1 @@\n-a\n+b\n"
        );
        ChangedFile {
            group,
            letter,
            file: DiffFile::parse(&patch).expect("patch").remove(0),
            patch: patch.into(),
        }
    }

    fn target(group: ChangeGroup, letter: StatusLetter) -> OpenTarget {
        open_target(&changed(group, letter, "src/a.rs"), Path::new("/repo"))
    }

    #[test]
    fn each_change_opens_what_vs_code_opens() {
        use ChangeGroup::{Changes, Merge, Staged};
        use StatusLetter::{Added, Conflicted, Deleted, Modified, Renamed, Untracked};
        let diff = |group| TabKey::Diff {
            group,
            path: "src/a.rs".into(),
        };
        let file = TabKey::File(Path::new("/repo/src/a.rs").into());
        let revision = |rev| TabKey::Revision {
            path: "src/a.rs".into(),
            rev,
        };
        let cases = [
            (Changes, Modified, diff(Changes), None),
            (Staged, Renamed, diff(Staged), None),
            (Changes, Untracked, file.clone(), Some("未跟踪")),
            (Staged, Added, revision(Rev::Index), Some("索引")),
            (Changes, Deleted, revision(Rev::Head), Some("已删除")),
            (Staged, Deleted, revision(Rev::Head), Some("已删除")),
            (Merge, Conflicted, file, Some("工作树")),
        ];
        for (group, letter, key, suffix) in cases {
            assert_eq!(
                target(group, letter),
                OpenTarget { key, suffix },
                "{group:?} {letter:?}"
            );
        }
    }

    #[test]
    fn a_tab_on_the_file_reveals_its_row() {
        let root = Path::new("/repo");
        let files = [
            changed(ChangeGroup::Staged, StatusLetter::Modified, "a.rs"),
            changed(ChangeGroup::Changes, StatusLetter::Modified, "a.rs"),
            changed(ChangeGroup::Staged, StatusLetter::Modified, "b.rs"),
        ];
        let file = |path: &str| TabKey::File(root.join(path).into());
        // 更改 comes first, as VS Code searches the groups from the last.
        assert_eq!(
            row_of(&file("a.rs"), &files, root),
            Some((ChangeGroup::Changes, "a.rs".into()))
        );
        assert_eq!(
            row_of(&file("b.rs"), &files, root),
            Some((ChangeGroup::Staged, "b.rs".into()))
        );
        let staged_diff = TabKey::Diff {
            group: ChangeGroup::Staged,
            path: "a.rs".into(),
        };
        assert_eq!(row_of(&staged_diff, &files, root), None);
        assert_eq!(row_of(&file("c.rs"), &files, root), None);
        assert_eq!(row_of(&TabKey::File(Path::new("/elsewhere/a.rs").into()), &files, root), None);
    }
}
