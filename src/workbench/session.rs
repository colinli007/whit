//! The window's part of the session (design 3): reading its state into a
//! [`SavedWindow`] and its repository's into a [`SavedWorkspace`], and
//! handing them to the [`SessionStore`] at the moments VS Code writes its
//! own: losing focus, closing, leaving a folder, quitting.
use std::path::{Path, PathBuf};

use gpui_kit::*;

use super::{
    OpenAs, SideView, Workbench,
    editor_group::{Rev, TabKey},
};
use crate::{
    RecentFolders,
    session::{SavedBounds, SavedTab, SavedTabKind, SavedView, SavedWindow, SavedWorkspace, SessionStore, WindowState},
};

impl From<SideView> for SavedView {
    fn from(view: SideView) -> Self {
        match view {
            SideView::Explorer => Self::Explorer,
            SideView::Search => Self::Search,
            SideView::SourceControl => Self::SourceControl,
        }
    }
}

impl From<SavedView> for SideView {
    fn from(view: SavedView) -> Self {
        match view {
            SavedView::Explorer => Self::Explorer,
            SavedView::Search => Self::Search,
            SavedView::SourceControl => Self::SourceControl,
        }
    }
}

/// What a tab is saved as; a save conflict's diff and a replace preview are
/// not, as VS Code does not restore them.
pub(super) fn saved_kind(key: &TabKey) -> Option<SavedTabKind> {
    Some(match key {
        TabKey::File(path) => SavedTabKind::File { path: path.to_path_buf() },
        TabKey::Diff { group, path } => SavedTabKind::Diff { group: *group, path: path.to_string() },
        TabKey::Revision { path, rev } => SavedTabKind::Revision {
            path: path.to_string(),
            index: *rev == Rev::Index,
        },
        TabKey::Commit { hash } => SavedTabKind::Commit { hash: hash.to_string() },
        TabKey::Compare { left, right } => SavedTabKind::Compare {
            left: left.to_string(),
            right: right.to_string(),
        },
        TabKey::Settings => SavedTabKind::Settings,
        // Git's output lives as long as the window, as VS Code's does.
        TabKey::SaveConflict(_) | TabKey::ReplacePreview(_) | TabKey::Output(_) => return None,
    })
}

/// The tab a saved one opens again.
pub(super) fn tab_key(kind: &SavedTabKind) -> TabKey {
    match kind {
        SavedTabKind::File { path } => TabKey::File(path.as_path().into()),
        SavedTabKind::Diff { group, path } => TabKey::Diff { group: *group, path: path.clone().into() },
        SavedTabKind::Revision { path, index } => TabKey::Revision {
            path: path.clone().into(),
            rev: if *index { Rev::Index } else { Rev::Head },
        },
        SavedTabKind::Commit { hash } => TabKey::Commit { hash: hash.clone().into() },
        SavedTabKind::Compare { left, right } => TabKey::Compare {
            left: left.clone().into(),
            right: right.clone().into(),
        },
        SavedTabKind::Settings => TabKey::Settings,
    }
}

/// Where the window is, in the terms it opens with again: the frame's
/// top-left corner and the size under its title bar. gpui opens a window
/// with that size (`initWithContentRect`) but reports the whole frame, so
/// a saved frame would grow the window by its title bar at every launch.
/// Full screen has no title bar to measure, and its frame to come back to
/// is kept as gpui reports it.
fn saved_bounds(window: &Window) -> SavedBounds {
    let (state, frame) = match window.window_bounds() {
        WindowBounds::Windowed(frame) => (WindowState::Windowed, frame),
        WindowBounds::Maximized(frame) => (WindowState::Maximized, frame),
        WindowBounds::Fullscreen(frame) => (WindowState::Fullscreen, frame),
    };
    let title_bar = match state {
        WindowState::Windowed => window.bounds().size.height - window.viewport_size().height,
        WindowState::Maximized | WindowState::Fullscreen => px(0.),
    };
    SavedBounds {
        state,
        x: frame.origin.x.into(),
        y: frame.origin.y.into(),
        width: frame.size.width.into(),
        height: (frame.size.height - title_bar).into(),
    }
}

