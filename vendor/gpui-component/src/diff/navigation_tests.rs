// Added by Whit; its patches/ folder holds the changes.
//! Change navigation as VS Code's diff editor does it (`goToDiff`,
//! `revealRangeInCenter`), the cursor of each side, and the unchanged
//! regions folded with VS Code's thresholds (`UnchangedRegion.fromDiffs`).
use gpui::{
    AppContext as _, Context, Entity, IntoElement, ListOffset, ParentElement as _, Render,
    Styled as _, TestAppContext, VisualTestContext, Window, div, px, size,
};

use super::{
    Diff, DiffFile, DiffLinePosition, DiffLineRange, DiffMode, DiffSide, DiffState,
    DiffTextPosition,
    document::fixture,
    state::{Caret, DisplayRow, LayoutKey},
};

/// `count` lines, `line N`, with the given one-based lines changed.
fn file(count: usize, changed: &[usize]) -> DiffFile {
    let original = (1..=count)
        .map(|line| format!("line {line}\n"))
        .collect::<String>();
    let modified = (1..=count)
        .map(|line| {
            if changed.contains(&line) {
                format!("changed {line}\n")
            } else {
                format!("line {line}\n")
            }
        })
        .collect::<String>();
    fixture::modified("nav.txt", &original, &modified)
}

/// The modified cursor's one-based line.
fn cursor_line(state: &DiffState) -> Option<usize> {
    let caret = state.cursor(DiffSide::Modified)?;
    Some(state.files()[caret.file].line_number(DiffSide::Modified, caret.line))
}

fn caret(side: DiffSide, line: usize) -> Caret {
    Caret {
        file: 0,
        side,
        line: line - 1,
        column: 0,
    }
}

/// Rows 20 pixels tall in a viewport 200 tall, without a window.
fn measured(state: &mut DiffState) {
    let key = LayoutKey::new(
        px(16.),
        px(14.),
        "Mono".into(),
        state.mode(),
        true,
        false,
        false,
    );
    state.update_layout(key, px(20.));
    state.record_paint(size(px(1200.), px(200.)), px(0.));
}

#[gpui::test]
fn next_and_previous_go_from_the_modified_cursor_and_wrap(cx: &mut TestAppContext) {
    let state = cx.new(|cx| {
        DiffState::new([file(300, &[10, 50, 200])], cx)
            .with_mode(DiffMode::Split)
            .with_context_lines(None)
    });
    state.update(cx, |state, cx| {
        assert!(state.has_changes());
        state.go_to_first_change(cx);
        assert_eq!(cursor_line(state), Some(10));
        state.go_to_change(true, cx);
        assert_eq!(cursor_line(state), Some(50));
        state.go_to_change(true, cx);
        assert_eq!(cursor_line(state), Some(200));
        state.go_to_change(true, cx);
        assert_eq!(cursor_line(state), Some(10), "past the last change: the first");
        state.go_to_change(false, cx);
        assert_eq!(cursor_line(state), Some(200), "before the first change: the last");

        // A press elsewhere is the new base, whatever the viewport shows.
        state.set_caret(caret(DiffSide::Modified, 100), cx);
        state.list().scroll_to(ListOffset {
            item_ix: 180,
            offset_in_item: px(0.),
        });
        state.go_to_change(false, cx);
        assert_eq!(cursor_line(state), Some(50));
        state.set_caret(caret(DiffSide::Modified, 100), cx);
        state.go_to_change(true, cx);
        assert_eq!(cursor_line(state), Some(200));
    });
}

#[gpui::test]
fn the_last_line_goes_back_to_the_first_change(cx: &mut TestAppContext) {
    // Without a final line ending the last line is the editor's last too.
    let state = cx.new(|cx| {
        DiffState::new(
            [fixture::modified("nav.txt", "a\nb\nc\nd", "a\nB\nc\nd")],
            cx,
        )
    });
    state.update(cx, |state, cx| {
        state.set_caret(caret(DiffSide::Modified, 4), cx);
        state.go_to_change(true, cx);
        assert_eq!(cursor_line(state), Some(2));
    });
}

