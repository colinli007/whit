//! Where each line of the editor's text came from: a line of HEAD's version,
//! or a change not committed yet, staged or not. VS Code reads the same from
//! the editor's quick diff against HEAD and against the index
//! (`diffInformation` in its blame controller); here two line diffs give it.
use std::time::Duration;

use similar::{DiffOp, TextDiff};

use crate::workbench::file_buffer::{Decoded, decode};

/// Past this a diff settles for larger changed blocks than strictly needed,
/// as reloading a file does.
const DIFF_TIMEOUT: Duration = Duration::from_millis(500);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LineState {
    /// Unchanged since HEAD, where it is this line (from 0).
    Committed(u32),
    /// Differs from HEAD, and the index has it as it is.
    Staged,
    /// Differs from the index: an unstaged or unsaved change.
    Unstaged,
}

/// Equal runs of lines: where a run starts in the text, where in the other
/// version, and how long it is.
#[derive(Clone, Copy, Debug)]
struct Run {
    start: u32,
    other: u32,
    len: u32,
}

#[derive(Debug, Default)]
pub(crate) struct LineMap {
    /// Lines in the text; rows past them (the empty row after a final line
    /// break) have no state.
    lines: u32,
    head: Vec<Run>,
    index: Vec<Run>,
}

impl LineMap {
    /// Compares `text` with the HEAD and index versions, `None` where the
    /// file is not in one.
    pub(crate) fn compute(head: Option<&str>, index: Option<&str>, text: &str) -> Self {
        Self {
            lines: text.split_inclusive('\n').count() as u32,
            head: head.map(|head| equal_runs(head, text)).unwrap_or_default(),
            index: index.map(|index| equal_runs(index, text)).unwrap_or_default(),
        }
    }

    pub(crate) fn line(&self, row: u32) -> Option<LineState> {
        if row >= self.lines {
            return None;
        }
        if let Some(run) = run_at(&self.head, row) {
            return Some(LineState::Committed(run.other + row - run.start));
        }
        Some(if run_at(&self.index, row).is_some() {
            LineState::Staged
        } else {
            LineState::Unstaged
        })
    }
}

fn run_at(runs: &[Run], row: u32) -> Option<&Run> {
    let ix = runs.partition_point(|run| run.start <= row);
    let run = runs.get(ix.checked_sub(1)?)?;
    (row < run.start + run.len).then_some(run)
}

/// The runs of `text` equal to `other`, sorted by where they start in `text`.
fn equal_runs(other: &str, text: &str) -> Vec<Run> {
    TextDiff::configure()
        .timeout(DIFF_TIMEOUT)
        .diff_lines(other, text)
        .ops()
        .iter()
        .filter_map(|op| match *op {
            DiffOp::Equal {
                old_index,
                new_index,
                len,
            } => Some(Run {
                start: new_index as u32,
                other: old_index as u32,
                len: len as u32,
            }),
            _ => None,
        })
        .collect()
}

/// A version's bytes as the editor holds text, `None` when the editor would
/// not show it as text.
pub(crate) fn editor_text(bytes: Vec<u8>) -> Option<String> {
    match decode(bytes) {
        Decoded::Text { text, .. } => Some(text),
        Decoded::Unsupported => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use LineState::*;

    fn states(map: &LineMap, rows: u32) -> Vec<Option<LineState>> {
        (0..rows).map(|row| map.line(row)).collect()
    }

    #[test]
    fn inserted_lines_shift_the_rest() {
        let head = "a\nb\nc\n";
        let text = "x\ny\na\nb\nc\n";
        let map = LineMap::compute(Some(head), Some(head), text);
        assert_eq!(
            states(&map, 6),
            [
                Some(Unstaged),
                Some(Unstaged),
                Some(Committed(0)),
                Some(Committed(1)),
                Some(Committed(2)),
                None
            ]
        );
    }

    #[test]
    fn a_staged_change_is_staged_until_edited_again() {
        let head = "a\nb\nc\n";
        let index = "a\nB\nc\n";
        let staged = LineMap::compute(Some(head), Some(index), index);
        assert_eq!(staged.line(1), Some(Staged));
        assert_eq!(staged.line(2), Some(Committed(2)));

        // The same line changed again in the working tree is not staged.
        let edited = LineMap::compute(Some(head), Some(index), "a\nBB\nc\n");
        assert_eq!(edited.line(1), Some(Unstaged));
    }

    #[test]
    fn a_file_not_in_head() {
        let map = LineMap::compute(None, Some("new\n"), "new\nmore\n");
        assert_eq!(states(&map, 2), [Some(Staged), Some(Unstaged)]);
    }

    #[test]
    fn an_empty_file_has_no_lines() {
        let map = LineMap::compute(Some(""), Some(""), "");
        assert_eq!(map.line(0), None);
    }

    #[test]
    fn versions_are_compared_as_the_editor_holds_text() {
        let head = editor_text(b"\xef\xbb\xbfa\r\nb\r\n".to_vec()).expect("text");
        let map = LineMap::compute(Some(&head), Some(&head), "a\nb\n");
        assert_eq!(states(&map, 2), [Some(Committed(0)), Some(Committed(1))]);
        assert_eq!(editor_text(b"\0binary".to_vec()), None);
    }
}
