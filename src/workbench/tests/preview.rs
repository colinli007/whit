//! Whether a look gives a preview tab, and where the keyboard goes
//! (`file-editor`「预览标签」, `worktree-diff`「点击文件打开 diff」).
use super::*;

/// `worktree-diff`「点击打开」「关闭预览时连续单击」.
#[gpui_kit::test]
async fn clicks_open_diff_tabs_that_stay_by_default(cx: &mut TestAppContext) {
    let repository = repository_with_changes(&["a.txt", "b.txt", "c.txt"]);
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness
        .wait_for(&[(Changes, "a.txt"), (Changes, "b.txt"), (Changes, "c.txt")], cx)
        .await;
    harness.click(file_row_id(Changes, "a.txt"), cx);
    harness.click(file_row_id(Changes, "b.txt"), cx);
    assert_eq!(
        harness.tabs(cx),
        [diff_tab(Changes, "a.txt"), diff_tab(Changes, "b.txt")]
    );
    assert_eq!(harness.active_tab(cx), Some(diff_tab(Changes, "b.txt")));
    assert!(!harness.is_preview(&diff_tab(Changes, "a.txt"), cx));
    assert!(!harness.is_preview(&diff_tab(Changes, "b.txt"), cx));
    assert!(harness.list_focused(cx), "the keyboard stays in the list");
}

/// `worktree-diff`「点击文件打开 diff」: a double click hands the keyboard to
/// the tab it opens.
#[gpui_kit::test]
async fn a_double_click_gives_the_tab_the_keyboard(cx: &mut TestAppContext) {
    let repository = repository_with_changes(&["a.txt"]);
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.wait_for(&[(Changes, "a.txt")], cx).await;
    harness.double_click(file_row_id(Changes, "a.txt"), cx);
    assert_eq!(harness.active_tab(cx), Some(diff_tab(Changes, "a.txt")));
    assert!(!harness.list_focused(cx));
}

/// `file-editor`「关掉设置时转为普通标签」.
#[gpui_kit::test]
async fn turning_previews_off_keeps_the_preview_tab(cx: &mut TestAppContext) {
    let repository = repository_with_changes(&["a.txt", "b.txt"]);
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.enable_previews(cx);
    harness.wait_for(&[(Changes, "a.txt"), (Changes, "b.txt")], cx).await;
    harness.click(file_row_id(Changes, "a.txt"), cx);
    assert!(harness.is_preview(&diff_tab(Changes, "a.txt"), cx));

    harness.write_settings("{}", cx);
    assert!(!harness.is_preview(&diff_tab(Changes, "a.txt"), cx));
    harness.click(file_row_id(Changes, "b.txt"), cx);
    assert_eq!(
        harness.tabs(cx),
        [diff_tab(Changes, "a.txt"), diff_tab(Changes, "b.txt")]
    );
}
