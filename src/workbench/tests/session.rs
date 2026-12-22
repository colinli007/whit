//! The session written at the moments VS Code writes its own (design 3):
//! a window losing focus, closing, a folder left, the app quitting.
use crate::session::{
    SavedBounds, SavedTab, SavedTabKind, SavedView, SavedWindow, SavedWorkspace, SessionStore,
    WindowState,
};

use super::*;

impl Harness {
    /// What the session files hold now, read back from disk.
    fn saved(&self) -> SessionStore {
        let directory = self._recent.as_ref().expect("the first window holds the files").path();
        SessionStore::load_from(Some(directory.to_path_buf()))
    }
}

#[gpui_kit::test]
async fn each_moment_writes_the_session(cx: &mut TestAppContext) {
    let repository = repository_with_changes(&["a.txt", "b.txt"]);
    let root = canonical(repository.path());
    let first = open_window(Some(repository.path().to_path_buf()), cx);
    first.wait_for(&[(Changes, "a.txt"), (Changes, "b.txt")], cx).await;
    first.update(cx, |window, _| window.activate_window());
    first.write_settings("{ \"workbench.editor.enablePreview\": true }", cx);
    first.open_file("a.txt", cx);
    first.press("cmd-k", cx);
    first.press("shift-enter", cx);
    first.click(file_row_id(Changes, "b.txt"), cx);
    first.press("cmd-shift-e", cx);
    first.press("cmd-b", cx);
    cx.run_until_parked();

    // Losing focus.
    let second = first.open_new_window(cx);
    second.update(cx, |window, _| window.activate_window());
    cx.run_until_parked();
    let saved = first.saved();
    let windows = saved.windows_to_restore();
    assert_eq!(windows.len(), 1);
    assert_eq!(windows[0].folder.as_deref(), Some(root.as_path()));
    assert_eq!((windows[0].bounds.width, windows[0].bounds.height), (1200., 800.));
    let workspace = saved.workspace(&root).expect("the repository's state");
    assert_eq!(
        workspace.tabs,
        [
            SavedTab {
                kind: SavedTabKind::File { path: root.join("a.txt") },
                preview: false,
                sticky: true,
                markdown_preview: false,
                suffix: None,
            },
            SavedTab {
                kind: SavedTabKind::Diff { group: ChangeGroup::Changes, path: "b.txt".into() },
                preview: true,
                sticky: false,
                markdown_preview: false,
                suffix: None,
            },
        ]
    );
    assert_eq!(workspace.active, Some(1));
    assert_eq!(workspace.side_view, SavedView::Explorer);
    assert!(!workspace.side_bar_visible);
    assert_eq!(saved.side_bar_width(), Some(300.));

    // Closing a window: no longer one to restore.
    second.press("shift-cmd-w", cx);
    cx.run_until_parked();
    let windows = first.saved().windows_to_restore();
    assert_eq!(windows.len(), 1);
    assert_eq!(windows[0].folder.as_deref(), Some(root.as_path()));

    // Leaving the folder.
    first.press("cmd-b", cx);
    first.press("cmd-k", cx);
    first.press("f", cx);
    cx.run_until_parked();
    assert!(first.saved().workspace(&root).unwrap().side_bar_visible);

    // Quitting, after every window was asked.
    first.press("cmd-q", cx);
    cx.run_until_parked();
    let windows = first.saved().windows_to_restore();
    assert_eq!(windows.len(), 1);
    assert_eq!(windows[0].folder, None, "the folder was closed");
}

/// `workbench-layout`「关掉全部窗口后退出」: the last window closed is
/// what comes back.
#[gpui_kit::test]
async fn the_last_window_closed_is_kept(cx: &mut TestAppContext) {
    let repository = repository_with_changes(&["a.txt"]);
    let root = canonical(repository.path());
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.wait_for(&[(Changes, "a.txt")], cx).await;
    harness.press("shift-cmd-w", cx);
    cx.run_until_parked();
    let windows = harness.saved().windows_to_restore();
    assert_eq!(windows.len(), 1);
    assert_eq!(windows[0].folder.as_deref(), Some(root.as_path()));
}

pub(super) fn saved_window(folder: Option<&Path>, x: f32) -> SavedWindow {
    SavedWindow {
        folder: folder.map(Path::to_path_buf),
        bounds: SavedBounds { state: WindowState::Windowed, x, y: 100., width: 900., height: 700. },
        display: None,
        tabs: vec![],
        active: None,
    }
}

/// Writes a session as the last launch would have left it, in `directory`.
fn leave_session(directory: &Path, windows: &[SavedWindow], last_closed: Option<SavedWindow>) {
    let mut store = SessionStore::load_from(Some(directory.to_path_buf()));
    let mut order = Vec::new();
    for (ix, window) in windows.iter().enumerate() {
        let id = WindowId::from(ix as u64 + 1);
        store.remember(id, window.clone(), None, None);
        order.push(id);
    }
    if let Some(window) = last_closed {
        let id = WindowId::from(100);
        store.remember(id, window, None, None);
        store.forget(id, true);
    }
    store.save(&order, &[]);
}

