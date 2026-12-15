//! The search view (`search`): how it opens, its fields and switches, running
//! a search and what it says about it.
use super::*;
use crate::watcher::{Batch, Change};
use explorer_panel::explorer_row_id;
use search_panel::{FieldName, SearchPanel};

impl Harness {
    pub(super) fn search_panel(&self, cx: &mut TestAppContext) -> Entity<SearchPanel> {
        self.view.read_with(cx, |view, _| view.repository.as_ref().expect("repository").search.clone())
    }

    /// Lets `time` pass, with everything it sets off.
    pub(super) fn pass(&self, millis: u64, cx: &mut TestAppContext) {
        cx.executor().advance_clock(Duration::from_millis(millis));
        cx.run_until_parked();
    }

    /// Puts `text` in a field as typing it would, the field keeping the
    /// keyboard.
    pub(super) fn type_in_field(&self, field: FieldName, text: &str, cx: &mut TestAppContext) {
        let panel = self.search_panel(cx);
        self.update(cx, |window, cx| {
            panel.update(cx, |panel, cx| panel.field(field).focus_and_select(window, cx));
            window.render_frame(cx);
        });
        if text.is_empty() {
            self.press("backspace", cx);
        } else {
            self.update(cx, |window, cx| window.input(text, cx));
        }
    }

    /// Searches for `text` with Enter and lets the search end.
    pub(super) fn search(&self, text: &str, cx: &mut TestAppContext) {
        self.type_in_field(FieldName::Search, text, cx);
        self.press("enter", cx);
        cx.run_until_parked();
    }

    pub(super) fn field_text(&self, field: FieldName, cx: &mut TestAppContext) -> String {
        let panel = self.search_panel(cx);
        cx.read(|cx| panel.read(cx).field(field).text(cx))
    }

    pub(super) fn field_focused(&self, field: FieldName, cx: &mut TestAppContext) -> bool {
        let panel = self.search_panel(cx);
        self.update(cx, |window, cx| panel.read(cx).field(field).is_focused(window, cx))
    }

    pub(super) fn results_focused(&self, cx: &mut TestAppContext) -> bool {
        let panel = self.search_panel(cx);
        self.update(cx, |window, cx| panel.read(cx).results_focus.is_focused(window))
    }

    /// The rows listed, two spaces a level: names with their counts, and the
    /// place of each match.
    pub(super) fn results(&self, cx: &mut TestAppContext) -> Vec<String> {
        let panel = self.search_panel(cx);
        cx.read(|cx| {
            let rows = panel.read(cx).results.shown();
            rows.iter()
                .map(|shown| {
                    let text = match &shown.row {
                        search_results::Row::Match(_, range) => {
                            format!("{}:{}", range.start.line + 1, range.start.column + 1)
                        }
                        _ => format!("{} {}", shown.name, shown.count),
                    };
                    format!("{}{text}", "  ".repeat(shown.depth))
                })
                .collect()
        })
    }

    pub(super) fn search_message(&self, cx: &mut TestAppContext) -> Option<String> {
        self.update(cx, |window, cx| {
            window.render_frame(cx);
            window.try_find("search-message").and_then(|message| message.label().map(str::to_owned))
        })
    }

    pub(super) fn search_batch(&self, changes: &[&str], cx: &mut TestAppContext) {
        let batch = Batch {
            changes: changes.iter().map(|path| Change::Worktree((*path).into())).collect(),
            rescan: false,
        };
        let view = self.view.clone();
        self.update(cx, |window, cx| view.update(cx, |view, cx| view.files_changed(&batch, window, cx)));
        cx.run_until_parked();
    }

    fn follow(&self, text: &str, cx: &mut TestAppContext) {
        let panel = self.search_panel(cx);
        self.update(cx, |window, cx| {
            panel.update(cx, |panel, cx| {
                let message = panel.message(cx).expect("a message");
                let (_, link) = message
                    .links
                    .iter()
                    .find(|(range, _)| &message.text[range.clone()] == text)
                    .expect("the link");
                panel.follow(*link, window, cx)
            })
        });
        cx.run_until_parked();
    }
}

