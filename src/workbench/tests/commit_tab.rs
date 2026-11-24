//! A commit's changes in a tab of their own (`commit-diff`), as VS Code's
//! `git.viewCommit` opens them.
use gpui_kit::component::diff::DiffFileStatus;

use super::*;

fn head(path: &Path) -> String {
    git_output(path, &["rev-parse", "HEAD"]).trim().to_owned()
}

fn commit(path: &Path, message: &str) -> String {
    git(path, &["add", "--all"]);
    git(path, &["commit", "--quiet", "--message", message]);
    head(path)
}

/// 120 numbered lines, the `changed` ones rewritten.
fn lines(changed: &[usize]) -> String {
    (0..120)
        .map(|ix| {
            if changed.contains(&ix) {
                format!("changed {ix}\n")
            } else {
                format!("line {ix}\n")
            }
        })
        .collect()
}

fn commit_tab(hash: &str) -> TabKey {
    TabKey::Commit {
        hash: hash.to_owned().into(),
    }
}

impl Harness {
    fn open_commit(&self, hash: &str, reveal: Option<&str>, cx: &mut TestAppContext) {
        let view = self.view.clone();
        let (hash, reveal) = (
            SharedString::from(hash.to_owned()),
            reveal.map(|path| SharedString::from(path.to_owned())),
        );
        self.update(cx, |window, cx| {
            view.update(cx, |view, cx| view.open_commit(hash, reveal, window, cx))
        });
        cx.run_until_parked();
    }

    /// The files of the diff, as git names them, with their status.
    fn diff_files(&self, cx: &mut TestAppContext) -> Vec<(String, DiffFileStatus)> {
        self.view.read_with(cx, |view, cx| {
            view.repository
                .as_ref()
                .expect("repository")
                .diff
                .read(cx)
                .files()
                .iter()
                .map(|file| (file.path().to_string(), file.status()))
                .collect()
        })
    }

    /// Whether a line of the `ix`th file of the diff is in view: its line
    /// number cell, `("line", n)`, sits under the file's `("diff-file", ix)`.
    fn shows_file(&self, ix: usize, cx: &mut TestAppContext) -> bool {
        let file = ElementId::from(("diff-file", ix));
        self.update(cx, |window, cx| {
            window.render_frame(cx);
            (0..130usize).any(|line| {
                window
                    .find_all(("line", line))
                    .iter()
                    .any(|cell| cell.visible() && cell.path().contains(&file))
            })
        })
    }
}

/// A repository whose history is: "first" adds `a.txt`, `b.txt`, `c.txt`;
/// "数字人和声音" changes `a.txt`, deletes `b.txt` and renames `c.txt`
/// to `d.txt`.
struct History {
    repository: TempDir,
    harness: Harness,
    first: String,
    second: String,
}

async fn history(cx: &mut TestAppContext) -> History {
    let repository = new_repository();
    let path = repository.path();
    write(path, "a.txt", lines(&[]));
    write(path, "b.txt", "b\n");
    write(path, "c.txt", "same content\nfor the rename\n");
    let first = commit(path, "first");
    write(path, "a.txt", lines(&[3]));
    std::fs::remove_file(path.join("b.txt")).expect("delete b.txt");
    git(path, &["mv", "c.txt", "d.txt"]);
    let second = commit(path, "数字人和声音\n\nbody");
    let harness = open_window(Some(path.to_path_buf()), cx);
    harness.wait_for(&[], cx).await;
    History {
        repository,
        harness,
        first,
        second,
    }
}

#[gpui_kit::test]
async fn a_commit_opens_beside_the_file_with_its_title(cx: &mut TestAppContext) {
    let History { repository: _repository, harness, second, .. } = history(cx).await;
    harness.open_file("a.txt", cx);
    harness.open_commit(&second, Some("a.txt"), cx);
    assert_eq!(
        harness.tabs(cx),
        [harness.file_tab("a.txt"), commit_tab(&second)]
    );
    assert_eq!(harness.active_tab(cx), Some(commit_tab(&second)));
    let title = format!("{} - 数字人和声音", &second[..7]);
    assert_eq!(harness.label(tab_id(&commit_tab(&second)), cx).as_deref(), Some(title.as_str()));

    // The same commit again: the same tab.
    harness.click(tab_id(&harness.file_tab("a.txt")), cx);
    harness.open_commit(&second, None, cx);
    assert_eq!(harness.tabs(cx).len(), 2);
    assert_eq!(harness.active_tab(cx), Some(commit_tab(&second)));
}

#[gpui_kit::test]
async fn every_file_of_the_commit_against_its_first_parent(cx: &mut TestAppContext) {
    let History { repository: _repository, harness, first, second } = history(cx).await;
    harness.open_commit(&second, None, cx);
    assert_eq!(
        harness.diff_files(cx),
        [
            ("a.txt".to_owned(), DiffFileStatus::Modified),
            ("b.txt".to_owned(), DiffFileStatus::Deleted),
            ("d.txt".to_owned(), DiffFileStatus::Renamed),
        ]
    );
    // A root commit adds every file.
    harness.open_commit(&first, None, cx);
    let statuses: Vec<_> = harness.diff_files(cx).into_iter().map(|(_, status)| status).collect();
    assert_eq!(statuses, [DiffFileStatus::Added; 3]);
    // Switching between the two commit tabs shows each one's files.
    harness.click(tab_id(&commit_tab(&second)), cx);
    assert_eq!(harness.diff_files(cx).len(), 3);
    assert_eq!(harness.diff_files(cx)[1].1, DiffFileStatus::Deleted);
}

