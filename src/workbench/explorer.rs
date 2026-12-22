//! The explorer's tree as VS Code keeps it: a folder is read only when it is
//! expanded, and the rows on screen are the expanded folders walked depth
//! first. Zed's project panel builds its visible entries the same way, from a
//! set of expanded folders, rebuilding the whole list on every change
//! (`crates/project_panel/src/project_panel.rs`, `update_visible_entries`);
//! this is a rewrite that reads folders on demand instead of scanning ahead.
use std::{
    cmp::Ordering,
    collections::{HashMap, HashSet},
    fs,
    path::Path,
};

use crate::git::{ChangeGroup, Snapshot, StatusLetter};

/// VS Code's `files.exclude` defaults: never shown.
const EXCLUDED: &[&str] = &[".git", ".svn", ".hg", "CVS", ".DS_Store", "Thumbs.db"];

/// Whether `path` (relative to the root) is in or under an excluded entry,
/// which the tree never shows: `.git/COMMIT_EDITMSG` has no row to reveal.
pub(crate) fn is_excluded(path: &str) -> bool {
    path.split('/').any(|part| EXCLUDED.contains(&part))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DirEntry {
    pub name: String,
    pub is_dir: bool,
}

/// One line of the tree on screen. A chain of folders each holding only the
/// next is one row, VS Code's compact folders: `src/main/java`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Row {
    /// Relative to the root, `/`-separated: the last segment's.
    pub path: String,
    /// The names of the folders the row stands for, outermost first; one
    /// name for any row that is not a chain.
    pub segments: Vec<String>,
    /// 0 for the root's own entries.
    pub depth: usize,
    pub is_dir: bool,
    pub expanded: bool,
    /// The row of the folder this one is in; `None` for the root's entries.
    pub parent: Option<usize>,
    /// The row being named, VS Code's `NewExplorerItem`: `path` is the folder
    /// it goes in, `segments` one empty name, and nothing focuses it.
    pub is_new: bool,
}

impl Row {
    /// The name shown and matched by typing: the segments joined by `/`.
    pub(crate) fn name(&self) -> String {
        self.segments.join("/")
    }

    pub(crate) fn last_segment(&self) -> usize {
        self.segments.len() - 1
    }

    /// The path of the folder segment `ix` stands for.
    pub(crate) fn segment_path(&self, ix: usize) -> &str {
        let mut end = self.path.len();
        for _ in ix.min(self.last_segment())..self.last_segment() {
            end = self.path[..end].rfind('/').unwrap_or(0);
        }
        &self.path[..end]
    }

    fn segment_paths(&self) -> impl Iterator<Item = &str> {
        (0..self.segments.len()).map(|ix| self.segment_path(ix))
    }
}

/// A file or folder being named in the tree: the folder it goes in, and
/// which of the two it makes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct NewEntry {
    pub folder: String,
    pub is_dir: bool,
}

/// The tree's state: the folders read and expanded, the rows they make, and
/// VS Code's three marks on them. The focused row is where the keyboard is
/// (`getFocus()`), the selected one what the user picked (`getSelection()`);
/// arrows move the first and leave the second, as VS Code's file tree does
/// not turn `selectionNavigation` on. Both are kept by path, which may be
/// any segment of a chain row.
#[derive(Default)]
pub(crate) struct Explorer {
    /// The entries of every folder read so far, by path (`""` is the root).
    children: HashMap<String, Vec<DirEntry>>,
    expanded: HashSet<String>,
    rows: Vec<Row>,
    /// The row of every path on screen, each segment of a chain included.
    index: HashMap<String, usize>,
    focused: Option<String>,
    selected: Option<String>,
    /// The segment of the focused chain row commands act on; its last one
    /// when `None`, as VS Code's compressed navigation starts there.
    active_segment: Option<usize>,
    /// The entry being named, which has a row of its own in its folder.
    new_entry: Option<NewEntry>,
}

impl Explorer {
    pub(crate) fn rows(&self) -> &[Row] {
        &self.rows
    }

    pub(crate) fn is_expanded(&self, path: &str) -> bool {
        self.expanded.contains(path)
    }

    /// Whether `path` was read; an expanded folder shows once it is.
    pub(crate) fn is_read(&self, path: &str) -> bool {
        self.children.contains_key(path)
    }

