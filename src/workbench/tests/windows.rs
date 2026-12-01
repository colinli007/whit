//! More than one window (`workbench-layout`「多窗口」).
use super::*;

fn origin(harness: &Harness, cx: &mut TestAppContext) -> Point<Pixels> {
    harness.update(cx, |window, _| window.bounds().origin)
}

#[gpui_kit::test]
async fn a_new_window_opens_on_the_welcome_page_off_the_others(cx: &mut TestAppContext) {
    let repository = repository_with_changes(&["a.txt"]);
    let first = open_window(Some(repository.path().to_path_buf()), cx);
    first.wait_for(&[(Changes, "a.txt")], cx).await;

    let second = first.open_new_window(cx);
    assert_eq!(cx.update(|cx| cx.windows().len()), 2);
    assert_eq!(second.root(cx), None);
    // The first window keeps its repository.
    assert_eq!(first.root(cx), Some(canonical(repository.path())));

    // Centered like the one before it, the next one steps down and right.
    let third = second.open_new_window(cx);
    let step = origin(&third, cx) - origin(&second, cx);
    assert_eq!(step, point(px(30.), px(30.)));
}

#[gpui_kit::test]
async fn every_window_lists_the_same_recent_folders(cx: &mut TestAppContext) {
    let first = open_window(None, cx);
    let second = first.open_new_window(cx);
    second.update(cx, |window, cx| {
        window.render_frame(cx);
        assert!(window.try_find(("recent-folder", 0usize)).is_none());
    });

    let repository = repository_with_changes(&["a.txt"]);
    let view = first.view.clone();
    let folder = repository.path().to_path_buf();
    first.update(cx, |window, cx| {
        view.update(cx, |view, cx| view.open_folder(folder, window, cx))
    });
    first.wait_for(&[(Changes, "a.txt")], cx).await;

    let name = repository
        .path()
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    assert_eq!(
        second.label(("recent-folder", 0usize), cx).as_deref(),
        Some(name.as_str())
    );
}

/// `workbench-layout`「关闭最后一个窗口」「点击 Dock 重新开窗口」: the app
/// keeps running with no window, and the Dock icon opens a welcome page.
#[gpui_kit::test]
async fn the_last_window_closes_and_the_dock_opens_one(cx: &mut TestAppContext) {
    let harness = open_window(None, cx);
    harness.press("shift-cmd-w", cx);
    cx.run_until_parked();
    assert!(cx.update(|cx| cx.windows().is_empty()), "closed, not quit");

    cx.update(crate::reopen);
    cx.run_until_parked();
    let windows = cx.update(|cx| cx.windows());
    assert_eq!(windows.len(), 1);
}

/// `workbench-layout`「关闭窗口时询问保存」.
#[gpui_kit::test]
async fn closing_the_window_asks_about_unsaved_edits(cx: &mut TestAppContext) {
    let repository = repository_with_changes(&["a.txt"]);
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.wait_for(&[(Changes, "a.txt")], cx).await;
    harness.open_file("a.txt", cx);
    harness.update(cx, |window, cx| {
        window.render_frame(cx);
        window.input("x", cx);
    });
    cx.run_until_parked();
    harness.press("shift-cmd-w", cx);
    cx.run_until_parked();
    assert!(cx.has_pending_prompt());
    cx.simulate_prompt_answer("取消");
    cx.run_until_parked();
    assert_eq!(cx.update(|cx| cx.windows().len()), 1);
    assert!(harness.is_dirty("a.txt", cx));
}

/// `workbench-layout`「没有窗口时打开文件夹」.
#[gpui_kit::test]
async fn opening_a_folder_with_no_window_opens_one(cx: &mut TestAppContext) {
    let harness = open_window(None, cx);
    harness.press("shift-cmd-w", cx);
    cx.run_until_parked();
    let repository = repository_with_changes(&["a.txt"]);
    cx.update(|cx| cx.dispatch_action(&crate::OpenFolder));
    cx.run_until_parked();
    assert!(cx.did_prompt_for_paths());
    let folder = repository.path().to_path_buf();
    cx.simulate_path_prompt_response(move |_| Some(vec![folder]));
    cx.run_until_parked();
    let window = cx.update(|cx| cx.windows()).first().copied().expect("a window");
    Harness::of(window, cx).wait_for(&[(Changes, "a.txt")], cx).await;
}

