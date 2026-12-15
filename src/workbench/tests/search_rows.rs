//! The search view's results (`search`「结果列表」 to 「从结果调整搜索范围」,
//! 「打开结果」「编辑器中的高亮」): rows, keys, menus and opening them.
use super::search::search_on;
use super::*;
use gpui_kit::test::ClickOptions;
use search_panel::FieldName;
use search_results::Row;

const MENU_ITEMS: &[&str] = &[
    "替换",
    "全部替换",
    "消除",
    "将搜索限制为文件夹",
    "以递归方式展开",
    "从搜索中排除文件夹",
    "从搜索中排除文件类型",
    "在搜索中包括文件类型",
    "复制",
    "复制路径",
    "全部复制",
    "在资源管理器视图中显示",
];

impl Harness {
    /// The element id of the row listed as `text` in [`Harness::results`].
    pub(super) fn result_id(&self, ix: usize, cx: &mut TestAppContext) -> SharedString {
        let panel = self.search_panel(cx);
        cx.read(|cx| {
            let panel = panel.read(cx);
            panel.row_id(&panel.results.rows()[ix])
        })
    }

    pub(super) fn click_result(&self, ix: usize, cx: &mut TestAppContext) {
        let id = self.result_id(ix, cx);
        self.click(id, cx);
        cx.run_until_parked();
    }

    fn click_result_with(&self, ix: usize, options: ClickOptions, cx: &mut TestAppContext) {
        let id = self.result_id(ix, cx);
        self.update(cx, |window, cx| {
            window.render_frame(cx);
            window.click_with_options(id, options, cx);
        });
        cx.run_until_parked();
    }

    /// Clicks a button of a row, shown once the pointer is on it.
    pub(super) fn click_result_action(&self, ix: usize, action: &str, cx: &mut TestAppContext) {
        let row = self.result_id(ix, cx);
        let action = SharedString::from(format!("{action}-{row}"));
        self.click_row_action(row, action, cx);
        cx.run_until_parked();
    }

    /// Which rows are selected, by their place in the list.
    pub(super) fn selected_results(&self, cx: &mut TestAppContext) -> Vec<usize> {
        let panel = self.search_panel(cx);
        cx.read(|cx| {
            let results = &panel.read(cx).results;
            let rows = results.rows().iter().enumerate();
            rows.filter(|(_, row)| results.selection.is_selected(row)).map(|(ix, _)| ix).collect()
        })
    }

    fn focused_result(&self, cx: &mut TestAppContext) -> Option<usize> {
        let panel = self.search_panel(cx);
        cx.read(|cx| {
            let results = &panel.read(cx).results;
            let focus: &Row = results.selection.focus()?;
            results.rows().iter().position(|row| row == focus)
        })
    }

    /// The active file tab's selected text and the line it is on.
    fn editor_selection(&self, cx: &mut TestAppContext) -> (String, usize) {
        self.view.read_with(cx, |view, cx| {
            let editor = view.editors.active_buffer().expect("a file tab").read(cx).editor().unwrap().read(cx);
            let start = editor.selected_range().start;
            (editor.selected_text().to_string(), editor.value()[..start].matches('\n').count() + 1)
        })
    }

    fn marks(&self, path: &str, cx: &mut TestAppContext) -> (usize, usize) {
        let path = self.file_path(path);
        self.view.read_with(cx, |view, cx| {
            let (text, ruler) = view.editors.buffers[&path].buffer.read(cx).search_marks(cx);
            (text.len(), ruler.len())
        })
    }

    fn result_menu(&self, ix: usize, cx: &mut TestAppContext) -> Vec<String> {
        let id = self.result_id(ix, cx);
        self.right_click(id, cx);
        self.menu_items(MENU_ITEMS, cx)
    }
}

/// 「按文件分组」「同一行两处匹配」「悬停显示按钮」, and a row's text.
#[gpui_kit::test]
async fn results_are_listed_by_file(cx: &mut TestAppContext) {
    let (_repository, harness) = search_on(&[("src/a.rs", "  foo(foo)\n"), ("b.md", "foo\n")], cx).await;
    harness.click("search-toggle-replace", cx);
    harness.search("foo", cx);
    assert_eq!(harness.results(cx), ["b.md 1", "  1:1", "a.rs 2", "  1:3", "  1:7"]);
    let file = harness.result_id(2, cx);
    let badge = SharedString::from(format!("{file}-count"));
    assert_eq!(harness.label(badge.clone(), cx).as_deref(), Some("2"));
    let matched = harness.result_id(3, cx);
    assert_eq!(harness.label(matched, cx).as_deref(), Some("foo(foo)"));
    harness.update(cx, |window, cx| {
        window.hover(file.clone(), cx);
        window.render_frame(cx);
    });
    assert!(!harness.shows_element(badge, cx));
    assert!(harness.shows_element(SharedString::from(format!("dismiss-{file}")), cx));
    assert!(!harness.shows_element(SharedString::from(format!("replace-{file}")), cx));

    harness.click_result(2, cx);
    assert_eq!(harness.results(cx), ["b.md 1", "  1:1", "a.rs 2"]);
}