/// A repository of `files`, committed, its search view shown.
pub(super) async fn search_on(files: &[(&str, &str)], cx: &mut TestAppContext) -> (TempDir, Harness) {
    let repository = new_repository();
    for (path, text) in files {
        write(repository.path(), path, text);
    }
    commit_all(repository.path());
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.wait_for(&[], cx).await;
    harness.click("activity-search", cx);
    cx.run_until_parked();
    (repository, harness)
}

/// 「第一次打开」「展开搜索详细信息」「收起替换框」, `explorer`「切换到搜索」.
#[gpui_kit::test]
async fn the_view_as_it_first_opens(cx: &mut TestAppContext) {
    let (_repository, harness) = search_on(&[("a.rs", "foo\n")], cx).await;
    assert_eq!(harness.label("side-bar-title-搜索", cx).as_deref(), Some("搜索"));
    for shown in ["search-field-search", "search-field-replace", "search-more"] {
        assert!(harness.shows_element(shown, cx), "{shown}");
    }
    assert!(!harness.shows_element("search-field-include", cx));
    assert!(harness.results(cx).is_empty());
    assert!(harness.field_focused(FieldName::Search, cx));

    harness.click("search-more", cx);
    cx.run_until_parked();
    assert!(harness.shows_element("search-field-include", cx) && harness.shows_element("search-field-exclude", cx));
    assert!(harness.field_focused(FieldName::Include, cx));
    harness.click("search-more", cx);
    cx.run_until_parked();
    assert!(!harness.shows_element("search-field-include", cx));
    assert!(harness.field_focused(FieldName::Search, cx));

    harness.click("search-toggle-replace", cx);
    assert!(!harness.shows_element("search-field-replace", cx));
}

/// 「⇧⌘F」「⇧⌘H」「没有选中文字」, 「⌘0 聚焦搜索」.
#[gpui_kit::test]
async fn the_keys_show_it(cx: &mut TestAppContext) {
    let (_repository, harness) = search_on(&[("a.rs", "foo\n")], cx).await;
    harness.search("foo", cx);
    harness.press("ctrl-shift-g", cx);
    harness.press("cmd-shift-f", cx);
    cx.run_until_parked();
    assert!(harness.field_focused(FieldName::Search, cx));
    assert!(!harness.shows_element("search-field-replace", cx));
    assert_eq!(harness.field_text(FieldName::Search, cx), "foo");
    assert_eq!(harness.results(cx), ["a.rs 1", "  1:1"]);

    harness.press("cmd-shift-h", cx);
    cx.run_until_parked();
    assert!(harness.shows_element("search-field-replace", cx));
    assert!(harness.field_focused(FieldName::Search, cx));

    harness.press("cmd-1", cx);
    assert!(!harness.field_focused(FieldName::Search, cx));
    harness.press("cmd-0", cx);
    assert!(harness.field_focused(FieldName::Search, cx));
}

/// 「欢迎页」.
#[gpui_kit::test]
async fn nothing_happens_with_no_folder(cx: &mut TestAppContext) {
    let harness = open_window(None, cx);
    harness.press("cmd-shift-f", cx);
    cx.run_until_parked();
    assert!(!harness.shows_element("search-view", cx));
}

/// 「带上选中的文字」「正则打开时转义」.
#[gpui_kit::test]
async fn it_takes_the_selected_text(cx: &mut TestAppContext) {
    let (_repository, harness) = search_on(&[("a.rs", "foo(bar)\nfoo\n")], cx).await;
    harness.open_file("a.rs", cx);
    let select = |harness: &Harness, cx: &mut TestAppContext| {
        harness.view.update(cx, |view, cx| {
            let editor = view.editors.active_buffer().unwrap().read(cx).editor().unwrap().clone();
            editor.update(cx, |editor, cx| editor.set_selected_range(0..8, cx));
        })
    };
    select(&harness, cx);
    harness.press("cmd-shift-f", cx);
    cx.run_until_parked();
    harness.pass(400, cx);
    assert_eq!(harness.field_text(FieldName::Search, cx), "foo(bar)");
    assert_eq!(harness.results(cx), ["a.rs 1", "  1:1"]);

    harness.click("search-regex", cx);
    select(&harness, cx);
    harness.press("cmd-1", cx);
    harness.press("cmd-shift-f", cx);
    cx.run_until_parked();
    assert_eq!(harness.field_text(FieldName::Search, cx), "foo\\(bar\\)");
}