/// `open-repository`「用一个对话框打开文件和文件夹」: ⌘O, VS Code's
/// `openFileFolder`. The first folder opens here, each other in a window of
/// its own, the files in tabs here.
#[gpui_kit::test]
async fn cmd_o_opens_files_and_folders(cx: &mut TestAppContext) {
    let first = repository_with_changes(&["a.txt"]);
    let second = repository_with_changes(&["b.txt"]);
    let elsewhere = tempfile::tempdir().unwrap();
    let notes = elsewhere.path().join("notes.md");
    std::fs::write(&notes, "notes\n").unwrap();
    let harness = open_window(None, cx);

    harness.press("cmd-o", cx);
    let picked = vec![first.path().to_path_buf(), notes.clone(), second.path().to_path_buf()];
    cx.simulate_path_prompt_response(move |options| {
        assert!(options.files && options.directories && options.multiple);
        Some(picked)
    });
    harness.wait_for(&[(Changes, "a.txt")], cx).await;
    assert_eq!(harness.root(cx), Some(canonical(first.path())));
    assert_eq!(harness.tabs(cx), [TabKey::File(notes.as_path().into())]);

    let windows = cx.update(|cx| cx.windows());
    assert_eq!(windows.len(), 2);
    let other = windows.into_iter().find(|window| *window != harness.handle).unwrap();
    let other = Harness::of(other, cx);
    other.wait_for(&[(Changes, "b.txt")], cx).await;
    assert_eq!(other.root(cx), Some(canonical(second.path())));
}

/// 「打开文件夹...」 picks one folder, and has no key, as on macOS in VS Code.
#[gpui_kit::test]
async fn open_folder_picks_one_folder(cx: &mut TestAppContext) {
    let harness = open_window(None, cx);
    harness.update(cx, |window, cx| window.dispatch_action(Box::new(crate::OpenFolder), cx));
    cx.run_until_parked();
    cx.simulate_path_prompt_response(|options| {
        assert!(options.directories && !options.files && !options.multiple);
        None
    });
    cx.run_until_parked();
    assert_eq!(harness.root(cx), None);
}

/// ⌘O with no window: what is picked opens in a new one.
#[gpui_kit::test]
async fn cmd_o_with_no_window_opens_one(cx: &mut TestAppContext) {
    let harness = open_window(None, cx);
    harness.press("shift-cmd-w", cx);
    cx.run_until_parked();
    let elsewhere = tempfile::tempdir().unwrap();
    let notes = elsewhere.path().join("notes.md");
    std::fs::write(&notes, "notes\n").unwrap();
    cx.update(|cx| cx.dispatch_action(&crate::OpenFileFolder));
    cx.run_until_parked();
    let picked = notes.clone();
    cx.simulate_path_prompt_response(move |_| Some(vec![picked]));
    cx.run_until_parked();
    let window = cx.update(|cx| cx.windows()).first().copied().expect("a window");
    assert_eq!(Harness::of(window, cx).tabs(cx), [TabKey::File(notes.as_path().into())]);
}

/// `workbench-layout`「已在别的窗口打开」, `open-repository`「目标已在另一个
/// 窗口打开」: the window showing it comes forward, this one stays.
#[gpui_kit::test]
async fn a_folder_open_elsewhere_brings_that_window_forward(cx: &mut TestAppContext) {
    let repository = repository_with_changes(&["a.txt"]);
    std::fs::create_dir_all(repository.path().join("src")).unwrap();
    let first = open_window(Some(repository.path().to_path_buf()), cx);
    first.wait_for(&[(Changes, "a.txt")], cx).await;
    let second = first.open_new_window(cx);
    second.update(cx, |window, _| window.activate_window());

    // Opened from a folder inside it, the root is the same.
    let view = second.view.clone();
    let folder = repository.path().join("src");
    second.update(cx, |window, cx| view.update(cx, |view, cx| view.open_folder(folder, window, cx)));
    cx.run_until_parked();
    assert!(first.update(cx, |window, _| window.is_window_active()));
    assert_eq!(second.root(cx), None, "the second window still shows the welcome page");
    assert_eq!(cx.update(|cx| cx.windows().len()), 2);
}

/// `open-repository`「打开当前窗口的仓库」: nothing happens, nothing asked.
#[gpui_kit::test]
async fn opening_this_window_s_repository_does_nothing(cx: &mut TestAppContext) {
    let repository = repository_with_changes(&["a.txt"]);
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.wait_for(&[(Changes, "a.txt")], cx).await;
    harness.open_file("a.txt", cx);
    harness.update(cx, |window, cx| {
        window.render_frame(cx);
        window.input("x", cx);
    });
    cx.run_until_parked();
    let tabs = harness.tabs(cx);
    let view = harness.view.clone();
    let folder = repository.path().to_path_buf();
    harness.update(cx, |window, cx| view.update(cx, |view, cx| view.open_folder(folder, window, cx)));
    cx.run_until_parked();
    assert!(!cx.has_pending_prompt());
    assert_eq!(harness.tabs(cx), tabs);
    assert!(harness.is_dirty("a.txt", cx));
}