    /// The expanded folders and the root, whose entries are on screen.
    pub(crate) fn shown_folders(&self) -> impl Iterator<Item = &str> {
        std::iter::once("").chain(self.expanded.iter().map(String::as_str))
    }

    /// Takes in what `read_dir` found in `folder`.
    #[cfg(test)]
    pub(crate) fn set_children(&mut self, folder: &str, entries: Vec<DirEntry>) {
        self.set_read(vec![(folder.to_owned(), entries)]);
    }

    /// Takes in what was read of several folders, rebuilding once.
    pub(crate) fn set_read(&mut self, read: Vec<(String, Vec<DirEntry>)>) {
        self.children.extend(read);
        self.rebuild();
    }

    /// Expands `folder`. A chain row expands with every folder in it, and
    /// the folders below that hold one folder each, when read, open too:
    /// VS Code's tree expands with `autoExpandSingleChildren`.
    pub(crate) fn expand(&mut self, folder: &str) {
        let mut opened: Vec<String> = match self.row(folder) {
            Some((_, row)) => row.segment_paths().map(str::to_owned).collect(),
            None => vec![folder.to_owned()],
        };
        let mut last = opened.last().cloned().unwrap_or_default();
        while let Some([only]) = self.children.get(&last).map(Vec::as_slice)
            && only.is_dir
            && self.is_read(&join(&last, &only.name))
        {
            last = join(&last, &only.name);
            opened.push(last.clone());
        }
        let mut changed = false;
        for folder in opened {
            changed |= self.expanded.insert(folder);
        }
        if changed {
            self.rebuild();
        }
    }

    /// Collapses `folder`; a chain row folds at its last segment, the rest
    /// of the chain staying expanded under it.
    pub(crate) fn collapse(&mut self, folder: &str) {
        let last = match self.row(folder) {
            Some((_, row)) => row.path.clone(),
            None => folder.to_owned(),
        };
        if self.expanded.remove(&last) {
            self.rebuild();
        }
    }

    pub(crate) fn collapse_all(&mut self) {
        self.expanded.clear();
        self.rebuild();
    }

    /// Puts the row of an entry being named in its folder, or takes it away.
    /// The folder's row shows it once the folder is read and expanded.
    pub(crate) fn set_new_entry(&mut self, new_entry: Option<NewEntry>) {
        if new_entry != self.new_entry {
            self.new_entry = new_entry;
            self.rebuild();
        }
    }

    pub(crate) fn new_entry(&self) -> Option<&NewEntry> {
        self.new_entry.as_ref()
    }

    /// The row of the entry being named, when it is on screen.
    pub(crate) fn new_row(&self) -> Option<(usize, &Row)> {
        self.rows.iter().enumerate().find(|(_, row)| row.is_new)
    }

    /// Drops what was read of `folder`, which changed while out of sight;
    /// expanding it reads it again.
    pub(crate) fn forget(&mut self, folder: &str) {
        self.children.remove(folder);
    }

    /// The row showing `path` and its index, when it is on screen; a folder
    /// inside a chain shows in the chain's row.
    pub(crate) fn row(&self, path: &str) -> Option<(usize, &Row)> {
        let ix = *self.index.get(path)?;
        Some((ix, &self.rows[ix]))
    }

    #[cfg(test)]
    pub(crate) fn focused(&self) -> Option<&str> {
        self.focused.as_deref()
    }

    #[cfg(test)]
    pub(crate) fn selected(&self) -> Option<&str> {
        self.selected.as_deref()
    }

    /// The index of the focused row, when it is on screen.
    pub(crate) fn focused_ix(&self) -> Option<usize> {
        self.row(self.focused.as_deref()?).map(|(ix, _)| ix)
    }

    pub(crate) fn selected_ix(&self) -> Option<usize> {
        self.row(self.selected.as_deref()?).map(|(ix, _)| ix)
    }

    /// Moves the keyboard to `path`. Another row starts at its last
    /// segment.
    pub(crate) fn focus(&mut self, path: Option<String>) {
        if path != self.focused {
            self.active_segment = None;
            self.focused = path;
        }
    }

    pub(crate) fn select(&mut self, path: Option<String>) {
        self.selected = path;
    }

    /// A click, a right click, a reveal: the row is both focused and
    /// selected.
    pub(crate) fn focus_and_select(&mut self, path: &str) {
        self.focus(Some(path.to_owned()));
        self.select(Some(path.to_owned()));
    }