/// 「单击」, 「用方向键浏览」, 「Enter」.
#[gpui_kit::test]
async fn opening_a_match(cx: &mut TestAppContext) {
    let lines: String = (1..=300).map(|line| if line % 100 == 0 { "foo\n" } else { "x\n" }).collect();
    let (_repository, harness) = search_on(&[("a.rs", &lines)], cx).await;
    harness.search("foo", cx);
    harness.click_result(2, cx);
    assert_eq!(harness.active_tab(cx), Some(harness.file_tab("a.rs")));
    assert_eq!(harness.editor_selection(cx), ("foo".into(), 200));
    assert!(harness.results_focused(cx));
    // Out of view, it goes to the middle.
    for _ in 0..3 {
        harness.update(cx, |window, cx| {
            window.render_frame(cx);
            window.simulate_next_frame(cx);
        });
    }
    let shown = harness.view.read_with(cx, |view, cx| {
        view.editors.active_buffer().unwrap().read(cx).editor().unwrap().read(cx).visible_row_range()
    });
    let shown = shown.expect("laid out");
    let middle = (shown.start + shown.end) / 2;
    assert!(middle.abs_diff(199) <= 2, "{shown:?}");

    harness.press("up", cx);
    harness.press("up", cx);
    cx.run_until_parked();
    assert_eq!(harness.selected_results(cx), [0]);
    harness.press("down", cx);
    cx.run_until_parked();
    assert_eq!(harness.editor_selection(cx), ("foo".into(), 100));
    assert!(harness.results_focused(cx));

    harness.press("enter", cx);
    cx.run_until_parked();
    assert!(!harness.results_focused(cx));
    harness.update(cx, |window, cx| {
        window.render_frame(cx);
        window.input("bar", cx);
    });
    assert!(harness.is_dirty("a.rs", cx));
}

/// 「打开结果」 by double click and ⌘↓, the keyboard going along; by space it
/// stays. 「多选结果」 with ⇧.
#[gpui_kit::test]
async fn other_ways_to_open_and_select(cx: &mut TestAppContext) {
    let (_repository, harness) = search_on(&[("a.rs", "foo\nfoo\n"), ("b.rs", "foo\n")], cx).await;
    harness.search("foo", cx);
    harness.click_result_with(1, ClickOptions::new().with_count(2), cx);
    assert_eq!(harness.active_tab(cx), Some(harness.file_tab("a.rs")));
    assert!(!harness.results_focused(cx));

    harness.click_result(1, cx);
    harness.click_result_with(4, ClickOptions::new().with_modifiers(Modifiers::shift()), cx);
    assert_eq!(harness.selected_results(cx), [1, 2, 3, 4]);
    assert_eq!(harness.active_tab(cx), Some(harness.file_tab("a.rs")));
    harness.press("space", cx);
    cx.run_until_parked();
    assert_eq!(harness.active_tab(cx), Some(harness.file_tab("b.rs")));
    assert!(harness.results_focused(cx));
    harness.press("shift-up", cx);
    assert_eq!(harness.selected_results(cx), [3, 4]);
    harness.click_result(2, cx);
    harness.press("cmd-down", cx);
    cx.run_until_parked();
    assert_eq!(harness.editor_selection(cx), ("foo".into(), 2));
    assert!(!harness.results_focused(cx));
}

/// 「高亮所有匹配」「离开搜索视图」; the line lit goes with the cursor.
#[gpui_kit::test]
async fn matches_are_lit_in_the_editor(cx: &mut TestAppContext) {
    let (_repository, harness) = search_on(&[("a.rs", "foo\r\nfoo foo\r\nfoo\r\nfoo\r\n")], cx).await;
    harness.search("foo", cx);
    harness.click_result(2, cx);
    // Five matches and the line.
    assert_eq!(harness.marks("a.rs", cx), (6, 5));
    assert_eq!(harness.editor_selection(cx), ("foo".into(), 2));
    harness.press("cmd-1", cx);
    harness.press("right", cx);
    cx.run_until_parked();
    assert_eq!(harness.marks("a.rs", cx), (5, 5));

    harness.click("activity-explorer", cx);
    cx.run_until_parked();
    assert_eq!(harness.marks("a.rs", cx), (0, 0));
    harness.click("activity-search", cx);
    cx.run_until_parked();
    assert_eq!(harness.marks("a.rs", cx), (5, 5));
    harness.press("cmd-b", cx);
    cx.run_until_parked();
    assert_eq!(harness.marks("a.rs", cx), (0, 0));
}