/// `open-repository`「用快捷键关闭文件夹」; with no folder the key does nothing.
#[gpui_kit::test]
async fn cmd_k_f_closes_the_folder(cx: &mut TestAppContext) {
    let repository = repository_with_changes(&["a.txt"]);
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.wait_for(&[(Changes, "a.txt")], cx).await;
    harness.press("cmd-k", cx);
    harness.press("f", cx);
    cx.run_until_parked();
    assert_eq!(harness.root(cx), None);
    harness.press("cmd-k", cx);
    harness.press("f", cx);
    cx.run_until_parked();
    assert_eq!(cx.update(|cx| cx.windows().len()), 1);
}

/// `open-repository`「已不是 git 仓库」: said on the welcome page, still listed.
#[gpui_kit::test]
async fn a_recent_folder_no_longer_a_repository_stays_listed(cx: &mut TestAppContext) {
    let recent = tempfile::tempdir().expect("temporary directory");
    let plain = tempfile::tempdir().expect("temporary directory");
    {
        let mut folders = RecentFolders::load_from(Some(recent.path().join("recent.json")));
        folders.record(plain.path());
    }
    let harness = open_window_with_recent(None, recent, cx);
    harness.click(("recent-folder", 0usize), cx);
    cx.run_until_parked();
    assert!(!cx.has_pending_prompt());
    assert!(harness.view.read_with(cx, |view, _| view.open_error.is_some()));
    assert_eq!(harness.recent(cx), [plain.path().to_path_buf()]);
}

/// `open-repository`「在新窗口中打开」: ⌘-click on the welcome page.
#[gpui_kit::test]
async fn cmd_click_on_a_recent_folder_opens_a_new_window(cx: &mut TestAppContext) {
    let recent = tempfile::tempdir().expect("temporary directory");
    let repository = repository_with_changes(&["a.txt"]);
    {
        let mut folders = RecentFolders::load_from(Some(recent.path().join("recent.json")));
        folders.record(&canonical(repository.path()));
    }
    let harness = open_window_with_recent(None, recent, cx);
    harness.update(cx, |window, cx| {
        window.render_frame(cx);
        window.click_with_modifiers(("recent-folder", 0usize), Modifiers::command(), cx);
    });
    cx.run_until_parked();
    assert_eq!(cx.update(|cx| cx.windows().len()), 2);
    assert_eq!(harness.root(cx), None, "this window stays on the welcome page");
}

/// `workbench-layout`「在终端中打开」: ⇧⌘C starts Ghostty in the folder open
/// here, or with none in the active file's folder; ⌘J does nothing.
#[gpui_kit::test]
async fn shift_cmd_c_opens_the_terminal_where_vs_code_would(cx: &mut TestAppContext) {
    let harness = open_window(None, cx);
    harness.press("shift-cmd-c", cx);
    cx.run_until_parked();
    assert_eq!(crate::terminal::opened(), [["-a", "Ghostty"]], "nowhere in particular");

    let outside = tempfile::tempdir().expect("temporary directory");
    write(outside.path(), "settings.json", "{}\n");
    let view = harness.view.clone();
    let key = TabKey::File(outside.path().join("settings.json").into());
    harness.update(cx, |window, cx| view.update(cx, |view, cx| view.open_tab(key, OpenAs::Open, window, cx)));
    cx.run_until_parked();
    harness.press("cmd-j", cx);
    cx.run_until_parked();
    assert!(crate::terminal::opened().is_empty(), "⌘J opens nothing");
    harness.press("shift-cmd-c", cx);
    cx.run_until_parked();
    let folder = outside.path().as_os_str().to_owned();
    assert_eq!(crate::terminal::opened(), [vec!["-a".into(), "Ghostty".into(), folder]]);

    let repository = repository_with_changes(&["a.txt"]);
    let folder = repository.path().to_path_buf();
    harness.update(cx, |window, cx| view.update(cx, |view, cx| view.open_folder(folder, window, cx)));
    harness.wait_for(&[(Changes, "a.txt")], cx).await;
    harness.press("cmd-j", cx);
    harness.press("shift-cmd-c", cx);
    cx.run_until_parked();
    let root = canonical(repository.path()).into_os_string();
    assert_eq!(crate::terminal::opened(), [vec!["-a".into(), "Ghostty".into(), root]]);
}

