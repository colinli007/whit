//! The changes list's own selection, apart from the active tab, as VS Code's
//! SCM tree keeps one: the selected rows, the row the keyboard is on, and
//! the anchor a shift-click extends from. Its rows are the group headers and
//! the files under the open groups, in the order the list shows them.
use std::collections::HashSet;

use gpui_kit::SharedString;

use crate::git::ChangeGroup;

/// One row of the list.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) enum Row {
    Group(ChangeGroup),
    File(ChangeGroup, SharedString),
}

impl Row {
    pub(super) fn group(&self) -> ChangeGroup {
        match self {
            Row::Group(group) | Row::File(group, _) => *group,
        }
    }
}

#[derive(Default)]
pub(super) struct ScmSelection {
    selected: HashSet<Row>,
    /// The row the keyboard is on, outlined while the list has focus.
    focus: Option<Row>,
    /// Where a shift-click or shift-arrow range starts.
    anchor: Option<Row>,
}

impl ScmSelection {
    pub(super) fn is_selected(&self, row: &Row) -> bool {
        self.selected.contains(row)
    }

    pub(super) fn focus(&self) -> Option<&Row> {
        self.focus.as_ref()
    }

    /// A click: the row alone.
    pub(super) fn select(&mut self, row: Row) {
        self.selected = HashSet::from([row.clone()]);
        self.anchor = Some(row.clone());
        self.focus = Some(row);
    }

    /// ⌘-click: the row in or out, the others kept.
    pub(super) fn toggle(&mut self, row: Row) {
        if !self.selected.remove(&row) {
            self.selected.insert(row.clone());
        }
        self.anchor = Some(row.clone());
        self.focus = Some(row);
    }

    /// ⇧-click: every row from the anchor to this one, in list order.
    pub(super) fn extend(&mut self, row: Row, rows: &[Row]) {
        let Some(anchor) = self.anchor.clone() else {
            self.select(row);
            return;
        };
        let at = |row: &Row| rows.iter().position(|other| other == row);
        let (Some(from), Some(to)) = (at(&anchor), at(&row)) else {
            self.select(row);
            return;
        };
        let range = from.min(to)..=from.max(to);
        self.selected = rows[range].iter().cloned().collect();
        self.focus = Some(row);
    }

    /// ↑ or ↓, by `step` rows, or ⇧↑ ⇧↓ with `extend`. With nothing
    /// focused, ↓ starts at the first row. Returns the row moved to.
    pub(super) fn step(&mut self, step: isize, extend: bool, rows: &[Row]) -> Option<Row> {
        let next = match self.focus.as_ref().and_then(|focus| rows.iter().position(|row| row == focus)) {
            Some(ix) => ix.checked_add_signed(step).filter(|&ix| ix < rows.len())?,
            None if step > 0 => 0,
            None => return None,
        };
        let row = rows.get(next)?.clone();
        if extend {
            self.extend(row.clone(), rows);
        } else {
            self.select(row.clone());
        }
        Some(row)
    }

    /// ⌘A: every file.
    pub(super) fn select_all(&mut self, rows: &[Row]) {
        self.selected = rows
            .iter()
            .filter(|row| matches!(row, Row::File(..)))
            .cloned()
            .collect();
    }

    /// The selected files of `group` when `clicked` is one of them, in list
    /// order, else `clicked` alone: what a row's button or menu acts on, as
    /// VS Code passes a command the selected resources of the clicked one's
    /// group.
    pub(super) fn targets(&self, clicked: &Row, rows: &[Row]) -> Vec<Row> {
        if !self.is_selected(clicked) {
            return vec![clicked.clone()];
        }
        rows.iter()
            .filter(|row| {
                matches!(row, Row::File(..))
                    && row.group() == clicked.group()
                    && self.is_selected(row)
            })
            .cloned()
            .collect()
    }