#[gpui::test]
fn a_deletion_starts_at_the_line_after_it(cx: &mut TestAppContext) {
    let state = cx.new(|cx| {
        DiffState::new(
            [fixture::modified("nav.txt", "a\nb\nc\nd\n", "a\nd\n")],
            cx,
        )
    });
    state.update(cx, |state, cx| {
        state.go_to_first_change(cx);
        assert_eq!(cursor_line(state), Some(2), "the line after the deleted b and c");
    });
    // At the end there is no line after it; the cursor stops on the last.
    let state = cx.new(|cx| DiffState::new([fixture::modified("nav.txt", "a\nb\n", "a\n")], cx));
    state.update(cx, |state, cx| {
        state.go_to_first_change(cx);
        assert_eq!(cursor_line(state), Some(1));
    });
}

#[gpui::test]
fn inline_and_side_by_side_go_to_the_same_changes(cx: &mut TestAppContext) {
    let visits = |mode: DiffMode, cx: &mut TestAppContext| {
        let state = cx.new(|cx| {
            DiffState::new(
                [fixture::modified(
                    "nav.txt",
                    "a\nb\nc\nd\ne\nf\n",
                    "a\nB\nB2\nc\ne\nF\n",
                )],
                cx,
            )
            .with_mode(mode)
        });
        state.update(cx, |state, cx| {
            state.go_to_first_change(cx);
            let mut lines = vec![cursor_line(state)];
            for _ in 0..3 {
                state.go_to_change(true, cx);
                lines.push(cursor_line(state));
            }
            lines
        })
    };
    let split = visits(DiffMode::Split, cx);
    assert_eq!(split, [Some(2), Some(5), Some(6), Some(2)]);
    assert_eq!(visits(DiffMode::Unified, cx), split);
}

#[gpui::test]
fn without_changes_nothing_moves(cx: &mut TestAppContext) {
    let state = cx.new(|cx| DiffState::new([fixture::modified("nav.txt", "a\nb\n", "a\nb\n")], cx));
    state.update(cx, |state, cx| {
        assert!(!state.has_changes());
        state.list().scroll_to(ListOffset {
            item_ix: 1,
            offset_in_item: px(0.),
        });
        state.go_to_first_change(cx);
        state.go_to_change(true, cx);
        state.go_to_change(false, cx);
        assert_eq!(state.list().logical_scroll_top().item_ix, 1);
        assert_eq!(state.cursor(DiffSide::Modified), None);
    });
}

#[gpui::test]
fn a_press_moves_only_its_side_s_cursor(cx: &mut TestAppContext) {
    let state = cx.new(|cx| DiffState::new([file(20, &[5])], cx).with_mode(DiffMode::Split));
    state.update(cx, |state, cx| {
        state.set_caret(caret(DiffSide::Original, 3), cx);
        assert_eq!(state.cursor(DiffSide::Modified), None);
        assert_eq!(state.caret().map(|caret| caret.side), Some(DiffSide::Original));

        state.set_caret(caret(DiffSide::Modified, 12), cx);
        assert_eq!(cursor_line(state), Some(12));
        state.set_caret(caret(DiffSide::Original, 7), cx);
        assert_eq!(cursor_line(state), Some(12), "the left press leaves the right cursor");
        // The guides follow the side pressed last.
        assert_eq!(state.caret(), Some(caret(DiffSide::Original, 7)));
    });
}

struct Host {
    state: Entity<DiffState>,
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .w(px(800.))
            .h(px(300.))
            .child(gpui_base::TextSelectionLayer)
            .child(Diff::new(&self.state).size_full())
    }
}

