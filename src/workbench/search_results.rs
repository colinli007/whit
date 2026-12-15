//! What a search found, as the search view lists it: the files in VS Code's
//! order, what was dismissed, the rows on screen and the list's selection
//! (`search`「结果列表」「结果的排序」「树形式查看」「去掉结果」). No UI here;
//! `search_panel` draws the rows.
//!
//! The rows are worked out again from the files whenever something changes, as
//! the explorer's are; a search finds at most 20,000 matches, so that costs a
//! few milliseconds at worst.
use std::{
    cmp::Ordering,
    collections::{BTreeMap, HashSet},
    ops::Range,
    path::Path,
    sync::Arc,
};

use super::list_selection::ListSelection;
use crate::search::{FileMatches, Match, Position};

/// A row, named by what it stands for so that it stays itself when the rows
/// around it change.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) enum Row {
    /// By its path under the searched folder.
    Folder(Arc<str>),
    File(Arc<Path>),
    Match(Arc<Path>, Range<Position>),
}

/// A row as the list draws it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ShownRow {
    pub row: Row,
    pub depth: usize,
    /// The row of the folder or file this one is in.
    pub parent: Option<usize>,
    /// The folder's or file's name, a chain of single folders joined by `/`.
    pub name: Arc<str>,
    /// The folder's or file's matches.
    pub count: usize,
}

/// A file's path, split and ordered as VS Code's `comparePaths`: a folder's own
/// files before its subfolders, all without case, and only the files' names
/// with numbers by value.
#[derive(Clone, Debug, PartialEq, Eq)]
struct PathKey {
    /// A file outside the searched folder, after all inside.
    outside: bool,
    parts: Vec<String>,
    /// `parts` in lower case: sorting compares them thousands of times.
    folded: Vec<String>,
}

impl PathKey {
    fn new(path: &Path, root: &Path) -> Self {
        let inside = path.strip_prefix(root).ok();
        let parts = inside.unwrap_or(path).components();
        let parts: Vec<String> =
            parts.map(|part| part.as_os_str().to_string_lossy().into_owned()).collect();
        Self {
            outside: inside.is_none(),
            folded: parts.iter().map(|part| part.to_lowercase()).collect(),
            parts,
        }
    }
}

impl Ord for PathKey {
    fn cmp(&self, other: &Self) -> Ordering {
        let by_part = || {
            let last = (self.parts.len() - 1, other.parts.len() - 1);
            for (ix, (a, b)) in self.parts.iter().zip(&other.parts).enumerate() {
                let folders = (ix != last.0, ix != last.1);
                let (a_folded, b_folded) = (&self.folded[ix], &other.folded[ix]);
                let by_name = match folders {
                    (true, true) => a_folded.cmp(b_folded),
                    _ => natord::compare(a_folded, b_folded),
                };
                let order = folders.0.cmp(&folders.1).then(by_name).then_with(|| a.cmp(b));
                if order != Ordering::Equal {
                    return order;
                }
            }
            last.0.cmp(&last.1)
        };
        self.outside.cmp(&other.outside).then_with(by_part)
    }
}