/// Where a saved window opens: its frame, maximized again if it was, and
/// its display. Full screen comes back as a normal window, VS Code's
/// `window.restoreFullscreen: false`. A frame on no display now is dropped,
/// as VS Code's `validateWindowState` does; the window then opens centred.
pub(super) fn restored_bounds(saved: &SavedWindow, cx: &App) -> Option<(WindowBounds, Option<DisplayId>)> {
    let bounds = saved.bounds;
    let frame = Bounds {
        origin: point(px(bounds.x), px(bounds.y)),
        size: size(px(bounds.width), px(bounds.height)),
    };
    let displays = cx.displays();
    let display = displays.iter().find(|display| {
        let uuid = display.uuid().ok().map(|uuid| uuid.to_string());
        uuid.is_some() && uuid == saved.display
    });
    let visible = match display {
        Some(display) => display.visible_bounds().intersects(&frame),
        None => displays.iter().any(|display| display.visible_bounds().intersects(&frame)),
    };
    if !visible {
        return None;
    }
    let window_bounds = match bounds.state {
        WindowState::Maximized => WindowBounds::Maximized(frame),
        WindowState::Windowed | WindowState::Fullscreen => WindowBounds::Windowed(frame),
    };
    Some((window_bounds, display.map(|display| display.id())))
}

/// The windows the app starts with (design 4): the folder given on the
/// command line alone, VS Code's `getPathsToOpen` with paths; otherwise
/// the windows open at the last quit, or the last one closed, those whose
/// folder is gone left out; otherwise a welcome page. Back to front, so
/// the window that was in front is again.
///
/// The windows are up on return, their folders still opening; what is
/// returned ends once none is, their tabs back.
pub fn restore_or_open(cli_folder: Option<PathBuf>, cx: &mut App) -> impl Future<Output = ()> + use<> {
    let (opening, opened_all) = async_channel::bounded(1);
    let saved: Vec<SavedWindow> = match cli_folder {
        Some(_) => Vec::new(),
        None => cx
            .try_global::<SessionStore>()
            .map(SessionStore::windows_to_restore)
            .unwrap_or_default()
            .into_iter()
            .filter(|saved| saved.folder.as_deref().is_none_or(Path::is_dir))
            .map(SavedWindow::without_missing_files)
            .collect(),
    };
    let opened = if saved.is_empty() {
        Workbench::open_window_with(cli_folder, None, Some(opening.clone()), cx).map(drop)
    } else {
        saved.iter().try_for_each(|saved| {
            Workbench::open_window_with(saved.folder.clone(), Some(saved), Some(opening.clone()), cx).map(drop)
        })
    };
    if let Err(error) = opened {
        log::error!("failed to open window: {error:#}");
        cx.quit();
    }
    drop(opening);
    async move {
        // Nothing is ever sent: this ends when the last sender is gone.
        let _ = opened_all.recv().await;
    }
}

/// The open windows' ids, back to front.
fn back_to_front(cx: &App) -> Vec<WindowId> {
    Workbench::windows_front_to_back(cx).iter().rev().map(AnyWindowHandle::window_id).collect()
}

/// Changes the store, where there is one (not in every test).
fn update_store(cx: &mut App, update: impl FnOnce(&mut SessionStore)) {
    if cx.has_global::<SessionStore>() {
        update(cx.global_mut::<SessionStore>());
    }
}

fn write_session(cx: &mut App) {
    let order = back_to_front(cx);
    let Some(store) = cx.try_global::<SessionStore>() else {
        return;
    };
    let recent = cx.try_global::<RecentFolders>().map(|recent| recent.folders()).unwrap_or_default();
    store.save(&order, recent);
}

impl Workbench {
    /// Opens `tabs` after those already open, then the active one: a tab
    /// open already is not opened twice, a preview one opens as a preview,
    /// a sticky one is stuck. Gone files were left out before.
    pub(super) fn restore_tabs(
        &mut self,
        tabs: &[SavedTab],
        active: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let keys: Vec<(TabKey, &SavedTab)> = tabs.iter().map(|tab| (tab_key(&tab.kind), tab)).collect();
        let active = active.and_then(|ix| tabs.get(ix)).map(|tab| tab_key(&tab.kind));
        for (key, tab) in &keys {
            if self.editors.group.tabs().contains(key) {
                continue;
            }
            // Opened without moving the keyboard; a preview stays one only
            // while previews are on.
            let open_as = if tab.preview { OpenAs::Peek } else { OpenAs::Background };
            let suffix = tab.suffix.as_deref().and_then(super::scm_open::known_suffix);
            self.open_tab_with_suffix(key.clone(), open_as, suffix, window, cx);
            if tab.sticky {
                self.editors.group.stick(key);
            }
            if let TabKey::File(path) = key {
                self.set_previewed(path, tab.markdown_preview, window, cx);
            }
        }
        if let Some(active) = active.filter(|key| self.editors.group.tabs().contains(key)) {
            self.activate_tab(&active, window, cx);
        }
    }

