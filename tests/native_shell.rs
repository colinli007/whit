//! What AppKit itself is handed: the menu bar, the Dock icon's menu, what a
//! Dock click with no window does, and the window state written as the last
//! window closes. The other tests run on platforms that keep none of these
//! (gpui's test platform records the menus, the visual one drops them), so
//! this target runs the real `NSApplication` and reads them back from it.
//!
//! Nothing is clicked or typed: the menus are read, and the Dock's calls are
//! made the way the Dock makes them, to the application delegate. The one
//! window is transparent and lets the pointer through. Like `visual`, it
//! needs the main thread, so it has its own `main`:
//!
//! ```sh
//! cargo test --features visual-tests --test native_shell
//! ```
use std::{cell::Cell, panic::AssertUnwindSafe, path::Path, process::Command, rc::Rc, time::Duration};

use gpui_kit::*;
use objc2::{
    class, msg_send,
    runtime::{AnyObject, Bool, Sel},
    sel,
};
use objc2_foundation::NSString;
use whit::{AppAssets, RecentFolders, ScmState, SessionStore, SettingsStore, Workbench};

/// `NSEventModifierFlags` bits.
const SHIFT: usize = 1 << 17;
const CONTROL: usize = 1 << 18;
const OPTION: usize = 1 << 19;
const COMMAND: usize = 1 << 20;

fn main() {
    whit::git_editor::exit_if_run_by_git();
    if !in_bundle() {
        relaunch_in_bundle();
    }
    let home = tempfile::tempdir().expect("temporary directory");
    let state = home.path().to_path_buf();
    let reopened = Rc::new(Cell::new(0));
    let app = gpui_kit::application().with_assets(AppAssets);
    app.on_reopen({
        let reopened = reopened.clone();
        move |_| reopened.set(reopened.get() + 1)
    });
    app.run(move |cx| {
        // Whit quitting by itself, as on its last window closing, fails the run.
        cx.on_app_quit(|_| async {
            eprintln!("native_shell: the app quit by itself");
            std::process::exit(1);
        })
        .detach();
        whit::init(cx);
        cx.set_global(SettingsStore::load_from(Some(state.join("settings.json"))));
        cx.set_global(RecentFolders::load_from(Some(state.join("recent.json"))));
        cx.set_global(ScmState::load_from(Some(state.join("scm.json"))));
        cx.set_global(SessionStore::load_from(Some(state.clone())));
        whit::install_app_handlers(cx);

        if let Err(panic) = std::panic::catch_unwind(AssertUnwindSafe(|| {
            the_menu_bar();
            the_dock_menu();
        })) {
            fail(panic);
        }
        let handle = open_off_screen(cx);
        cx.spawn(async move |cx| {
            let checks = async {
                the_window_menu(cx).await;
                the_window_for_a_file(handle, cx).await;
                the_last_window(handle, &state, &reopened, cx).await;
            };
            match futures_lite::FutureExt::catch_unwind(AssertUnwindSafe(checks)).await {
                Ok(()) => {
                    println!("native_shell: passed");
                    std::process::exit(0);
                }
                Err(panic) => fail(panic),
            }
        })
        .detach();
    });
}

fn in_bundle() -> bool {
    let exe = std::env::current_exe().expect("this executable");
    let mut dirs = exe.ancestors().skip(1).filter_map(Path::file_name);
    dirs.next().is_some_and(|dir| dir == "MacOS") && dirs.next().is_some_and(|dir| dir == "Contents")
}

