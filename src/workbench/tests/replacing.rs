//! Replacing search results (`search`「在结果中显示替换」 to 「替换预览」).
use std::{fs, os::unix::fs::PermissionsExt as _};

use super::search::search_on;
use super::*;
use search_panel::FieldName;

fn read(repository: &TempDir, path: &str) -> String {
    fs::read_to_string(repository.path().join(path)).unwrap()
}

impl Harness {
    /// Searches for `foo` with `bar` in the replace box.
    async fn replacing(&self, text: &str, cx: &mut TestAppContext) {
        self.search("foo", cx);
        self.type_in_field(FieldName::Replace, text, cx);
        self.pass(260, cx);
    }

    fn preview_sides(&self, cx: &mut TestAppContext) -> (String, String) {
        self.view.read_with(cx, |view, cx| {
            let file = &view.editors.diff.read(cx).files()[0];
            (file.source(DiffSide::Original).to_owned(), file.source(DiffSide::Modified).to_owned())
        })
    }
}

/// 「显示替换前后」「替换一处」, and the next match selected and opened.
#[gpui_kit::test]
async fn replacing_one_match(cx: &mut TestAppContext) {
    let (repository, harness) = search_on(&[("a.rs", "foo\r\nx foo foo\r\n"), ("b.rs", "foo\n")], cx).await;
    harness.replacing("bar", cx).await;
    let row = harness.result_id(2, cx);
    assert_eq!(harness.label(row, cx).as_deref(), Some("x foobar foo"));
    harness.click_result_action(2, "replace", cx);
    // 「保留换行符」: only the match changes.
    assert_eq!(read(&repository, "a.rs"), "foo\r\nx bar foo\r\n");
    assert_eq!(harness.results(cx), ["a.rs 2", "  1:1", "  2:7", "b.rs 1", "  1:1"]);
    assert_eq!(harness.selected_results(cx), [2]);
    assert!(harness.results_focused(cx));
    assert_eq!(harness.active_tab(cx), Some(TabKey::ReplacePreview(harness.file_path("a.rs"))));
    harness.press("shift-cmd-1", cx);
    cx.run_until_parked();
    assert_eq!(read(&repository, "a.rs"), "foo\r\nx bar bar\r\n");
    assert_eq!(harness.selected_results(cx), [3], "{:?}", harness.results(cx));
}

/// 「替换一个文件」; deleting with an empty replacement; the keys.
#[gpui_kit::test]
async fn replacing_a_file(cx: &mut TestAppContext) {
    let (repository, harness) = search_on(&[("a.rs", "foo foo\nfoo"), ("b.rs", "\u{feff}foo;\n")], cx).await;
    harness.replacing("bar", cx).await;
    harness.click_result_action(0, "replace", cx);
    assert_eq!(read(&repository, "a.rs"), "bar bar\nbar");
    assert_eq!(harness.results(cx), ["b.rs 1", "  1:1"]);
    harness.type_in_field(FieldName::Replace, "", cx);
    harness.pass(260, cx);
    harness.press("cmd-down", cx);
    harness.press("shift-cmd-enter", cx);
    cx.run_until_parked();
    assert_eq!(read(&repository, "b.rs"), "\u{feff};\n");
    assert!(harness.results(cx).is_empty());
}

/// 「撤销打开的文件」: in its editor, with what was unsaved, and back with ⌘Z.
#[gpui_kit::test]
async fn an_open_file_is_replaced_in_its_editor(cx: &mut TestAppContext) {
    let (repository, harness) = search_on(&[("a.rs", "foo\nfoo\n")], cx).await;
    harness.open_file("a.rs", cx);
    harness.update(cx, |window, cx| {
        window.render_frame(cx);
        window.input("new ", cx);
    });
    harness.press("cmd-shift-h", cx);
    harness.replacing("bar", cx).await;
    harness.click_result_action(0, "replace", cx);
    assert_eq!(read(&repository, "a.rs"), "new bar\nbar\n");
    assert!(!harness.is_dirty("a.rs", cx));
    harness.open_file("a.rs", cx);
    harness.press("cmd-z", cx);
    cx.run_until_parked();
    let text = harness.view.read_with(cx, |view, cx| {
        view.editors.active_buffer().unwrap().read(cx).editor().unwrap().read(cx).value().to_string()
    });
    assert_eq!(text, "new foo\nfoo\n");
    assert!(harness.is_dirty("a.rs", cx));
}

