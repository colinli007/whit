// Added by Whit; its patches/ folder holds the changes.
//! A diff's view state: taken, set aside while other files show, and given
//! back, as VS Code's diff editor does per input; and moved with the text
//! when the files change under it.
use gpui::{
    AppContext as _, Context, Entity, IntoElement, ListOffset, Modifiers, MouseButton,
    ParentElement as _, Render, Styled as _, TestAppContext, VisualTestContext, Window, div,
    point, px,
};

use super::{
    Diff, DiffFile, DiffLineRange, DiffMode, DiffSide, DiffState, DiffView,
    document::fixture,
    state::{Caret, DisplayRow, FoldExpansion},
};

fn lines(count: usize) -> String {
    (1..=count).map(|line| format!("line {line}\n")).collect()
}

/// `line 1` … `line count` on the left; the right changes line `changed`.
fn file(count: usize, changed: usize, prefix: &str) -> DiffFile {
    let original = lines(count);
    let modified = format!(
        "{prefix}{}",
        original.replace(&format!("line {changed}\n"), &format!("changed {changed}\n"))
    );
    fixture::modified("a.txt", &original, &modified)
}

fn cursor_line(state: &DiffState) -> Option<usize> {
    let caret = state.cursor(DiffSide::Modified)?;
    Some(state.files()[caret.file].line_number(DiffSide::Modified, caret.line))
}

/// The one-based line at the top of the viewport, on the side it shows.
fn top_line(state: &DiffState) -> usize {
    let row = state.list().logical_scroll_top().item_ix;
    match state.rows()[row] {
        DisplayRow::Code {
            modified: Some(ix), ..
        } => state.files()[0].line_number(DiffSide::Modified, ix),
        ref row => panic!("the top row is {row:?}"),
    }
}

fn scroll_to(state: &DiffState, item_ix: usize) {
    state.list().scroll_to(ListOffset {
        item_ix,
        offset_in_item: px(4.),
    });
}

fn folded(count: usize, changed: usize, cx: &mut TestAppContext) -> Entity<DiffState> {
    cx.new(|cx| {
        DiffState::new([file(count, changed, "")], cx)
            .with_mode(DiffMode::Split)
            .with_context_lines(Some(3))
            .with_min_collapsed_lines(3)
    })
}

#[gpui::test]
fn a_view_state_comes_back_as_it_was(cx: &mut TestAppContext) {
    let state = folded(200, 100, cx);
    // Let syntax be prepared, to see that restoring does not prepare it again.
    state.update(cx, |state, cx| state.ensure_presentation(cx));
    cx.run_until_parked();
    let (saved, before) = state.update(cx, |state, cx| {
        let fold = state
            .rows()
            .iter()
            .find_map(|row| match row {
                DisplayRow::Fold { pairs, .. } => Some(pairs.clone()),
                _ => None,
            })
            .unwrap();
        state.expand_fold(0, fold, FoldExpansion::Up, cx);
        state.set_selected_lines(
            Some(DiffLineRange::new("a.txt", DiffSide::Modified, 99, 101)),
            cx,
        );
        state.set_caret(
            Caret {
                file: 0,
                side: DiffSide::Modified,
                line: 104,
                column: 3,
            },
            cx,
        );
        scroll_to(state, 5);
        let before = (
            state.rows().clone(),
            state.list().logical_scroll_top(),
            state.selected_lines(),
            state.cursor(DiffSide::Modified),
        );
        (state.view_state(cx), before)
    });
    state.update(cx, |state, cx| {
        state.show([file(10, 2, "")], DiffView::Fresh, cx);
        assert_eq!(state.cursor(DiffSide::Modified), None);
        state.show(saved.files().to_vec(), DiffView::Restore(saved), cx);
        assert_eq!(*state.rows(), before.0, "the same region revealed");
        assert_eq!(state.list().logical_scroll_top(), before.1);
        assert_eq!(state.selected_lines(), before.2);
        assert_eq!(state.cursor(DiffSide::Modified), before.3);
        assert!(
            state.presentations().iter().all(Option::is_some),
            "syntax is kept, not queued again"
        );
    });
}