    /// The segment of the focused row commands act on.
    pub(crate) fn active_segment(&self) -> Option<usize> {
        let (_, row) = self.row(self.focused.as_deref()?)?;
        Some(self.active_segment.unwrap_or(row.last_segment()).min(row.last_segment()))
    }

    pub(crate) fn set_active_segment(&mut self, segment: Option<usize>) {
        self.active_segment = segment;
    }

    /// What the keyboard's commands act on: the focused row, at its active
    /// segment.
    pub(crate) fn target(&self) -> Option<&str> {
        let (_, row) = self.row(self.focused.as_deref()?)?;
        Some(row.segment_path(self.active_segment()?))
    }

    /// The rows whose level of indent guides shows at all times: of the
    /// focused and the selected row, an expanded folder itself, anything
    /// else its parent, as VS Code's `_onDidChangeActiveNodes`.
    pub(crate) fn active_levels(&self) -> [Option<usize>; 2] {
        [self.focused_ix(), self.selected_ix()].map(|ix| {
            let row = &self.rows[ix?];
            if row.is_dir && row.expanded { ix } else { row.parent }
        })
    }

    /// Walks the expanded folders depth first. Costs the number of entries
    /// in expanded folders, however large the repository.
    fn rebuild(&mut self) {
        let mut rows = Vec::new();
        self.push_rows("", 0, None, &mut rows);
        self.index = rows
            .iter()
            .enumerate()
            .filter(|(_, row)| !row.is_new)
            .flat_map(|(ix, row)| row.segment_paths().map(move |path| (path.to_owned(), ix)))
            .collect();
        self.rows = rows;
    }

    fn push_rows(&self, folder: &str, depth: usize, parent: Option<usize>, rows: &mut Vec<Row>) {
        let Some(entries) = self.children.get(folder) else {
            return;
        };
        // The entry being named goes where an empty name sorts: a folder
        // before every folder, a file after them (VS Code's `default` sort
        // order, folders first).
        let new_entry = self.new_entry.as_ref().filter(|new| new.folder == folder);
        let new_at = new_entry.map(|new| match new.is_dir {
            true => 0,
            false => entries.iter().take_while(|entry| entry.is_dir).count(),
        });
        for (ix, entry) in entries.iter().enumerate() {
            if new_at == Some(ix) {
                push_new_row(folder, new_entry, depth, parent, rows);
            }
            let mut path = join(folder, &entry.name);
            let mut segments = vec![entry.name.clone()];
            // A folder holding one folder takes it in, both read, as VS
            // Code's `compress` folds every node with a single child that
            // is not `isIncompressible`; the root's entries are, so the
            // chain starts at most at one of them.
            // Nor does it take in past the folder an entry is being named
            // in, which then holds two (`isIncompressible` of a
            // `NewExplorerItem`).
            while entry.is_dir
                && self.new_entry.as_ref().is_none_or(|new| new.folder != path)
                && let Some([only]) = self.children.get(&path).map(Vec::as_slice)
                && only.is_dir
                && self.is_read(&join(&path, &only.name))
            {
                path = join(&path, &only.name);
                segments.push(only.name.clone());
            }
            let expanded = entry.is_dir && self.expanded.contains(&path);
            let ix = rows.len();
            rows.push(Row {
                path: path.clone(),
                segments,
                depth,
                is_dir: entry.is_dir,
                expanded,
                parent,
                is_new: false,
            });
            if expanded {
                self.push_rows(&path, depth + 1, Some(ix), rows);
            }
        }
        if new_at == Some(entries.len()) {
            push_new_row(folder, new_entry, depth, parent, rows);
        }
    }
}

fn push_new_row(folder: &str, new_entry: Option<&NewEntry>, depth: usize, parent: Option<usize>, rows: &mut Vec<Row>) {
    rows.push(Row {
        path: folder.to_owned(),
        segments: vec![String::new()],
        depth,
        is_dir: new_entry.is_some_and(|new| new.is_dir),
        expanded: false,
        parent,
        is_new: true,
    });
}

/// Whether typing `word` finds `name`, as VS Code's type navigation does:
/// `name` starts with it, or, two characters or more, it is one run in
/// `name` (`matchesFuzzy2` giving a single range longer than one), case
/// ignored either way.
pub(crate) fn type_matches(word: &str, name: &str) -> bool {
    let (word, name) = (word.to_lowercase(), name.to_lowercase());
    name.starts_with(&word) || (word.chars().count() > 1 && name.contains(&word))
}