/// 「折叠文件」, 「全部折叠与展开」, 「切换到树」「合并单子文件夹」.
#[gpui_kit::test]
async fn folding_and_the_tree(cx: &mut TestAppContext) {
    let files = [("src/git/read.rs", "foo foo foo\n"), ("src/lib.rs", "foo\n"), ("a/b/c.rs", "foo\n")];
    let (_repository, harness) = search_on(&files, cx).await;
    assert!(harness.is_disabled("search-view-mode", cx) && harness.is_disabled("search-collapse-all", cx));
    harness.search("foo", cx);
    let listed = ["c.rs 1", "  1:1", "lib.rs 1", "  1:1", "read.rs 3", "  1:1", "  1:5", "  1:9"];
    assert_eq!(harness.results(cx), listed);
    harness.click_result(3, cx);
    harness.press("left", cx);
    assert_eq!(harness.focused_result(cx), Some(2));
    harness.press("left", cx);
    assert_eq!(harness.results(cx)[2..4], ["lib.rs 1", "read.rs 3"]);
    harness.press("right", cx);
    assert_eq!(harness.results(cx), listed);

    harness.click("search-collapse-all", cx);
    assert_eq!(harness.results(cx), ["c.rs 1", "lib.rs 1", "read.rs 3"]);
    harness.click("search-expand-all", cx);
    assert_eq!(harness.results(cx), listed);

    harness.click("search-view-mode", cx);
    assert_eq!(
        harness.results(cx),
        [
            "a/b 1", "  c.rs 1", "    1:1", "src 4", "  git 3", "    read.rs 3", "      1:1", "      1:5",
            "      1:9", "  lib.rs 1", "    1:1",
        ]
    );
}

/// 「清除」.
#[gpui_kit::test]
async fn clearing(cx: &mut TestAppContext) {
    let (_repository, harness) = search_on(&[("a.rs", "foo\n")], cx).await;
    assert!(harness.is_disabled("search-clear", cx) && harness.is_disabled("search-refresh", cx));
    harness.click("search-more", cx);
    harness.type_in_field(FieldName::Include, "*.rs", cx);
    harness.search("foo", cx);
    harness.click("search-clear", cx);
    cx.run_until_parked();
    assert_eq!(harness.field_text(FieldName::Search, cx), "");
    assert_eq!(harness.field_text(FieldName::Include, cx), "*.rs");
    assert!(harness.results(cx).is_empty());
    assert_eq!(harness.search_message(cx), None);
    harness.click("search-clear", cx);
    assert_eq!(harness.field_text(FieldName::Include, cx), "");
}

/// 「去掉一处匹配」「去掉最后一处」「一次去掉多个文件」, and searched again
/// they are back.
#[gpui_kit::test]
async fn dismissing(cx: &mut TestAppContext) {
    let files = [("a.rs", "foo\nfoo\n"), ("b.rs", "foo\n"), ("c.rs", "foo\n")];
    let (_repository, harness) = search_on(&files, cx).await;
    harness.search("foo", cx);
    harness.click_result(1, cx);
    harness.click_result_action(1, "dismiss", cx);
    assert_eq!(harness.results(cx)[..2], ["a.rs 1", "  2:1"]);
    assert_eq!(harness.selected_results(cx), [1]);
    assert_eq!(harness.search_message(cx).as_deref(), Some("3 文件中有 3 个结果"));
    harness.press("cmd-backspace", cx);
    cx.run_until_parked();
    assert_eq!(harness.results(cx), ["b.rs 1", "  1:1", "c.rs 1", "  1:1"]);

    harness.click_result(0, cx);
    harness.click_result(0, cx);
    harness.click_result_with(2, ClickOptions::new().with_modifiers(Modifiers::command()), cx);
    assert_eq!(harness.selected_results(cx), [0, 2]);
    harness.click_result_action(2, "dismiss", cx);
    assert!(harness.results(cx).is_empty());
    harness.click("search-refresh", cx);
    cx.run_until_parked();
    assert_eq!(harness.results(cx).len(), 7);
}

