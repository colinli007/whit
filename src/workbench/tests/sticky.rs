//! Sticky tabs and closing with ⌘W (`file-editor`「固定标签」「固定标签不被
//! 误关」「没有标签时关闭窗口」).
use gpui_kit::test::ClickOptions;

use super::*;

/// A repository with `names` changed, each opened in turn for good; the
/// last one is active.
pub(super) async fn opened_files(names: &[&str], cx: &mut TestAppContext) -> (TempDir, Harness) {
    let repository = repository_with_changes(names);
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    let mut changes: Vec<_> = names.iter().map(|name| (Changes, *name)).collect();
    changes.sort();
    harness.wait_for(&changes, cx).await;
    for name in names {
        harness.open_tab(harness.file_tab(name), OpenAs::Open, cx);
    }
    (repository, harness)
}

impl Harness {
    pub(super) fn file_tabs(&self, names: &[&str]) -> Vec<TabKey> {
        names.iter().map(|name| self.file_tab(name)).collect()
    }

    pub(super) fn is_sticky(&self, key: &TabKey, cx: &mut TestAppContext) -> bool {
        self.view.read_with(cx, |view, _| view.editors.group.is_sticky(key))
    }

    /// Makes `name`'s tab active and presses ⌘K ⇧Enter on it.
    pub(super) fn toggle_pin(&self, name: &str, cx: &mut TestAppContext) {
        self.click(tab_id(&self.file_tab(name)), cx);
        cx.run_until_parked();
        self.press("cmd-k", cx);
        self.press("shift-enter", cx);
        cx.run_until_parked();
    }
}

#[gpui_kit::test]
async fn a_pinned_tab_moves_first_and_shows_its_pin(cx: &mut TestAppContext) {
    let (_repository, harness) = opened_files(&["a.txt", "b.txt", "c.txt"], cx).await;
    harness.toggle_pin("c.txt", cx);
    assert_eq!(harness.tabs(cx), harness.file_tabs(&["c.txt", "a.txt", "b.txt"]));
    let id = tab_id(&harness.file_tab("c.txt"));
    assert!(harness.shows_element(format!("{id}-unpin"), cx));
    assert!(!harness.shows_element(format!("{id}-close"), cx));

    // `file-editor`「点击图钉取消固定」.
    harness.toggle_pin("a.txt", cx);
    assert_eq!(harness.tabs(cx), harness.file_tabs(&["c.txt", "a.txt", "b.txt"]));
    harness.click(format!("{id}-unpin"), cx);
    cx.run_until_parked();
    assert_eq!(harness.tabs(cx), harness.file_tabs(&["a.txt", "c.txt", "b.txt"]));
    assert!(!harness.is_sticky(&harness.file_tab("c.txt"), cx));
    assert!(!harness.shows_element(format!("{id}-unpin"), cx));
}

#[gpui_kit::test]
async fn cmd_w_passes_over_a_pinned_tab(cx: &mut TestAppContext) {
    let (_repository, harness) = opened_files(&["a.txt", "b.txt", "c.txt"], cx).await;
    harness.toggle_pin("a.txt", cx);
    // Used last: a.txt, then c.txt, then b.txt.
    harness.click(tab_id(&harness.file_tab("b.txt")), cx);
    harness.click(tab_id(&harness.file_tab("c.txt")), cx);
    harness.click(tab_id(&harness.file_tab("a.txt")), cx);
    cx.run_until_parked();
    harness.press("cmd-w", cx);
    cx.run_until_parked();
    assert!(harness.tabs(cx).contains(&harness.file_tab("a.txt")));
    assert_eq!(harness.active_tab(cx), Some(harness.file_tab("c.txt")));
}

#[gpui_kit::test]
async fn a_middle_click_leaves_a_pinned_tab(cx: &mut TestAppContext) {
    let (_repository, harness) = opened_files(&["a.txt", "b.txt"], cx).await;
    harness.toggle_pin("a.txt", cx);
    let middle = || ClickOptions::new().with_button(MouseButton::Middle);
    harness.update(cx, |window, cx| {
        window.render_frame(cx);
        window.click_with_options(tab_id(&harness.file_tab("a.txt")), middle(), cx);
    });
    cx.run_until_parked();
    assert!(harness.tabs(cx).contains(&harness.file_tab("a.txt")));
    // An ordinary tab still closes.
    harness.update(cx, |window, cx| {
        window.render_frame(cx);
        window.click_with_options(tab_id(&harness.file_tab("b.txt")), middle(), cx);
    });
    cx.run_until_parked();
    assert_eq!(harness.tabs(cx), harness.file_tabs(&["a.txt"]));
}

/// `file-editor`「没有标签时按 ⌘W」.
#[gpui_kit::test]
async fn cmd_w_without_tabs_closes_the_window(cx: &mut TestAppContext) {
    let repository = repository_with_changes(&["a.txt"]);
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.wait_for(&[(Changes, "a.txt")], cx).await;
    let other = harness.open_new_window(cx);
    harness.update(cx, |window, _| window.activate_window());
    harness.press("cmd-w", cx);
    cx.run_until_parked();
    assert!(cx.update_window(harness.handle, |_, _, _| ()).is_err(), "closed");
    assert!(cx.update_window(other.handle, |_, _, _| ()).is_ok());
}

/// `file-editor`「欢迎页上按 ⌘W」.
#[gpui_kit::test]
async fn cmd_w_on_the_welcome_page_closes_it(cx: &mut TestAppContext) {
    let harness = open_window(None, cx);
    harness.press("cmd-w", cx);
    cx.run_until_parked();
    assert!(cx.update_window(harness.handle, |_, _, _| ()).is_err());
}