/// 「区分大小写」「全字匹配」, by click and by key.
#[gpui_kit::test]
async fn the_switches_search_again(cx: &mut TestAppContext) {
    let (_repository, harness) = search_on(&[("a.rs", "Foo foo food\n")], cx).await;
    harness.search("foo", cx);
    assert_eq!(harness.results(cx), ["a.rs 3", "  1:1", "  1:5", "  1:9"]);
    harness.click("search-case", cx);
    cx.run_until_parked();
    assert_eq!(harness.results(cx), ["a.rs 2", "  1:5", "  1:9"]);
    harness.press("alt-cmd-w", cx);
    cx.run_until_parked();
    assert_eq!(harness.results(cx), ["a.rs 1", "  1:5"]);
    harness.press("alt-cmd-c", cx);
    cx.run_until_parked();
    assert_eq!(harness.results(cx), ["a.rs 2", "  1:1", "  1:5"]);
}

/// 「停止输入后搜索」「新搜索取代旧搜索」「清空搜索框」.
#[gpui_kit::test]
async fn it_searches_once_typing_stops(cx: &mut TestAppContext) {
    let (_repository, harness) = search_on(&[("a.rs", "p pa par parse\n")], cx).await;
    for text in ["p", "pa", "par", "parse"] {
        harness.type_in_field(FieldName::Search, text, cx);
        harness.pass(100, cx);
        assert!(harness.results(cx).is_empty(), "{text}");
    }
    harness.pass(200, cx);
    assert_eq!(harness.results(cx), ["a.rs 1", "  1:10"]);
    harness.type_in_field(FieldName::Search, "pa", cx);
    harness.press("enter", cx);
    harness.type_in_field(FieldName::Search, "par", cx);
    harness.press("enter", cx);
    cx.run_until_parked();
    assert_eq!(harness.results(cx), ["a.rs 2", "  1:6", "  1:10"]);

    harness.type_in_field(FieldName::Search, "", cx);
    harness.pass(400, cx);
    assert!(harness.results(cx).is_empty());
    assert_eq!(harness.search_message(cx), None);
}

/// 「写错的正则」: the message, the old results still there.
#[gpui_kit::test]
async fn a_broken_expression_is_not_searched(cx: &mut TestAppContext) {
    let (_repository, harness) = search_on(&[("a.rs", "foo\n")], cx).await;
    harness.search("foo", cx);
    harness.click("search-regex", cx);
    cx.run_until_parked();
    harness.type_in_field(FieldName::Search, "foo(", cx);
    harness.pass(400, cx);
    assert!(harness.shows_element("search-error", cx));
    assert_eq!(harness.results(cx), ["a.rs 1", "  1:1"]);
    harness.type_in_field(FieldName::Search, "fo+", cx);
    assert!(!harness.shows_element("search-error", cx));
    harness.pass(400, cx);
    assert_eq!(harness.results(cx), ["a.rs 1", "  1:1"]);
}

/// 「跨行匹配」: pasted lines, and ⌃Enter.
#[gpui_kit::test]
async fn several_lines_can_be_searched_for(cx: &mut TestAppContext) {
    let (_repository, harness) = search_on(&[("a.rs", "foo\nbar\n")], cx).await;
    harness.type_in_field(FieldName::Search, "foo", cx);
    harness.press("ctrl-enter", cx);
    harness.update(cx, |window, cx| window.input("bar", cx));
    assert_eq!(harness.field_text(FieldName::Search, cx), "foo\nbar");
    harness.press("enter", cx);
    cx.run_until_parked();
    assert_eq!(harness.results(cx), ["a.rs 1", "  1:1"]);
}

