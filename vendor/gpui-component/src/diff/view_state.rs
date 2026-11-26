// Added by Whit; its patches/ folder holds the changes.
//! A diff's view state, kept apart from the diff while another one shows, as
//! VS Code's diff editor saves and restores the view state of each input
//! (`saveViewState` / `restoreViewState`), and carried across a change of
//! the files by moving each position with its text: lines through a line
//! diff of the side's source, as Zed's scroll anchor stays on its text
//! (`crates/editor/src/scroll.rs`), and selection ends through a character
//! diff of the lines replaced around them, as Monaco moves a selection with
//! an edit (`TrackedRangeStickiness.AlwaysGrowsWhenTypingAtEdges`).
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    ops::Range,
    rc::Rc,
    sync::Arc,
    time::Duration,
};

use gpui::{ListOffset, Pixels, Point, SharedString};
use similar::{DiffOp, DiffTag, TextDiff};

use super::{
    DiffConflictResolution, DiffFile, DiffLinePosition, DiffLineRange, DiffSide,
    presentation::{DiffSyntaxHighlighter, FilePresentation, PresentationOptions},
    state::Caret,
};

/// What a [`super::DiffState`] shows apart from its files: where it is
/// scrolled, its cursors, the selected lines and text, and which unchanged
/// regions and files are open. Take it with [`super::DiffState::view_state`],
/// give it back with [`DiffView::Restore`]. Cloning is cheap.
#[derive(Clone)]
pub struct DiffViewState {
    pub(crate) files: Vec<DiffFile>,
    pub(crate) presentations: Vec<Option<Arc<FilePresentation>>>,
    pub(crate) presentation_options: PresentationOptions,
    pub(crate) syntax_highlighter: Option<DiffSyntaxHighlighter>,
    /// The list's top, and the source line it shows, which outlives a
    /// change of rows.
    pub(crate) top: ListOffset,
    pub(crate) top_line: Option<DiffLinePosition>,
    pub(crate) horizontal: Point<Pixels>,
    pub(crate) cursors: [Option<Caret>; 2],
    pub(crate) cursor_side: DiffSide,
    pub(crate) pending_reveal: Option<usize>,
    pub(crate) selected_lines: Option<DiffLineRange>,
    pub(crate) selection_anchor: Option<DiffLinePosition>,
    pub(crate) selection_cursor: Option<DiffLinePosition>,
    /// The text selection's two keys, while it was the diff's.
    pub(crate) text_selection: Option<(u64, u64)>,
    /// Pair ranges revealed in each file.
    pub(crate) expanded: Vec<Vec<Range<usize>>>,
    pub(crate) collapsed: HashSet<SharedString>,
    pub(crate) resolutions: HashMap<(SharedString, usize), DiffConflictResolution>,
}

impl DiffViewState {
    /// The files it was taken with. Show them again to restore it exactly,
    /// prepared syntax included; other files move it with their text.
    pub fn files(&self) -> &[DiffFile] {
        &self.files
    }
}

/// How [`super::DiffState::show`] places new files.
pub enum DiffView {
    /// At the top, nothing selected or expanded.
    Fresh,
    /// As a view state left them, moved with the text where the files differ.
    Restore(DiffViewState),
}

/// Where a position exactly at an insertion goes: before it, as a
/// selection's start does so that the selection grows, or after it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Bias {
    Before,
    After,
}

/// The longest a diff for moving positions may take; past it `similar`
/// gives a coarser diff, which still maps every position.
const TIMEOUT: Duration = Duration::from_millis(200);

/// Moves positions on one side of a file from its old source to its new one.
pub(crate) struct LineMap {
    /// `None` when the source is the same.
    ops: Option<Vec<DiffOp>>,
    old: SharedString,
    new: SharedString,
    /// Where each line starts, then the end of the source.
    old_starts: Vec<usize>,
    new_starts: Vec<usize>,
}

fn line_starts(file: &DiffFile, side: DiffSide) -> Vec<usize> {
    let lines = file.lines(side);
    let mut starts: Vec<usize> = lines.iter().map(|line| line.source().start).collect();
    starts.push(lines.last().map_or(0, |line| line.source().end));
    starts
}