/// AppKit draws its own items (自动填充, the window menu's arranging items)
/// in the languages of the main bundle, which an executable alone does not
/// have: the test runs again inside one carrying Whit's `Info.plist`.
fn relaunch_in_bundle() -> ! {
    let exe = std::env::current_exe().expect("this executable");
    let dir = tempfile::tempdir().expect("temporary directory");
    let contents = dir.path().join("Whit.app/Contents");
    std::fs::create_dir_all(contents.join("MacOS")).expect("the bundle");
    let inner = contents.join("MacOS/native_shell");
    std::fs::hard_link(&exe, &inner)
        .or_else(|_| std::fs::copy(&exe, &inner).map(drop))
        .expect("the executable in the bundle");
    let whit = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/Info.plist"))
        .expect("Whit's Info.plist");
    let keys = "<key>CFBundleExecutable</key><string>native_shell</string>\
        <key>CFBundleIdentifier</key><string>whit.native-shell-test</string>\
        <key>CFBundlePackageType</key><string>APPL</string>";
    std::fs::write(contents.join("Info.plist"), whit.replacen("<dict>", &format!("<dict>{keys}"), 1))
        .expect("the bundle's Info.plist");
    let status = Command::new(&inner).status().expect("run inside the bundle");
    std::process::exit(status.code().unwrap_or(1));
}

/// Whether AppKit speaks Chinese here: the bundle's language for this
/// machine's, as it picks it.
fn in_chinese() -> bool {
    unsafe {
        let bundle: *mut AnyObject = msg_send![class!(NSBundle), mainBundle];
        let languages: *mut AnyObject = msg_send![bundle, preferredLocalizations];
        let first: *mut NSString = msg_send![languages, firstObject];
        string(first).starts_with("zh")
    }
}

fn fail(panic: Box<dyn std::any::Any + Send>) -> ! {
    let message = panic
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| panic.downcast_ref::<&str>().copied())
        .unwrap_or("panicked");
    eprintln!("native_shell: {message}");
    std::process::exit(1);
}

fn app() -> *mut AnyObject {
    unsafe { msg_send![class!(NSApplication), sharedApplication] }
}

fn string(value: *mut NSString) -> String {
    unsafe { value.as_ref() }.map(NSString::to_string).unwrap_or_default()
}

/// An item as the menu bar shows it: its title, then its key equivalent in
/// the menu's own notation (`⇧⌘W`), then `→ selector` for one AppKit sends
/// itself rather than handing to gpui.
fn describe(item: *mut AnyObject) -> String {
    unsafe {
        let separator: bool = msg_send![item, isSeparatorItem];
        if separator {
            return "-".into();
        }
        let mut text = string(msg_send![item, title]);
        let submenu: *mut AnyObject = msg_send![item, submenu];
        if !submenu.is_null() {
            return format!("{text} ▸ [{}]", items(submenu).join(", "));
        }
        let key = string(msg_send![item, keyEquivalent]);
        if !key.is_empty() {
            let mask: usize = msg_send![item, keyEquivalentModifierMask];
            text.push(' ');
            for (flag, glyph) in [(CONTROL, '⌃'), (OPTION, '⌥'), (SHIFT, '⇧'), (COMMAND, '⌘')] {
                if mask & flag != 0 {
                    text.push(glyph);
                }
            }
            text.extend(key.chars().map(|key| match key as u32 {
                0xF702 => '←',
                0xF703 => '→',
                _ => key.to_ascii_uppercase(),
            }));
        }
        let action: Option<Sel> = msg_send![item, action];
        if let Some(action) = action.filter(|action| *action != sel!(handleGPUIMenuItem:)) {
            text.push_str(" → ");
            text.push_str(&action.name().to_string_lossy());
        }
        text
    }
}

fn items(menu: *mut AnyObject) -> Vec<String> {
    unsafe {
        let count: isize = msg_send![menu, numberOfItems];
        (0..count)
            .map(|ix| describe(msg_send![menu, itemAtIndex: ix]))
            .collect()
    }
}