/// 「结果计数」「没有结果时的提示」 with their links.
#[gpui_kit::test]
async fn the_message_tells_what_was_found(cx: &mut TestAppContext) {
    let files = [("a.rs", "foo foo\n"), ("b.md", "foo\n"), ("c.md", "one\n")];
    let (_repository, harness) = search_on(&files, cx).await;
    harness.search("foo", cx);
    assert_eq!(harness.search_message(cx).as_deref(), Some("2 文件中有 3 个结果"));
    harness.search("one", cx);
    assert_eq!(harness.search_message(cx).as_deref(), Some("1 个结果，包含于 1 个文件中"));
    harness.search("none", cx);
    assert_eq!(
        harness.search_message(cx).as_deref(),
        Some("找不到结果。请检查配置的排除项，并查看 gitignore 文件")
    );

    harness.click("search-more", cx);
    harness.type_in_field(FieldName::Include, "*.rs", cx);
    harness.search("one", cx);
    assert_eq!(
        harness.search_message(cx).as_deref(),
        Some("“*.rs”中未找到任何结果 - 在所有文件中再次搜索")
    );
    harness.type_in_field(FieldName::Exclude, "docs", cx);
    harness.press("enter", cx);
    cx.run_until_parked();
    assert_eq!(
        harness.search_message(cx).as_deref(),
        Some("在“*.rs”中找不到结果(“docs”除外) - 在所有文件中再次搜索")
    );
    harness.follow("在所有文件中再次搜索", cx);
    assert_eq!(harness.field_text(FieldName::Include, cx), "");
    assert_eq!(harness.field_text(FieldName::Exclude, cx), "");
    assert_eq!(harness.results(cx), ["c.md 1", "  1:1"]);
}

/// 「搜索被忽略的文件」「重新启用」「只搜索打开的文件」.
#[gpui_kit::test]
async fn the_range_switches(cx: &mut TestAppContext) {
    let files = [("a.rs", "foo\n"), ("b.rs", "foo\n"), (".gitignore", "target/\n")];
    let (repository, harness) = search_on(&files, cx).await;
    write(repository.path(), "node_modules/x/index.js", "foo\n");
    write(repository.path(), "target/out.txt", "foo\n");
    harness.search("foo", cx);
    harness.click("search-more", cx);
    cx.run_until_parked();
    assert_eq!(harness.results(cx).len(), 4);
    harness.click("search-excludes", cx);
    cx.run_until_parked();
    assert_eq!(harness.results(cx).len(), 8);
    assert_eq!(
        harness.search_message(cx).as_deref(),
        Some("4 文件中有 4 个结果 - 已禁止排除设置和忽略文件 (启用)")
    );
    harness.follow("启用", cx);
    assert_eq!(harness.results(cx).len(), 4);

    harness.open_file("a.rs", cx);
    harness.click("search-open-editors", cx);
    cx.run_until_parked();
    assert_eq!(harness.results(cx), ["a.rs 1", "  1:1"]);
    assert_eq!(
        harness.search_message(cx).as_deref(),
        Some("1 个结果，包含于 1 个文件中 - 仅在打开的文件中搜索 (禁用)")
    );
    harness.follow("禁用", cx);
    assert_eq!(harness.results(cx).len(), 4);
}

impl Harness {
    /// Keeps the next search from ending until the sender is dropped.
    fn hold_search(&self, cx: &mut TestAppContext) -> futures_channel::oneshot::Sender<()> {
        let (release, held) = futures_channel::oneshot::channel();
        self.search_panel(cx).update(cx, |panel, _| panel.held = Some(held));
        release
    }
}

