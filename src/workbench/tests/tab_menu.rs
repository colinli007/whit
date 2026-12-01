//! A tab's context menu, the batch closes and 「更多操作...」 (`file-editor`
//! 「标签右键菜单」「批量关闭标签」「复制路径与显示位置」「更多操作菜单」「文件
//! 标签的暂存操作」).
use super::sticky::opened_files;
use super::*;

/// Every item a tab's menu may have.
const TAB_ITEMS: &[&str] = &[
    "关闭",
    "关闭其他",
    "关闭右侧标签页",
    "关闭已保存",
    "全部关闭",
    "复制路径",
    "复制相对路径",
    "在 Finder 中显示",
    "在资源管理器视图中显示",
    "保持打开状态",
    "固定",
    "取消固定",
];

impl Harness {
    /// Right-clicks `key`'s tab and waits for its menu.
    fn tab_menu(&self, key: &TabKey, cx: &mut TestAppContext) -> Vec<String> {
        self.right_click(tab_id(key), cx);
        cx.executor().advance_clock(Duration::from_secs(1));
        self.menu_items(TAB_ITEMS, cx)
    }

    fn on_tab(&self, key: &TabKey, item: &str, cx: &mut TestAppContext) {
        self.tab_menu(key, cx);
        self.choose_from_menu(item, cx);
    }

    pub(super) fn clipboard(&self, cx: &mut TestAppContext) -> Option<String> {
        cx.read_from_clipboard().and_then(|item| item.text())
    }

    /// Types into `name`'s file tab, which becomes active.
    fn edit(&self, name: &str, cx: &mut TestAppContext) {
        self.open_tab(self.file_tab(name), OpenAs::Open, cx);
        self.update(cx, |window, cx| {
            window.render_frame(cx);
            window.input("x", cx);
        });
        cx.run_until_parked();
    }
}

#[gpui_kit::test]
async fn a_file_tab_s_menu(cx: &mut TestAppContext) {
    let (_repository, harness) = opened_files(&["a.txt", "b.txt"], cx).await;
    harness.click(tab_id(&harness.file_tab("a.txt")), cx);
    let items = harness.tab_menu(&harness.file_tab("b.txt"), cx);
    assert_eq!(
        items,
        [
            "关闭",
            "关闭其他",
            "关闭右侧标签页",
            "关闭已保存",
            "全部关闭",
            "-",
            "复制路径",
            "复制相对路径",
            "-",
            "在 Finder 中显示",
            "在资源管理器视图中显示",
            "-",
            "固定",
        ]
    );
    // Which items are enabled is `tab_menu`'s unit tests'.
    assert_eq!(harness.active_tab(cx), Some(harness.file_tab("a.txt")), "the active tab stays");
}

#[gpui_kit::test]
async fn the_settings_tab_s_menu(cx: &mut TestAppContext) {
    let harness = open_window(None, cx);
    harness.open_settings(cx);
    let items = harness.tab_menu(&TabKey::Settings, cx);
    assert_eq!(
        items,
        ["关闭", "关闭其他", "关闭右侧标签页", "关闭已保存", "全部关闭", "-", "固定"]
    );
}

#[gpui_kit::test]
async fn keep_open_with_previews_on(cx: &mut TestAppContext) {
    let repository = repository_with_changes(&["a.txt"]);
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.enable_previews(cx);
    harness.wait_for(&[(Changes, "a.txt")], cx).await;
    harness.open_tab(harness.file_tab("a.txt"), OpenAs::Peek, cx);
    let items = harness.tab_menu(&harness.file_tab("a.txt"), cx);
    assert_eq!(items[items.len() - 2..], ["保持打开状态", "固定"]);
    harness.choose_from_menu("保持打开状态", cx);
    assert!(!harness.is_preview(&harness.file_tab("a.txt"), cx));
}

/// 「右键菜单关闭」, and 「右键关闭固定标签」.
#[gpui_kit::test]
async fn close_from_the_menu(cx: &mut TestAppContext) {
    let (_repository, harness) = opened_files(&["a.txt", "b.txt", "p.txt"], cx).await;
    harness.toggle_pin("p.txt", cx);
    harness.click(tab_id(&harness.file_tab("a.txt")), cx);
    harness.on_tab(&harness.file_tab("b.txt"), "关闭", cx);
    assert_eq!(harness.tabs(cx), harness.file_tabs(&["p.txt", "a.txt"]));
    assert_eq!(harness.active_tab(cx), Some(harness.file_tab("a.txt")));
    harness.on_tab(&harness.file_tab("p.txt"), "关闭", cx);
    assert_eq!(harness.tabs(cx), harness.file_tabs(&["a.txt"]));
}

/// 「关闭右侧」.
#[gpui_kit::test]
async fn close_to_the_right_leaves_the_pinned(cx: &mut TestAppContext) {
    let (_repository, harness) = opened_files(&["a.txt", "b.txt", "c.txt", "p.txt"], cx).await;
    harness.toggle_pin("p.txt", cx);
    harness.on_tab(&harness.file_tab("a.txt"), "关闭右侧标签页", cx);
    assert_eq!(harness.tabs(cx), harness.file_tabs(&["p.txt", "a.txt"]));
}

