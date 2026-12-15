//! What the next launch picks up: the windows open when Whit quit, and each
//! repository's tabs and side bar (`workbench-layout`「恢复上次的窗口」,
//! `open-repository`「恢复文件夹的工作状态」). Two files, as VS Code keeps two
//! scopes: `windows.json` is its main process's `windowsState`
//! (`windowsStateHandler.ts`), `workspaces.json` its per-workspace storage.
//! One store for the whole app, like [`crate::RecentFolders`], so the windows
//! never write over each other. Written only when the state is about to be
//! read elsewhere (design 3): a window losing focus or closing, a folder
//! left, the app quitting.
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

use gpui_kit::{Global, WindowId};
use serde::{Deserialize, Deserializer, Serialize};

use crate::{git::ChangeGroup, json_file};

const WINDOWS_FILE: &str = "windows.json";
const WORKSPACES_FILE: &str = "workspaces.json";
const VERSION: u32 = 1;

/// Where a window was: its frame, and whether it filled the screen.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedBounds {
    pub state: WindowState,
    /// The frame, or the one it returns to when maximized or full screen.
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WindowState {
    Windowed,
    Maximized,
    Fullscreen,
}

/// A window as it was left.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedWindow {
    pub folder: Option<PathBuf>,
    pub bounds: SavedBounds,
    /// The display's UUID, which outlives its id across launches.
    pub display: Option<String>,
    /// The tabs of a window with no folder; a folder's are in its workspace.
    #[serde(default, deserialize_with = "known_tabs")]
    pub tabs: Vec<SavedTab>,
    #[serde(default)]
    pub active: Option<usize>,
}

/// What a tab shows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum SavedTabKind {
    File { path: PathBuf },
    Diff { group: ChangeGroup, path: String },
    /// A file as stored in HEAD (`index: false`) or the index.
    Revision { path: String, index: bool },
    Commit { hash: String },
    /// Two files of the repository compared, by their relative paths.
    Compare { left: String, right: String },
    Settings,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedTab {
    #[serde(flatten)]
    pub kind: SavedTabKind,
    #[serde(default)]
    pub preview: bool,
    #[serde(default)]
    pub sticky: bool,
    /// A Markdown file shown rendered, not its source.
    #[serde(default)]
    pub markdown_preview: bool,
    /// The words after a change's file opened by itself, 「(工作树)」 and so on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suffix: Option<String>,
}

/// The side bar's view, VS Code's `workbench.sidebar.activeviewletid`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SavedView {
    Explorer,
    Search,
    SourceControl,
}

/// A repository's state, kept by its root.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedWorkspace {
    #[serde(default, deserialize_with = "known_tabs")]
    pub tabs: Vec<SavedTab>,
    #[serde(default)]
    pub active: Option<usize>,
    pub side_view: SavedView,
    /// VS Code's `sideBar.hidden`, turned over.
    pub side_bar_visible: bool,
    /// The search view's fields; not what they found.
    #[serde(default)]
    pub search: SavedSearch,
}

/// The search view as it was left, VS Code's `searchView` memento and its
/// search history.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedSearch {
    pub pattern: String,
    pub case_sensitive: bool,
    pub whole_word: bool,
    pub regex: bool,
    pub replacement: String,
    pub preserve_case: bool,
    pub include: String,
    pub exclude: String,
    pub open_editors_only: bool,
    pub use_excludes: bool,
    pub replace_shown: bool,
    pub details_shown: bool,
    pub tree: bool,
    pub history: SavedSearchHistory,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedSearchHistory {
    pub search: Vec<String>,
    pub replace: Vec<String>,
    pub include: Vec<String>,
    pub exclude: Vec<String>,
}

impl Default for SavedSearch {
    /// VS Code's view in a folder it has not searched: the replace box shown.
    fn default() -> Self {
        Self {
            pattern: String::new(),
            case_sensitive: false,
            whole_word: false,
            regex: false,
            replacement: String::new(),
            preserve_case: false,
            include: String::new(),
            exclude: String::new(),
            open_editors_only: false,
            use_excludes: true,
            replace_shown: true,
            details_shown: false,
            tree: false,
            history: SavedSearchHistory::default(),
        }
    }
}

/// Leaves out the file tabs whose file is gone, keeping which is active
/// if it is still there. Reads the disk: off the main thread.
fn without_missing(tabs: Vec<SavedTab>, active: Option<usize>) -> (Vec<SavedTab>, Option<usize>) {
    let mut kept = Vec::new();
    let mut kept_active = None;
    for (ix, tab) in tabs.into_iter().enumerate() {
        let there = match &tab.kind {
            SavedTabKind::File { path } => path.is_file(),
            _ => true,
        };
        if there {
            if active == Some(ix) {
                kept_active = Some(kept.len());
            }
            kept.push(tab);
        }
    }
    (kept, kept_active)
}

impl SavedWorkspace {
    pub fn without_missing_files(self) -> Self {
        let (tabs, active) = without_missing(self.tabs, self.active);
        Self { tabs, active, ..self }
    }
}