impl LineMap {
    pub(crate) fn new(old: &DiffFile, new: &DiffFile, side: DiffSide) -> Self {
        let (old_text, new_text) = (old.source(side), new.source(side));
        let old_starts = line_starts(old, side);
        let new_starts = line_starts(new, side);
        let ops = (old_text != new_text || old_starts != new_starts).then(|| {
            fn lines<'t>(text: &'t str, starts: &[usize]) -> Vec<&'t str> {
                starts.windows(2).map(|pair| &text[pair[0]..pair[1]]).collect()
            }
            let (old_lines, new_lines) = (lines(old_text, &old_starts), lines(new_text, &new_starts));
            TextDiff::configure()
                .timeout(TIMEOUT)
                .diff_slices(&old_lines, &new_lines)
                .ops()
                .to_vec()
        });
        Self {
            ops,
            old: old_text.to_owned().into(),
            new: new_text.to_owned().into(),
            old_starts,
            new_starts,
        }
    }

    fn new_lines(&self) -> usize {
        self.new_starts.len() - 1
    }

    /// The new index of the old line `ix`: the same text, the line that
    /// replaced it, or for a deleted line the one after it.
    pub(crate) fn line(&self, ix: usize) -> Option<usize> {
        let mapped = match &self.ops {
            None => ix,
            Some(ops) => ops
                .iter()
                .find_map(|op| {
                    let (tag, old, new) = op.as_tag_tuple();
                    if !old.contains(&ix) {
                        return None;
                    }
                    Some(match tag {
                        DiffTag::Equal => new.start + (ix - old.start),
                        DiffTag::Replace => new.start + (ix - old.start).min(new.len() - 1),
                        DiffTag::Delete | DiffTag::Insert => new.start,
                    })
                })
                .unwrap_or(self.new_lines()),
        };
        Some(mapped.min(self.new_lines().checked_sub(1)?))
    }

    /// The new byte offset of the old byte offset `offset`. A deleted
    /// character moves to where it was deleted.
    pub(crate) fn offset(&self, offset: usize, bias: Bias) -> usize {
        let Some(ops) = &self.ops else {
            return offset.min(self.new.len());
        };
        let line = self
            .old_starts
            .partition_point(|start| *start <= offset)
            .saturating_sub(1);
        for op in ops {
            let (tag, old, new) = op.as_tag_tuple();
            if tag == DiffTag::Insert {
                if old.start == line && offset == self.old_starts[line] && bias == Bias::Before {
                    return self.new_starts[new.start];
                }
                continue;
            }
            if !old.contains(&line) {
                continue;
            }
            return match tag {
                DiffTag::Equal => {
                    self.new_starts[new.start + (line - old.start)] + (offset - self.old_starts[line])
                }
                DiffTag::Delete => self.new_starts[new.start],
                _ => {
                    let old_block = self.old_starts[old.start]..self.old_starts[old.end];
                    let new_block = self.new_starts[new.start]..self.new_starts[new.end];
                    new_block.start
                        + char_offset(
                            &self.old[old_block.clone()],
                            &self.new[new_block],
                            offset - old_block.start,
                            bias,
                        )
                }
            };
        }
        self.new.len()
    }

    /// The new number of an old one-based line number.
    pub(crate) fn line_number(&self, old: &DiffFile, new: &DiffFile, side: DiffSide, line: usize) -> Option<usize> {
        let ix = old
            .lines(side)
            .partition_point(|source| source.line_number() < line)
            .min(old.lines_count(side).checked_sub(1)?);
        Some(new.line_number(side, self.line(ix)?))
    }
}

/// Moves positions from the files a view state was taken with to the files
/// shown now, matching files by path and mapping each side's lines once.
pub(crate) struct Moved<'a> {
    old: &'a [DiffFile],
    new: &'a [DiffFile],
    new_of_old: Vec<Option<usize>>,
    maps: RefCell<HashMap<(usize, DiffSide), Rc<LineMap>>>,
}

impl<'a> Moved<'a> {
    pub(crate) fn new(old: &'a [DiffFile], new: &'a [DiffFile]) -> Self {
        let new_of_old = old
            .iter()
            .map(|file| new.iter().position(|other| other.path() == file.path()))
            .collect();
        Self {
            old,
            new,
            new_of_old,
            maps: RefCell::default(),
        }
    }

    /// The line map of `side` of the old file `file`, and the new file's index.
    fn map(&self, file: usize, side: DiffSide) -> Option<(usize, Rc<LineMap>)> {
        let new = (*self.new_of_old.get(file)?)?;
        let map = self
            .maps
            .borrow_mut()
            .entry((file, side))
            .or_insert_with(|| Rc::new(LineMap::new(&self.old[file], &self.new[new], side)))
            .clone();
        Some((new, map))
    }

    pub(crate) fn caret(&self, caret: Caret) -> Option<Caret> {
        let (file, map) = self.map(caret.file, caret.side)?;
        let line = map.line(caret.line)?;
        let width = self.new[file].lines(caret.side)[line].display().chars().count() as u32;
        Some(Caret {
            file,
            line,
            column: caret.column.min(width),
            ..caret
        })
    }

    fn old_file(&self, path: &str) -> Option<usize> {
        self.old.iter().position(|file| file.path().as_str() == path)
    }

    fn line_number(&self, path: &str, side: DiffSide, line: usize) -> Option<usize> {
        let file = self.old_file(path)?;
        let (new, map) = self.map(file, side)?;
        map.line_number(&self.old[file], &self.new[new], side, line)
    }

    pub(crate) fn position(&self, position: &DiffLinePosition) -> Option<DiffLinePosition> {
        let line = self.line_number(position.path(), position.side(), position.line())?;
        Some(DiffLinePosition::new(position.path().clone(), position.side(), line))
    }

    pub(crate) fn range(&self, range: &DiffLineRange) -> Option<DiffLineRange> {
        let start = self.line_number(range.path(), range.side(), range.start())?;
        let end = self.line_number(range.path(), range.end_side(), range.end())?;
        Some(
            DiffLineRange::new(range.path().clone(), range.side(), start, end)
                .with_end_side(range.end_side()),
        )
    }