/// 「关闭已保存」.
#[gpui_kit::test]
async fn close_saved_asks_nothing(cx: &mut TestAppContext) {
    let (_repository, harness) = opened_files(&["a.txt", "b.txt", "c.txt"], cx).await;
    harness.edit("a.txt", cx);
    harness.press("cmd-k", cx);
    harness.press("u", cx);
    cx.run_until_parked();
    assert!(!cx.has_pending_prompt());
    assert_eq!(harness.tabs(cx), harness.file_tabs(&["a.txt"]));
}

/// 「全部关闭保留固定标签」.
#[gpui_kit::test]
async fn closing_all_editors_keeps_the_pinned(cx: &mut TestAppContext) {
    let (_repository, harness) = opened_files(&["p.txt", "a.txt", "b.txt"], cx).await;
    harness.toggle_pin("p.txt", cx);
    harness.press("cmd-k", cx);
    harness.press("cmd-w", cx);
    cx.run_until_parked();
    assert_eq!(harness.tabs(cx), harness.file_tabs(&["p.txt"]));
}

/// 「关闭其他时逐个询问」.
#[gpui_kit::test]
async fn closing_others_asks_about_each_in_turn(cx: &mut TestAppContext) {
    let (repository, harness) = opened_files(&["a.txt", "b.txt", "c.txt"], cx).await;
    // Used last: a.txt, then b.txt, then c.txt.
    harness.edit("c.txt", cx);
    harness.edit("b.txt", cx);
    harness.click(tab_id(&harness.file_tab("a.txt")), cx);
    harness.on_tab(&harness.file_tab("a.txt"), "关闭其他", cx);

    assert_eq!(cx.pending_prompt().map(|prompt| prompt.0).as_deref(), Some("是否要保存对 b.txt 的更改?"));
    assert_eq!(harness.active_tab(cx), Some(harness.file_tab("b.txt")));
    cx.simulate_prompt_answer("保存");
    cx.run_until_parked();
    assert_eq!(cx.pending_prompt().map(|prompt| prompt.0).as_deref(), Some("是否要保存对 c.txt 的更改?"));
    assert_eq!(harness.active_tab(cx), Some(harness.file_tab("c.txt")));
    cx.simulate_prompt_answer("取消");
    cx.run_until_parked();

    assert_eq!(harness.tabs(cx).len(), 3, "a cancel closes none");
    assert_eq!(std::fs::read_to_string(repository.path().join("b.txt")).unwrap(), "xafter\n");
    assert!(!harness.is_dirty("b.txt", cx));
    assert!(harness.is_dirty("c.txt", cx));
}

/// 「关闭所有编辑器一起询问」.
#[gpui_kit::test]
async fn closing_all_editors_asks_once(cx: &mut TestAppContext) {
    let (_repository, harness) = opened_files(&["a.txt", "b.txt"], cx).await;
    harness.edit("a.txt", cx);
    harness.edit("b.txt", cx);
    harness.press("cmd-k", cx);
    harness.press("cmd-w", cx);
    cx.run_until_parked();
    assert_eq!(
        cx.pending_prompt().map(|prompt| prompt.0).as_deref(),
        Some("是否要保存对下列 2 个文件的更改?")
    );
    cx.simulate_prompt_answer("不保存");
    cx.run_until_parked();
    assert!(harness.tabs(cx).is_empty());
}

/// 「复制相对路径」.
#[gpui_kit::test]
async fn copy_relative_path(cx: &mut TestAppContext) {
    let (_repository, harness) = opened_files(&["src/a.txt"], cx).await;
    harness.on_tab(&harness.file_tab("src/a.txt"), "复制相对路径", cx);
    assert_eq!(harness.clipboard(cx).as_deref(), Some("src/a.txt"));
    harness.on_tab(&harness.file_tab("src/a.txt"), "复制路径", cx);
    let whole = harness.file_path("src/a.txt").to_string_lossy().into_owned();
    assert_eq!(harness.clipboard(cx), Some(whole));
}

/// 「仓库外的文件」: its whole path, never from `~`.
#[gpui_kit::test]
async fn an_outside_file_copies_its_whole_path(cx: &mut TestAppContext) {
    let repository = repository_with_changes(&["a.txt"]);
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.wait_for(&[(Changes, "a.txt")], cx).await;
    harness.write_settings("{}", cx);
    harness.update(cx, |window, cx| {
        window.dispatch_action(Box::new(crate::OpenUserSettingsJson), cx)
    });
    cx.run_until_parked();
    let key = harness.active_tab(cx).expect("settings.json");
    harness.on_tab(&key, "复制相对路径", cx);
    let copied = harness.clipboard(cx).expect("copied");
    assert!(copied.starts_with('/') && copied.ends_with("settings.json"), "{copied}");
}

