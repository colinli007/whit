//! Files opened from outside, as `open -a Whit <file>` hands them over
//! (`file-editor`「从外部打开文件」「从外部打开文件时选择窗口」「启动时从外部
//! 打开文件」). A settings link is in `settings_editor`.
use std::fs;

use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};

use super::session::{saved_window, tab};
use super::*;
use crate::session::{SavedTabKind, SavedView, SavedWindow, SavedWorkspace, SessionStore};

/// `path` as macOS writes it in an address.
fn address(path: &Path) -> String {
    const ESCAPED: &AsciiSet = &NON_ALPHANUMERIC.remove(b'/').remove(b'.').remove(b'-').remove(b'_');
    format!("file://{}", utf8_percent_encode(path.to_str().unwrap(), ESCAPED))
}

fn open(path: &Path, cx: &mut TestAppContext) {
    cx.update(|cx| Workbench::open_url(&address(path), cx));
    cx.run_until_parked();
}

fn file_tab(path: &Path) -> TabKey {
    TabKey::File(path.into())
}

/// A folder of files outside every repository, by its real path as macOS
/// gives it.
fn files(names: &[&str]) -> (TempDir, PathBuf) {
    let folder = tempfile::tempdir().expect("temporary directory");
    let path = canonical(folder.path());
    for name in names {
        fs::create_dir_all(path.join(name).parent().unwrap()).unwrap();
        fs::write(path.join(name), "text\n").unwrap();
    }
    (folder, path)
}

fn active_window(cx: &mut TestAppContext) -> Option<AnyWindowHandle> {
    cx.update(|cx| cx.active_window())
}

fn bring_forward(harness: &Harness, cx: &mut TestAppContext) {
    harness.update(cx, |window, _| window.activate_window());
    cx.run_until_parked();
}

/// Two windows, the first on the one repository and the second, in front,
/// on the other.
async fn two_windows(first: &TempDir, second: &TempDir, cx: &mut TestAppContext) -> (Harness, Harness) {
    let one = open_window(Some(first.path().to_path_buf()), cx);
    let two = one.open_new_window(cx);
    let view = two.view.clone();
    let folder = second.path().to_path_buf();
    two.update(cx, |window, cx| view.update(cx, |view, cx| view.open_folder(folder, window, cx)));
    cx.run_until_parked();
    assert_eq!(one.root(cx), Some(canonical(first.path())));
    assert_eq!(two.root(cx), Some(canonical(second.path())));
    bring_forward(&two, cx);
    (one, two)
}

#[gpui_kit::test]
async fn a_path_with_chinese_and_spaces_opens_for_good(cx: &mut TestAppContext) {
    let (_folder, folder) = files(&["中文 目录/成稿 100%#_待审.txt"]);
    let file = folder.join("中文 目录/成稿 100%#_待审.txt");
    let harness = open_window(None, cx);
    harness.enable_previews(cx);
    open(&file, cx);
    assert_eq!(harness.tabs(cx), [file_tab(&file)]);
    harness.view.read_with(cx, |view, cx| {
        assert!(!view.editors.group.is_preview(&file_tab(&file)));
        let buffer = view.editors.buffers[file.as_path()].buffer.read(cx);
        assert_eq!(buffer.editor().expect("read as text").read(cx).value().as_ref(), "text\n");
    });
    assert_eq!(active_window(cx), Some(harness.handle));
}

/// 「仓库已在后面的窗口打开」.
#[gpui_kit::test]
async fn a_file_opens_in_the_window_of_its_repository(cx: &mut TestAppContext) {
    let (a, b) = (repository_with_changes(&["a.txt"]), repository_with_changes(&["b.txt"]));
    let (one, two) = two_windows(&a, &b, cx).await;
    let file = canonical(a.path()).join("a.txt");
    open(&file, cx);
    assert_eq!(one.tabs(cx), [file_tab(&file)]);
    assert!(two.tabs(cx).is_empty());
    assert_eq!(active_window(cx), Some(one.handle));
}

/// 「嵌套的仓库」: the deepest, whichever window is in front.
#[gpui_kit::test]
async fn the_deepest_repository_takes_the_file(cx: &mut TestAppContext) {
    let outer = repository_with_changes(&["a.txt"]);
    let inner = outer.path().join("sub");
    fs::create_dir(&inner).unwrap();
    git(&inner, &["init", "-q"]);
    write(&inner, "x.txt", "x\n");
    let one = open_window(Some(inner.clone()), cx);
    let two = one.open_new_window(cx);
    let view = two.view.clone();
    let folder = outer.path().to_path_buf();
    two.update(cx, |window, cx| view.update(cx, |view, cx| view.open_folder(folder, window, cx)));
    cx.run_until_parked();
    let file = canonical(&inner).join("x.txt");
    for front in [&two, &one] {
        bring_forward(front, cx);
        open(&file, cx);
        assert_eq!(one.tabs(cx), [file_tab(&file)]);
        assert!(two.tabs(cx).is_empty());
    }
    // Beside it, a folder whose name only starts the same is not inside.
    write(outer.path(), "sub-2/y.txt", "y\n");
    let beside = canonical(outer.path()).join("sub-2/y.txt");
    open(&beside, cx);
    assert_eq!(two.tabs(cx), [file_tab(&beside)]);
}