#[gpui::test]
fn a_line_selection_moves_its_side_s_cursor(cx: &mut TestAppContext) {
    cx.update(crate::init);
    let state = cx.new(|cx| DiffState::new([file(40, &[5, 35])], cx).with_mode(DiffMode::Split));
    let (_, cx): (_, &mut VisualTestContext) = cx.add_window_view({
        let state = state.clone();
        move |_, _| Host { state }
    });
    cx.update(|window, cx| {
        state.update(cx, |state, cx| {
            let position = DiffLinePosition::new("nav.txt", DiffSide::Modified, 20);
            state.click_line(position, false, window, cx);
            assert_eq!(cursor_line(state), Some(20));
            state.go_to_change(true, cx);
            assert_eq!(cursor_line(state), Some(35));
            // A left line leaves the right cursor where it was.
            let position = DiffLinePosition::new("nav.txt", DiffSide::Original, 2);
            state.click_line(position, false, window, cx);
            assert_eq!(cursor_line(state), Some(35));
        })
    });
}

#[gpui::test]
fn a_change_is_centered_or_its_top_aligned_when_taller(cx: &mut TestAppContext) {
    let centered = |changed: &[usize], cx: &mut TestAppContext| {
        let state = cx.new(|cx| {
            DiffState::new([file(300, changed)], cx)
                .with_mode(DiffMode::Split)
                .with_context_lines(None)
        });
        state.update(cx, |state, cx| {
            measured(state);
            state.go_to_first_change(cx);
            state.list().logical_scroll_top()
        })
    };
    // Row 0 is the file header, so line 100 is row 100. 90 pixels go above
    // it: four rows and half of the fifth.
    assert_eq!(
        centered(&[100], cx),
        ListOffset {
            item_ix: 95,
            offset_in_item: px(10.),
        }
    );
    // Fifteen lines are 300 pixels, more than the viewport: top aligned.
    let tall: Vec<usize> = (100..115).collect();
    assert_eq!(
        centered(&tall, cx),
        ListOffset {
            item_ix: 100,
            offset_in_item: px(0.),
        }
    );
    // Near the start there is not enough above to center: no negative offset.
    assert_eq!(centered(&[2], cx), ListOffset::default());
}

#[gpui::test]
fn a_change_waits_for_the_viewport_to_center(cx: &mut TestAppContext) {
    let state = cx.new(|cx| {
        DiffState::new([file(300, &[100])], cx)
            .with_mode(DiffMode::Split)
            .with_context_lines(None)
    });
    state.update(cx, |state, cx| {
        state.go_to_first_change(cx);
        assert_eq!(cursor_line(state), Some(100));
        assert_eq!(state.list().logical_scroll_top(), ListOffset::default());
        measured(state);
        assert_eq!(state.list().logical_scroll_top().item_ix, 95);
    });
}

/// The folds of a file shown with VS Code's three context lines and three
/// lines at least to fold.
fn folds(file: DiffFile, cx: &mut TestAppContext) -> Vec<std::ops::Range<usize>> {
    let state = cx.new(|cx| {
        DiffState::new([file], cx)
            .with_mode(DiffMode::Split)
            .with_context_lines(Some(3))
            .with_min_collapsed_lines(3)
            .with_expansion_lines(20)
    });
    state.read_with(cx, |state, _| {
        state
            .rows()
            .iter()
            .filter_map(|row| match row {
                DisplayRow::Fold { pairs, .. } => Some(pairs.clone()),
                _ => None,
            })
            .collect()
    })
}

#[gpui::test]
fn unchanged_regions_fold_at_vs_code_s_thresholds(cx: &mut TestAppContext) {
    // At the start, `p >= n + o`: 5 lines stay, 6 fold their first 3.
    assert!(folds(file(9, &[6]), cx).is_empty());
    assert_eq!(folds(file(10, &[7]), cx), [0..3]);
    // Between changes, `p >= 2n + o`: 8 lines stay, 9 fold their middle 3.
    assert!(folds(file(10, &[1, 10]), cx).is_empty());
    assert_eq!(folds(file(11, &[1, 11]), cx), [4..7]);
}

