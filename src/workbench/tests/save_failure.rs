//! A save refused by the file's permissions (`file-editor`「保存失败的通知」).
use std::{fs, os::unix::fs::PermissionsExt as _};

use super::*;

/// `a.txt` made read-only, edited to start with `x`, and ⌘S pressed.
async fn read_only(cx: &mut TestAppContext) -> (TempDir, Harness) {
    let repository = repository_with_changes(&["a.txt"]);
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.wait_for(&[(Changes, "a.txt")], cx).await;
    let path = repository.path().join("a.txt");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o444)).unwrap();
    harness.open_file("a.txt", cx);
    harness.update(cx, |window, cx| {
        window.render_frame(cx);
        window.input("x", cx);
    });
    cx.run_until_parked();
    harness.press("cmd-s", cx);
    cx.run_until_parked();
    harness.notices_shown(cx);
    (repository, harness)
}

/// 「没有写权限」 and its buttons.
#[gpui_kit::test]
async fn a_read_only_file_offers_to_overwrite(cx: &mut TestAppContext) {
    let (repository, harness) = read_only(cx).await;
    for button in ["save-unlock", "save-as", "save-revert"] {
        assert!(harness.shows_element(button, cx), "{button}");
    }
    assert!(harness.is_dirty("a.txt", cx));
    assert_eq!(fs::read_to_string(repository.path().join("a.txt")).unwrap(), "after\n");
}

/// 「覆盖只读文件」.
#[gpui_kit::test]
async fn overwriting_makes_it_writable_and_saves(cx: &mut TestAppContext) {
    let (repository, harness) = read_only(cx).await;
    harness.click("save-unlock", cx);
    cx.run_until_parked();
    assert_eq!(fs::read_to_string(repository.path().join("a.txt")).unwrap(), "xafter\n");
    assert!(!harness.is_dirty("a.txt", cx));
    harness.notices_shown(cx);
    assert!(!harness.shows_element("save-unlock", cx), "the notice is gone");
}

/// 「放弃修改」.
#[gpui_kit::test]
async fn reverting_drops_the_edits(cx: &mut TestAppContext) {
    let (_repository, harness) = read_only(cx).await;
    harness.click("save-revert", cx);
    cx.run_until_parked();
    assert!(!harness.is_dirty("a.txt", cx));
    let text = harness.view.read_with(cx, |view, cx| {
        let buffer = view.editors.buffers[&*harness.file_path("a.txt")].buffer.read(cx);
        buffer.editor().expect("text").read(cx).value().to_string()
    });
    assert_eq!(text, "after\n");
    harness.notices_shown(cx);
    assert!(!harness.shows_element("save-revert", cx), "the notice is gone");
}

/// 「另存为...」: the text in the chosen file, whose tab takes the place of
/// the old one.
#[gpui_kit::test]
async fn saving_elsewhere_replaces_the_tab(cx: &mut TestAppContext) {
    let (repository, harness) = read_only(cx).await;
    let target = canonical(repository.path()).join("copy.txt");
    harness.click("save-as", cx);
    cx.run_until_parked();
    assert!(cx.did_prompt_for_new_path());
    let chosen = target.clone();
    cx.simulate_new_path_selection(move |_| Some(chosen));
    cx.run_until_parked();
    assert_eq!(fs::read_to_string(&target).unwrap(), "xafter\n");
    assert_eq!(harness.tabs(cx), [TabKey::File(target.into())]);
}