/// 「不属于任何已打开的仓库」: the frontmost window, whichever opened last,
/// its repository as it was.
#[gpui_kit::test]
async fn another_file_opens_in_the_frontmost_window(cx: &mut TestAppContext) {
    let (a, b) = (repository_with_changes(&["a.txt"]), repository_with_changes(&["b.txt"]));
    let (_folder, folder) = files(&["c.txt", "d.txt"]);
    let (one, two) = two_windows(&a, &b, cx).await;
    open(&folder.join("c.txt"), cx);
    assert_eq!(two.tabs(cx), [file_tab(&folder.join("c.txt"))]);
    assert_eq!(two.root(cx), Some(canonical(b.path())));
    assert!(one.tabs(cx).is_empty());

    bring_forward(&one, cx);
    open(&folder.join("d.txt"), cx);
    assert_eq!(one.tabs(cx), [file_tab(&folder.join("d.txt"))]);
    assert_eq!(one.root(cx), Some(canonical(a.path())));
    assert_eq!(cx.update(|cx| cx.windows().len()), 2);
}

/// 「没有窗口」.
#[gpui_kit::test]
async fn with_no_window_one_opens(cx: &mut TestAppContext) {
    let (_folder, folder) = files(&["c.txt"]);
    let harness = open_window(None, cx);
    harness.press("shift-cmd-w", cx);
    cx.run_until_parked();
    assert!(cx.update(|cx| cx.windows().is_empty()));
    open(&folder.join("c.txt"), cx);
    let windows = cx.update(|cx| cx.windows());
    assert_eq!(windows.len(), 1);
    let opened = Harness::of(windows[0], cx);
    assert_eq!(opened.root(cx), None);
    assert_eq!(opened.tabs(cx), [file_tab(&folder.join("c.txt"))]);
}

/// 「文件已经打开」, from the explorer too: the paths are written the same.
#[gpui_kit::test]
async fn an_open_file_is_gone_to(cx: &mut TestAppContext) {
    let repository = repository_with_changes(&["a.txt", "b.txt"]);
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.wait_for(&[(Changes, "a.txt"), (Changes, "b.txt")], cx).await;
    harness.open_file("a.txt", cx);
    harness.open_file("b.txt", cx);
    let tabs = harness.tabs(cx);
    open(&canonical(repository.path()).join("a.txt"), cx);
    assert_eq!(harness.tabs(cx), tabs);
    assert_eq!(harness.active_tab(cx), Some(harness.file_tab("a.txt")));
}

/// 「传入文件夹」, and links Whit does not know.
#[gpui_kit::test]
async fn a_folder_and_unknown_links_change_nothing(cx: &mut TestAppContext) {
    let (_folder, folder) = files(&["app/c.txt"]);
    let harness = open_window(None, cx);
    let app = format!("{}/", address(&folder.join("app")));
    for url in [app.as_str(), "whit://file/c.txt", "https://example.com/c.txt"] {
        cx.update(|cx| Workbench::open_url(url, cx));
        cx.run_until_parked();
    }
    assert!(harness.tabs(cx).is_empty());
    assert_eq!(harness.root(cx), None);
    assert_eq!(cx.update(|cx| cx.windows().len()), 1);
}