/// A staged diff shows a `git:` file: no Finder, and the explorer comes up
/// without selecting it.
#[gpui_kit::test]
async fn a_staged_diff_only_brings_the_explorer_up(cx: &mut TestAppContext) {
    let repository = repository_with_changes(&["a.txt"]);
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.wait_for(&[(Changes, "a.txt")], cx).await;
    harness.click_row_action(file_row_id(Changes, "a.txt"), "stage-changes-a.txt", cx);
    harness.wait_for(&[(Staged, "a.txt")], cx).await;
    harness.click(file_row_id(Staged, "a.txt"), cx);
    let staged = diff_tab(Staged, "a.txt");
    let items = harness.tab_menu(&staged, cx);
    assert!(!items.contains(&"在 Finder 中显示".to_owned()));
    // Whatever the tree had selected stays.
    harness.view.update(cx, |view, _| view.repository.as_mut().unwrap().explorer.select(None));
    harness.choose_from_menu("在资源管理器视图中显示", cx);
    harness.view.read_with(cx, |view, _| {
        let repository = view.repository.as_ref().unwrap();
        assert_eq!(repository.side_view, SideView::Explorer);
        assert_eq!(repository.explorer.selected(), None);
    });
}

/// 「从菜单开启预览」 and 「配置编辑器」.
#[gpui_kit::test]
async fn the_more_menu_turns_previews_on_and_configures(cx: &mut TestAppContext) {
    let harness = open_window(None, cx);
    harness.open_settings(cx);
    harness.click("editor-more", cx);
    cx.executor().advance_clock(Duration::from_secs(1));
    harness.click_menu_item("启用预览编辑器", cx);
    cx.run_until_parked();
    assert_eq!(
        harness.settings_text(),
        "{\n    \"workbench.editor.enablePreview\": true\n}\n"
    );
    harness.click("editor-more", cx);
    cx.executor().advance_clock(Duration::from_secs(1));
    let checked = harness.update(cx, |window, cx| {
        window.render_frame(cx);
        window.find_by_label("启用预览编辑器").checked()
    });
    assert_eq!(checked, Some(true));
    harness.click_menu_item("配置编辑器", cx);
    let query = harness.view.read_with(cx, |view, cx| {
        let editor = view.editors.settings.as_ref().expect("open").editor.read(cx);
        editor.search.read(cx).value().to_string()
    });
    assert_eq!(query, "workbench.editor");
}

/// 「文件标签的暂存」.
#[gpui_kit::test]
async fn a_file_tab_stages_from_the_more_menu(cx: &mut TestAppContext) {
    let (_repository, harness) = opened_files(&["a.txt"], cx).await;
    let labels = ["暂存更改", "取消暂存更改", "显示打开的编辑器"];
    harness.click("editor-more", cx);
    cx.executor().advance_clock(Duration::from_secs(1));
    assert_eq!(harness.menu_items(&labels, cx), ["暂存更改", "-", "显示打开的编辑器"]);
    harness.click_menu_item("暂存更改", cx);
    harness.wait_until_idle(cx).await;
    harness.wait_for(&[(Staged, "a.txt")], cx).await;
    harness.click("editor-more", cx);
    cx.executor().advance_clock(Duration::from_secs(1));
    assert_eq!(harness.menu_items(&labels, cx), ["取消暂存更改", "-", "显示打开的编辑器"]);
}

/// A file without changes has no git group.
#[gpui_kit::test]
async fn an_unchanged_file_has_no_stage_items(cx: &mut TestAppContext) {
    let repository = new_repository();
    write(repository.path(), "a.txt", "a\n");
    commit_all(repository.path());
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.wait_for(&[], cx).await;
    harness.open_tab(harness.file_tab("a.txt"), OpenAs::Open, cx);
    harness.click("editor-more", cx);
    cx.executor().advance_clock(Duration::from_secs(1));
    let labels = ["暂存更改", "取消暂存更改", "显示打开的编辑器"];
    assert_eq!(harness.menu_items(&labels, cx), ["显示打开的编辑器"]);
}

/// The keys copy the active tab's path: ⌥⌘C outside a text editor, ⌘K ⌥⌘C
/// inside one, where ⌥⌘C alone is the editor's.
#[gpui_kit::test]
async fn the_copy_keys_follow_the_focus(cx: &mut TestAppContext) {
    let (_repository, harness) = opened_files(&["a.txt"], cx).await;
    let whole = harness.file_path("a.txt").to_string_lossy().into_owned();
    // Opened for good, the file has the keyboard.
    harness.press("alt-cmd-c", cx);
    assert_eq!(harness.clipboard(cx), None);
    harness.press("cmd-k", cx);
    harness.press("alt-cmd-c", cx);
    assert_eq!(harness.clipboard(cx), Some(whole));

    harness.click(file_row_id(Changes, "a.txt"), cx);
    harness.press("alt-shift-cmd-c", cx);
    assert_eq!(harness.clipboard(cx).as_deref(), Some("a.txt"));
}