/// 「依次浏览」, round the end, folded files opening, from another view.
#[gpui_kit::test]
async fn f4_goes_through_the_matches(cx: &mut TestAppContext) {
    let (_repository, harness) = search_on(&[("a.rs", "foo\nfoo\n"), ("b.rs", "x\nfoo\n")], cx).await;
    harness.search("foo", cx);
    harness.click("search-collapse-all", cx);
    harness.press("ctrl-shift-g", cx);
    for (tab, line) in [("a.rs", 1), ("a.rs", 2), ("b.rs", 2), ("a.rs", 1)] {
        harness.press("f4", cx);
        cx.run_until_parked();
        assert_eq!(harness.active_tab(cx), Some(harness.file_tab(tab)));
        assert_eq!(harness.editor_selection(cx), ("foo".into(), line));
        assert!(!harness.results_focused(cx));
    }
    harness.press("shift-f4", cx);
    cx.run_until_parked();
    assert_eq!(harness.active_tab(cx), Some(harness.file_tab("b.rs")));
    assert!(harness.shows_element("search-view", cx));
}

/// 「文件行的菜单」「匹配行的菜单」「排除文件类型」, a folder's menu and
/// its commands.
#[gpui_kit::test]
async fn the_menus_and_their_commands(cx: &mut TestAppContext) {
    let files = [("a.md", "foo\n"), ("src/b.rs", "foo\n"), ("src/git/c.rs", "foo\n")];
    let (_repository, harness) = search_on(&files, cx).await;
    harness.search("foo", cx);
    assert_eq!(harness.result_menu(1, cx), ["替换", "消除", "-", "复制", "全部复制"]);
    harness.press("escape", cx);
    harness.click("search-toggle-replace", cx);
    assert_eq!(
        harness.result_menu(0, cx),
        [
            "消除", "从搜索中排除文件类型", "在搜索中包括文件类型", "-", "复制", "复制路径", "全部复制", "-",
            "在资源管理器视图中显示",
        ]
    );
    harness.press("escape", cx);
    harness.click("search-more", cx);
    harness.type_in_field(FieldName::Exclude, "docs", cx);
    harness.result_menu(0, cx);
    harness.choose_from_menu("从搜索中排除文件类型", cx);
    assert_eq!(harness.field_text(FieldName::Exclude, cx), "docs, *.md");
    assert_eq!(harness.results(cx), ["b.rs 1", "  1:1", "c.rs 1", "  1:1"]);

    harness.click("search-view-mode", cx);
    assert_eq!(harness.results(cx)[..2], ["src 2", "  git 1"]);
    assert_eq!(
        harness.result_menu(0, cx),
        [
            "消除", "将搜索限制为文件夹", "以递归方式展开", "从搜索中排除文件夹", "-", "复制路径", "全部复制",
        ]
    );
    harness.press("escape", cx);
    harness.result_menu(1, cx);
    harness.choose_from_menu("将搜索限制为文件夹", cx);
    assert_eq!(harness.field_text(FieldName::Include, cx), "./src/git");
    assert_eq!(harness.results(cx), ["src/git 1", "  c.rs 1", "    1:1"]);
    harness.result_menu(1, cx);
    harness.choose_from_menu("在资源管理器视图中显示", cx);
    assert_eq!(harness.explorer_selected(cx).as_deref(), Some("src/git/c.rs"));
    assert!(harness.explorer_focused(cx));
}

/// 「复制匹配行」「复制文件行」 and the path, by key.
#[gpui_kit::test]
async fn copying(cx: &mut TestAppContext) {
    let (_repository, harness) = search_on(&[("a.rs", "x\nx\nfoo\n    foo();\n"), ("b.rs", "foo\n")], cx).await;
    harness.search("foo", cx);
    let (a, b) = (harness.file_path("a.rs"), harness.file_path("b.rs"));
    let a_text = format!("{}\n  3,1: foo\n  4,5:     foo();", a.display());
    harness.click_result(2, cx);
    harness.press("cmd-c", cx);
    assert_eq!(harness.clipboard(cx).as_deref(), Some("4,5:     foo();"));
    harness.press("up", cx);
    harness.press("up", cx);
    harness.press("cmd-c", cx);
    assert_eq!(harness.clipboard(cx).as_deref(), Some(a_text.as_str()));
    harness.press("alt-cmd-c", cx);
    assert_eq!(harness.clipboard(cx).as_deref(), a.to_str());
    harness.result_menu(0, cx);
    harness.choose_from_menu("全部复制", cx);
    assert_eq!(
        harness.clipboard(cx),
        Some(format!("{a_text}\n\n{}\n  1,1: foo", b.display()))
    );
}