/// Starts the app as `main` does, with `cli_folder` as its argument; the
/// windows it opened, in order, with their folders and frames.
fn launch(directory: &Path, cli_folder: Option<PathBuf>, cx: &mut TestAppContext) -> Vec<(Option<PathBuf>, Bounds<Pixels>)> {
    cx.update(|cx| {
        set_up_app(directory, cx);
        drop(crate::restore_or_open(cli_folder, cx));
    });
    cx.run_until_parked();
    cx.update(|cx| {
        cx.windows()
            .into_iter()
            .map(|handle| {
                let root = handle.downcast::<gpui_kit::base::Root>().unwrap();
                let view = root.read(cx).unwrap().view().clone().downcast::<Workbench>().unwrap();
                let folder = view.read(cx).repository.as_ref().map(|repository| repository.root.clone());
                let bounds = handle.update(cx, |_, window, _| window.bounds()).unwrap();
                (folder, bounds)
            })
            .collect()
    })
}

/// `workbench-layout`「恢复两个窗口」: back where they were, the front one
/// in front.
#[gpui_kit::test]
async fn the_windows_come_back_where_they_were(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().expect("temporary directory");
    let (a, b) = (repository_with_changes(&["a.txt"]), repository_with_changes(&["b.txt"]));
    let (a_root, b_root) = (canonical(a.path()), canonical(b.path()));
    leave_session(
        directory.path(),
        &[saved_window(Some(&a_root), 100.), saved_window(Some(&b_root), 300.)],
        None,
    );
    let windows = launch(directory.path(), None, cx);
    assert_eq!(windows.len(), 2);
    assert_eq!(windows[0].0.as_deref(), Some(a_root.as_path()));
    assert_eq!(windows[1].0.as_deref(), Some(b_root.as_path()));
    assert_eq!(windows[0].1.origin, point(px(100.), px(100.)));
    assert_eq!(windows[1].1.origin, point(px(300.), px(100.)));
    assert_eq!(windows[1].1.size, size(px(900.), px(700.)));
}

/// 「关掉全部窗口后退出」: with none open at the quit, the last closed.
#[gpui_kit::test]
async fn with_no_window_left_the_last_closed_comes_back(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().expect("temporary directory");
    let a = repository_with_changes(&["a.txt"]);
    let a_root = canonical(a.path());
    leave_session(directory.path(), &[], Some(saved_window(Some(&a_root), 100.)));
    let windows = launch(directory.path(), None, cx);
    assert_eq!(windows.len(), 1);
    assert_eq!(windows[0].0.as_deref(), Some(a_root.as_path()));
}

/// 「带参数启动」: the folder given, nothing else.
#[gpui_kit::test]
async fn a_folder_on_the_command_line_opens_alone(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().expect("temporary directory");
    let (a, b) = (repository_with_changes(&["a.txt"]), repository_with_changes(&["b.txt"]));
    leave_session(directory.path(), &[saved_window(Some(&canonical(a.path())), 100.)], None);
    let windows = launch(directory.path(), Some(b.path().to_path_buf()), cx);
    assert_eq!(windows.len(), 1);
    assert_eq!(windows[0].0.as_deref(), Some(canonical(b.path()).as_path()));
}

/// 「文件夹已被删除」: left out; with nothing left, a welcome page. A frame
/// on no display opens centred instead.
#[gpui_kit::test]
async fn a_deleted_folder_is_left_out(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().expect("temporary directory");
    let a = repository_with_changes(&["a.txt"]);
    leave_session(
        directory.path(),
        &[saved_window(Some(Path::new("/no/such/folder")), 100.), saved_window(Some(&canonical(a.path())), 9000.)],
        None,
    );
    let windows = launch(directory.path(), None, cx);
    assert_eq!(windows.len(), 1);
    assert_eq!(windows[0].0.as_deref(), Some(canonical(a.path()).as_path()));
    assert_ne!(windows[0].1.origin.x, px(9000.), "off every display: centred");

    let directory = tempfile::tempdir().expect("temporary directory");
    leave_session(directory.path(), &[saved_window(Some(Path::new("/no/such/folder")), 100.)], None);
    cx.update(|cx| cx.windows().into_iter().for_each(|handle| {
        handle.update(cx, |_, window, _| window.remove_window()).unwrap();
    }));
    let windows = launch(directory.path(), None, cx);
    assert_eq!(windows.len(), 1);
    assert_eq!(windows[0].0, None, "a welcome page");
}

