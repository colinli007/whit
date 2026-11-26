//! More than one window (`workbench-layout`「多窗口」).
use super::*;

fn origin(harness: &Harness, cx: &mut TestAppContext) -> Point<Pixels> {
    harness.update(cx, |window, _| window.bounds().origin)
}

#[gpui_kit::test]
async fn a_new_window_opens_on_the_welcome_page_off_the_others(cx: &mut TestAppContext) {
    let repository = repository_with_changes(&["a.txt"]);
    let first = open_window(Some(repository.path().to_path_buf()), cx);
    first.wait_for(&[(Changes, "a.txt")], cx).await;

    let second = first.open_new_window(cx);
    assert_eq!(cx.update(|cx| cx.windows().len()), 2);
    assert_eq!(second.root(cx), None);
    // The first window keeps its repository.
    assert_eq!(first.root(cx), Some(canonical(repository.path())));

    // Centered like the one before it, the next one steps down and right.
    let third = second.open_new_window(cx);
    let step = origin(&third, cx) - origin(&second, cx);
    assert_eq!(step, point(px(30.), px(30.)));
}

#[gpui_kit::test]
async fn every_window_lists_the_same_recent_folders(cx: &mut TestAppContext) {
    let first = open_window(None, cx);
    let second = first.open_new_window(cx);
    second.update(cx, |window, cx| {
        window.render_frame(cx);
        assert!(window.try_find(("recent-folder", 0usize)).is_none());
    });

    let repository = repository_with_changes(&["a.txt"]);
    let view = first.view.clone();
    let folder = repository.path().to_path_buf();
    first.update(cx, |window, cx| {
        view.update(cx, |view, cx| view.open_folder(folder, window, cx))
    });
    first.wait_for(&[(Changes, "a.txt")], cx).await;

    let name = repository
        .path()
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    assert_eq!(
        second.label(("recent-folder", 0usize), cx).as_deref(),
        Some(name.as_str())
    );
}