/// The menu bar as AppKit has it, each item's key as its menu shows it.
/// Those are what VS Code's menus show, and the four AppKit sends to the
/// text under the pointer's focus (the Open panel's ⇧⌘G path field among
/// them, which no gpui view reaches) must carry their keys, or ⌘V there
/// does nothing.
fn the_menu_bar() {
    let menu: *mut AnyObject = unsafe { msg_send![app(), mainMenu] };
    assert!(!menu.is_null(), "no menu bar");
    let mut menus = items(menu);
    // AppKit appends AutoFill, Dictation and Emoji & Symbols to the edit
    // menu, as it does to VS Code's, in the bundle's language.
    let edit = &mut menus[2];
    let ours = "在文件中替换 ⇧⌘H";
    let appended = edit.find(ours).map(|start| edit.split_off(start + ours.len()));
    let appended = appended.expect("our edit items");
    assert!(appended.contains("startDictation:") && appended.contains("orderFrontCharacterPalette:"), "{appended}");
    if in_chinese() {
        for title in ["自动填充", "开始听写…", "表情与符号"] {
            assert!(appended.contains(title), "{title} in {appended}");
        }
    }
    edit.push(']');
    let expected = [
        "Whit ▸ [关于 Whit, -, 首选项 ▸ [设置 ⌘,], -, 服务 ▸ [], -, 隐藏 Whit ⌘H, 隐藏其他 ⌥⌘H, 全部显示, -, 退出 Whit ⌘Q]",
        "文件 ▸ [新建窗口 ⇧⌘N, -, 打开... ⌘O, 打开文件夹..., 打开最近的文件 ▸ [重新打开已关闭的编辑器 ⇧⌘T, -, 更多... ⌃R, -, 清除最近打开的…], -, 保存 ⌘S, 全部保存 ⌥⌘S, -, 关闭编辑器 ⌘W, 关闭文件夹 [⌘K F], 关闭窗口 ⇧⌘W]",
        "编辑 ▸ [撤消 ⌘Z, 恢复 ⇧⌘Z, -, 剪切 ⌘X → cut:, 复制 ⌘C → copy:, 粘贴 ⌘V → paste:, -, 在文件中查找 ⇧⌘F, 在文件中替换 ⇧⌘H]",
        "选择 ▸ [全选 ⌘A → selectAll:]",
        "查看 ▸ [外观 ▸ [主侧边栏 ⌘B], -, 资源管理器 ⇧⌘E, 搜索 ⇧⌘F, 源代码管理 ⌃⇧G]",
        "转到 ▸ [切换编辑器 ▸ [下一个编辑器 ⌥⌘→, 上一个编辑器 ⌥⌘←]]",
        "窗口 ▸ [最小化 ⌘M → performMiniaturize:, 缩放 → performZoom:, -, 全部置于顶层 → arrangeInFront:]",
    ];
    let shown: Vec<&str> = menus.iter().map(String::as_str).collect();
    assert_eq!(shown, expected, "the menu bar");
}

/// What the Dock asks the delegate for on a right click. The Dock shows
/// no keys, so only the titles count.
fn the_dock_menu() {
    unsafe {
        let delegate: *mut AnyObject = msg_send![app(), delegate];
        let menu: *mut AnyObject = msg_send![delegate, applicationDockMenu: app()];
        assert!(!menu.is_null(), "no Dock menu");
        let count: isize = msg_send![menu, numberOfItems];
        let titles: Vec<String> = (0..count)
            .map(|ix| {
                let item: *mut AnyObject = msg_send![menu, itemAtIndex: ix];
                string(msg_send![item, title])
            })
            .collect();
        assert_eq!(titles, ["新建窗口"], "the Dock menu");
    }
}

