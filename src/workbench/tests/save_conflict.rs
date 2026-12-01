//! A save that finds the file changed on disk (`file-watching`「保存冲突」
//! 「解决保存冲突标签」).
use std::fs;

use super::*;
use crate::watcher::Change;

impl Harness {
    /// Past a notice's slide-in, which runs on the simulated clock.
    pub(super) fn notices_shown(&self, cx: &mut TestAppContext) {
        cx.executor().advance_clock(Duration::from_secs(1));
        cx.run_until_parked();
    }
}

/// `a.txt` edited in its tab to start with `y`, while the disk's third line
/// became `x`; ⌘S found the conflict.
async fn conflicted(cx: &mut TestAppContext) -> (TempDir, Harness) {
    let repository = new_repository();
    let root = repository.path();
    write(root, "a.txt", "one\ntwo\nthree\n");
    commit_all(root);
    let harness = open_window(Some(root.to_path_buf()), cx);
    harness.wait_for(&[], cx).await;
    harness.open_file("a.txt", cx);
    harness.update(cx, |window, cx| {
        window.render_frame(cx);
        window.input("y", cx);
    });
    cx.run_until_parked();
    write(root, "a.txt", "one\ntwo\nx\n");
    harness.changed(&[Change::Worktree("a.txt".into())], cx);
    harness.press("cmd-s", cx);
    cx.run_until_parked();
    harness.notices_shown(cx);
    (repository, harness)
}

fn read(repository: &TempDir) -> String {
    fs::read_to_string(repository.path().join("a.txt")).expect("read")
}

/// `file-watching`「覆盖外部修改」.
#[gpui_kit::test]
async fn overwriting_writes_the_editor_s_text(cx: &mut TestAppContext) {
    let (repository, harness) = conflicted(cx).await;
    assert!(harness.shows_element("save-compare", cx));
    assert_eq!(read(&repository), "one\ntwo\nx\n", "not written");
    harness.click("save-overwrite", cx);
    cx.run_until_parked();
    assert_eq!(read(&repository), "yone\ntwo\nthree\n");
    assert!(!harness.is_dirty("a.txt", cx));
    harness.notices_shown(cx);
    assert!(!harness.shows_element("save-compare", cx), "the notice is gone");
}

/// `file-watching`「先比较」「比较后覆盖」.
#[gpui_kit::test]
async fn comparing_then_keeping_the_edits(cx: &mut TestAppContext) {
    let (repository, harness) = conflicted(cx).await;
    harness.click("save-compare", cx);
    cx.run_until_parked();
    let conflict = TabKey::SaveConflict(harness.file_path("a.txt"));
    assert_eq!(harness.active_tab(cx), Some(conflict.clone()));
    assert!(!harness.is_preview(&conflict, cx));
    harness.notices_shown(cx);
    assert!(!harness.shows_element("save-compare", cx), "the guide has no buttons");
    let diff = harness.diff(cx);
    cx.read(|cx| {
        let diff = diff.read(cx);
        assert!(diff.has_changes());
        let file = &diff.files()[0];
        assert_eq!((file.additions(), file.deletions()), (2, 2));
    });

    harness.click("accept-local-changes", cx);
    cx.run_until_parked();
    assert_eq!(read(&repository), "yone\ntwo\nthree\n");
    assert!(!harness.tabs(cx).contains(&conflict));
    assert_eq!(harness.active_tab(cx), Some(harness.file_tab("a.txt")));
    assert!(!harness.is_dirty("a.txt", cx));
}

/// `file-watching`「比较后放弃」.
#[gpui_kit::test]
async fn comparing_then_reverting(cx: &mut TestAppContext) {
    let (repository, harness) = conflicted(cx).await;
    harness.click("save-compare", cx);
    cx.run_until_parked();
    harness.click("revert-local-changes", cx);
    cx.run_until_parked();
    assert_eq!(read(&repository), "one\ntwo\nx\n", "the disk is left alone");
    assert_eq!(harness.active_tab(cx), Some(harness.file_tab("a.txt")));
    assert!(!harness.is_dirty("a.txt", cx));
    let text = harness.view.read_with(cx, |view, cx| {
        let buffer = view.editors.buffers[&*harness.file_path("a.txt")].buffer.read(cx);
        buffer.editor().expect("text").read(cx).value().to_string()
    });
    assert_eq!(text, "one\ntwo\nx\n");
}

/// The disk changing again while the comparison shows updates its left side.
#[gpui_kit::test]
async fn the_comparison_follows_the_disk(cx: &mut TestAppContext) {
    let (repository, harness) = conflicted(cx).await;
    harness.click("save-compare", cx);
    cx.run_until_parked();
    write(repository.path(), "a.txt", "yone\ntwo\nthree\n");
    harness.changed(&[Change::Worktree("a.txt".into())], cx);
    let diff = harness.diff(cx);
    cx.read(|cx| assert!(!diff.read(cx).has_changes(), "both sides the same now"));
}
