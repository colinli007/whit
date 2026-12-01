//! A diff tab's title bar, its 「更多操作...」 menu and ⌥F5 / ⇧⌥F5, and the
//! `diffEditor.*` settings they write and the diff follows
//! (`worktree-diff`「diff 标签的标题栏按钮」「diff 标签的更多操作菜单」
//! 「上一个更改与下一个更改」「并排与内联」「未改动行的折叠与展开」).
use super::diff_view::{lines, repository};
use super::*;
use crate::settings::SettingsStore;
use gpui_kit::component::diff::DiffMode;

impl Harness {
    /// Resizes the window, which lays the diff out at its new width.
    fn resize(&self, width: f32, cx: &mut TestAppContext) {
        let window = VisualTestContext::from_window(self.handle, cx);
        window.simulate_resize(size(px(width), px(800.)));
        window.run_until_parked();
        self.update(cx, |window, cx| window.render_frame(cx));
    }

    async fn open_a_diff(&self, cx: &mut TestAppContext) {
        self.wait_for(&[(Changes, "a.txt")], cx).await;
        self.click(file_row_id(Changes, "a.txt"), cx);
    }

    fn checked(&self, id: &'static str, cx: &mut TestAppContext) -> Option<bool> {
        self.update(cx, |window, cx| {
            window.render_frame(cx);
            window.find(id).checked()
        })
    }

    fn description(&self, id: &'static str, cx: &mut TestAppContext) -> Option<String> {
        self.update(cx, |window, cx| {
            window.render_frame(cx);
            window.find(id).description().map(str::to_owned)
        })
    }

    fn open_diff_menu(&self, cx: &mut TestAppContext) {
        self.click("editor-more", cx);
        cx.executor().advance_clock(Duration::from_secs(1));
        self.update(cx, |window, cx| window.render_frame(cx));
    }

    /// Whether the open menu has `label`, and whether it is checked.
    fn menu_item(&self, label: &str, cx: &mut TestAppContext) -> Option<Option<bool>> {
        self.update(cx, |window, cx| {
            window.render_frame(cx);
            window.try_find_by_label(label).map(|item| item.checked())
        })
    }

    fn mode_shown(&self, cx: &mut TestAppContext) -> DiffMode {
        let diff = self.diff(cx);
        cx.read(|cx| diff.read(cx).effective_mode())
    }
}

#[gpui_kit::test]
async fn the_title_bar_has_vs_code_s_buttons_in_order(cx: &mut TestAppContext) {
    let repository = repository(&[("a.txt", 40, &[10])]);
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.open_a_diff(cx).await;
    let ids = [
        "open-file",
        "previous-change",
        "next-change",
        "toggle-whitespace",
        "toggle-unchanged-regions",
        "editor-more",
    ];
    let lefts: Vec<Pixels> = harness.update(cx, |window, cx| {
        window.render_frame(cx);
        ids.iter().map(|id| window.find(*id).bounds().left()).collect()
    });
    assert!(lefts.windows(2).all(|pair| pair[0] < pair[1]), "{lefts:?}");
    assert!(harness.update(cx, |window, _| window.try_find("toggle-inline").is_none()));
    // With the default settings only the whitespace toggle is on.
    assert_eq!(harness.checked("toggle-whitespace", cx), Some(true));
    assert_eq!(harness.checked("toggle-unchanged-regions", cx), Some(false));
    assert_eq!(harness.description("next-change", cx).as_deref(), Some("下一个更改 (⌥F5)"));
    assert_eq!(harness.description("previous-change", cx).as_deref(), Some("上一个更改 (⇧⌥F5)"));
    assert!(!harness.is_disabled("next-change", cx));
}

#[gpui_kit::test]
async fn without_changes_the_change_buttons_are_off(cx: &mut TestAppContext) {
    let repository = new_repository();
    let path = repository.path();
    write(path, "a.txt", lines(40, &[]));
    commit_all(path);
    let file = path.join("a.txt");
    let mut permissions = std::fs::metadata(&file).unwrap().permissions();
    std::os::unix::fs::PermissionsExt::set_mode(&mut permissions, 0o755);
    std::fs::set_permissions(&file, permissions).unwrap();
    let harness = open_window(Some(path.to_path_buf()), cx);
    harness.open_a_diff(cx).await;
    assert!(harness.is_disabled("previous-change", cx));
    assert!(harness.is_disabled("next-change", cx));
    harness.press("alt-f5", cx);
    assert_eq!(harness.first_visible_line(cx), 1);
}