#[gpui::test]
fn lines_inserted_above_keep_the_top_line_and_the_cursor_on_their_text(cx: &mut TestAppContext) {
    let state = cx.new(|cx| {
        DiffState::new([file(300, 250, "")], cx)
            .with_mode(DiffMode::Split)
            .with_context_lines(None)
    });
    state.update(cx, |state, cx| {
        // Row 0 is the header: row 200 shows line 200.
        scroll_to(state, 200);
        state.set_caret(
            Caret {
                file: 0,
                side: DiffSide::Modified,
                line: 209,
                column: 0,
            },
            cx,
        );
        let saved = state.view_state(cx);
        state.show([file(300, 250, "new 1\nnew 2\n")], DiffView::Restore(saved), cx);
        assert_eq!(top_line(state), 202);
        assert_eq!(state.list().logical_scroll_top().offset_in_item, px(4.));
        assert_eq!(cursor_line(state), Some(212));
    });
}

#[gpui::test]
fn a_deleted_top_line_gives_way_to_the_line_after_it(cx: &mut TestAppContext) {
    let state = cx.new(|cx| {
        DiffState::new([file(30, 25, "")], cx)
            .with_mode(DiffMode::Split)
            .with_context_lines(None)
    });
    state.update(cx, |state, cx| {
        scroll_to(state, 10);
        let saved = state.view_state(cx);
        // Line 10 goes from the right side.
        let original = lines(30).replace("line 25\n", "changed 25\n");
        let modified = original.replace("line 10\n", "");
        state.show(
            [fixture::modified("a.txt", &lines(30), &modified)],
            DiffView::Restore(saved),
            cx,
        );
        let row = state.list().logical_scroll_top().item_ix;
        assert!(
            matches!(state.rows()[row], DisplayRow::Code { modified: Some(9), .. }),
            "line 11, now the tenth line, is at the top: {:?}",
            state.rows()[row]
        );
    });
}

#[gpui::test]
fn a_change_on_the_left_leaves_the_right_where_it_was(cx: &mut TestAppContext) {
    let state = cx.new(|cx| {
        DiffState::new([file(30, 25, "")], cx)
            .with_mode(DiffMode::Split)
            .with_context_lines(None)
    });
    state.update(cx, |state, cx| {
        state.set_caret(
            Caret {
                file: 0,
                side: DiffSide::Modified,
                line: 19,
                column: 2,
            },
            cx,
        );
        let saved = state.view_state(cx);
        // Staged, the left side becomes the right one; the right stays.
        let modified = lines(30).replace("line 25\n", "changed 25\n");
        state.show(
            [fixture::modified("a.txt", &modified, &modified)],
            DiffView::Restore(saved),
            cx,
        );
        assert_eq!(cursor_line(state), Some(20));
        assert_eq!(state.cursor(DiffSide::Modified).map(|caret| caret.column), Some(2));
    });
}

#[gpui::test]
fn selected_lines_move_with_their_text(cx: &mut TestAppContext) {
    let state = cx.new(|cx| {
        DiffState::new([file(30, 25, "")], cx)
            .with_mode(DiffMode::Split)
            .with_context_lines(None)
    });
    state.update(cx, |state, cx| {
        state.set_selected_lines(
            Some(DiffLineRange::new("a.txt", DiffSide::Modified, 12, 14)),
            cx,
        );
        let saved = state.view_state(cx);
        state.show([file(30, 25, "x\ny\n")], DiffView::Restore(saved), cx);
        assert_eq!(
            state.selected_lines(),
            Some(DiffLineRange::new("a.txt", DiffSide::Modified, 14, 16))
        );
        assert_eq!(state.selected_text(cx), "line 12\nline 13\nline 14\n");
    });
}

struct Host {
    state: Entity<DiffState>,
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .w(px(800.))
            .h(px(400.))
            .child(gpui_base::TextSelectionLayer)
            .child(Diff::new(&self.state).size_full())
    }
}

fn draw(cx: &mut VisualTestContext) {
    cx.run_until_parked();
    cx.update(|window, cx| {
        _ = window.draw(cx);
    });
}