/// 「没有结果时取消」 with Esc, and the progress bar.
#[gpui_kit::test]
async fn a_search_can_be_stopped(cx: &mut TestAppContext) {
    let (_repository, harness) = search_on(&[("a.rs", "foo\n")], cx).await;
    let held = harness.hold_search(cx);
    harness.type_in_field(FieldName::Search, "none", cx);
    harness.pass(300, cx);
    assert!(!harness.shows_element("search-progress", cx), "not at once for a typed search");
    harness.pass(300, cx);
    assert!(harness.shows_element("search-progress", cx));
    assert_eq!(harness.search_message(cx), None);
    harness.press("escape", cx);
    cx.run_until_parked();
    assert_eq!(harness.search_message(cx).as_deref(), Some("在找到结果前取消了搜索 - 再次搜索"));
    assert!(!harness.shows_element("search-progress", cx));
    drop(held);
    harness.follow("再次搜索", cx);
    assert!(harness.search_message(cx).unwrap().starts_with("找不到结果。"));
}

/// 「取消搜索」: the button after two seconds, what was found staying.
#[gpui_kit::test]
async fn stopping_keeps_what_was_found(cx: &mut TestAppContext) {
    let (_repository, harness) = search_on(&[("a.rs", "foo\n")], cx).await;
    let _held = harness.hold_search(cx);
    harness.search("foo", cx);
    harness.pass(160, cx);
    assert_eq!(harness.results(cx), ["a.rs 1", "  1:1"]);
    // Not all of it is found yet.
    assert!(harness.is_disabled("search-replace-all", cx));
    assert!(harness.shows_element("search-refresh", cx));
    harness.pass(1900, cx);
    assert!(!harness.shows_element("search-refresh", cx));
    harness.click("search-cancel", cx);
    cx.run_until_parked();
    assert!(harness.shows_element("search-refresh", cx));
    assert_eq!(harness.results(cx), ["a.rs 1", "  1:1"]);
    assert_eq!(harness.search_message(cx).as_deref(), Some("1 个结果，包含于 1 个文件中"));
}

/// 「达到上限」.
#[gpui_kit::test]
async fn a_search_stops_at_twenty_thousand(cx: &mut TestAppContext) {
    let (_repository, harness) = search_on(&[("a.txt", &"e\n".repeat(20_500))], cx).await;
    harness.search("e", cx);
    assert_eq!(harness.search_message(cx).as_deref(), Some("1 文件中有 20000 个结果"));
    assert_eq!(
        harness.label("search-limit", cx).as_deref(),
        Some("结果集仅包含所有匹配项的子集。请使你的搜索更加具体以减少结果。")
    );
}

/// 「用编辑器选中的文字搜索」: the find bar's text while it is typed in.
#[gpui_kit::test]
async fn it_takes_the_find_bars_text(cx: &mut TestAppContext) {
    let (_repository, harness) = search_on(&[("a.rs", "foo bar\n")], cx).await;
    harness.open_file("a.rs", cx);
    harness.update(cx, |window, cx| window.render_frame(cx));
    harness.press("cmd-f", cx);
    harness.update(cx, |window, cx| {
        window.render_frame(cx);
        window.input("bar", cx);
        window.render_frame(cx);
    });
    harness.press("cmd-shift-f", cx);
    cx.run_until_parked();
    assert_eq!(harness.field_text(FieldName::Search, cx), "bar");
}

/// 「搜索未保存的内容」「编辑后更新结果」.
#[gpui_kit::test]
async fn it_follows_what_is_typed_in_an_open_file(cx: &mut TestAppContext) {
    let (_repository, harness) = search_on(&[("a.rs", "foo\nfoo\n")], cx).await;
    harness.open_file("a.rs", cx);
    harness.press("cmd-1", cx);
    harness.update(cx, |window, cx| window.input("new_name\n", cx));
    harness.press("cmd-shift-f", cx);
    harness.search("new_name", cx);
    assert_eq!(harness.results(cx), ["a.rs 1", "  1:1"]);
    harness.search("foo", cx);
    assert_eq!(harness.results(cx), ["a.rs 2", "  2:1", "  3:1"]);

    harness.press("cmd-1", cx);
    harness.press("cmd-down", cx);
    harness.press("up", cx);
    harness.press("delete", cx);
    cx.run_until_parked();
    assert_eq!(harness.results(cx).len(), 3, "not while typing");
    harness.pass(260, cx);
    assert_eq!(harness.results(cx), ["a.rs 1", "  2:1"]);
    assert_eq!(harness.search_message(cx).as_deref(), Some("1 个结果，包含于 1 个文件中"));
}