/// 「窗口」 is AppKit's windows menu, which lists the window; and filled as
/// AppKit fills it when it is read, the arranging items of VS Code's are
/// there, in order. AppKit adds those only when the menu is opened or read
/// through accessibility, so that part asks System Events to read it, and
/// is skipped where this process may not.
async fn the_window_menu(cx: &mut AsyncApp) {
    let menu: *mut AnyObject = unsafe { msg_send![app(), windowsMenu] };
    assert!(!menu.is_null(), "a windows menu");
    let title: *mut NSString = unsafe { msg_send![menu, title] };
    assert_eq!(string(title), "窗口");
    assert_eq!(items(menu).last().map(String::as_str), Some("Whit → makeKeyAndOrderFront:"));

    let script = format!(
        "Application('System Events').processes.whose({{unixId: {}}})[0]\
         .menuBars[0].menuBarItems.byName('窗口').menus[0].menuItems.name()",
        std::process::id()
    );
    let read = cx
        .background_executor()
        .spawn(async move { Command::new("osascript").args(["-l", "JavaScript", "-e", &script]).output() })
        .await
        .expect("osascript");
    if !read.status.success() {
        eprintln!(
            "native_shell: the window menu's AppKit items not read ({})",
            String::from_utf8_lossy(&read.stderr).trim()
        );
        return;
    }
    let shown = items(menu);
    for action in ["miniaturizeAll:", "zoomAll:", "_zoomFill:", "_zoomCenter:", "alternateArrangeInFront:"] {
        assert!(shown.iter().any(|item| item.ends_with(action)), "{action} in {shown:?}");
    }
    if in_chinese() {
        // VS Code's, less its 「切换窗口…」 and the move to another display
        // that AppKit offers with more than one.
        let titles: Vec<String> = shown
            .iter()
            .map(|item| item.split([' ', '▸']).next().unwrap_or_default().to_owned())
            .filter(|title| !title.starts_with("移到"))
            .collect();
        let mut titles = titles;
        titles.dedup_by(|a, b| a == "-" && b == "-");
        assert_eq!(
            titles,
            [
                "最小化", "全部最小化", "缩放", "全部缩放", "填充", "居中", "-", "移动与调整大小", "全屏幕拼贴",
                "-", "从组中移除窗口", "-", "全部置于顶层", "排在前面", "-", "Whit",
            ],
        );
    }
}

fn native_windows() -> Vec<*mut AnyObject> {
    unsafe {
        let windows: *mut AnyObject = msg_send![app(), windows];
        let count: usize = msg_send![windows, count];
        (0..count).map(|ix| msg_send![windows, objectAtIndex: ix]).collect()
    }
}

fn is_minimized(window: *mut AnyObject) -> bool {
    unsafe { msg_send![window, isMiniaturized] }
}

/// A file from outside every repository, with another app active, as when a
/// terminal runs `open -a Whit <file>`: it opens in the window stacked on
/// top, not the last opened, and with every window minimized it opens no
/// other but brings one back.
async fn the_window_for_a_file(first: AnyWindowHandle, cx: &mut AsyncApp) {
    let settle = |cx: &mut AsyncApp| cx.background_executor().timer(Duration::from_millis(1200));
    let folder = tempfile::tempdir().expect("temporary directory");
    let folder = folder.path().canonicalize().expect("its real path");
    let file = |name: &str| {
        let path = folder.join(name);
        std::fs::write(&path, "text\n").expect("write the file");
        format!("file://{}", path.display())
    };
    let title = |handle: AnyWindowHandle, cx: &mut AsyncApp| {
        // The title is set as the window draws, which one unseen does not.
        handle
            .update(cx, |_, window, cx| {
                window.draw(cx).clear(cx);
                window.window_title()
            })
            .expect("the window is open")
    };
    // `open_url` activates the app; one that may not be active takes
    // nothing from whoever is at the keyboard.
    let policy = |policy: isize| unsafe {
        let _: Bool = msg_send![app(), setActivationPolicy: policy];
    };
    const REGULAR: isize = 0;
    const PROHIBITED: isize = 2;

    let front = native_windows()[0];
    let second = cx.update(open_off_screen);
    policy(PROHIBITED);
    let _: () = unsafe { msg_send![front, orderFront: std::ptr::null_mut::<AnyObject>()] };
    settle(cx).await;
    let active: bool = unsafe { msg_send![app(), isActive] };
    assert!(!active, "another app is active");
    assert_eq!(cx.update(|cx| cx.window_stack()), Some(vec![first, second]), "the stacking order");
    let url = file("stacked.txt");
    cx.update(|cx| Workbench::open_url(&url, cx));
    settle(cx).await;
    assert!(title(first, cx).contains("stacked.txt"), "in the window on top: {}", title(first, cx));

    for window in native_windows() {
        let _: () = unsafe { msg_send![window, miniaturize: std::ptr::null_mut::<AnyObject>()] };
    }
    settle(cx).await;
    assert!(native_windows().into_iter().all(is_minimized), "minimized");
    assert_eq!(cx.update(|cx| cx.window_stack()).map(|stack| stack.len()), Some(2), "still in the stacking order");
    let url = file("minimized.txt");
    cx.update(|cx| Workbench::open_url(&url, cx));
    settle(cx).await;
    assert_eq!(cx.update(|cx| cx.windows().len()), 2, "no other window");
    let shown = [first, second].into_iter().filter(|handle| title(*handle, cx).contains("minimized.txt")).count();
    assert_eq!(shown, 1, "opened in one of them");
    assert_eq!(native_windows().into_iter().filter(|window| !is_minimized(*window)).count(), 1, "which came back");

    // Back to the one window the other checks know.
    policy(REGULAR);
    second.update(cx, |_, window, _| window.remove_window()).expect("the second window is open");
    let _: () = unsafe { msg_send![front, deminiaturize: std::ptr::null_mut::<AnyObject>()] };
    settle(cx).await;
}