/// Three repositories in the recent list, newest first: `[a, b, c]`.
fn three_recent(cx: &mut TestAppContext) -> (TempDir, [TempDir; 3]) {
    let recent = tempfile::tempdir().expect("temporary directory");
    let repositories = [
        repository_with_changes(&["a.txt"]),
        repository_with_changes(&["b.txt"]),
        repository_with_changes(&["c.txt"]),
    ];
    let _ = cx;
    {
        let mut folders = RecentFolders::load_from(Some(recent.path().join("recent.json")));
        for repository in repositories.iter().rev() {
            folders.record(&canonical(repository.path()));
        }
    }
    (recent, repositories)
}

fn name_of(repository: &TempDir) -> String {
    canonical(repository.path()).file_name().unwrap().to_string_lossy().into_owned()
}

/// `open-repository`「用 ⌃R 打开」: the folder shown here first, the next
/// one highlighted; Enter opens it here.
#[gpui_kit::test]
async fn ctrl_r_opens_a_recent_folder(cx: &mut TestAppContext) {
    let (recent, [a, b, c]) = three_recent(cx);
    let harness = open_window_with_recent(Some(a.path().to_path_buf()), recent, cx);
    harness.wait_for(&[(Changes, "a.txt")], cx).await;
    harness.press("ctrl-r", cx);
    cx.run_until_parked();
    let names = [name_of(&a), name_of(&b), name_of(&c)];
    let shown = harness.shown(cx);
    assert_eq!(shown, [format!("{} [文件夹]", names[0]), names[1].clone(), names[2].clone()]);
    let pick = harness.quick_pick(cx).unwrap();
    pick.read_with(cx, |pick, cx| {
        assert_eq!(pick.placeholder(), "选中以打开(按 Cmd 键强制打开新窗口，或按 Option 键打开同一窗口)");
        assert_eq!(pick.highlighted(cx).as_deref(), Some(names[1].as_str()));
    });
    harness.key("enter", cx);
    harness.wait_for(&[(Changes, "b.txt")], cx).await;
    assert_eq!(harness.root(cx), Some(canonical(b.path())));
}

/// 「在选择框中移除」: the row and the folder go, the picker stays.
#[gpui_kit::test]
async fn removing_from_the_picker(cx: &mut TestAppContext) {
    let (recent, [a, b, c]) = three_recent(cx);
    let harness = open_window_with_recent(None, recent, cx);
    harness.press("ctrl-r", cx);
    cx.run_until_parked();
    harness.key("down", cx);
    harness.key("down", cx);
    harness.click("pick-button-2-0", cx);
    assert!(harness.has_quick_input(cx));
    assert_eq!(harness.shown(cx), [format!("{} [文件夹]", name_of(&a)), name_of(&b)]);
    assert!(!harness.recent(cx).contains(&canonical(c.path())));
}

/// 「按 ⌘ 确认」: a new window shows it; this one stays as it was.
#[gpui_kit::test]
async fn cmd_enter_opens_a_new_window(cx: &mut TestAppContext) {
    let (recent, [_a, b, _c]) = three_recent(cx);
    let harness = open_window_with_recent(None, recent, cx);
    harness.press("ctrl-r", cx);
    cx.run_until_parked();
    harness.key("down", cx);
    harness.key("cmd-enter", cx);
    cx.run_until_parked();
    assert_eq!(cx.update(|cx| cx.windows().len()), 2);
    assert_eq!(harness.root(cx), None);
    let _ = b;
}

/// `open-repository`「从欢迎页移除」: the row's button takes the folder out,
/// the page staying as it is.
#[gpui_kit::test]
async fn removing_from_the_welcome_page(cx: &mut TestAppContext) {
    let (recent, [a, b, _c]) = three_recent(cx);
    let harness = open_window_with_recent(None, recent, cx);
    harness.update(cx, |window, cx| {
        window.render_frame(cx);
        window.hover(("recent-folder", 0usize), cx);
        window.render_frame(cx);
        window.click(("recent-remove", 0usize), cx);
    });
    cx.run_until_parked();
    assert!(!harness.recent(cx).contains(&canonical(a.path())));
    assert_eq!(harness.root(cx), None);
    assert_eq!(harness.label(("recent-folder", 0usize), cx), Some(name_of(&b)));
}
