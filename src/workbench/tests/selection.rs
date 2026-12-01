//! The changes list's own selection and keys (`source-control`「改动列表的
//! 选择与键盘」).
use super::*;
use scm_selection::Row;

fn file(group: ChangeGroup, path: &str) -> Row {
    Row::File(group, path.to_owned().into())
}

impl Harness {
    fn click_with(&self, id: SharedString, modifiers: Modifiers, cx: &mut TestAppContext) {
        self.update(cx, |window, cx| {
            window.render_frame(cx);
            window.click_with_modifiers(id, modifiers, cx);
        });
        cx.run_until_parked();
    }

    /// The selected rows, in list order.
    fn selected(&self, cx: &mut TestAppContext) -> Vec<Row> {
        self.view.read_with(cx, |view, _| {
            let repository = view.repository.as_ref().expect("repository");
            repository
                .scm_row_keys()
                .into_iter()
                .filter(|row| repository.scm_selection.is_selected(row))
                .collect()
        })
    }

    fn list_key(&self, key: &str, cx: &mut TestAppContext) {
        let view = self.view.clone();
        self.update(cx, |window, cx| {
            let focus = view.read(cx).scm_list_focus.clone();
            window.focus(&focus, cx);
            window.render_frame(cx);
            window.press(key, cx);
        });
        cx.run_until_parked();
    }
}

fn four_changes(cx: &mut TestAppContext) -> (TempDir, Harness) {
    let repository = repository_with_changes(&["a.txt", "b.txt", "c.txt", "d.txt"]);
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    (repository, harness)
}

async fn wait_for_four(harness: &Harness, cx: &mut TestAppContext) {
    harness
        .wait_for(
            &[(Changes, "a.txt"), (Changes, "b.txt"), (Changes, "c.txt"), (Changes, "d.txt")],
            cx,
        )
        .await;
}

#[gpui_kit::test]
async fn clicks_select_rows(cx: &mut TestAppContext) {
    let (_repository, harness) = four_changes(cx);
    wait_for_four(&harness, cx).await;

    harness.click(file_row_id(Changes, "a.txt"), cx);
    assert_eq!(harness.selected(cx), [file(Changes, "a.txt")]);
    // ⌘ adds a row without opening it.
    harness.click_with(file_row_id(Changes, "c.txt"), Modifiers::command(), cx);
    assert_eq!(harness.selected(cx), [file(Changes, "a.txt"), file(Changes, "c.txt")]);
    assert_eq!(harness.active_tab(cx), Some(diff_tab(Changes, "a.txt")));
    // ⇧ takes the range from the last click.
    harness.click_with(file_row_id(Changes, "d.txt"), Modifiers::shift(), cx);
    assert_eq!(harness.selected(cx), [file(Changes, "c.txt"), file(Changes, "d.txt")]);
}

#[gpui_kit::test]
async fn a_button_acts_on_the_selection(cx: &mut TestAppContext) {
    // 「多选后暂存」 and 「选区外的按钮只作用于本行」.
    let (_repository, harness) = four_changes(cx);
    wait_for_four(&harness, cx).await;
    harness.click(file_row_id(Changes, "a.txt"), cx);
    harness.click_with(file_row_id(Changes, "c.txt"), Modifiers::command(), cx);

    harness.click_row_action(file_row_id(Changes, "c.txt"), "stage-changes-c.txt", cx);
    harness.wait_until_idle(cx).await;
    harness
        .wait_for(
            &[(Staged, "a.txt"), (Staged, "c.txt"), (Changes, "b.txt"), (Changes, "d.txt")],
            cx,
        )
        .await;
    // The staged rows left 更改, and the selection with them.
    assert!(harness.selected(cx).is_empty());

    harness.click(file_row_id(Staged, "a.txt"), cx);
    harness.click_with(file_row_id(Staged, "c.txt"), Modifiers::command(), cx);
    harness.click_row_action(file_row_id(Changes, "d.txt"), "stage-changes-d.txt", cx);
    harness.wait_until_idle(cx).await;
    harness
        .wait_for(
            &[(Staged, "a.txt"), (Staged, "c.txt"), (Staged, "d.txt"), (Changes, "b.txt")],
            cx,
        )
        .await;
}

#[gpui_kit::test]
async fn the_keys_move_open_fold_and_select_all(cx: &mut TestAppContext) {
    let (_repository, harness) = four_changes(cx);
    // 「键盘浏览」 with previews on, so Enter's preview replaces the click's.
    harness.enable_previews(cx);
    wait_for_four(&harness, cx).await;
    harness.click(file_row_id(Changes, "a.txt"), cx);

    // 「键盘浏览」: ↓ moves, Enter opens a preview.
    harness.list_key("down", cx);
    assert_eq!(harness.selected(cx), [file(Changes, "b.txt")]);
    assert_eq!(harness.active_tab(cx), Some(diff_tab(Changes, "a.txt")));
    harness.list_key("enter", cx);
    assert_eq!(harness.tabs(cx), [diff_tab(Changes, "b.txt")]);

    harness.list_key("shift-down", cx);
    assert_eq!(harness.selected(cx), [file(Changes, "b.txt"), file(Changes, "c.txt")]);

    // ← goes up to the group, then folds it; → unfolds it.
    harness.list_key("left", cx);
    assert_eq!(harness.selected(cx), [Row::Group(Changes)]);
    harness.list_key("left", cx);
    assert!(!harness.shows_element(file_row_id(Changes, "a.txt"), cx));
    harness.list_key("right", cx);
    assert!(harness.shows_element(file_row_id(Changes, "a.txt"), cx));

    harness.list_key("cmd-a", cx);
    assert_eq!(harness.selected(cx).len(), 4);
}

#[gpui_kit::test]
async fn the_active_tab_selects_its_row(cx: &mut TestAppContext) {
    // 「当前标签带动选中」.
    let (_repository, harness) = four_changes(cx);
    wait_for_four(&harness, cx).await;
    harness.double_click(file_row_id(Changes, "a.txt"), cx);
    harness.double_click(file_row_id(Changes, "c.txt"), cx);
    assert_eq!(harness.selected(cx), [file(Changes, "c.txt")]);

    harness.click(tab_id(&diff_tab(Changes, "a.txt")), cx);
    assert_eq!(harness.selected(cx), [file(Changes, "a.txt")]);

    // A file tab selects its file's row too.
    harness.click_row_action(file_row_id(Changes, "d.txt"), "open-changes-d.txt", cx);
    cx.run_until_parked();
    assert_eq!(harness.active_tab(cx), Some(harness.file_tab("d.txt")));
    assert_eq!(harness.selected(cx), [file(Changes, "d.txt")]);
    harness.click(tab_id(&diff_tab(Changes, "a.txt")), cx);
    assert_eq!(harness.selected(cx), [file(Changes, "a.txt")]);

    // A refresh leaves a selection made by hand alone.
    harness.click_with(file_row_id(Changes, "b.txt"), Modifiers::command(), cx);
    harness.refresh(cx);
    cx.run_until_parked();
    assert_eq!(harness.selected(cx), [file(Changes, "a.txt"), file(Changes, "b.txt")]);
}