impl PartialOrd for PathKey {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

pub(super) struct SearchResults {
    root: Arc<Path>,
    files: BTreeMap<PathKey, FileMatches>,
    /// The matches dismissed or replaced, which do not come back when their
    /// file is searched again (VS Code's `_removedTextSearchMatches`).
    removed: HashSet<(Arc<Path>, Range<Position>, String)>,
    collapsed: HashSet<Row>,
    /// 「以树形式查看」 rather than 「以列表形式查看」.
    tree: bool,
    shown: Vec<ShownRow>,
    /// `shown`'s rows alone, as the selection takes them.
    rows: Vec<Row>,
    count: usize,
    pub selection: ListSelection<Row>,
}

impl SearchResults {
    pub fn new(root: Arc<Path>, tree: bool) -> Self {
        Self {
            root,
            files: BTreeMap::new(),
            removed: HashSet::new(),
            collapsed: HashSet::new(),
            tree,
            shown: Vec::new(),
            rows: Vec::new(),
            count: 0,
            selection: ListSelection::default(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    pub fn match_count(&self) -> usize {
        self.count
    }

    pub fn file_count(&self) -> usize {
        self.files.len()
    }

    pub fn is_tree(&self) -> bool {
        self.tree
    }

    pub fn shown(&self) -> &[ShownRow] {
        &self.shown
    }

    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    pub fn files(&self) -> impl Iterator<Item = &FileMatches> {
        self.files.values()
    }

    pub fn file(&self, path: &Path) -> Option<&FileMatches> {
        self.files.get(&PathKey::new(path, &self.root))
    }

    pub fn found(&self, path: &Path, range: &Range<Position>) -> Option<&Match> {
        self.file(path)?.matches.iter().find(|found| found.range == *range)
    }

    pub fn is_collapsed(&self, row: &Row) -> bool {
        self.collapsed.contains(row)
    }

    /// Forgets everything for a new search.
    pub fn clear(&mut self) {
        *self = Self::new(self.root.clone(), self.tree);
    }

    /// Adds what a running search found.
    pub fn add(&mut self, files: impl IntoIterator<Item = FileMatches>) {
        for file in files {
            // Two patterns may both lead to a file; what they find is the same.
            self.files.insert(PathKey::new(&file.path, &self.root), file);
        }
        self.rebuild();
    }

    /// A file searched again after an edit.
    pub fn update_file(&mut self, path: &Arc<Path>, mut matches: Vec<Match>) {
        matches.retain(|found| !self.removed.contains(&removed_key(path, found)));
        let key = PathKey::new(path, &self.root);
        match matches.is_empty() {
            true => self.files.remove(&key),
            false => self.files.insert(key, FileMatches { path: path.clone(), matches }),
        };
        self.rebuild();
    }

    pub fn remove_files(&mut self, paths: &[Arc<Path>]) {
        for path in paths {
            self.files.remove(&PathKey::new(path, &self.root));
        }
        self.rebuild();
    }

    pub fn set_tree(&mut self, tree: bool) {
        self.tree = tree;
        self.rebuild();
    }

    /// The matches `rows` stand for, by file: those of a folder or file row are
    /// all of its.
    pub fn matches_of(&self, rows: &[Row]) -> Vec<FileMatches> {
        let whole = |file: &FileMatches| {
            rows.iter().any(|row| match row {
                Row::Folder(folder) => self.is_under(&file.path, folder),
                Row::File(path) => *path == file.path,
                Row::Match(..) => false,
            })
        };
        let picked: HashSet<&Row> = rows.iter().collect();
        let files = self.files.values().filter_map(|file| {
            if whole(file) {
                return Some(file.clone());
            }
            let mut matches = file.matches.clone();
            matches.retain(|found| {
                picked.contains(&Row::Match(file.path.clone(), found.range.clone()))
            });
            (!matches.is_empty()).then(|| FileMatches { path: file.path.clone(), matches })
        });
        files.collect()
    }

    /// Takes matches out of the list for good.
    pub fn remove(&mut self, removed: Vec<FileMatches>) {
        for FileMatches { path, matches } in removed {
            let key = PathKey::new(&path, &self.root);
            let Some(file) = self.files.get_mut(&key) else { continue };
            let gone: HashSet<_> = matches.iter().map(|found| &found.range).collect();
            file.matches.retain(|found| !gone.contains(&found.range));
            if file.matches.is_empty() {
                self.files.remove(&key);
            }
            self.removed.extend(matches.iter().map(|found| removed_key(&path, found)));
        }
        self.rebuild();
    }

    /// Whether everything `row` stands for is among `going`.
    pub fn is_among(&self, row: &Row, going: &[FileMatches]) -> bool {
        self.matches_of(std::slice::from_ref(row)).iter().all(|file| {
            let gone = going.iter().find(|gone| gone.path == file.path);
            gone.is_some_and(|gone| file.matches.iter().all(|found| gone.matches.contains(found)))
        })
    }

    /// The row to go to when `going` leave the list with the focused row among
    /// them: the next of its kind that stays, else the last one (VS Code's
    /// `getElementToFocusAfterRemoved` and `getLastNodeFromSameType`).
    pub fn row_after(&self, focused: &Row, going: &[FileMatches]) -> Option<Row> {
        let going: HashSet<(&Path, &Range<Position>)> = going
            .iter()
            .flat_map(|file| file.matches.iter().map(|found| (&*file.path, &found.range)))
            .collect();
        let stays = |file: &FileMatches| {
            file.matches.iter().any(|found| !going.contains(&(&*file.path, &found.range)))
        };
        let same_kind: Vec<Row> = match focused {
            Row::Folder(_) => {
                self.rows.iter().filter(|row| matches!(row, Row::Folder(_))).cloned().collect()
            }
            Row::File(_) => self.files.values().map(|file| Row::File(file.path.clone())).collect(),
            Row::Match(..) => self.all_matches().collect(),
        };
        let stays = |row: &Row| match row {
            Row::Folder(folder) => {
                self.files.values().any(|file| self.is_under(&file.path, folder) && stays(file))
            }
            Row::File(path) => self.file(path).is_some_and(stays),
            Row::Match(path, range) => !going.contains(&(&**path, range)),
        };
        let at = same_kind.iter().position(|row| row == focused).map_or(0, |ix| ix + 1);
        let next = same_kind[at..].iter().find(|row| stays(row));
        next.or_else(|| same_kind.iter().rev().find(|row| stays(row))).cloned()
    }

    fn all_matches(&self) -> impl DoubleEndedIterator<Item = Row> {
        self.files.values().flat_map(|file| {
            file.matches.iter().map(|found| Row::Match(file.path.clone(), found.range.clone()))
        })
    }

    /// The match after the selected row, or before it, round the ends: F4 and
    /// ⇧F4. From a file's or folder's row, its first match or the one before.
    pub fn match_beside(&self, forward: bool) -> Option<Row> {
        let matches: Vec<Row> = self.all_matches().collect();
        let selected = self.rows.iter().find(|row| self.selection.is_selected(row));
        // Where the selected row is among the matches, and whether on one.
        let at = selected.and_then(|row| {
            let first = match row {
                Row::Match(..) => return Some((matches.iter().position(|m| m == row)?, true)),
                Row::File(path) => self.file(path)?,
                Row::Folder(folder) => {
                    self.files.values().find(|file| self.is_under(&file.path, folder))?
                }
            };
            let first = Row::Match(first.path.clone(), first.matches.first()?.range.clone());
            Some((matches.iter().position(|row| *row == first)?, false))
        });
        let beside = match (at, forward) {
            (Some((ix, true)), true) => matches.get(ix + 1),
            (Some((ix, false)), true) => matches.get(ix),
            (Some((ix, _)), false) => ix.checked_sub(1).and_then(|ix| matches.get(ix)),
            (None, _) => None,
        };
        let around = if forward { matches.first() } else { matches.last() };
        beside.or(around).cloned()
    }

    /// Opens what is folded around `row`, then selects it alone.
    pub fn reveal(&mut self, row: Row) -> Option<usize> {
        let folded = self.collapsed.len();
        let path = match &row {
            Row::Match(path, _) => {
                self.collapsed.remove(&Row::File(path.clone()));
                Some(path.clone())
            }
            Row::File(path) => Some(path.clone()),
            Row::Folder(_) => None,
        };
        if let Some(path) = path {
            let root = self.root.clone();
            self.collapsed.retain(|row| match row {
                Row::Folder(folder) => !is_under(&path, folder, &root),
                _ => true,
            });
        }
        if self.collapsed.len() != folded {
            self.rebuild();
        }
        self.selection.select(row.clone());
        self.rows.iter().position(|shown| *shown == row)
    }

    pub fn toggle(&mut self, row: &Row) {
        self.set_collapsed(row, !self.is_collapsed(row));
    }

    pub fn set_collapsed(&mut self, row: &Row, collapsed: bool) {
        match collapsed {
            true => {
                // The keyboard inside goes to the row that folded.
                let focused = self.selection.focus().cloned();
                self.collapsed.insert(row.clone());
                self.rebuild();
                if focused.is_some_and(|focused| !self.rows.contains(&focused)) {
                    self.selection.set_focus(Some(row.clone()));
                }
            }
            false => {
                self.collapsed.remove(row);
                self.rebuild();
            }
        }
    }

    /// 「以递归方式展开」: the folder and everything in it.
    pub fn expand_recursively(&mut self, folder: &str) {
        let root = self.root.clone();
        let is_inside = |inside: &str| {
            inside == folder || inside.strip_prefix(folder).is_some_and(|rest| rest.starts_with('/'))
        };
        self.collapsed.retain(|row| match row {
            Row::Folder(inside) => !is_inside(inside),
            Row::File(path) => !is_under(path, folder, &root),
            Row::Match(..) => true,
        });
        self.rebuild();
    }

    /// Whether any row is open, which is what 「全部折叠」 folds.
    pub fn can_collapse(&self) -> bool {
        self.rows.iter().any(|row| !matches!(row, Row::Match(..)) && !self.is_collapsed(row))
    }

    /// 「全部折叠」: the files first; with those folded, the folders.
    pub fn collapse_deepest(&mut self) {
        let files: Vec<Row> =
            self.files.values().map(|file| Row::File(file.path.clone())).collect();
        if files.iter().any(|row| self.rows.contains(row) && !self.is_collapsed(row)) {
            self.collapsed.extend(files);
        } else {
            let folders = self.rows.iter().filter(|row| matches!(row, Row::Folder(_))).cloned();
            self.collapsed.extend(folders.collect::<Vec<_>>());
        }
        self.rebuild();
    }

    pub fn expand_all(&mut self) {
        self.collapsed.clear();
        self.rebuild();
    }

    fn is_under(&self, path: &Path, folder: &str) -> bool {
        is_under(path, folder, &self.root)
    }

    fn rebuild(&mut self) {
        let mut shown = Vec::new();
        let files: Vec<(&[String], &FileMatches)> =
            self.files.iter().map(|(key, file)| (key.parts.as_slice(), file)).collect();
        match self.tree {
            true => self.push_tree(&files, "", 0, None, &mut shown),
            false => {
                for (_, file) in &files {
                    self.push_file(file, 0, None, &mut shown);
                }
            }
        }
        self.count = files.iter().map(|(_, file)| file.matches.len()).sum();
        self.rows = shown.iter().map(|shown: &ShownRow| shown.row.clone()).collect();
        self.shown = shown;
        self.selection.retain(&self.rows);
    }

    fn push_file(
        &self,
        file: &FileMatches,
        depth: usize,
        parent: Option<usize>,
        shown: &mut Vec<ShownRow>,
    ) {
        let row = Row::File(file.path.clone());
        let name = file.path.file_name().unwrap_or_default().to_string_lossy().into();
        let collapsed = self.is_collapsed(&row);
        let parent_ix = shown.len();
        shown.push(ShownRow { row, depth, parent, name, count: file.matches.len() });
        if !collapsed {
            let empty: Arc<str> = "".into();
            shown.extend(file.matches.iter().map(|found| ShownRow {
                row: Row::Match(file.path.clone(), found.range.clone()),
                depth: depth + 1,
                parent: Some(parent_ix),
                name: empty.clone(),
                count: 0,
            }));
        }
    }

    /// The subfolders of one folder, then its files (VS Code's
    /// `searchMatchComparer`): `files` are all under it, each with its path
    /// from here on. A folder holding one folder and nothing else shares its
    /// row, as in the explorer.
    fn push_tree(
        &self,
        files: &[(&[String], &FileMatches)],
        folder: &str,
        depth: usize,
        parent: Option<usize>,
        shown: &mut Vec<ShownRow>,
    ) {
        let own = files.partition_point(|(parts, _)| parts.len() == 1);
        let (own, below) = files.split_at(own);
        let mut folders: Vec<_> = below.chunk_by(|(a, _), (b, _)| a[0] == b[0]).collect();
        folders.sort_by(|a, b| natord::compare_ignore_case(&a[0].0[0], &b[0].0[0]));
        for group in folders {
            let (parts, _) = group[0];
            // All of them share a path this long before any file.
            let shared = (1..parts.len())
                .take_while(|&length| {
                    group.iter().all(|(other, _)| {
                        other.len() > length && other[..length] == parts[..length]
                    })
                })
                .last()
                .unwrap_or(1);
            let name = parts[..shared].join("/");
            let path = if folder.is_empty() { name.clone() } else { format!("{folder}/{name}") };
            let row = Row::Folder(path.as_str().into());
            let collapsed = self.is_collapsed(&row);
            let ix = shown.len();
            let count = group.iter().map(|(_, file)| file.matches.len()).sum();
            shown.push(ShownRow { row, depth, parent, name: name.into(), count });
            if !collapsed {
                let inside: Vec<_> =
                    group.iter().map(|(parts, file)| (&parts[shared..], *file)).collect();
                self.push_tree(&inside, &path, depth + 1, Some(ix), shown);
            }
        }
        for (_, file) in own {
            self.push_file(file, depth, parent, shown);
        }
    }
}

/// What makes a match the same one after its file changed: its place and what
/// it matched, whatever the rest of the line (VS Code's `MatchImpl.id`).
fn removed_key(path: &Arc<Path>, found: &Match) -> (Arc<Path>, Range<Position>, String) {
    (path.clone(), found.range.clone(), found.matched_text().to_owned())
}

/// Whether `path` is in the folder `folder` of `root`.
fn is_under(path: &Path, folder: &str, root: &Path) -> bool {
    path.strip_prefix(root).unwrap_or(path).starts_with(folder)
}

/// A match's line as its row shows it: what comes before the match without
/// its indent and cut at a word so that the match stays in view, the match's
/// first line, and the rest, 250 characters in all (VS Code's
/// `MatchImpl.preview`).
#[derive(Debug, PartialEq, Eq)]
pub(super) struct MatchPreview {
    pub before: String,
    pub inside: String,
    pub after: String,
    /// How many more lines the match goes on for, shown as `+1`.
    pub more_lines: usize,
}

impl MatchPreview {
    pub fn of(found: &Match) -> Self {
        const MOST: usize = 250;
        let line_start = found.text[..found.text_range.start].rfind('\n').map_or(0, |ix| ix + 1);
        let before = cut_start(&found.text[line_start..found.text_range.start]);
        let mut left = MOST.saturating_sub(before.chars().count());
        let mut take = |text: &str| {
            let text: String = text.chars().take(left).collect();
            left -= text.chars().count();
            text
        };
        let more_lines = found.range.end.line - found.range.start.line;
        let inside = first_line(found.matched_text());
        let after = if more_lines > 0 { "" } else { first_line(&found.text[found.text_range.end..]) };
        Self { before, inside: take(inside), after: take(after), more_lines }
    }
}

fn first_line(text: &str) -> &str {
    text.lines().next().unwrap_or_default()
}

/// VS Code's `lcut(text, 26, "…")`: the end of the text from a word's edge on,
/// no shorter than 26 characters.
fn cut_start(text: &str) -> String {
    const SHORTEST: usize = 26;
    let text = text.trim_start();
    let Some((longest, _)) = text.char_indices().rev().nth(SHORTEST - 1) else {
        return text.to_owned();
    };
    let is_word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let mut before = None;
    let mut cut = 0;
    for (ix, c) in text.char_indices() {
        if ix > longest {
            break;
        }
        if is_word(c) != before.is_some_and(is_word) {
            cut = ix;
        }
        before = Some(c);
    }
    match cut {
        0 => text.to_owned(),
        cut => format!("…{}", text[cut..].trim_start()),
    }
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    fn at(line: usize, column: usize) -> Range<Position> {
        Position { line, column }..Position { line, column: column + 3 }
    }

    fn file(path: &str, lines: &[usize]) -> FileMatches {
        let matches = lines.iter().map(|&line| Match {
            range: at(line, 0),
            text: "foo".into(),
            text_range: 0..3,
        });
        FileMatches { path: Path::new("/r").join(path).into(), matches: matches.collect() }
    }

    fn results(tree: bool, files: Vec<FileMatches>) -> SearchResults {
        let mut results = SearchResults::new(Path::new("/r").into(), tree);
        results.add(files);
        results
    }

    /// The rows as text: folders and files with their count, matches by line.
    fn shown(results: &SearchResults) -> Vec<String> {
        let shown = results.shown().iter().map(|shown| {
            let label = match &shown.row {
                Row::Folder(_) => format!("{}/ {}", shown.name, shown.count),
                Row::File(_) => format!("{} {}", shown.name, shown.count),
                Row::Match(_, range) => range.start.line.to_string(),
            };
            "  ".repeat(shown.depth) + &label
        });
        shown.collect()
    }

    fn row(path: &str, line: usize) -> Row {
        Row::Match(Path::new("/r").join(path).into(), at(line, 0))
    }

    fn file_row(path: &str) -> Row {
        Row::File(Path::new("/r").join(path).into())
    }

    #[test]
    fn files_come_in_the_order_of_their_paths() {
        let results = results(
            false,
            ["b.rs", "src/a.rs", "a10.rs", "src/git/x.rs", "a2.rs", "doc/z.md"]
                .map(|path| file(path, &[0]))
                .into(),
        );
        let files: Vec<_> = results.files().map(|file| file.path.display().to_string()).collect();
        assert_eq!(
            files,
            ["/r/a2.rs", "/r/a10.rs", "/r/b.rs", "/r/doc/z.md", "/r/src/a.rs", "/r/src/git/x.rs"]
        );
    }

    #[test]
    fn a_tree_of_folders() {
        let files = vec![file("src/git/read.rs", &[1, 2, 3]), file("src/lib.rs", &[4])];
        assert_eq!(
            shown(&results(true, files)),
            ["src/ 4", "  git/ 3", "    read.rs 3", "      1", "      2", "      3", "  lib.rs 1", "    4"]
        );
        assert_eq!(
            shown(&results(true, vec![file("a/b/c.rs", &[0])])),
            ["a/b/ 1", "  c.rs 1", "    0"]
        );
        assert_eq!(
            shown(&results(true, vec![file("a/b/c.rs", &[0]), file("a/d/e.rs", &[0])])),
            ["a/ 2", "  b/ 1", "    c.rs 1", "      0", "  d/ 1", "    e.rs 1", "      0"]
        );
    }

    #[test]
    fn new_files_leave_the_list_as_the_user_has_it() {
        let mut results = results(false, vec![file("b.rs", &[0, 1]), file("d.rs", &[0])]);
        results.toggle(&file_row("d.rs"));
        results.selection.select(row("b.rs", 1));
        results.add([file("a.rs", &[0]), file("c.rs", &[0])]);
        assert_eq!(
            shown(&results),
            ["a.rs 1", "  0", "b.rs 2", "  0", "  1", "c.rs 1", "  0", "d.rs 1"]
        );
        assert_eq!(results.selection.focus(), Some(&row("b.rs", 1)));
        assert!(results.selection.is_selected(&row("b.rs", 1)));
    }

    #[test]
    fn folding() {
        let files = vec![file("src/a.rs", &[0, 1]), file("b.rs", &[0])];
        let mut results = results(true, files);
        results.selection.select(row("src/a.rs", 1));
        results.set_collapsed(&file_row("src/a.rs"), true);
        assert_eq!(results.selection.focus(), Some(&file_row("src/a.rs")));
        results.collapse_deepest();
        assert_eq!(shown(&results), ["src/ 2", "  a.rs 2", "b.rs 1"]);
        results.collapse_deepest();
        assert_eq!(shown(&results), ["src/ 2", "b.rs 1"]);
        assert!(!results.can_collapse());
        results.expand_recursively("src");
        assert_eq!(shown(&results), ["src/ 2", "  a.rs 2", "    0", "    1", "b.rs 1"]);
        results.collapse_deepest();
        results.collapse_deepest();
        assert_eq!(results.reveal(row("src/a.rs", 1)), Some(3));
        assert_eq!(shown(&results), ["src/ 2", "  a.rs 2", "    0", "    1", "b.rs 1"]);
    }

    #[test]
    fn removing_goes_on_to_the_next_of_its_kind() {
        let mut results = results(
            false,
            vec![file("a.rs", &[0, 1]), file("b.rs", &[0]), file("c.rs", &[0])],
        );
        let mut remove = |gone: Row| {
            let going = results.matches_of(std::slice::from_ref(&gone));
            let next = results.row_after(&gone, &going);
            results.remove(going);
            (next, results.match_count(), results.file_count())
        };
        assert_eq!(remove(row("a.rs", 0)), (Some(row("a.rs", 1)), 3, 3));
        assert_eq!(remove(row("a.rs", 1)), (Some(row("b.rs", 0)), 2, 2));
        assert_eq!(remove(file_row("c.rs")), (Some(file_row("b.rs")), 1, 1));
        assert_eq!(remove(file_row("b.rs")), (None, 0, 0));
    }

    #[test]
    fn what_was_removed_stays_away_when_its_file_is_searched_again() {
        let mut results = results(false, vec![file("a.rs", &[0, 1])]);
        let going = results.matches_of(&[row("a.rs", 0)]);
        results.remove(going);
        let again = file("a.rs", &[0, 1, 2]);
        results.update_file(&again.path, again.matches);
        assert_eq!(shown(&results), ["a.rs 2", "  1", "  2"]);
        results.update_file(&again.path, Vec::new());
        assert!(results.is_empty());
    }

    #[test]
    fn stepping_through_the_matches() {
        let mut results = results(false, vec![file("a.rs", &[0, 1]), file("b.rs", &[0])]);
        let mut step = |forward| {
            let next = results.match_beside(forward).unwrap();
            results.reveal(next.clone());
            next
        };
        assert_eq!([step(true), step(true), step(true)], [row("a.rs", 0), row("a.rs", 1), row("b.rs", 0)]);
        assert_eq!(step(true), row("a.rs", 0), "round the end");
        assert_eq!(step(false), row("b.rs", 0), "and back");
        results.selection.select(file_row("b.rs"));
        assert_eq!(results.match_beside(true), Some(row("b.rs", 0)));
        assert_eq!(results.match_beside(false), Some(row("a.rs", 1)));
    }

    fn preview(text: &str, matched: &str) -> MatchPreview {
        let start = text.find(matched).unwrap();
        let lines = matched.matches('\n').count();
        MatchPreview::of(&Match {
            range: Position { line: 0, column: start }..Position { line: lines, column: 0 },
            text: text.into(),
            text_range: start..start + matched.len(),
        })
    }

    #[test]
    fn a_match_keeps_its_place_in_view() {
        let short = preview("    let foo = 1;", "foo");
        assert_eq!((&*short.before, &*short.inside, &*short.after), ("let ", "foo", " = 1;"));

        let late = preview(&format!("{}foo bar", "word ".repeat(40)), "foo");
        assert_eq!(late.before, "…word word word word word ");
        let wide = preview(&format!("foo{}", "x".repeat(400)), "foo");
        assert_eq!(wide.after.len(), 247);

        let lines = preview("  foo\nbar baz", "foo\nbar");
        assert_eq!((&*lines.inside, &*lines.after, lines.more_lines), ("foo", "", 1));
    }
}