    /// A byte offset in a side's source, in the new file.
    pub(crate) fn offset(
        &self,
        file: usize,
        side: DiffSide,
        offset: usize,
        bias: Bias,
    ) -> Option<(usize, usize)> {
        let (new, map) = self.map(file, side)?;
        Some((new, map.offset(offset, bias)))
    }

    /// The revealed pair ranges of the new file `file`, carried as ranges of
    /// its modified lines: a region revealed stays revealed.
    pub(crate) fn expanded(&self, file: usize, expanded: &[Vec<Range<usize>>]) -> Vec<Range<usize>> {
        let Some(old) = self.new_of_old.iter().position(|new| *new == Some(file)) else {
            return Vec::new();
        };
        let Some((_, map)) = self.map(old, DiffSide::Modified) else {
            return Vec::new();
        };
        let old_pairs = self.old[old].pairs();
        let mut pair_of_line = vec![0; self.new[file].lines_count(DiffSide::Modified)];
        for (ix, pair) in self.new[file].pairs().iter().enumerate() {
            if let Some(line) = pair.modified() {
                pair_of_line[line] = ix;
            }
        }
        expanded[old]
            .iter()
            .filter_map(|range| {
                let mut lines = old_pairs[range.clone()].iter().filter_map(|pair| pair.modified());
                let first = map.line(lines.next()?)?;
                let last = lines.last().map_or(Some(first), |line| map.line(line))?;
                Some(pair_of_line[first]..pair_of_line[last] + 1)
            })
            .collect()
    }
}

/// The new byte offset, in `new`, of the byte offset `offset` in `old`.
fn char_offset(old: &str, new: &str, offset: usize, bias: Bias) -> usize {
    let diff = TextDiff::configure().timeout(TIMEOUT).diff_chars(old, new);
    let target = old[..offset.min(old.len())].chars().count();
    let mapped = diff
        .ops()
        .iter()
        .find_map(|op| {
            let (tag, old, new) = op.as_tag_tuple();
            match tag {
                DiffTag::Insert => {
                    (old.start == target && bias == Bias::Before).then_some(new.start)
                }
                _ if !old.contains(&target) => None,
                DiffTag::Equal => Some(new.start + (target - old.start)),
                _ => Some(new.start),
            }
        })
        .unwrap_or(new.chars().count());
    new.char_indices()
        .nth(mapped)
        .map_or(new.len(), |(byte, _)| byte)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diff::document::fixture;

    fn line_map(old: &str, new: &str) -> (DiffFile, DiffFile, LineMap) {
        let old = fixture::modified("a.txt", "", old);
        let new = fixture::modified("a.txt", "", new);
        let map = LineMap::new(&old, &new, DiffSide::Modified);
        (old, new, map)
    }

    #[test]
    fn inserted_lines_move_the_lines_after_them() {
        let (_, _, map) = line_map("a\nb\nc\n", "x\ny\na\nb\nc\n");
        assert_eq!(map.line(0), Some(2));
        assert_eq!(map.line(2), Some(4));
        // `b` is at byte 2, and at byte 6 after `x\ny\n`.
        assert_eq!(map.offset(2, Bias::After), 6);
        // A selection starting at `a`'s line grows to take the inserted lines.
        assert_eq!(map.offset(0, Bias::Before), 0);
        assert_eq!(map.offset(0, Bias::After), 4);
    }

    #[test]
    fn a_deleted_line_goes_to_the_line_after_it() {
        let (_, _, map) = line_map("a\nb\nc\n", "a\nc\n");
        assert_eq!(map.line(1), Some(1), "b's place is c's now");
        assert_eq!(map.offset(3, Bias::After), 2, "inside b: where b was");
        // The last line deleted: the line before is the last one left.
        let (_, _, map) = line_map("a\nb\n", "a\n");
        assert_eq!(map.line(1), Some(0));
    }

    #[test]
    fn a_rewritten_line_keeps_the_text_that_stayed() {
        // The first half of the line changes; `let total` stays.
        let (_, _, map) = line_map("x\nfoo(); let total\ny\n", "x\nbar_baz(); let total\ny\n");
        let old_start = "x\nfoo(); ".len();
        let new_start = "x\nbar_baz(); ".len();
        assert_eq!(map.offset(old_start, Bias::Before), new_start);
        assert_eq!(map.offset(old_start + "let total".len(), Bias::After), new_start + "let total".len());
        assert_eq!(map.line(1), Some(1));
    }

    #[test]
    fn the_same_text_maps_to_itself() {
        let (old, new, map) = line_map("a\nb\n", "a\nb\n");
        assert!(map.ops.is_none());
        assert_eq!(map.line(1), Some(1));
        assert_eq!(map.offset(3, Bias::After), 3);
        assert_eq!(map.line_number(&old, &new, DiffSide::Modified, 2), Some(2));
    }

    #[test]
    fn nothing_left_maps_nowhere() {
        let (_, _, map) = line_map("a\n", "");
        assert_eq!(map.line(0), None);
        assert_eq!(map.offset(1, Bias::After), 0);
    }
}
