//! Moving between tabs, reopening them and saving all (`file-editor`「切换标
//! 签」「重新打开已关闭的标签」「全部保存」「拖动标签」's keys).
use super::sticky::opened_files;
use super::*;

/// 「循环切换」.
#[gpui_kit::test]
async fn the_next_and_previous_tabs_wrap_around(cx: &mut TestAppContext) {
    let (_repository, harness) = opened_files(&["a.txt", "b.txt", "c.txt"], cx).await;
    harness.press("alt-cmd-right", cx);
    assert_eq!(harness.active_tab(cx), Some(harness.file_tab("a.txt")));
    assert!(harness.file_focused("a.txt", cx), "the keyboard goes with it");
    harness.press("cmd-{", cx);
    assert_eq!(harness.active_tab(cx), Some(harness.file_tab("c.txt")));
    harness.press("alt-cmd-left", cx);
    assert_eq!(harness.active_tab(cx), Some(harness.file_tab("b.txt")));
    harness.press("cmd-}", cx);
    assert_eq!(harness.active_tab(cx), Some(harness.file_tab("c.txt")));
}

/// 「按位置切换」.
#[gpui_kit::test]
async fn ctrl_and_a_number_goes_to_that_tab(cx: &mut TestAppContext) {
    let (_repository, harness) = opened_files(&["a.txt", "b.txt", "c.txt"], cx).await;
    harness.press("ctrl-2", cx);
    assert_eq!(harness.active_tab(cx), Some(harness.file_tab("b.txt")));
    harness.press("ctrl-5", cx);
    assert_eq!(harness.active_tab(cx), Some(harness.file_tab("b.txt")), "no fifth tab");
    harness.press("ctrl-0", cx);
    assert_eq!(harness.active_tab(cx), Some(harness.file_tab("c.txt")));
    harness.press("ctrl-1", cx);
    harness.press("cmd-9", cx);
    assert_eq!(harness.active_tab(cx), Some(harness.file_tab("c.txt")));
}

/// 「重新打开」.
#[gpui_kit::test]
async fn a_closed_tab_reopens_where_it_was(cx: &mut TestAppContext) {
    let (_repository, harness) = opened_files(&["a.txt", "b.txt", "c.txt"], cx).await;
    harness.click(tab_id(&harness.file_tab("b.txt")), cx);
    harness.press("cmd-w", cx);
    cx.run_until_parked();
    assert_eq!(harness.tabs(cx), harness.file_tabs(&["a.txt", "c.txt"]));
    harness.press("shift-cmd-t", cx);
    cx.run_until_parked();
    assert_eq!(harness.tabs(cx), harness.file_tabs(&["a.txt", "b.txt", "c.txt"]));
    assert_eq!(harness.active_tab(cx), Some(harness.file_tab("b.txt")));
}

/// 「连续重新打开」, passing over a file deleted meanwhile.
#[gpui_kit::test]
async fn closed_tabs_reopen_last_first(cx: &mut TestAppContext) {
    let (repository, harness) = opened_files(&["a.txt", "b.txt", "c.txt", "d.txt"], cx).await;
    for name in ["a.txt", "b.txt", "c.txt"] {
        harness.click(tab_id(&harness.file_tab(name)), cx);
        harness.press("cmd-w", cx);
        cx.run_until_parked();
    }
    std::fs::remove_file(repository.path().join("c.txt")).unwrap();
    harness.press("shift-cmd-t", cx);
    cx.run_until_parked();
    assert_eq!(harness.active_tab(cx), Some(harness.file_tab("b.txt")), "c.txt is gone");
    harness.press("shift-cmd-t", cx);
    cx.run_until_parked();
    assert_eq!(harness.tabs(cx), harness.file_tabs(&["a.txt", "b.txt", "d.txt"]));
}

/// A sticky tab reopens sticky, with the title it had.
#[gpui_kit::test]
async fn a_sticky_tab_reopens_sticky(cx: &mut TestAppContext) {
    let (_repository, harness) = opened_files(&["a.txt", "b.txt"], cx).await;
    harness.toggle_pin("b.txt", cx);
    harness.update(cx, |window, cx| {
        window.render_frame(cx);
        window.right_click(tab_id(&harness.file_tab("b.txt")), cx);
    });
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_secs(1));
    harness.choose_from_menu("关闭", cx);
    assert_eq!(harness.tabs(cx), harness.file_tabs(&["a.txt"]));
    harness.press("shift-cmd-t", cx);
    cx.run_until_parked();
    assert_eq!(harness.tabs(cx), harness.file_tabs(&["b.txt", "a.txt"]));
    assert!(harness.is_sticky(&harness.file_tab("b.txt"), cx));
}

/// 「保存多个文件」.
#[gpui_kit::test]
async fn save_all_writes_every_edited_file(cx: &mut TestAppContext) {
    let (repository, harness) = opened_files(&["a.txt", "b.txt"], cx).await;
    for name in ["b.txt", "a.txt"] {
        harness.open_tab(harness.file_tab(name), OpenAs::Open, cx);
        harness.update(cx, |window, cx| {
            window.render_frame(cx);
            window.input("x", cx);
        });
        cx.run_until_parked();
    }
    harness.press("alt-cmd-s", cx);
    cx.run_until_parked();
    for name in ["a.txt", "b.txt"] {
        assert_eq!(std::fs::read_to_string(repository.path().join(name)).unwrap(), "xafter\n");
        assert!(!harness.is_dirty(name, cx));
    }
}