/// Shows `modified` against `original` in a window and drags across the
/// text of the right side's line `line` from `from` to `to` pixels into it.
fn select<'a>(
    original: &str,
    modified: &str,
    line: usize,
    (from, to): (f32, f32),
    cx: &'a mut TestAppContext,
) -> (Entity<DiffState>, &'a mut VisualTestContext) {
    cx.update(crate::init);
    let state = cx.new(|cx| {
        DiffState::new([fixture::modified("a.txt", original, modified)], cx)
            .with_mode(DiffMode::Split)
            .with_context_lines(None)
    });
    let (_, cx) = cx.add_window_view({
        let state = state.clone();
        move |_, _| Host { state }
    });
    for _ in 0..3 {
        draw(cx);
    }
    let bounds = cx.update(|_, cx| {
        state
            .read(cx)
            .geometry()
            .borrow()
            .run_bounds()
            .into_iter()
            .filter(|(side, _)| *side == DiffSide::Modified)
            .nth(line - 1)
            .unwrap()
            .1
    });
    let y = bounds.center().y;
    cx.simulate_mouse_down(point(bounds.left() + px(from), y), MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(point(bounds.left() + px(to), y), Some(MouseButton::Left), Modifiers::none());
    cx.simulate_mouse_up(point(bounds.left() + px(to), y), MouseButton::Left, Modifiers::none());
    draw(cx);
    (state, cx)
}

/// The modified side's text selected, and the line it starts on.
fn selected(state: &Entity<DiffState>, cx: &mut VisualTestContext) -> (String, usize) {
    cx.update(|_, cx| {
        let state = state.read(cx);
        let (_, side, range) =
            super::selection::selected_source_range(state.selection(), cx).expect("a selection");
        assert_eq!(side, DiffSide::Modified);
        let line = state.files()[0]
            .lines(side)
            .iter()
            .position(|line| line.source().contains(&range.start))
            .unwrap()
            + 1;
        (state.selected_text(cx), line)
    })
}

#[gpui::test]
fn selected_text_moves_with_lines_inserted_above(cx: &mut TestAppContext) {
    let modified = "fn main() {\n    let total = 1;\n}\n";
    let (state, cx) = select("fn main() {\n}\n", modified, 2, (30., 300.), cx);
    let before = selected(&state, cx);
    assert!(before.0.contains("let total"), "{before:?}");
    cx.update(|_, cx| {
        state.update(cx, |state, cx| {
            let saved = state.view_state(cx);
            let file = fixture::modified("a.txt", "fn main() {\n}\n", &format!("// a\n// b\n{modified}"));
            state.show([file], DiffView::Restore(saved), cx);
        })
    });
    draw(cx);
    assert_eq!(selected(&state, cx), (before.0, 4));
}

#[gpui::test]
fn selected_text_follows_the_text_left_of_a_rewritten_line(cx: &mut TestAppContext) {
    let modified = "a\nfoo(); let total = 1;\nb\n";
    // Drag over `let total = 1;`, which starts 7 characters in.
    let (state, cx) = select("a\nb\n", modified, 2, (60., 400.), cx);
    let (text, line) = selected(&state, cx);
    assert!(text.contains("total"), "{text:?}");
    cx.update(|_, cx| {
        state.update(cx, |state, cx| {
            let saved = state.view_state(cx);
            let file = fixture::modified("a.txt", "a\nb\n", "a\nbar_baz(); let total = 1;\nb\n");
            state.show([file], DiffView::Restore(saved), cx);
        })
    });
    draw(cx);
    assert_eq!(selected(&state, cx), (text, line));
}

#[gpui::test]
fn showing_other_files_fresh_drops_the_selection(cx: &mut TestAppContext) {
    let (state, cx) = select("a\n", "a\nlet total = 1;\n", 2, (0., 300.), cx);
    cx.update(|_, cx| {
        state.update(cx, |state, cx| {
            state.show([file(10, 2, "")], DiffView::Fresh, cx);
            assert_eq!(state.selected_text(cx), "");
            assert!(state.selected_lines().is_none());
        })
    });
}

#[gpui::test]
fn the_reveal_position_is_the_selected_text(cx: &mut TestAppContext) {
    let (state, cx) = select("a\n", "a\nlet total = 1;\n", 2, (40., 300.), cx);
    cx.update(|_, cx| {
        let state = state.read(cx);
        let (_, _, range) = super::selection::selected_source_range(state.selection(), cx).unwrap();
        let line_start = "a\n".len();
        let position = state.reveal_position(cx).unwrap();
        assert_eq!(position.selection.0.line, 2);
        assert_eq!(position.selection.0.offset, range.start - line_start);
        assert_eq!(position.selection.1.offset, range.end - line_start);
        assert!(position.selection.0.offset < position.selection.1.offset);
    });
}