    /// Drops the rows the list no longer has.
    pub(super) fn retain(&mut self, rows: &[Row]) {
        let shown: HashSet<&Row> = rows.iter().collect();
        self.selected.retain(|row| shown.contains(row));
        for kept in [&mut self.focus, &mut self.anchor] {
            if kept.as_ref().is_some_and(|row| !shown.contains(row)) {
                *kept = None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;
    use ChangeGroup::{Changes, Staged};

    fn file(group: ChangeGroup, path: &str) -> Row {
        Row::File(group, path.to_owned().into())
    }

    fn rows() -> Vec<Row> {
        vec![
            Row::Group(Staged),
            file(Staged, "s.rs"),
            Row::Group(Changes),
            file(Changes, "a.rs"),
            file(Changes, "b.rs"),
            file(Changes, "c.rs"),
            file(Changes, "d.rs"),
        ]
    }

    fn selected(selection: &ScmSelection) -> Vec<Row> {
        rows()
            .into_iter()
            .filter(|row| selection.is_selected(row))
            .collect()
    }

    #[test]
    fn clicks_select_toggle_and_extend() {
        let rows = rows();
        let mut selection = ScmSelection::default();
        selection.select(file(Changes, "a.rs"));
        selection.toggle(file(Changes, "c.rs"));
        assert_eq!(selected(&selection), [file(Changes, "a.rs"), file(Changes, "c.rs")]);
        selection.toggle(file(Changes, "a.rs"));
        assert_eq!(selected(&selection), [file(Changes, "c.rs")]);
        // From the last click, a.rs, down to c.rs.
        selection.extend(file(Changes, "c.rs"), &rows);
        assert_eq!(
            selected(&selection),
            [file(Changes, "a.rs"), file(Changes, "b.rs"), file(Changes, "c.rs")]
        );
        // The anchor stays: from a.rs to b.rs instead.
        selection.extend(file(Changes, "b.rs"), &rows);
        assert_eq!(selected(&selection), [file(Changes, "a.rs"), file(Changes, "b.rs")]);
    }

    #[test]
    fn a_button_in_the_selection_acts_on_its_group() {
        let rows = rows();
        let mut selection = ScmSelection::default();
        selection.select(file(Changes, "a.rs"));
        selection.toggle(file(Changes, "c.rs"));
        selection.toggle(file(Staged, "s.rs"));
        assert_eq!(
            selection.targets(&file(Changes, "c.rs"), &rows),
            [file(Changes, "a.rs"), file(Changes, "c.rs")]
        );
        assert_eq!(
            selection.targets(&file(Changes, "d.rs"), &rows),
            [file(Changes, "d.rs")]
        );
    }

    #[test]
    fn the_keys_step_extend_and_select_all() {
        let rows = rows();
        let mut selection = ScmSelection::default();
        assert_eq!(selection.step(1, false, &rows), Some(Row::Group(Staged)));
        selection.select(file(Changes, "a.rs"));
        assert_eq!(selection.step(1, false, &rows), Some(file(Changes, "b.rs")));
        assert_eq!(selection.step(1, true, &rows), Some(file(Changes, "c.rs")));
        assert_eq!(selected(&selection), [file(Changes, "b.rs"), file(Changes, "c.rs")]);
        assert_eq!(selection.step(-10, false, &rows), None, "before the first row");
        assert_eq!(selection.step(1, false, &rows), Some(file(Changes, "d.rs")));
        assert_eq!(selection.step(1, false, &rows), None, "past the last row");
        selection.select_all(&rows);
        assert_eq!(selected(&selection).len(), 5);
    }

    #[test]
    fn rows_gone_leave_the_selection() {
        let mut selection = ScmSelection::default();
        selection.select(file(Changes, "a.rs"));
        selection.toggle(file(Changes, "b.rs"));
        let rows: Vec<Row> = rows()
            .into_iter()
            .filter(|row| row != &file(Changes, "b.rs"))
            .collect();
        selection.retain(&rows);
        assert_eq!(selected(&selection), [file(Changes, "a.rs")]);
        assert_eq!(selection.focus(), None);
    }
}