#[gpui_kit::test]
async fn alt_f5_goes_from_the_cursor_with_the_list_focused(cx: &mut TestAppContext) {
    let repository = repository(&[("a.txt", 300, &[10, 50, 200])]);
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.open_a_diff(cx).await;
    assert_eq!(harness.cursor_line(cx), 10);
    let list_focused = |harness: &Harness, cx: &mut TestAppContext| {
        let view = harness.view.clone();
        harness.update(cx, |window, cx| view.read(cx).scm_list_focus.is_focused(window))
    };
    assert!(list_focused(&harness, cx), "the click left the keyboard in the list");

    // From the cursor, not the viewport scrolled near line 180.
    harness.scroll_diff_to(180, "a.txt", cx);
    harness.press("alt-f5", cx);
    assert_eq!(harness.cursor_line(cx), 50);
    assert!(list_focused(&harness, cx), "the list keeps the keyboard");
    harness.press("alt-f5", cx);
    assert_eq!(harness.cursor_line(cx), 200);
    // Past the last change: the first again, from the button too.
    harness.click("next-change", cx);
    assert_eq!(harness.cursor_line(cx), 10);
    harness.press("alt-shift-f5", cx);
    assert_eq!(harness.cursor_line(cx), 200);
    harness.click("previous-change", cx);
    assert_eq!(harness.cursor_line(cx), 50);
}

#[gpui_kit::test]
async fn the_menu_on_a_wide_diff_and_staging_from_it(cx: &mut TestAppContext) {
    let repository = repository(&[("a.txt", 40, &[10])]);
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.open_a_diff(cx).await;
    harness.resize(1600., cx);
    harness.open_diff_menu(cx);
    assert_eq!(harness.menu_item("内联视图", cx), Some(Some(false)));
    assert_eq!(harness.menu_item("空间受限时使用内联视图", cx), None, "wide enough");
    assert!(harness.menu_item("暂存更改", cx).is_some());
    assert_eq!(harness.menu_item("取消暂存更改", cx), None);

    harness.click_menu_item("暂存更改", cx);
    harness.wait_until_idle(cx).await;
    harness.wait_for(&[(Staged, "a.txt")], cx).await;
    assert_eq!(harness.tabs(cx), [diff_tab(Changes, "a.txt")], "the tab stays");

    harness.click(file_row_id(Staged, "a.txt"), cx);
    harness.open_diff_menu(cx);
    assert!(harness.menu_item("取消暂存更改", cx).is_some());
    assert_eq!(harness.menu_item("暂存更改", cx), None);
}

#[gpui_kit::test]
async fn a_narrow_diff_shows_inline_and_its_menu_item(cx: &mut TestAppContext) {
    let repository = repository(&[("a.txt", 40, &[10])]);
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.open_a_diff(cx).await;
    harness.resize(1600., cx);
    assert_eq!(harness.mode_shown(cx), DiffMode::Split);

    // The side bar leaves the diff less than 900 pixels.
    harness.resize(1000., cx);
    assert_eq!(harness.mode_shown(cx), DiffMode::Unified);
    assert!(!harness.settings_file().exists(), "showing inline writes no setting");
    harness.open_diff_menu(cx);
    assert_eq!(harness.menu_item("内联视图", cx), Some(Some(false)));
    assert_eq!(harness.menu_item("空间受限时使用内联视图", cx), Some(Some(true)));

    // Turned off, the narrow diff is side by side again.
    harness.click_menu_item("空间受限时使用内联视图", cx);
    assert_eq!(
        harness.settings_text(),
        "{\n    \"diffEditor.useInlineViewWhenSpaceIsLimited\": false\n}\n"
    );
    assert_eq!(harness.mode_shown(cx), DiffMode::Split);
}