impl SavedWindow {
    pub fn without_missing_files(self) -> Self {
        let (tabs, active) = without_missing(self.tabs, self.active);
        Self { tabs, active, ..self }
    }
}

/// A tab kind this version does not know, from a newer one, is skipped
/// rather than losing the whole file.
fn known_tabs<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<SavedTab>, D::Error> {
    let values = Vec::<serde_json::Value>::deserialize(deserializer)?;
    Ok(values
        .into_iter()
        .filter_map(|value| serde_json::from_value(value).ok())
        .collect())
}

#[derive(Default, Serialize, Deserialize)]
struct StoredWindows {
    version: u32,
    /// The windows open at the last quit, back to front.
    #[serde(default)]
    windows: Vec<SavedWindow>,
    /// The last window closed, VS Code's `lastClosedState`: what opens when
    /// Whit quit with no window left.
    #[serde(default)]
    last_closed: Option<SavedWindow>,
    /// VS Code keeps `sideBar.size` for the profile: one width for all.
    #[serde(default)]
    side_bar_width: Option<f32>,
}

#[derive(Serialize, Deserialize)]
struct StoredWorkspace {
    folder: PathBuf,
    #[serde(flatten)]
    workspace: SavedWorkspace,
}

#[derive(Default, Serialize, Deserialize)]
struct StoredWorkspaces {
    version: u32,
    #[serde(default)]
    workspaces: Vec<StoredWorkspace>,
}

pub struct SessionStore {
    /// The folder both files are kept in; `None` when there is nowhere.
    directory: Option<PathBuf>,
    /// What the last launch left, read once at start.
    last: StoredWindows,
    /// The windows open now, as each last told its state.
    open: HashMap<WindowId, SavedWindow>,
    last_closed: Option<SavedWindow>,
    side_bar_width: Option<f32>,
    workspaces: HashMap<PathBuf, SavedWorkspace>,
}

impl Global for SessionStore {}

impl SessionStore {
    /// The files in `~/Library/Application Support/Whit`.
    pub fn load() -> Self {
        Self::load_from(json_file::data_file(WINDOWS_FILE).and_then(|file| file.parent().map(Path::to_path_buf)))
    }

    /// The files in `directory`. Missing or unreadable ones are empty:
    /// losing a session must never stop the app from starting.
    pub fn load_from(directory: Option<PathBuf>) -> Self {
        let read = |name| directory.as_deref().map(|directory| directory.join(name));
        let last: StoredWindows = read(WINDOWS_FILE)
            .as_deref()
            .and_then(json_file::read)
            .unwrap_or_default();
        let workspaces: StoredWorkspaces = read(WORKSPACES_FILE)
            .as_deref()
            .and_then(json_file::read)
            .unwrap_or_default();
        Self {
            directory,
            last_closed: last.last_closed.clone(),
            side_bar_width: last.side_bar_width,
            last,
            open: HashMap::new(),
            workspaces: workspaces
                .workspaces
                .into_iter()
                .map(|stored| (stored.folder, stored.workspace))
                .collect(),
        }
    }

    /// The windows to bring back: those open at the last quit, back to
    /// front, or with none the last one closed.
    pub fn windows_to_restore(&self) -> Vec<SavedWindow> {
        if self.last.windows.is_empty() {
            self.last.last_closed.iter().cloned().collect()
        } else {
            self.last.windows.clone()
        }
    }

    pub fn side_bar_width(&self) -> Option<f32> {
        self.side_bar_width
    }

    pub fn workspace(&self, folder: &Path) -> Option<&SavedWorkspace> {
        self.workspaces.get(folder)
    }

    /// Takes in a window's state, and its repository's.
    pub fn remember(
        &mut self,
        id: WindowId,
        window: SavedWindow,
        workspace: Option<(PathBuf, SavedWorkspace)>,
        side_bar_width: Option<f32>,
    ) {
        self.open.insert(id, window);
        if let Some((folder, workspace)) = workspace {
            self.remember_workspace(folder, workspace);
        }
        if side_bar_width.is_some() {
            self.side_bar_width = side_bar_width;
        }
    }

    pub fn set_side_bar_width(&mut self, width: f32) {
        self.side_bar_width = Some(width);
    }

    /// Takes in a repository's state as it is left.
    pub fn remember_workspace(&mut self, folder: PathBuf, workspace: SavedWorkspace) {
        self.workspaces.insert(folder, workspace);
    }

    /// A window closed: no longer open, and kept as the last closed when it
    /// was the `last` window.
    pub fn forget(&mut self, id: WindowId, last: bool) {
        let window = self.open.remove(&id);
        if last && window.is_some() {
            self.last_closed = window;
        }
    }