#[gpui_kit::test]
async fn a_merge_shows_what_it_brought_in(cx: &mut TestAppContext) {
    let History { repository, harness, first, .. } = history(cx).await;
    let path = repository.path();
    git(path, &["checkout", "--quiet", "-b", "feature", &first]);
    write(path, "feature.txt", "f\n");
    commit(path, "feature");
    git(path, &["checkout", "--quiet", "main"]);
    git(path, &["merge", "--quiet", "--no-ff", "--no-edit", "feature"]);
    let merge = head(path);
    harness.open_commit(&merge, None, cx);
    assert_eq!(
        harness.diff_files(cx),
        [("feature.txt".to_owned(), DiffFileStatus::Added)]
    );
}

#[gpui_kit::test]
async fn opening_for_a_file_scrolls_to_it(cx: &mut TestAppContext) {
    let repository = new_repository();
    let path = repository.path();
    for name in ["a.txt", "b.txt", "c.txt"] {
        write(path, name, lines(&[]));
    }
    commit(path, "first");
    for name in ["a.txt", "b.txt", "c.txt"] {
        write(path, name, lines(&[3, 100]));
    }
    let second = commit(path, "second");
    let harness = open_window(Some(path.to_path_buf()), cx);
    harness.wait_for(&[], cx).await;

    harness.open_commit(&second, Some("c.txt"), cx);
    assert!(harness.shows_file(2, cx), "c.txt is in view");
    assert!(!harness.shows_file(0, cx), "a.txt is scrolled past");

    // Open for another file: the tab scrolls to it.
    harness.open_commit(&second, Some("a.txt"), cx);
    assert!(harness.shows_file(0, cx));
    assert!(!harness.shows_file(2, cx));
}

#[gpui_kit::test]
async fn the_commit_tab_has_the_diff_buttons_and_no_path(cx: &mut TestAppContext) {
    let History { repository: _repository, harness, second, .. } = history(cx).await;
    harness.open_commit(&second, None, cx);
    harness.update(cx, |window, cx| {
        window.render_frame(cx);
        for id in ["previous-change", "next-change", "toggle-inline"] {
            assert!(window.try_find(id).is_some(), "{id}");
        }
        assert!(window.try_find("open-file").is_none());
        assert!(window.try_find("breadcrumbs").is_none());
    });
}

#[gpui_kit::test]
async fn the_next_change_may_be_in_the_next_file(cx: &mut TestAppContext) {
    let repository = new_repository();
    let path = repository.path();
    write(path, "a.txt", lines(&[]));
    write(path, "b.txt", lines(&[]));
    commit(path, "first");
    write(path, "a.txt", lines(&[2]));
    write(path, "b.txt", lines(&[110]));
    let second = commit(path, "second");
    let harness = open_window(Some(path.to_path_buf()), cx);
    harness.wait_for(&[], cx).await;
    harness.open_commit(&second, None, cx);
    assert!(harness.shows_file(0, cx));

    // At `a.txt`'s one change, the next is `b.txt`'s.
    harness.click("next-change", cx);
    cx.run_until_parked();
    assert!(harness.shows_file(0, cx), "a.txt's change");
    harness.click("next-change", cx);
    cx.run_until_parked();
    assert!(harness.shows_file(1, cx));
    assert!(!harness.shows_file(0, cx));
}

#[gpui_kit::test]
async fn a_refresh_leaves_the_commit_tab_as_it_was(cx: &mut TestAppContext) {
    let History { repository, harness, second, .. } = history(cx).await;
    harness.open_commit(&second, None, cx);
    let diff = harness
        .view
        .read_with(cx, |view, _| view.repository.as_ref().unwrap().diff.clone());
    harness.update(cx, |_, cx| {
        diff.update(cx, |diff, cx| diff.set_file_collapsed("a.txt", true, cx))
    });

    write(repository.path(), "a.txt", "edited elsewhere\n");
    harness.press("cmd-r", cx);
    harness.wait_for(&[(Changes, "a.txt")], cx).await;
    assert_eq!(harness.active_tab(cx), Some(commit_tab(&second)));
    assert!(diff.read_with(cx, |diff, _| diff.is_file_collapsed("a.txt")));
    assert_eq!(harness.diff_files(cx).len(), 3);
}

#[gpui_kit::test]
async fn commit_tabs_close_with_the_folder(cx: &mut TestAppContext) {
    let History { repository: _repository, harness, second, .. } = history(cx).await;
    harness.open_commit(&second, None, cx);
    harness.press("cmd-,", cx);
    cx.run_until_parked();
    let view = harness.view.clone();
    harness.update(cx, |window, cx| {
        view.update(cx, |view, cx| view.close_folder(&crate::CloseFolder, window, cx))
    });
    cx.run_until_parked();
    assert_eq!(harness.tabs(cx), [TabKey::Settings]);
}

#[gpui_kit::test]
async fn a_commit_that_cannot_be_read_says_why(cx: &mut TestAppContext) {
    let History { repository: _repository, harness, .. } = history(cx).await;
    harness.open_commit("0123456789abcdef0123456789abcdef01234567", None, cx);
    let message = harness.label("diff-message", cx).expect("a message");
    assert!(message.contains("git"), "{message}");
}