/// ⌘K ⇧⌘← and ⌘K ⇧⌘→ move the active tab.
#[gpui_kit::test]
async fn the_active_tab_moves_left_and_right(cx: &mut TestAppContext) {
    let (_repository, harness) = opened_files(&["a.txt", "b.txt", "c.txt"], cx).await;
    harness.click(tab_id(&harness.file_tab("b.txt")), cx);
    harness.press("cmd-k", cx);
    harness.press("shift-cmd-left", cx);
    assert_eq!(harness.tabs(cx), harness.file_tabs(&["b.txt", "a.txt", "c.txt"]));
    harness.press("cmd-k", cx);
    harness.press("shift-cmd-left", cx);
    assert_eq!(harness.tabs(cx), harness.file_tabs(&["b.txt", "a.txt", "c.txt"]), "first already");
    harness.press("cmd-k", cx);
    harness.press("shift-cmd-right", cx);
    assert_eq!(harness.tabs(cx), harness.file_tabs(&["a.txt", "b.txt", "c.txt"]));
}

impl Harness {
    /// Lets go of every modifier key, as when ⌃ comes up.
    fn release_modifiers(&self, cx: &mut TestAppContext) {
        self.update(cx, |window, cx| {
            window.dispatch_event(
                PlatformInput::ModifiersChanged(ModifiersChangedEvent {
                    modifiers: Modifiers::default(),
                    capslock: Capslock::default(),
                }),
                cx,
            );
        });
        cx.run_until_parked();
    }

    fn highlighted(&self, cx: &mut TestAppContext) -> Option<String> {
        self.update(cx, |window, cx| window.render_frame(cx));
        let pick = self.quick_pick(cx).expect("a picker");
        pick.read_with(cx, |pick, cx| pick.highlighted(cx).map(|label| label.to_string()))
    }
}

/// 「快速切回上一个标签」.
#[gpui_kit::test]
async fn ctrl_tab_goes_back_to_the_tab_before(cx: &mut TestAppContext) {
    let (_repository, harness) = opened_files(&["a.txt", "b.txt"], cx).await;
    harness.press("ctrl-tab", cx);
    cx.run_until_parked();
    assert_eq!(harness.shown(cx), ["b.txt", "a.txt"]);
    let field = harness.quick_pick(cx).unwrap().read_with(cx, |pick, _| pick.shows_field());
    assert!(!field, "no field to type in");
    assert_eq!(harness.highlighted(cx).as_deref(), Some("a.txt"));
    harness.release_modifiers(cx);
    assert_eq!(harness.active_tab(cx), Some(harness.file_tab("a.txt")));
    assert!(!harness.has_quick_input(cx));
}

/// 「按住 ⌃ 连按 Tab」.
#[gpui_kit::test]
async fn holding_ctrl_tab_goes_further_back(cx: &mut TestAppContext) {
    let (_repository, harness) = opened_files(&["a.txt", "b.txt", "c.txt"], cx).await;
    harness.press("ctrl-tab", cx);
    cx.run_until_parked();
    harness.press("ctrl-tab", cx);
    assert_eq!(harness.shown(cx), ["c.txt", "b.txt", "a.txt"]);
    assert_eq!(harness.highlighted(cx).as_deref(), Some("a.txt"));
    harness.press("ctrl-shift-tab", cx);
    harness.press("ctrl-tab", cx);
    harness.release_modifiers(cx);
    assert_eq!(harness.active_tab(cx), Some(harness.file_tab("a.txt")));
}

/// Escape leaves the active tab as it was; a preview tab is in italics.
#[gpui_kit::test]
async fn escape_keeps_the_tab_and_a_preview_is_italic(cx: &mut TestAppContext) {
    let repository = repository_with_changes(&["a.txt", "b.txt"]);
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.wait_for(&[(Changes, "a.txt"), (Changes, "b.txt")], cx).await;
    harness.open_tab(harness.file_tab("a.txt"), OpenAs::Open, cx);
    harness.enable_previews(cx);
    harness.open_tab(harness.file_tab("b.txt"), OpenAs::Peek, cx);
    // The keyboard was left in a.txt's editor, out of sight now.
    harness.click(tab_id(&harness.file_tab("b.txt")), cx);
    harness.press("ctrl-tab", cx);
    cx.run_until_parked();
    let pick = harness.quick_pick(cx).unwrap();
    assert!(pick.read_with(cx, |pick, _| pick.is_italic("b.txt")));
    assert!(!pick.read_with(cx, |pick, _| pick.is_italic("a.txt")));
    harness.press("escape", cx);
    cx.run_until_parked();
    assert!(!harness.has_quick_input(cx));
    assert_eq!(harness.active_tab(cx), Some(harness.file_tab("b.txt")));
}

/// 「显示打开的编辑器」: the same list with a field, the first row
/// highlighted, filtered by typing.
#[gpui_kit::test]
async fn show_opened_editors_filters(cx: &mut TestAppContext) {
    let (_repository, harness) = opened_files(&["a.txt", "b.txt"], cx).await;
    harness.click("editor-more", cx);
    cx.executor().advance_clock(Duration::from_secs(1));
    harness.click_menu_item("显示打开的编辑器", cx);
    let field = harness.quick_pick(cx).unwrap().read_with(cx, |pick, _| pick.shows_field());
    assert!(field);
    assert_eq!(harness.highlighted(cx).as_deref(), Some("b.txt"));
    harness.type_text("a", cx);
    assert_eq!(harness.shown(cx), ["a.txt"]);
    harness.key("enter", cx);
    assert_eq!(harness.active_tab(cx), Some(harness.file_tab("a.txt")));
}