pub(crate) fn join(folder: &str, name: &str) -> String {
    if folder.is_empty() {
        name.to_owned()
    } else {
        format!("{folder}/{name}")
    }
}

/// The ancestors of `path`, outermost first: `a/b/c.rs` has `a` and `a/b`.
pub(crate) fn ancestors(path: &str) -> impl Iterator<Item = &str> {
    path.match_indices('/').map(|(ix, _)| &path[..ix])
}

/// The entries of `folder` under `root`, in VS Code's default order: folders
/// first, then files, each by name in natural order ignoring case (`file2`
/// before `file10`). An unreadable folder has none.
pub(crate) fn read_dir(root: &Path, folder: &str) -> Vec<DirEntry> {
    let Ok(read) = fs::read_dir(root.join(folder)) else {
        return Vec::new();
    };
    let mut entries: Vec<DirEntry> = read
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            if EXCLUDED.contains(&name.as_str()) {
                return None;
            }
            // Follows symbolic links, as VS Code shows a linked folder as one.
            let is_dir = fs::metadata(entry.path()).is_ok_and(|metadata| metadata.is_dir());
            Some(DirEntry { name, is_dir })
        })
        .collect();
    entries.sort_by(compare);
    entries
}

/// `folder` and, while what was read holds a single folder, that folder
/// too, VS Code's `resolveSingleChildDescendants` (`h === 1 && isDirectory`)
/// for compact folders. Costs one `read_dir` per folder of the chain.
pub(crate) fn read_chain(root: &Path, folder: &str) -> Vec<(String, Vec<DirEntry>)> {
    let mut read = Vec::new();
    let mut next = Some(folder.to_owned());
    while let Some(folder) = next.take() {
        let entries = read_dir(root, &folder);
        if let [only] = entries.as_slice()
            && only.is_dir
        {
            next = Some(join(&folder, &only.name));
        }
        read.push((folder, entries));
    }
    read
}

fn compare(a: &DirEntry, b: &DirEntry) -> Ordering {
    b.is_dir
        .cmp(&a.is_dir)
        .then_with(|| natord::compare_ignore_case(&a.name, &b.name))
        .then_with(|| a.name.cmp(&b.name))
}

/// The git status the explorer shows for each path, folders included.
#[derive(Default)]
pub(crate) struct Decorations(HashMap<String, StatusLetter>);

impl Decorations {
    /// A file shows its unstaged status over its staged one; a folder shows
    /// the most urgent status in it: conflict, untracked, deleted, modified,
    /// then added.
    pub(crate) fn of(snapshot: &Snapshot) -> Self {
        let mut files: HashMap<&str, StatusLetter> = HashMap::new();
        for changed in &snapshot.files {
            let path = changed.file.path().as_ref();
            let unstaged_wins = changed.group != ChangeGroup::Staged;
            if unstaged_wins || !files.contains_key(path) {
                files.insert(path, changed.letter);
            }
        }
        let mut decorations: HashMap<String, StatusLetter> = HashMap::new();
        for (path, letter) in files {
            decorations.insert(path.to_owned(), letter);
            for folder in ancestors(path) {
                let shown = decorations.entry(folder.to_owned()).or_insert(letter);
                if urgency(letter) > urgency(*shown) {
                    *shown = letter;
                }
            }
        }
        Self(decorations)
    }

    pub(crate) fn get(&self, path: &str) -> Option<StatusLetter> {
        self.0.get(path).copied()
    }
}