/// `markdown.defaultView` decides, as for a file opened inside Whit.
#[gpui_kit::test]
async fn markdown_shows_as_the_setting_says(cx: &mut TestAppContext) {
    let (_folder, folder) = files(&["a.md", "b.md"]);
    let harness = open_window(None, cx);
    let previews = |file: &Path, cx: &mut TestAppContext| {
        harness.view.read_with(cx, |view, cx| view.editors.buffers[file].buffer.read(cx).previews())
    };
    open(&folder.join("a.md"), cx);
    assert!(previews(&folder.join("a.md"), cx));
    harness.write_settings(r#"{ "markdown.defaultView": "source" }"#, cx);
    open(&folder.join("b.md"), cx);
    assert!(!previews(&folder.join("b.md"), cx));
}

/// Starts the app as `main` does, macOS having handed over `files` before
/// the first window.
fn launch_with(directory: &Path, files: &[&Path], cx: &mut TestAppContext) -> Vec<Harness> {
    let (links, opened) = async_channel::unbounded();
    for file in files {
        links.try_send(address(file)).unwrap();
    }
    cx.update(|cx| {
        set_up_app(directory, cx);
        let restored = crate::restore_or_open(None, cx);
        crate::open_urls(opened, restored, cx);
    });
    cx.run_until_parked();
    let windows = cx.update(|cx| cx.windows());
    windows.into_iter().map(|window| Harness::of(window, cx)).collect()
}

/// Leaves `windows` to restore, back to front, `workspaces` with them.
fn leave_session(directory: &Path, windows: &[SavedWindow], workspace: Option<(PathBuf, SavedWorkspace)>) {
    let mut store = SessionStore::load_from(Some(directory.to_path_buf()));
    let ids: Vec<WindowId> = (1..=windows.len() as u64).map(WindowId::from).collect();
    for (id, window) in ids.iter().zip(windows) {
        store.remember(*id, window.clone(), None, None);
    }
    let recent = workspace.iter().map(|(root, _)| root.clone()).collect::<Vec<_>>();
    if let Some((root, workspace)) = workspace {
        store.remember_workspace(root, workspace);
    }
    store.save(&ids, &recent);
}

/// 「恢复后再打开」: the windows and tabs back first, then the file, in its
/// repository's window and in front of the tabs that came back.
#[gpui_kit::test]
async fn a_launch_restores_then_opens_the_file(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().expect("temporary directory");
    let (a, b) = (repository_with_changes(&["a.txt", "b.txt", "c.txt"]), repository_with_changes(&["b.txt"]));
    let (a, b) = (canonical(a.path()), canonical(b.path()));
    let file = |name: &str| SavedTabKind::File { path: a.join(name) };
    let workspace = SavedWorkspace {
        tabs: vec![tab(file("a.txt"), false), tab(file("b.txt"), false)],
        active: Some(1),
        side_view: SavedView::Explorer,
        side_bar_visible: true,
        search: Default::default(),
    };
    leave_session(
        directory.path(),
        &[saved_window(Some(&a), 100.), saved_window(Some(&b), 300.)],
        Some((a.clone(), workspace)),
    );
    let windows = launch_with(directory.path(), &[&a.join("c.txt")], cx);
    assert_eq!(windows.len(), 2);
    assert_eq!(windows[0].root(cx), Some(a.clone()));
    assert_eq!(windows[1].root(cx), Some(b));
    assert_eq!(windows[0].tabs(cx), ["a.txt", "b.txt", "c.txt"].map(|name| file_tab(&a.join(name))));
    assert_eq!(windows[0].active_tab(cx), Some(file_tab(&a.join("c.txt"))));
    assert!(windows[1].tabs(cx).is_empty());
    assert_eq!(active_window(cx), Some(windows[0].handle));
}

/// 「没有可恢复的窗口」, and 「一次打开多个文件」: one window for all.
#[gpui_kit::test]
async fn a_first_launch_opens_the_files_in_one_window(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().expect("temporary directory");
    let (_folder, folder) = files(&["c.txt", "d.txt"]);
    let (c, d) = (folder.join("c.txt"), folder.join("d.txt"));
    let windows = launch_with(directory.path(), &[&c, &d], cx);
    assert_eq!(windows.len(), 1);
    assert_eq!(windows[0].tabs(cx), [file_tab(&c), file_tab(&d)]);
    assert_eq!(windows[0].active_tab(cx), Some(file_tab(&d)));
}

/// The file does not wait for a folder that will not show: no repository
/// any more, or shown by another window already.
#[gpui_kit::test]
async fn a_folder_that_does_not_open_holds_up_no_file(cx: &mut TestAppContext) {
    let (_folder, folder) = files(&["c.txt"]);
    let repository = repository_with_changes(&["a.txt"]);
    let root = canonical(repository.path());
    fs::create_dir(root.join("inside")).unwrap();
    let inside = root.join("inside");
    for folders in [vec![folder.as_path()], vec![root.as_path(), inside.as_path()]] {
        cx.update(|cx| cx.windows()).into_iter().for_each(|window| {
            cx.update_window(window, |_, window, _| window.remove_window()).unwrap();
        });
        let directory = tempfile::tempdir().expect("temporary directory");
        let saved: Vec<_> = folders.iter().map(|folder| saved_window(Some(folder), 100.)).collect();
        leave_session(directory.path(), &saved, None);
        let windows = launch_with(directory.path(), &[&folder.join("c.txt")], cx);
        assert_eq!(windows.len(), folders.len());
        let tabs: Vec<TabKey> = windows.iter().flat_map(|window| window.tabs(cx)).collect();
        assert_eq!(tabs, [file_tab(&folder.join("c.txt"))], "{folders:?}");
    }
}

/// Nor for a window closed before its folder is open.
#[gpui_kit::test]
async fn a_window_closed_while_opening_holds_up_no_file(cx: &mut TestAppContext) {
    let directory = tempfile::tempdir().expect("temporary directory");
    let repository = repository_with_changes(&["a.txt"]);
    let root = canonical(repository.path());
    leave_session(directory.path(), &[saved_window(Some(&root), 100.)], None);
    let (links, opened) = async_channel::unbounded();
    links.try_send(address(&root.join("a.txt"))).unwrap();
    cx.update(|cx| {
        set_up_app(directory.path(), cx);
        let restored = crate::restore_or_open(None, cx);
        crate::open_urls(opened, restored, cx);
        let window = cx.windows()[0];
        window.update(cx, |_, window, _| window.remove_window()).unwrap();
    });
    cx.run_until_parked();
    let windows = cx.update(|cx| cx.windows());
    assert_eq!(windows.len(), 1, "a new one");
    assert_eq!(Harness::of(windows[0], cx).tabs(cx), [file_tab(&root.join("a.txt"))]);
}
