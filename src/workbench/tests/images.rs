//! Images show as VS Code's image preview shows them (`file-editor`「图片预览」,
//! `worktree-diff`「图片的改动」): a file tab shows the image, a diff tab the
//! versions side by side, or one alone when the other side does not exist.
use super::*;
use crate::git::fixtures::{PNG_2X1, PNG_3X2};
use crate::watcher::Change;
use crate::workbench::image_preview::IMAGE_LOAD_ERROR;

/// An SVG that declares its size, four by two.
const SVG_4X2: &str =
    r#"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="2"><rect width="4" height="2" fill="red"/></svg>"#;

impl Harness {
    fn file_is_text(&self, path: &str, cx: &mut TestAppContext) -> bool {
        self.view.read_with(cx, |view, cx| {
            let buffer = view.editors.buffers[&*self.file_path(path)].buffer.read(cx);
            buffer.editor().is_some()
        })
    }
}

#[gpui_kit::test]
async fn an_image_file_opens_in_the_image_preview(cx: &mut TestAppContext) {
    let repository = new_repository();
    let path = repository.path();
    write(path, "logo.png", PNG_2X1);
    write(path, "broken.png", b"\x89PNG\r\n\x1a\n\0\0\0\r");
    commit_all(path);
    let harness = open_window(Some(path.to_path_buf()), cx);
    cx.run_until_parked();

    harness.open_file("logo.png", cx);
    assert_eq!(harness.label("image-preview", cx).as_deref(), Some("2x1"));
    assert!(!harness.file_is_text("logo.png", cx));
    // A PNG is no SVG: it has no source text to reopen as.
    assert!(!harness.shows("reopen-file", cx));

    // Changed on disk, it is read again.
    write(path, "logo.png", PNG_3X2);
    harness.changed(&[Change::Worktree("logo.png".into())], cx);
    assert_eq!(harness.label("image-preview", cx).as_deref(), Some("3x2"));

    harness.open_file("broken.png", cx);
    assert_eq!(harness.label("image-preview", cx).as_deref(), Some(IMAGE_LOAD_ERROR));
}

#[gpui_kit::test]
async fn an_svg_reopens_as_text_and_back(cx: &mut TestAppContext) {
    let repository = new_repository();
    let path = repository.path();
    write(path, "icon.svg", SVG_4X2);
    commit_all(path);
    let harness = open_window(Some(path.to_path_buf()), cx);
    cx.run_until_parked();

    harness.open_file("icon.svg", cx);
    assert_eq!(harness.label("image-preview", cx).as_deref(), Some("4x2"));
    assert!(harness.shows("reopen-file", cx));

    harness.click("reopen-file", cx);
    cx.run_until_parked();
    assert!(harness.file_is_text("icon.svg", cx));
    assert!(!harness.shows("image-preview", cx));

    harness.click("reopen-file", cx);
    cx.run_until_parked();
    assert_eq!(harness.label("image-preview", cx).as_deref(), Some("4x2"));
}

#[gpui_kit::test]
async fn a_changed_image_shows_both_versions(cx: &mut TestAppContext) {
    let repository = new_repository();
    let path = repository.path();
    write(path, "a.png", PNG_2X1);
    commit_all(path);
    write(path, "a.png", PNG_3X2);
    let harness = open_window(Some(path.to_path_buf()), cx);
    harness.wait_for(&[(Changes, "a.png")], cx).await;
    harness.click(file_row_id(Changes, "a.png"), cx);
    cx.run_until_parked();

    assert_eq!(harness.active_tab(cx), Some(diff_tab(Changes, "a.png")));
    assert_eq!(harness.label("image-original", cx).as_deref(), Some("2x1"));
    assert_eq!(harness.label("image-modified", cx).as_deref(), Some("3x2"));
    // An image has no changes to step through or lay out inline.
    assert!(harness.shows("open-file", cx));
    assert!(!harness.shows("next-change", cx));
    assert!(!harness.shows("toggle-inline", cx));

    // Staged, it is HEAD against the index; the working tree changes again.
    git(path, &["add", "a.png"]);
    write(path, "a.png", PNG_2X1);
    harness.press("cmd-r", cx);
    harness.wait_for(&[(Staged, "a.png"), (Changes, "a.png")], cx).await;
    harness.click(file_row_id(Staged, "a.png"), cx);
    cx.run_until_parked();
    assert_eq!(harness.label("image-original", cx).as_deref(), Some("2x1"));
    assert_eq!(harness.label("image-modified", cx).as_deref(), Some("3x2"));

    harness.click(file_row_id(Changes, "a.png"), cx);
    cx.run_until_parked();
    assert_eq!(harness.label("image-original", cx).as_deref(), Some("3x2"));
    assert_eq!(harness.label("image-modified", cx).as_deref(), Some("2x1"));
}

#[gpui_kit::test]
async fn a_new_or_deleted_image_shows_alone(cx: &mut TestAppContext) {
    let repository = new_repository();
    let path = repository.path();
    write(path, "old.png", PNG_3X2);
    commit_all(path);
    write(path, "new.png", PNG_2X1);
    std::fs::remove_file(path.join("old.png")).expect("delete");
    let harness = open_window(Some(path.to_path_buf()), cx);
    harness.wait_for(&[(Changes, "new.png"), (Changes, "old.png")], cx).await;

    // One side only opens that side by itself, as VS Code's git extension
    // does: the untracked file, and the deleted one's HEAD version.
    harness.click(file_row_id(Changes, "new.png"), cx);
    cx.run_until_parked();
    assert_eq!(harness.active_tab(cx), Some(harness.file_tab("new.png")));
    assert_eq!(harness.label("image-preview", cx).as_deref(), Some("2x1"));
    assert!(!harness.shows("image-original", cx));

    harness.click(file_row_id(Changes, "old.png"), cx);
    cx.run_until_parked();
    assert_eq!(
        harness.active_tab(cx),
        Some(TabKey::Revision {
            path: "old.png".into(),
            rev: editor_group::Rev::Head,
        })
    );
    assert_eq!(harness.label("image-preview", cx).as_deref(), Some("3x2"));
    assert!(!harness.shows("image-modified", cx));
}