#[gpui::test]
fn a_narrow_diff_shows_inline_without_changing_its_mode(cx: &mut TestAppContext) {
    let state = cx.new(|cx| DiffState::new([file(20, &[5])], cx).with_mode(DiffMode::Split));
    state.update(cx, |state, cx| {
        state.set_inline_breakpoint(Some(px(900.)), cx);
        let mut shown = Vec::new();
        for width in [1200., 900., 850., 1000.] {
            state.record_width(px(width));
            shown.push((state.effective_mode(), state.breakpoint_reached()));
            assert_eq!(state.mode(), DiffMode::Split);
        }
        assert_eq!(
            shown,
            [
                (DiffMode::Split, false),
                (DiffMode::Unified, true),
                (DiffMode::Unified, true),
                (DiffMode::Split, false),
            ]
        );
        // Turned off, narrow stays side by side, and the breakpoint still
        // counts as reached so the menu can turn it back on.
        state.record_width(px(850.));
        state.set_inline_when_narrow(false, cx);
        assert_eq!(state.effective_mode(), DiffMode::Split);
        assert!(state.breakpoint_reached());
        // Inline asked for: the breakpoint has nothing to do.
        state.set_mode(DiffMode::Unified, cx);
        assert!(!state.breakpoint_reached());
        assert!(
            state.rows().iter().all(|row| !matches!(
                row,
                DisplayRow::Code { original: Some(_), modified: Some(_), changed: true, .. }
            )),
            "rows are projected inline"
        );
    });
}

fn at(line: usize, offset: usize) -> DiffTextPosition {
    DiffTextPosition { line, offset }
}

#[gpui::test]
fn the_reveal_position_is_the_cursor_or_the_selected_lines(cx: &mut TestAppContext) {
    let state = cx.new(|cx| {
        DiffState::new([file(200, &[150])], cx)
            .with_mode(DiffMode::Split)
            .with_context_lines(None)
    });
    state.update(cx, |state, cx| {
        measured(state);
        // No cursor yet: line 1, as a fresh editor's position.
        let position = state.reveal_position(cx).unwrap();
        assert_eq!(position.selection, (at(1, 0), at(1, 0)));
        assert_eq!(position.first_visible_line, 1);

        // A press at column 8 of line 95, the viewport topped by line 80.
        state.set_caret(
            Caret {
                file: 0,
                side: DiffSide::Modified,
                line: 94,
                column: 8,
            },
            cx,
        );
        state.list().scroll_to(ListOffset {
            item_ix: 80,
            offset_in_item: px(0.),
        });
        let position = state.reveal_position(cx).unwrap();
        assert_eq!(position.selection, (at(95, 7), at(95, 7)), "`line 95` is 7 long");
        assert_eq!(position.first_visible_line, 80);

        // Selected lines are whole lines.
        state.set_selected_lines(
            Some(DiffLineRange::new("nav.txt", DiffSide::Modified, 12, 14)),
            cx,
        );
        assert_eq!(state.reveal_position(cx).unwrap().selection, (at(12, 0), at(15, 0)));
        // Lines on the left are not the right side's.
        state.set_selected_lines(
            Some(DiffLineRange::new("nav.txt", DiffSide::Original, 12, 14)),
            cx,
        );
        assert_eq!(state.reveal_position(cx).unwrap().selection, (at(95, 7), at(95, 7)));
    });
}

#[gpui::test]
fn with_folds_the_first_line_is_that_of_the_run_with_the_cursor(cx: &mut TestAppContext) {
    let state = cx.new(|cx| {
        DiffState::new([file(200, &[20, 60])], cx)
            .with_mode(DiffMode::Split)
            .with_context_lines(Some(3))
            .with_min_collapsed_lines(3)
    });
    state.update(cx, |state, cx| {
        let key = LayoutKey::new(px(16.), px(14.), "Mono".into(), DiffMode::Split, true, false, false);
        state.update_layout(key, px(20.));
        // Twenty rows: both runs of lines, 17–23 and 57–63, are in view.
        state.record_paint(size(px(1200.), px(400.)), px(0.));
        state.go_to_first_change(cx);
        state.list().scroll_to(ListOffset::default());
        assert_eq!(state.reveal_position(cx).unwrap().first_visible_line, 17);
        state.go_to_change(true, cx);
        state.list().scroll_to(ListOffset::default());
        let position = state.reveal_position(cx).unwrap();
        assert_eq!(position.selection.0.line, 60);
        assert_eq!(position.first_visible_line, 57);
    });
}