/// 「全部替换」「取消」「替换为空」; what was dismissed stays.
#[gpui_kit::test]
async fn replacing_everything(cx: &mut TestAppContext) {
    let files = [("a.rs", "foo foo\n"), ("b.rs", "foo\n"), ("c.rs", "foo\n")];
    let (repository, harness) = search_on(&files, cx).await;
    assert!(harness.is_disabled("search-replace-all", cx));
    harness.replacing("bar", cx).await;
    harness.click_result_action(6, "dismiss", cx);
    assert_eq!(harness.results(cx).len(), 5);
    harness.click("search-replace-all", cx);
    cx.run_until_parked();
    assert_eq!(
        cx.pending_prompt().map(|prompt| prompt.0).as_deref(),
        Some("是否将 2 个文件中的 3 次匹配替换为“bar”?")
    );
    cx.simulate_prompt_answer("取消");
    cx.run_until_parked();
    assert_eq!((read(&repository, "a.rs").as_str(), harness.results(cx).len()), ("foo foo\n", 5));

    harness.type_in_field(FieldName::Replace, "bar", cx);
    harness.press("alt-cmd-enter", cx);
    cx.run_until_parked();
    cx.simulate_prompt_answer("替换");
    cx.run_until_parked();
    assert_eq!(read(&repository, "a.rs"), "bar bar\n");
    assert_eq!(read(&repository, "b.rs"), "bar\n");
    assert_eq!(read(&repository, "c.rs"), "foo\n");
    assert!(harness.results(cx).is_empty());
    assert_eq!(
        harness.search_message(cx).as_deref(),
        Some("已将 2 个文件中出现的 3 处替换为“bar”。")
    );
}

/// 「只读文件」.
#[gpui_kit::test]
async fn a_file_that_cannot_be_written_stays_listed(cx: &mut TestAppContext) {
    let (repository, harness) = search_on(&[("a.rs", "foo\n"), ("ro.txt", "foo\n")], cx).await;
    let read_only = repository.path().join("ro.txt");
    fs::set_permissions(&read_only, fs::Permissions::from_mode(0o444)).unwrap();
    harness.replacing("bar", cx).await;
    harness.click("search-replace-all", cx);
    cx.run_until_parked();
    cx.simulate_prompt_answer("替换");
    cx.run_until_parked();
    assert_eq!((read(&repository, "a.rs"), read(&repository, "ro.txt")), ("bar\n".into(), "foo\n".into()));
    assert_eq!(harness.results(cx), ["ro.txt 1", "  1:1"]);
    assert_eq!(harness.notification_count(cx), 1);
}

/// 「搜索后文件改变」「位置超出文件」.
#[gpui_kit::test]
async fn it_replaces_where_the_search_found_it(cx: &mut TestAppContext) {
    let (repository, harness) = search_on(&[("a.rs", "1\n2\nfoo\n"), ("b.rs", "1\n2\n3\nfoo\n")], cx).await;
    harness.replacing("bar", cx).await;
    write(repository.path(), "a.rs", "0\n1\n222\nfoo\n");
    write(repository.path(), "b.rs", "1\n");
    harness.click_result_action(0, "replace", cx);
    assert_eq!(read(&repository, "a.rs"), "0\n1\nbar\nfoo\n");
    harness.click_result_action(0, "replace", cx);
    assert_eq!(read(&repository, "b.rs"), "1\nbar");
    assert_eq!(harness.notification_count(cx), 0);
}

/// 「打开预览」「预览不含去掉的结果」「替换完成后关闭」「替换预览标签和文件
/// 标签并存」, and a new replacement.
#[gpui_kit::test]
async fn the_preview(cx: &mut TestAppContext) {
    let (_repository, harness) = search_on(&[("a.rs", "foo\nx\nfoo\n"), ("b.rs", "foo\n")], cx).await;
    harness.open_file("a.rs", cx);
    harness.replacing("bar", cx).await;
    harness.click_result(2, cx);
    let preview = TabKey::ReplacePreview(harness.file_path("a.rs"));
    assert_eq!(harness.tabs(cx), [harness.file_tab("a.rs"), preview.clone()]);
    assert_eq!(harness.label(tab_id(&preview), cx).as_deref(), Some("a.rs ↔ a.rs (Replace Preview)"));
    assert_eq!(harness.preview_sides(cx), ("foo\nx\nfoo\n".into(), "bar\nx\nbar\n".into()));
    assert!(harness.results_focused(cx));
    harness.view.read_with(cx, |view, cx| {
        assert!(view.workspace_snapshot(cx).unwrap().1.tabs.len() == 1, "not kept for the next launch")
    });

    harness.type_in_field(FieldName::Replace, "baz", cx);
    harness.pass(260, cx);
    assert_eq!(harness.preview_sides(cx).1, "baz\nx\nbaz\n");
    harness.click_result_action(1, "dismiss", cx);
    assert_eq!(harness.preview_sides(cx).1, "foo\nx\nbaz\n");
    harness.click_result_action(0, "replace", cx);
    assert!(!harness.tabs(cx).contains(&preview));
}

/// A new search closes the previews of the one before.
#[gpui_kit::test]
async fn a_new_search_closes_the_previews(cx: &mut TestAppContext) {
    let (_repository, harness) = search_on(&[("a.rs", "foo\n")], cx).await;
    harness.replacing("bar", cx).await;
    harness.click_result(1, cx);
    assert_eq!(harness.tabs(cx).len(), 1);
    harness.search("foo", cx);
    assert!(harness.tabs(cx).is_empty());
}