    /// Writes both files: the open windows in `order`, back to front, and
    /// the workspaces of the folders still in `recent`.
    pub fn save(&self, order: &[WindowId], recent: &[PathBuf]) {
        let Some(directory) = &self.directory else {
            return;
        };
        let windows = StoredWindows {
            version: VERSION,
            windows: order.iter().filter_map(|id| self.open.get(id).cloned()).collect(),
            last_closed: self.last_closed.clone(),
            side_bar_width: self.side_bar_width,
        };
        json_file::write(&directory.join(WINDOWS_FILE), &windows);
        let workspaces = StoredWorkspaces {
            version: VERSION,
            workspaces: recent
                .iter()
                .filter_map(|folder| {
                    let workspace = self.workspaces.get(folder)?.clone();
                    Some(StoredWorkspace { folder: folder.clone(), workspace })
                })
                .collect(),
        };
        json_file::write(&directory.join(WORKSPACES_FILE), &workspaces);
    }
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;
    use std::fs;

    use super::*;

    fn window(folder: Option<&str>) -> SavedWindow {
        SavedWindow {
            folder: folder.map(PathBuf::from),
            bounds: SavedBounds { state: WindowState::Windowed, x: 10., y: 20., width: 800., height: 600. },
            display: Some("uuid".into()),
            tabs: vec![],
            active: None,
        }
    }

    fn workspace() -> SavedWorkspace {
        SavedWorkspace {
            tabs: vec![
                SavedTab {
                    kind: SavedTabKind::File { path: "/a/b.txt".into() },
                    preview: false,
                    sticky: true,
                    markdown_preview: true,
                    suffix: None,
                },
                SavedTab {
                    kind: SavedTabKind::Diff { group: ChangeGroup::Staged, path: "c.txt".into() },
                    preview: true,
                    sticky: false,
                    markdown_preview: false,
                    suffix: None,
                },
                SavedTab { kind: SavedTabKind::Settings, preview: false, sticky: false, markdown_preview: false, suffix: None },
            ],
            active: Some(1),
            side_view: SavedView::Explorer,
            side_bar_visible: false,
            search: SavedSearch::default(),
        }
    }

    #[test]
    fn the_session_comes_back_after_a_restart() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let mut store = SessionStore::load_from(Some(directory.path().into()));
        let (first, second) = (WindowId::from(1), WindowId::from(2));
        store.remember(first, window(Some("/a")), Some(("/a".into(), workspace())), Some(240.));
        store.remember(second, window(None), None, None);
        store.save(&[second, first], &["/a".into()]);

        let store = SessionStore::load_from(Some(directory.path().into()));
        assert_eq!(store.windows_to_restore(), [window(None), window(Some("/a"))]);
        assert_eq!(store.workspace(Path::new("/a")), Some(&workspace()));
        assert_eq!(store.side_bar_width(), Some(240.));
    }

    #[test]
    fn with_every_window_closed_the_last_one_comes_back() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let mut store = SessionStore::load_from(Some(directory.path().into()));
        let (first, second) = (WindowId::from(1), WindowId::from(2));
        store.remember(first, window(Some("/a")), None, None);
        store.remember(second, window(Some("/b")), None, None);
        store.forget(first, false);
        store.forget(second, true);
        store.save(&[], &[]);
        let store = SessionStore::load_from(Some(directory.path().into()));
        assert_eq!(store.windows_to_restore(), [window(Some("/b"))]);
    }

    #[test]
    fn a_broken_file_is_an_empty_session() {
        let directory = tempfile::tempdir().expect("temporary directory");
        fs::write(directory.path().join(WINDOWS_FILE), "{ not json").unwrap();
        fs::write(directory.path().join(WORKSPACES_FILE), "[]").unwrap();
        let store = SessionStore::load_from(Some(directory.path().into()));
        assert!(store.windows_to_restore().is_empty());
        assert!(store.workspace(Path::new("/a")).is_none());
    }

    #[test]
    fn unknown_tab_kinds_are_skipped() {
        let directory = tempfile::tempdir().expect("temporary directory");
        fs::write(
            directory.path().join(WORKSPACES_FILE),
            r#"{ "version": 1, "workspaces": [{ "folder": "/a",
                 "side_view": "explorer", "side_bar_visible": true,
                 "tabs": [{ "kind": "terminal" }, { "kind": "settings" }] }] }"#,
        )
        .unwrap();
        let store = SessionStore::load_from(Some(directory.path().into()));
        let tabs = &store.workspace(Path::new("/a")).unwrap().tabs;
        assert_eq!(tabs, &[SavedTab { kind: SavedTabKind::Settings, preview: false, sticky: false, markdown_preview: false, suffix: None }]);
    }

    #[test]
    fn only_recent_folders_keep_their_workspace() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let mut store = SessionStore::load_from(Some(directory.path().into()));
        store.remember_workspace("/a".into(), workspace());
        store.remember_workspace("/gone".into(), workspace());
        store.save(&[], &["/a".into()]);
        let store = SessionStore::load_from(Some(directory.path().into()));
        assert!(store.workspace(Path::new("/a")).is_some());
        assert!(store.workspace(Path::new("/gone")).is_none());
    }
}
