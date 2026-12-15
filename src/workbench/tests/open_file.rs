//! 「打开文件」 from a diff: where the keyboard goes and where the file shows
//! (`file-editor`「打开文件时的键盘焦点」「打开文件时带上位置」).
use super::diff_view::repository;
use super::*;
use gpui_kit::component::diff::DiffSide;

impl Harness {
    pub(super) fn list_focused(&self, cx: &mut TestAppContext) -> bool {
        let view = self.view.clone();
        self.update(cx, |window, cx| view.read(cx).scm_list_focus.is_focused(window))
    }

    pub(super) fn file_focused(&self, path: &str, cx: &mut TestAppContext) -> bool {
        let editor = self.file_editor(path, cx);
        self.update(cx, |window, cx| editor.read(cx).focus_handle(cx).is_focused(window))
    }

    /// The file's cursor as a one-based line and a column, and the selected
    /// text.
    pub(super) fn file_cursor(&self, path: &str, cx: &mut TestAppContext) -> ((u32, u32), String) {
        cx.run_until_parked();
        let editor = self.file_editor(path, cx);
        cx.read(|cx| {
            let editor = editor.read(cx);
            let position = editor.cursor_position();
            let text = editor.value();
            let selected = text[editor.selected_range()].to_owned();
            ((position.line + 1, position.character), selected)
        })
    }

    /// The file's first line in view, after a frame lays it out.
    pub(super) fn file_first_line(&self, path: &str, cx: &mut TestAppContext) -> usize {
        let editor = self.file_editor(path, cx);
        for _ in 0..3 {
            self.update(cx, |window, cx| window.render_frame(cx));
        }
        cx.read(|cx| {
            let editor = editor.read(cx);
            let height = editor.line_height().expect("laid out");
            (-editor.scroll_offset().y / height).round() as usize + 1
        })
    }
}

#[gpui_kit::test]
async fn the_file_opens_where_the_diff_is(cx: &mut TestAppContext) {
    let repository = repository(&[("a.txt", 300, &[95])]);
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.wait_for(&[(Changes, "a.txt")], cx).await;
    harness.click(file_row_id(Changes, "a.txt"), cx);
    // Just opened: the cursor at the start of the first change.
    harness.scroll_diff_to(80, "a.txt", cx);
    harness.click("open-file", cx);
    assert_eq!(harness.file_cursor("a.txt", cx), ((95, 0), String::new()));
    assert_eq!(harness.file_first_line("a.txt", cx), 80);
}

#[gpui_kit::test]
async fn selected_lines_open_selected(cx: &mut TestAppContext) {
    let repository = repository(&[("a.txt", 40, &[5])]);
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.wait_for(&[(Changes, "a.txt")], cx).await;
    harness.click(file_row_id(Changes, "a.txt"), cx);
    let diff = harness.diff(cx);
    diff.update(cx, |diff, cx| {
        diff.set_selected_lines(Some(DiffLineRange::new("a.txt", DiffSide::Modified, 12, 12)), cx)
    });
    harness.click("open-file", cx);
    assert_eq!(harness.file_cursor("a.txt", cx).1, "line 12\n");
}

#[gpui_kit::test]
async fn an_open_file_tab_moves_to_the_diff_s_place(cx: &mut TestAppContext) {
    let repository = repository(&[("a.txt", 80, &[40])]);
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.wait_for(&[(Changes, "a.txt")], cx).await;
    harness.open_file("a.txt", cx);
    assert_eq!(harness.file_cursor("a.txt", cx).0, (1, 0));

    harness.click(file_row_id(Changes, "a.txt"), cx);
    assert_eq!(harness.cursor_line(cx), 40);
    harness.click("open-file", cx);
    assert_eq!(harness.tabs(cx).iter().filter(|tab| **tab == harness.file_tab("a.txt")).count(), 1);
    assert_eq!(harness.file_cursor("a.txt", cx).0, (40, 0));
}

#[gpui_kit::test]
async fn another_file_s_diff_leaves_the_file_at_its_start(cx: &mut TestAppContext) {
    let repository = repository(&[("a.txt", 80, &[60]), ("b.txt", 80, &[30])]);
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.wait_for(&[(Changes, "a.txt"), (Changes, "b.txt")], cx).await;
    harness.click(file_row_id(Changes, "b.txt"), cx);
    harness.click_row_action(file_row_id(Changes, "a.txt"), "open-changes-a.txt", cx);
    assert_eq!(harness.active_tab(cx), Some(harness.file_tab("a.txt")));
    assert_eq!(harness.file_cursor("a.txt", cx).0, (1, 0));
    assert_eq!(harness.file_first_line("a.txt", cx), 1);
    assert!(harness.list_focused(cx));
}