    /// The tabs in order with their preview and sticky marks, and which is
    /// active.
    fn saved_tabs(&self, cx: &App) -> (Vec<SavedTab>, Option<usize>) {
        let group = &self.editors.group;
        let mut active = None;
        let mut tabs = Vec::new();
        for key in group.tabs() {
            let Some(kind) = saved_kind(key) else {
                continue;
            };
            if group.active() == Some(key) {
                active = Some(tabs.len());
            }
            tabs.push(SavedTab {
                kind,
                preview: group.is_preview(key),
                sticky: group.is_sticky(key),
                markdown_preview: match key {
                    TabKey::File(path) => self
                        .editors
                        .buffers
                        .get(path)
                        .is_some_and(|open| open.buffer.read(cx).previews()),
                    _ => false,
                },
                suffix: group.suffix(key).map(str::to_owned),
            });
        }
        (tabs, active)
    }

    /// The open repository's state, by its root.
    pub(super) fn workspace_snapshot(&self, cx: &App) -> Option<(PathBuf, SavedWorkspace)> {
        let repository = self.repository.as_ref()?;
        let (tabs, active) = self.saved_tabs(cx);
        Some((
            repository.root.clone(),
            SavedWorkspace {
                tabs,
                active,
                side_view: repository.side_view.into(),
                side_bar_visible: repository.side_bar_visible,
                search: repository.search.read(cx).saved(cx),
            },
        ))
    }

    /// The window as it is: where, on which display, its folder, and with
    /// no folder its tabs.
    pub(super) fn window_snapshot(&self, window: &Window, cx: &App) -> SavedWindow {
        let folder = self.repository.as_ref().map(|repository| repository.root.clone());
        let (tabs, active) = if folder.is_none() { self.saved_tabs(cx) } else { (Vec::new(), None) };
        SavedWindow {
            folder,
            bounds: saved_bounds(window),
            display: window
                .display(cx)
                .and_then(|display| display.uuid().ok())
                .map(|uuid| uuid.to_string()),
            tabs,
            active,
        }
    }

    /// The side bar's width, once it has been laid out.
    fn side_bar_width(&self, cx: &App) -> Option<f32> {
        self.side_bar_layout.read(cx).sizes().first().map(|width| f32::from(*width))
    }

    fn remember(&self, window: &Window, cx: &mut App) {
        let snapshot = self.window_snapshot(window, cx);
        let workspace = self.workspace_snapshot(cx);
        let width = self.side_bar_width(cx);
        let id = window.window_handle().window_id();
        update_store(cx, |store| store.remember(id, snapshot, workspace, width));
    }

    /// The window lost focus: VS Code saves its windows' state then.
    pub(super) fn save_session(&self, window: &Window, cx: &mut App) {
        self.remember(window, cx);
        write_session(cx);
    }

    /// The window is about to close: no longer one to restore, unless it
    /// is the last.
    pub(super) fn window_closing(&self, window: &Window, cx: &mut App) {
        self.remember(window, cx);
        let id = window.window_handle().window_id();
        let last = cx.windows().len() <= 1;
        update_store(cx, |store| store.forget(id, last));
        write_session(cx);
    }

    /// The repository is being left: its state, for when it opens again.
    pub(super) fn save_workspace(&self, cx: &mut App) {
        let Some((root, workspace)) = self.workspace_snapshot(cx) else {
            return;
        };
        let width = self.side_bar_width(cx);
        update_store(cx, |store| {
            store.remember_workspace(root, workspace);
            if let Some(width) = width {
                store.set_side_bar_width(width);
            }
        });
        write_session(cx);
    }

    /// ⌘Q, every window asked: all of them as they are, in one write.
    pub(super) fn save_all_windows(cx: &mut App) {
        for handle in cx.windows() {
            let Some(root) = handle.downcast::<base::Root>() else {
                continue;
            };
            let remembered = root.update(cx, |root, window, cx| {
                if let Ok(view) = root.view().clone().downcast::<Self>() {
                    view.update(cx, |view, cx| view.remember(window, cx));
                }
            });
            if let Err(error) = remembered {
                log::warn!("window gone before saving the session: {error:#}");
            }
        }
        write_session(cx);
    }
}