/// 「文件被删除」「终端里新增匹配」.
#[gpui_kit::test]
async fn results_stay_until_searched_again(cx: &mut TestAppContext) {
    let (repository, harness) = search_on(&[("a.rs", "foo\n"), ("b.rs", "bar\n")], cx).await;
    harness.search("foo", cx);
    write(repository.path(), "b.rs", "foo\n");
    write(repository.path(), "a.rs", "\nfoo\n");
    harness.search_batch(&["a.rs", "b.rs"], cx);
    assert_eq!(harness.results(cx), ["a.rs 1", "  1:1"]);
    harness.click("search-refresh", cx);
    cx.run_until_parked();
    assert_eq!(harness.results(cx), ["a.rs 1", "  2:1", "b.rs 1", "  1:1"]);
    std::fs::remove_file(repository.path().join("a.rs")).unwrap();
    harness.search_batch(&["a.rs"], cx);
    assert_eq!(harness.results(cx), ["b.rs 1", "  1:1"]);
}

/// 「包含与排除的文件」 the examples show in the focused box alone, and 「输入
/// 历史」 how to get at what was used.
#[gpui_kit::test]
async fn placeholders(cx: &mut TestAppContext) {
    let (_repository, harness) = search_on(&[("a.rs", "foo\n")], cx).await;
    // Focus is told about only in an active window.
    harness.update(cx, |window, _| window.activate_window());
    cx.run_until_parked();
    let shown = |field, cx: &mut TestAppContext| {
        harness.update(cx, |window, cx| window.render_frame(cx));
        cx.run_until_parked();
        let panel = harness.search_panel(cx);
        cx.read(|cx| match &panel.read(cx).field(field).input {
            search_field::FieldInput::Lines(input) => input.read(cx).presentation().placeholder().to_string(),
            search_field::FieldInput::Line(input) => input.read(cx).presentation().placeholder().to_string(),
        })
    };
    assert_eq!(shown(FieldName::Search, cx), "搜索");
    harness.search("foo", cx);
    // Told when the box takes the keyboard.
    harness.press("cmd-1", cx);
    assert_eq!(shown(FieldName::Search, cx), "搜索");
    harness.press("cmd-0", cx);
    assert_eq!(shown(FieldName::Search, cx), "搜索 (使用 ⇅ 查看历史记录)");
    harness.click("search-more", cx);
    assert_eq!(shown(FieldName::Include, cx), "例如 *.ts, src/**/include");
    assert_eq!(shown(FieldName::Exclude, cx), "");
    assert_eq!(shown(FieldName::Search, cx), "搜索");
}

/// 「取用上一次搜索」.
#[gpui_kit::test]
async fn used_texts_come_back(cx: &mut TestAppContext) {
    let (_repository, harness) = search_on(&[("a.rs", "foo bar\n")], cx).await;
    harness.search("foo", cx);
    harness.search("bar", cx);
    harness.type_in_field(FieldName::Search, "", cx);
    harness.press("up", cx);
    assert_eq!(harness.field_text(FieldName::Search, cx), "bar");
    harness.press("up", cx);
    assert_eq!(harness.field_text(FieldName::Search, cx), "foo");
    harness.press("down", cx);
    assert_eq!(harness.field_text(FieldName::Search, cx), "bar");
    harness.pass(400, cx);
    assert_eq!(harness.results(cx), ["a.rs 1", "  1:5"]);
}