pub(super) fn tab(kind: SavedTabKind, sticky: bool) -> SavedTab {
    SavedTab { kind, preview: false, sticky, markdown_preview: false, suffix: None }
}

/// Writes a repository's state as the last launch left it, with the side
/// bar `width`, and its window.
fn leave_workspace(directory: &Path, root: &Path, workspace: SavedWorkspace, width: Option<f32>) {
    let mut store = SessionStore::load_from(Some(directory.to_path_buf()));
    let id = WindowId::from(1);
    store.remember(id, saved_window(Some(root), 100.), Some((root.to_path_buf(), workspace)), width);
    store.save(&[id], &[root.to_path_buf()]);
}

fn first_window(cx: &mut TestAppContext) -> Harness {
    let handle = cx.update(|cx| cx.windows()[0]);
    Harness::of(handle, cx)
}

/// `open-repository`「重启后恢复标签」「文件已被删除」: the tabs in order, the
/// sticky one stuck, the active one active, the side bar as it was; a file
/// gone since is left out.
#[gpui_kit::test]
async fn a_repository_comes_back_as_it_was_left(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().expect("temporary directory");
    let repository = repository_with_changes(&["a.txt", "b.txt"]);
    let root = canonical(repository.path());
    leave_workspace(
        directory.path(),
        &root,
        SavedWorkspace {
            tabs: vec![
                tab(SavedTabKind::File { path: root.join("a.txt") }, true),
                tab(SavedTabKind::File { path: root.join("gone.txt") }, false),
                tab(SavedTabKind::Diff { group: ChangeGroup::Changes, path: "b.txt".into() }, false),
                tab(SavedTabKind::Settings, false),
            ],
            active: Some(2),
            side_view: SavedView::Explorer,
            side_bar_visible: false,
            search: Default::default(),
        },
        Some(240.),
    );
    launch(directory.path(), None, cx);
    let harness = first_window(cx);
    harness.wait_for(&[(Changes, "a.txt"), (Changes, "b.txt")], cx).await;
    let diff = TabKey::Diff { group: ChangeGroup::Changes, path: "b.txt".into() };
    assert_eq!(
        harness.tabs(cx),
        [TabKey::File(root.join("a.txt").into()), diff.clone(), TabKey::Settings]
    );
    assert_eq!(harness.active_tab(cx), Some(diff));
    harness.view.read_with(cx, |view, _| {
        assert!(view.editors.group.is_sticky(&TabKey::File(root.join("a.txt").into())));
        let repository = view.repository.as_ref().unwrap();
        assert_eq!(repository.side_view, SideView::Explorer);
        assert!(!repository.side_bar_visible);
    });

    // 「宽度在重启后保留」: shown again, the side bar is as wide as it was.
    harness.press("cmd-b", cx);
    harness.update(cx, |window, cx| window.render_frame(cx));
    let width = harness.view.read_with(cx, |view, cx| view.side_bar_layout.read(cx).sizes()[0]);
    assert_eq!(width, px(240.));
}

/// `open-repository`「从欢迎页再次打开」: the tabs left with the folder come
/// back with it.
#[gpui_kit::test]
async fn reopening_from_the_welcome_page_brings_the_tabs_back(cx: &mut TestAppContext) {
    let repository = repository_with_changes(&["a.txt"]);
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.wait_for(&[(Changes, "a.txt")], cx).await;
    harness.open_file("a.txt", cx);
    let tabs = harness.tabs(cx);
    harness.press("cmd-k", cx);
    harness.press("f", cx);
    cx.run_until_parked();
    assert!(harness.tabs(cx).is_empty());
    harness.click(("recent-folder", 0usize), cx);
    harness.wait_for(&[(Changes, "a.txt")], cx).await;
    assert_eq!(harness.tabs(cx), tabs);
}

/// A diff tab restored for a file that has left its group stays, and no
/// other tab opens (design 5, after `scm-vscode-parity`).
#[gpui_kit::test]
async fn a_restored_diff_tab_outlives_the_first_snapshot(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().expect("temporary directory");
    let repository = repository_with_changes(&["a.txt"]);
    let root = canonical(repository.path());
    let staged = TabKey::Diff { group: ChangeGroup::Staged, path: "a.txt".into() };
    leave_workspace(
        directory.path(),
        &root,
        SavedWorkspace {
            tabs: vec![tab(SavedTabKind::Diff { group: ChangeGroup::Staged, path: "a.txt".into() }, false)],
            active: Some(0),
            side_view: SavedView::SourceControl,
            side_bar_visible: true,
            search: Default::default(),
        },
        None,
    );
    launch(directory.path(), None, cx);
    let harness = first_window(cx);
    harness.wait_for(&[(Changes, "a.txt")], cx).await;
    assert_eq!(harness.tabs(cx), [staged]);
}