fn urgency(letter: StatusLetter) -> u8 {
    match letter {
        StatusLetter::Conflicted => 4,
        StatusLetter::Untracked => 3,
        StatusLetter::Deleted => 2,
        StatusLetter::Modified => 1,
        StatusLetter::Added | StatusLetter::Renamed | StatusLetter::Copied => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::fixtures::{commit_all, git, new_repository, write};
    use crate::git::load_snapshot;
    use core::prelude::v1::test;

    fn names(entries: &[DirEntry]) -> Vec<&str> {
        entries.iter().map(|entry| entry.name.as_str()).collect()
    }

    #[test]
    fn folders_first_in_natural_order_without_excluded_names() {
        let root = tempfile::tempdir().expect("temporary directory");
        let path = root.path();
        for name in ["b.rs", "A.rs", "file10.txt", "file2.txt", ".DS_Store", ".gitignore"] {
            write(path, name, "");
        }
        for folder in ["z", ".git", "src"] {
            fs::create_dir(path.join(folder)).unwrap();
        }
        std::os::unix::fs::symlink("src", path.join("linked")).unwrap();

        let entries = read_dir(path, "");
        assert_eq!(
            names(&entries),
            ["linked", "src", "z", ".gitignore", "A.rs", "b.rs", "file2.txt", "file10.txt"]
        );
        assert!(entries[0].is_dir, "a link to a folder is a folder");
        assert!(read_dir(path, "missing").is_empty());
    }

    fn explorer() -> Explorer {
        let entry = |name: &str, is_dir| DirEntry {
            name: name.into(),
            is_dir,
        };
        let mut explorer = Explorer::default();
        explorer.set_children("", vec![entry("src", true), entry("Cargo.toml", false)]);
        explorer.set_children("src", vec![entry("git", true), entry("main.rs", false)]);
        explorer.set_children("src/git", vec![entry("mod.rs", false)]);
        explorer
    }

    fn shown(explorer: &Explorer) -> Vec<String> {
        explorer
            .rows()
            .iter()
            .map(|row| format!("{}{}", "  ".repeat(row.depth), row.name()))
            .collect()
    }

    #[test]
    fn rows_follow_the_expanded_folders() {
        let mut explorer = explorer();
        assert_eq!(shown(&explorer), ["src", "Cargo.toml"]);

        explorer.expand("src");
        assert_eq!(shown(&explorer), ["src", "  git", "  main.rs", "Cargo.toml"]);
        explorer.expand("src/git");
        assert_eq!(
            shown(&explorer),
            ["src", "  git", "    mod.rs", "  main.rs", "Cargo.toml"]
        );

        // Collapsing hides the inside but remembers it.
        explorer.collapse("src");
        assert_eq!(shown(&explorer), ["src", "Cargo.toml"]);
        explorer.expand("src");
        assert_eq!(shown(&explorer).len(), 5);

        explorer.collapse_all();
        assert_eq!(shown(&explorer), ["src", "Cargo.toml"]);
        assert!(!explorer.is_expanded("src/git"));
    }

    #[test]
    fn ancestors_from_the_outside_in() {
        assert_eq!(ancestors("a/b/c.rs").collect::<Vec<_>>(), ["a", "a/b"]);
        assert!(ancestors("c.rs").next().is_none());
    }

    #[test]
    fn decorations_follow_the_unstaged_status_and_folders_the_most_urgent() {
        let repository = new_repository();
        let path = repository.path();
        write(path, "src/staged.rs", "a\n");
        write(path, "src/both.rs", "a\n");
        write(path, "src/deep/mod.rs", "a\n");
        commit_all(path);
        // Staged only, then staged and changed again.
        write(path, "src/staged.rs", "b\n");
        write(path, "src/both.rs", "b\n");
        git(path, &["add", "src/staged.rs", "src/both.rs"]);
        write(path, "src/both.rs", "c\n");
        // Untracked deeper down.
        write(path, "src/deep/new.rs", "n\n");

        let snapshot = load_snapshot(path, None).unwrap().unwrap();
        let decorations = Decorations::of(&snapshot);
        assert_eq!(decorations.get("src/staged.rs"), Some(StatusLetter::Modified));
        assert_eq!(decorations.get("src/both.rs"), Some(StatusLetter::Modified));
        assert_eq!(decorations.get("src/deep/new.rs"), Some(StatusLetter::Untracked));
        assert_eq!(decorations.get("src/deep"), Some(StatusLetter::Untracked));
        assert_eq!(decorations.get("src"), Some(StatusLetter::Untracked));
        assert_eq!(decorations.get("src/deep/mod.rs"), None);
    }

    fn dir(name: &str) -> DirEntry {
        DirEntry { name: name.into(), is_dir: true }
    }

    fn file(name: &str) -> DirEntry {
        DirEntry { name: name.into(), is_dir: false }
    }

    /// `explorer`「资源管理器的键盘操作」: focus and selection move apart,
    /// and a chain row's active segment follows the focus.
    #[test]
    fn focus_selection_and_segment_change_on_their_own() {
        let mut explorer = explorer();
        explorer.focus_and_select("Cargo.toml");
        explorer.focus(Some("src".into()));
        assert_eq!(explorer.focused(), Some("src"));
        assert_eq!(explorer.selected(), Some("Cargo.toml"), "focus leaves the selection");
        explorer.select(Some("src".into()));
        assert_eq!(explorer.focused_ix(), explorer.selected_ix());

        explorer.set_active_segment(Some(0));
        explorer.focus(Some("src".into()));
        assert_eq!(explorer.active_segment(), Some(0), "the same row keeps its segment");
        explorer.focus(Some("Cargo.toml".into()));
        assert_eq!(explorer.active_segment(), Some(0), "another row starts at its last");
        explorer.focus(None);
        explorer.select(None);
        assert_eq!((explorer.focused_ix(), explorer.selected_ix()), (None, None));
    }

    /// `explorer`「顺带读取单子文件夹链」.
    #[test]
    fn a_chain_of_single_folders_reads_at_once() {
        let root = tempfile::tempdir().expect("temporary directory");
        for file in 0..20 {
            write(root.path(), &format!("src/main/java/{file}.java"), "");
        }
        fs::create_dir_all(root.path().join("src/main/java/deeper/inside")).unwrap();
        let read = read_chain(root.path(), "src");
        let folders: Vec<&str> = read.iter().map(|(folder, _)| folder.as_str()).collect();
        assert_eq!(folders, ["src", "src/main", "src/main/java"]);
        assert_eq!(read[2].1.len(), 21, "java's own entries, its folder unread");
    }

    /// `explorer`「紧凑文件夹」: merged, folded at the last segment, split when
    /// the chain's head gains an entry.
    #[test]
    fn single_folder_chains_merge_into_one_row() {
        let mut explorer = Explorer::default();
        explorer.set_read(vec![
            ("".into(), vec![dir("src"), file("Cargo.toml")]),
        ]);
        explorer.expand("src");
        explorer.set_read(vec![
            ("src".into(), vec![dir("main")]),
            ("src/main".into(), vec![dir("java")]),
            ("src/main/java".into(), vec![file("App.java")]),
        ]);
        explorer.expand("src");
        assert_eq!(shown(&explorer), ["src/main/java", "  App.java", "Cargo.toml"]);
        let (_, row) = explorer.row("src/main").expect("the chain's row");
        assert_eq!(row.path, "src/main/java");
        assert_eq!(row.segment_path(0), "src");
        assert_eq!(row.segment_path(1), "src/main");
        assert!(row.expanded);

        explorer.collapse("src/main/java");
        assert_eq!(shown(&explorer), ["src/main/java", "Cargo.toml"]);
        assert!(explorer.is_expanded("src") && explorer.is_expanded("src/main"));

        explorer.expand("src/main/java");
        explorer.set_read(vec![("src".into(), vec![dir("main"), dir("test")])]);
        assert_eq!(
            shown(&explorer),
            ["src", "  main/java", "    App.java", "  test", "Cargo.toml"]
        );
        assert!(explorer.row("src").unwrap().1.expanded, "the head stays open");
    }

    /// `explorer`「缩进参考线」: each row knows its folder's row, a chain's
    /// children the chain.
    #[test]
    fn rows_know_their_parent() {
        let mut explorer = explorer();
        explorer.expand("src");
        explorer.expand("src/git");
        let parent = |path: &str| {
            let (_, row) = explorer.row(path).unwrap();
            row.parent.map(|ix| explorer.rows()[ix].path.clone())
        };
        assert_eq!(parent("src"), None);
        assert_eq!(parent("src/git").as_deref(), Some("src"));
        assert_eq!(parent("src/git/mod.rs").as_deref(), Some("src/git"));

        let mut chain = Explorer::default();
        chain.set_read(vec![
            ("".into(), vec![dir("src")]),
            ("src".into(), vec![dir("main")]),
            ("src/main".into(), vec![file("a.rs")]),
        ]);
        chain.expand("src");
        let (_, row) = chain.row("src/main/a.rs").unwrap();
        assert_eq!(chain.rows()[row.parent.unwrap()].path, "src/main");

        // Of a file, its folder's level; of an open folder, its own.
        explorer.focus_and_select("src/git/mod.rs");
        let git = explorer.row("src/git").unwrap().0;
        assert_eq!(explorer.active_levels(), [Some(git), Some(git)]);
        explorer.focus(Some("src".into()));
        assert_eq!(explorer.active_levels(), [Some(0), Some(git)]);
    }

    fn naming(explorer: &mut Explorer, folder: &str, is_dir: bool) {
        explorer.set_new_entry(Some(NewEntry { folder: folder.into(), is_dir }));
    }

    fn shown_with_new(explorer: &Explorer) -> Vec<String> {
        explorer
            .rows()
            .iter()
            .map(|row| match row.is_new {
                true => format!("{}<{}>", "  ".repeat(row.depth), if row.is_dir { "dir" } else { "file" }),
                false => format!("{}{}", "  ".repeat(row.depth), row.name()),
            })
            .collect()
    }

    /// `explorer`「新文件的位置」「新文件夹的位置」: a folder first, a file
    /// after the folders, in the root or a folder, empty ones too.
    #[test]
    fn the_new_row_goes_where_an_empty_name_sorts() {
        let mut explorer = explorer();
        naming(&mut explorer, "", false);
        assert_eq!(shown_with_new(&explorer), ["src", "<file>", "Cargo.toml"]);
        naming(&mut explorer, "", true);
        assert_eq!(shown_with_new(&explorer), ["<dir>", "src", "Cargo.toml"]);

        explorer.expand("src");
        naming(&mut explorer, "src", false);
        assert_eq!(
            shown_with_new(&explorer),
            ["src", "  git", "  <file>", "  main.rs", "Cargo.toml"]
        );
        let (ix, row) = explorer.new_row().expect("the new row");
        assert_eq!((ix, row.path.as_str(), row.parent), (2, "src", Some(0)));

        explorer.set_children("empty", vec![]);
        explorer.set_children("", vec![dir("empty"), dir("src"), file("Cargo.toml")]);
        explorer.expand("empty");
        naming(&mut explorer, "empty", true);
        assert_eq!(shown_with_new(&explorer)[..2], ["empty", "  <dir>"]);

        // Folded away, the row waits for its folder to open.
        explorer.collapse("empty");
        assert!(explorer.new_row().is_none());
    }

    /// The new row is no row of a path: focus, selection and type navigation
    /// skip it, and reading the folder again keeps it.
    #[test]
    fn the_new_row_stays_out_of_the_index_and_through_reads() {
        let mut explorer = explorer();
        explorer.focus_and_select("Cargo.toml");
        naming(&mut explorer, "", false);
        assert_eq!(explorer.focused_ix(), Some(2), "the focused row moved down a row");
        assert_eq!(explorer.row("").map(|(ix, _)| ix), None);

        explorer.set_read(vec![("".into(), vec![dir("src"), file("Cargo.toml"), file("new.rs")])]);
        assert_eq!(shown_with_new(&explorer), ["src", "<file>", "Cargo.toml", "new.rs"]);

        explorer.set_new_entry(None);
        assert_eq!(shown_with_new(&explorer), ["src", "Cargo.toml", "new.rs"]);
    }

    /// `explorer`「在合并行的中间一段新建」: naming in a chain's folder
    /// splits the chain there; done, it merges again.
    #[test]
    fn naming_in_a_chain_splits_it() {
        let mut explorer = Explorer::default();
        explorer.set_read(vec![
            ("".into(), vec![dir("src")]),
            ("src".into(), vec![dir("main")]),
            ("src/main".into(), vec![dir("java")]),
            ("src/main/java".into(), vec![file("App.java")]),
        ]);
        explorer.expand("src");
        assert_eq!(shown(&explorer), ["src/main/java", "  App.java"]);

        naming(&mut explorer, "src/main", false);
        assert_eq!(
            shown_with_new(&explorer),
            ["src/main", "  java", "    App.java", "  <file>"]
        );
        naming(&mut explorer, "src", true);
        assert_eq!(shown_with_new(&explorer), ["src", "  <dir>", "  main/java", "    App.java"]);

        explorer.set_new_entry(None);
        assert_eq!(shown(&explorer), ["src/main/java", "  App.java"]);
    }

    /// `explorer`「打字跳转」's matching.
    #[test]
    fn typing_matches_a_prefix_or_a_run_of_two() {
        assert!(type_matches("re", "README.md"));
        assert!(type_matches("ME.", "README.md"), "a run inside");
        assert!(!type_matches("m", "README.md"), "one character only from the start");
        assert!(!type_matches("rm", "README.md"), "not scattered");
        assert!(type_matches("main/j", "src/main/java"));
    }
}