#[gpui_kit::test]
async fn the_settings_file_lays_the_diff_out(cx: &mut TestAppContext) {
    // A change every 20 lines: folded, still taller than the viewport.
    let changed: Vec<usize> = (1..15).map(|ix| ix * 20).collect();
    let repository = repository(&[("a.txt", 300, &changed)]);
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.open_a_diff(cx).await;
    harness.resize(1600., cx);
    let diff = harness.diff(cx);
    // By default the whole file shows; folded, VS Code's 3 lines of context
    // around a change, 3 lines at least to fold, 20 a click.
    cx.read(|cx| {
        let diff = diff.read(cx);
        assert_eq!(diff.context_lines(), None);
        assert_eq!((diff.min_collapsed_lines(), diff.expansion_lines()), (3, 20));
    });

    harness.write_settings(r#"{ "diffEditor.renderSideBySide": false }"#, cx);
    assert_eq!(harness.mode_shown(cx), DiffMode::Unified);
    harness.open_diff_menu(cx);
    assert_eq!(harness.menu_item("内联视图", cx), Some(Some(true)));
    harness.press("escape", cx);

    // Folding keeps the line at the top of the viewport.
    harness.write_settings("{}\n", cx);
    harness.scroll_diff_to(198, "a.txt", cx);
    harness.click("toggle-unchanged-regions", cx);
    assert_eq!(
        harness.settings_text(),
        "{\n    \"diffEditor.hideUnchangedRegions.enabled\": true\n}\n"
    );
    cx.read(|cx| assert_eq!(diff.read(cx).context_lines(), Some(3)));
    assert_eq!(harness.checked("toggle-unchanged-regions", cx), Some(true));
    assert_eq!(harness.first_visible_line(cx), 198);
    // Again: the whole file, and the key is gone.
    harness.click("toggle-unchanged-regions", cx);
    assert_eq!(harness.settings_text(), "{}\n");
    cx.read(|cx| assert_eq!(diff.read(cx).context_lines(), None));
}

#[gpui_kit::test]
async fn unsaved_settings_refuse_a_toggle(cx: &mut TestAppContext) {
    let repository = repository(&[("a.txt", 40, &[10])]);
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.write_settings("{}\n", cx);
    harness.open_a_diff(cx).await;
    harness.update(cx, |window, cx| {
        window.dispatch_action(Box::new(crate::OpenUserSettingsJson), cx)
    });
    cx.run_until_parked();
    harness.update(cx, |window, cx| {
        window.render_frame(cx);
        window.input(" ", cx);
    });
    cx.run_until_parked();
    harness.click(tab_id(&diff_tab(Changes, "a.txt")), cx);

    harness.click("toggle-unchanged-regions", cx);
    assert_eq!(harness.settings_text(), "{}\n");
    assert_eq!(harness.notification_count(cx), 1);
    assert_eq!(harness.checked("toggle-unchanged-regions", cx), Some(false));
    let diff = harness.diff(cx);
    cx.read(|cx| {
        assert_eq!(diff.read(cx).context_lines(), None);
        assert!(!SettingsStore::global(cx).values().diff_hide_unchanged_regions);
    });
}

/// `settings-editor`「从 diff 标题栏改的设置」.
#[gpui_kit::test]
async fn the_settings_page_shows_a_toggle_from_the_title_bar(cx: &mut TestAppContext) {
    let repository = repository(&[("a.txt", 40, &[10])]);
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.open_a_diff(cx).await;
    harness.open_settings(cx);
    harness.click(tab_id(&diff_tab(Changes, "a.txt")), cx);
    harness.click("toggle-unchanged-regions", cx);
    harness.click(tab_id(&TabKey::Settings), cx);
    let id = "setting-diffEditor.hideUnchangedRegions.enabled";
    assert!(harness.is_selected(format!("{id}-control"), cx), "checked");
    assert!(harness.shows_element(format!("{id}-modified"), cx));
}

/// A repository whose `a.rs` changes from `before` to `after`.
fn whitespace_repository(before: &str, after: &str) -> TempDir {
    let repository = new_repository();
    let path = repository.path();
    write(path, "a.rs", before);
    commit_all(path);
    write(path, "a.rs", after);
    repository
}

impl Harness {
    /// The shown diff's additions and deletions, once background work is done.
    fn changed_lines(&self, cx: &mut TestAppContext) -> (usize, usize) {
        cx.run_until_parked();
        let diff = self.diff(cx);
        cx.read(|cx| {
            let file = &diff.read(cx).files()[0];
            (file.additions(), file.deletions())
        })
    }

    fn side_text(&self, side: DiffSide, cx: &mut TestAppContext) -> String {
        let diff = self.diff(cx);
        cx.read(|cx| diff.read(cx).files()[0].source(side).to_owned())
    }
}

/// `worktree-diff`「前导与尾随空白」 and `settings`「默认显示空白差异」.
#[gpui_kit::test]
async fn leading_and_trailing_whitespace_can_be_ignored(cx: &mut TestAppContext) {
    let before = "fn a() {\n  x\n  a  b\n}\n";
    let after = "fn a() {\n    x\n  a b\n}\n";
    let repository = whitespace_repository(before, after);
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.wait_for(&[(Changes, "a.rs")], cx).await;
    harness.click(file_row_id(Changes, "a.rs"), cx);
    // By default the indentation counts.
    assert_eq!(harness.changed_lines(cx), (2, 2));

    harness.click("toggle-whitespace", cx);
    assert_eq!(
        harness.settings_text(),
        "{\n    \"diffEditor.ignoreTrimWhitespace\": true\n}\n"
    );
    assert_eq!(harness.checked("toggle-whitespace", cx), Some(false));
    // The indented line is unchanged now, each side with its own text; the
    // space inside `a  b` still counts.
    assert_eq!(harness.changed_lines(cx), (1, 1));
    assert_eq!(harness.side_text(DiffSide::Original, cx), before);
    assert_eq!(harness.side_text(DiffSide::Modified, cx), after);

    // Back to the default: the key goes and the indentation counts again.
    harness.click("toggle-whitespace", cx);
    assert!(!harness.settings_text().contains("ignoreTrimWhitespace"));
    assert_eq!(harness.changed_lines(cx), (2, 2));
}

#[gpui_kit::test]
async fn a_whitespace_only_change_stays_listed_with_nothing_to_go_to(cx: &mut TestAppContext) {
    let repository = whitespace_repository("one\n  two\n", "one\n\ttwo  \n");
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.write_settings(r#"{ "diffEditor.ignoreTrimWhitespace": true }"#, cx);
    harness.wait_for(&[(Changes, "a.rs")], cx).await;
    harness.click(file_row_id(Changes, "a.rs"), cx);
    assert_eq!(harness.changed_lines(cx), (0, 0));
    assert!(harness.is_disabled("next-change", cx));
    assert!(harness.is_disabled("previous-change", cx));
    // Still a change in the list.
    harness.wait_for(&[(Changes, "a.rs")], cx).await;
}