/// The window, on screen only as far as AppKit is concerned: transparent,
/// letting the pointer through, and never key. A window never shown has no
/// frame to read, and one shown far off every display AppKit pulls back
/// onto one, so it is shown where AppKit puts it, invisibly.
fn open_off_screen(cx: &mut App) -> AnyWindowHandle {
    let handle = gpui_kit::open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(-10000.), px(-10000.)),
                size: size(px(1280.), px(800.)),
            })),
            focus: false,
            show: false,
            ..Default::default()
        },
        cx,
        |window, cx| cx.new(|cx| Workbench::new(None, window, cx)),
    )
    .expect("open the off-screen window")
    .0;
    unsafe {
        let window = *native_windows().last().expect("the window");
        let _: () = msg_send![window, setAlphaValue: 0.0f64];
        let _: () = msg_send![window, setIgnoresMouseEvents: Bool::YES];
        let _: () = msg_send![window, orderFront: std::ptr::null_mut::<AnyObject>()];
    }
    handle
}

/// ⇧⌘W on the only window: Whit keeps running with none, the window's place
/// is kept to reopen at the next launch in the size it opened with (gpui
/// reports the frame, title bar included, but opens with what is under it),
/// and a Dock click then asks for a window, which it does not while one
/// shows.
async fn the_last_window(handle: AnyWindowHandle, state: &Path, reopened: &Cell<u32>, cx: &mut AsyncApp) {
    let timer = |cx: &mut AsyncApp| cx.background_executor().timer(Duration::from_millis(200));
    timer(cx).await;
    unsafe {
        let delegate: *mut AnyObject = msg_send![app(), delegate];
        let reopen = |visible: bool| -> bool {
            let visible = Bool::new(visible);
            let handled: Bool =
                msg_send![delegate, applicationShouldHandleReopen: app(), hasVisibleWindows: visible];
            handled.as_bool()
        };
        assert!(reopen(true));
        assert_eq!(reopened.get(), 0, "a Dock click with a window shown opens none");

        handle
            .update(cx, |_, window, cx| window.dispatch_action(Box::new(whit::CloseWindow), cx))
            .expect("the window is open");
        timer(cx).await;
        assert!(cx.update(|cx| cx.windows().is_empty()), "the window closed");
        let quits: bool = msg_send![
            delegate,
            respondsToSelector: sel!(applicationShouldTerminateAfterLastWindowClosed:)
        ];
        assert!(!quits, "AppKit's default, keep running, holds");

        assert!(reopen(false));
        assert_eq!(reopened.get(), 1, "a Dock click with no window asks for one");
    }

    let saved = std::fs::read_to_string(state.join("windows.json")).expect("windows.json written");
    let saved: serde_json::Value = serde_json::from_str(&saved).expect("windows.json is JSON");
    let bounds = &saved["last_closed"]["bounds"];
    assert_eq!(bounds["state"], "windowed", "{saved}");
    assert_eq!((bounds["width"].as_f64(), bounds["height"].as_f64()), (Some(1280.), Some(800.)), "{saved}");
    assert!(saved["windows"].as_array().is_none_or(Vec::is_empty), "{saved}");
    let displays = cx.update(|cx| cx.displays());
    assert!(!displays.is_empty());
    for display in displays {
        let uuid = display.uuid().expect("a display's UUID, which restoring matches on");
        assert!(!uuid.is_nil());
    }
}
