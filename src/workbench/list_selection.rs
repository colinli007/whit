//! A list's own selection, apart from the active tab, as VS Code's trees keep
//! one: the selected rows, the row the keyboard is on, and the anchor a
//! shift-click extends from. The changes list and the search results have one
//! each; `rows` is always every row on screen, in the list's order.
use std::{collections::HashSet, hash::Hash};

pub(super) struct ListSelection<R> {
    selected: HashSet<R>,
    /// The row the keyboard is on, outlined while the list has focus.
    focus: Option<R>,
    /// Where a shift-click or shift-arrow range starts.
    anchor: Option<R>,
}

impl<R> Default for ListSelection<R> {
    fn default() -> Self {
        Self { selected: HashSet::new(), focus: None, anchor: None }
    }
}

impl<R: Clone + Eq + Hash> ListSelection<R> {
    pub(super) fn is_selected(&self, row: &R) -> bool {
        self.selected.contains(row)
    }

    pub(super) fn is_only_selected(&self, row: &R) -> bool {
        self.selected.len() == 1 && self.is_selected(row)
    }

    pub(super) fn focus(&self) -> Option<&R> {
        self.focus.as_ref()
    }

    /// A click: the row alone.
    pub(super) fn select(&mut self, row: R) {
        self.selected = HashSet::from([row.clone()]);
        self.anchor = Some(row.clone());
        self.focus = Some(row);
    }

    /// ⌘-click: the row in or out, the others kept.
    pub(super) fn toggle(&mut self, row: R) {
        if !self.selected.remove(&row) {
            self.selected.insert(row.clone());
        }
        self.anchor = Some(row.clone());
        self.focus = Some(row);
    }

    /// ⇧-click: every row from the anchor to this one, in list order.
    pub(super) fn extend(&mut self, row: R, rows: &[R]) {
        let Some(anchor) = self.anchor.clone() else {
            self.select(row);
            return;
        };
        let at = |row: &R| rows.iter().position(|other| other == row);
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
    pub(super) fn step(&mut self, step: isize, extend: bool, rows: &[R]) -> Option<R> {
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

    /// The keyboard to `row`, the selection left as it is.
    pub(super) fn set_focus(&mut self, row: Option<R>) {
        self.focus = row;
    }

    /// ⌘A: all of `rows`.
    pub(super) fn select_all(&mut self, rows: impl Iterator<Item = R>) {
        self.selected = rows.collect();
    }

    /// What a row's button or menu acts on: the selected ones of `candidates`
    /// when `clicked` is selected, in their order, else `clicked` alone.
    pub(super) fn targets<'a>(&self, clicked: &R, candidates: impl Iterator<Item = &'a R>) -> Vec<R>
    where
        R: 'a,
    {
        if !self.is_selected(clicked) {
            return vec![clicked.clone()];
        }
        candidates.filter(|row| self.is_selected(row)).cloned().collect()
    }

    /// Drops the rows the list no longer has.
    pub(super) fn retain(&mut self, rows: &[R]) {
        let shown: HashSet<&R> = rows.iter().collect();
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
    use crate::{git::ChangeGroup::{self, Changes, Staged}, workbench::scm_panel::Row};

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

    fn selected(selection: &ListSelection<Row>) -> Vec<Row> {
        rows()
            .into_iter()
            .filter(|row| selection.is_selected(row))
            .collect()
    }

    #[test]
    fn clicks_select_toggle_and_extend() {
        let rows = rows();
        let mut selection = ListSelection::default();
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
    fn a_button_in_the_selection_acts_on_its_candidates() {
        let rows = rows();
        let mut selection = ListSelection::default();
        selection.select(file(Changes, "a.rs"));
        selection.toggle(file(Changes, "c.rs"));
        selection.toggle(file(Staged, "s.rs"));
        let changes = || rows.iter().filter(|row| matches!(row, Row::File(Changes, _)));
        assert_eq!(
            selection.targets(&file(Changes, "c.rs"), changes()),
            [file(Changes, "a.rs"), file(Changes, "c.rs")]
        );
        assert_eq!(selection.targets(&file(Changes, "d.rs"), changes()), [file(Changes, "d.rs")]);
    }

    #[test]
    fn the_keys_step_extend_and_select_all() {
        let rows = rows();
        let mut selection = ListSelection::default();
        assert_eq!(selection.step(1, false, &rows), Some(Row::Group(Staged)));
        selection.select(file(Changes, "a.rs"));
        assert_eq!(selection.step(1, false, &rows), Some(file(Changes, "b.rs")));
        assert_eq!(selection.step(1, true, &rows), Some(file(Changes, "c.rs")));
        assert_eq!(selected(&selection), [file(Changes, "b.rs"), file(Changes, "c.rs")]);
        assert_eq!(selection.step(-10, false, &rows), None, "before the first row");
        assert_eq!(selection.step(1, false, &rows), Some(file(Changes, "d.rs")));
        assert_eq!(selection.step(1, false, &rows), None, "past the last row");
        selection.select_all(rows.iter().cloned());
        assert_eq!(selected(&selection), rows);
    }

    #[test]
    fn rows_gone_leave_the_selection() {
        let mut selection = ListSelection::default();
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