/// 「从搜索框到列表」「在替换框按 Esc」, and back up with ⌘↑.
#[gpui_kit::test]
async fn the_keyboard_goes_between_fields_and_results(cx: &mut TestAppContext) {
    let (_repository, harness) = search_on(&[("a.rs", "foo\n")], cx).await;
    harness.search("foo", cx);
    harness.press("cmd-down", cx);
    assert!(harness.field_focused(FieldName::Replace, cx));
    harness.press("escape", cx);
    assert!(harness.field_focused(FieldName::Search, cx));
    assert!(!harness.shows_element("search-field-replace", cx));
    harness.press("cmd-down", cx);
    assert!(harness.results_focused(cx));
    let panel = harness.search_panel(cx);
    cx.read(|cx| {
        let results = &panel.read(cx).results;
        assert_eq!(results.selection.focus(), results.rows().first());
    });
    harness.press("cmd-up", cx);
    assert!(harness.field_focused(FieldName::Search, cx));
    harness.press("shift-cmd-j", cx);
    assert!(harness.field_focused(FieldName::Include, cx));
}

/// `search`「在文件夹中查找」, by the menu and by ⌥⇧F.
#[gpui_kit::test]
async fn a_folder_of_the_explorer_is_searched(cx: &mut TestAppContext) {
    let files = [("src/git/log.rs", "log\n"), ("src/git/a.rs", "a\n"), ("src/b.rs", "log\n")];
    let (_repository, harness) = search_on(&files, cx).await;
    harness.click("activity-explorer", cx);
    cx.run_until_parked();
    // Its one folder is already open under the root.
    harness.click(explorer_row_id("src"), cx);
    cx.run_until_parked();
    harness.right_click(explorer_row_id("src/git"), cx);
    harness.choose_from_menu("在文件夹中查找...", cx);
    assert!(harness.field_focused(FieldName::Search, cx));
    assert_eq!(harness.field_text(FieldName::Include, cx), "./src/git");
    harness.search("log", cx);
    assert_eq!(harness.results(cx), ["log.rs 1", "  1:1"]);

    harness.press("cmd-shift-e", cx);
    harness.click(explorer_row_id("src"), cx);
    harness.press("alt-shift-f", cx);
    cx.run_until_parked();
    assert_eq!(harness.field_text(FieldName::Include, cx), "./src");
}

/// 「重启后恢复」「切换视图后返回」.
#[gpui_kit::test]
async fn the_view_is_remembered(cx: &mut TestAppContext) {
    let (_repository, harness) = search_on(&[("src/a.rs", "foo\n")], cx).await;
    harness.search("foo", cx);
    harness.click("search-case", cx);
    cx.run_until_parked();
    harness.click("search-view-mode", cx);
    harness.press("ctrl-shift-g", cx);
    harness.click("activity-search", cx);
    assert_eq!(harness.results(cx), ["src 1", "  a.rs 1", "    1:1"]);

    let view = harness.view.clone();
    let saved = cx.read(|cx| view.read(cx).workspace_snapshot(cx).unwrap().1);
    let text = serde_json::to_string(&saved.search).unwrap();
    let search: crate::session::SavedSearch = serde_json::from_str(&text).unwrap();
    assert!(search.case_sensitive && search.tree && search.replace_shown);
    assert_eq!((search.pattern.as_str(), search.history.search.as_slice()), ("foo", &["foo".to_owned()][..]));
    harness.press("cmd-k", cx);
    harness.press("f", cx);
    cx.run_until_parked();
    harness.click(("recent-folder", 0usize), cx);
    harness.wait_for(&[], cx).await;
    assert_eq!(harness.field_text(FieldName::Search, cx), "foo");
    assert!(harness.results(cx).is_empty());
    harness.click("search-field-search", cx);
    assert!(harness.field_focused(FieldName::Search, cx));
    harness.press("enter", cx);
    cx.run_until_parked();
    assert_eq!(harness.results(cx), ["src 1", "  a.rs 1", "    1:1"]);
}
