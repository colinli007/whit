//! The macOS menu bar as VS Code 1.117 lays it out (`workbench-layout`「菜单
//! 栏」), with only what Whit does. One function builds all of it from the
//! two things it shows: the recent folders, and whether the active window's
//! side bar is shown, for the check of 「主侧边栏」. It is set again when
//! either changes, after Zed's `app_menus` (`crates/zed/src/zed/app_menus.rs`),
//! rewritten for VS Code's menus.
use gpui_kit::component::input::{Copy, Cut, Paste, Redo, SelectAll, Undo};
use gpui_kit::*;

use crate::{
    APP_NAME, About, BringAllToFront, ClearRecent, CloseActiveTab, CloseFolder, CloseWindow,
    FindInFiles, Hide,
    HideOthers, Minimize, NewWindow, NextTab, OpenFileFolder, OpenFolder, OpenRecent, OpenRecentFolder,
    OpenSettings, PreviousTab, Quit, RecentFolders, ReopenClosedTab, ReplaceInFiles, Save, SaveAll, ShowAll,
    ShowExplorer, ShowSearch, ShowSourceControl, ToggleSideBar, Zoom, recent,
};

/// How many recent folders the 「打开最近的文件」 submenu lists, VS Code's
/// `MAX_MENU_RECENT_ENTRIES`.
const RECENT_IN_MENU: usize = 10;

/// What the menus show of the active window.
#[derive(Default)]
pub struct MenuState {
    side_bar_visible: bool,
}

impl Global for MenuState {}

/// The menu AppKit lists the windows in, as VS Code's `role: "window"`.
const WINDOW_MENU: &str = "窗口";

/// Sets the menus anew from the state they show.
pub fn refresh(cx: &mut App) {
    let menus = app_menus(cx);
    cx.set_menus(menus);
    make_windows_menu();
}

/// Tells AppKit that 「窗口」 is the windows menu, as VS Code's `role:
/// "window"` does, and hands its items to AppKit as VS Code's roles do
/// (`minimize`, `zoom`, `front`): AppKit then fills it as in VS Code, with
/// its alternates (全部最小化 and the like), its arranging items and the
/// open windows. gpui does the first only for a menu named "Window"
/// (`create_menu_bar`) and has no selectors for the others; their gpui
/// actions only build the items, and ⌘M's binding.
fn make_windows_menu() {
    use objc2::{msg_send, runtime::AnyObject};
    use objc2_foundation::NSString;

    #[link(name = "AppKit", kind = "framework")]
    unsafe extern "C" {
        static NSApp: *mut AnyObject;
    }
    // SAFETY: `NSApp` is AppKit's application, null until one is made, as on
    // gpui's test platforms; the messages are NSApplication's and NSMenu's.
    unsafe {
        let app = NSApp;
        if app.is_null() {
            return;
        }
        let bar: *mut AnyObject = msg_send![app, mainMenu];
        if bar.is_null() {
            return;
        }
        let item: *mut AnyObject = msg_send![bar, itemWithTitle: &*NSString::from_str(WINDOW_MENU)];
        if item.is_null() {
            return;
        }
        let menu: *mut AnyObject = msg_send![item, submenu];
        // AppKit sends these to the key window itself.
        for (title, action) in [
            ("最小化", objc2::sel!(performMiniaturize:)),
            ("缩放", objc2::sel!(performZoom:)),
            ("全部置于顶层", objc2::sel!(arrangeInFront:)),
        ] {
            let item: *mut AnyObject = msg_send![menu, itemWithTitle: &*NSString::from_str(title)];
            let _: () = msg_send![item, setAction: action];
            let _: () = msg_send![item, setTarget: std::ptr::null_mut::<AnyObject>()];
        }
        let _: () = msg_send![app, setWindowsMenu: menu];
    }
}

/// The active window's side bar shows or not: the check follows.
pub fn set_side_bar_visible(visible: bool, cx: &mut App) {
    let state = cx.default_global::<MenuState>();
    if state.side_bar_visible != visible {
        state.side_bar_visible = visible;
        refresh(cx);
    }
}

pub fn app_menus(cx: &App) -> Vec<Menu> {
    let side_bar_visible = cx.try_global::<MenuState>().is_some_and(|state| state.side_bar_visible);
    let recent: Vec<_> = cx
        .try_global::<RecentFolders>()
        .map(|recent| recent.folders().iter().take(RECENT_IN_MENU).cloned().collect())
        .unwrap_or_default();
    let home = dirs::home_dir();
    let mut open_recent = vec![
        MenuItem::action("重新打开已关闭的编辑器", ReopenClosedTab),
        MenuItem::separator(),
    ];
    open_recent.extend(recent.iter().map(|folder| {
        MenuItem::action(
            recent::display_path(folder, home.as_deref()),
            OpenRecentFolder { path: folder.clone() },
        )
    }));
    if !recent.is_empty() {
        open_recent.push(MenuItem::separator());
    }
    open_recent.extend([
        MenuItem::action("更多...", OpenRecent),
        MenuItem::separator(),
        MenuItem::action("清除最近打开的…", ClearRecent),
    ]);
    vec![
        Menu::new(APP_NAME).items([
            MenuItem::action(format!("关于 {APP_NAME}"), About),
            MenuItem::separator(),
            MenuItem::submenu(Menu::new("首选项").items([MenuItem::action("设置", OpenSettings)])),
            MenuItem::separator(),
            MenuItem::os_submenu("服务", SystemMenuType::Services),
            MenuItem::separator(),
            MenuItem::action(format!("隐藏 {APP_NAME}"), Hide),
            MenuItem::action("隐藏其他", HideOthers),
            MenuItem::action("全部显示", ShowAll),
            MenuItem::separator(),
            MenuItem::action(format!("退出 {APP_NAME}"), Quit),
        ]),
        Menu::new("文件").items([
            MenuItem::action("新建窗口", NewWindow),
            MenuItem::separator(),
            MenuItem::action("打开...", OpenFileFolder),
            MenuItem::action("打开文件夹...", OpenFolder),
            MenuItem::submenu(Menu::new("打开最近的文件").items(open_recent)),
            MenuItem::separator(),
            MenuItem::action("保存", Save),
            MenuItem::action("全部保存", SaveAll),
            MenuItem::separator(),
            MenuItem::action("关闭编辑器", CloseActiveTab),
            // A chord has no key equivalent in a native menu; VS Code's
            // `withKeybinding` writes it after the name instead.
            MenuItem::action(format!("{} [{}]", "关闭文件夹", "⌘K F"), CloseFolder),
            MenuItem::action("关闭窗口", CloseWindow),
        ]),
        Menu::new("编辑").items([
            MenuItem::os_action("撤消", Undo, OsAction::Undo),
            MenuItem::os_action("恢复", Redo, OsAction::Redo),
            MenuItem::separator(),
            MenuItem::os_action("剪切", Cut, OsAction::Cut),
            MenuItem::os_action("复制", Copy, OsAction::Copy),
            MenuItem::os_action("粘贴", Paste, OsAction::Paste),
            MenuItem::separator(),
            MenuItem::action("在文件中查找", FindInFiles),
            MenuItem::action("在文件中替换", ReplaceInFiles),
        ]),
        Menu::new("选择").items([MenuItem::os_action("全选", SelectAll, OsAction::SelectAll)]),
        Menu::new("查看").items([
            MenuItem::submenu(Menu::new("外观").items([
                MenuItem::action("主侧边栏", ToggleSideBar).checked(side_bar_visible),
            ])),
            MenuItem::separator(),
            MenuItem::action("资源管理器", ShowExplorer),
            MenuItem::action("搜索", ShowSearch),
            MenuItem::action("源代码管理", ShowSourceControl),
        ]),
        Menu::new("转到").items([MenuItem::submenu(Menu::new("切换编辑器").items([
            MenuItem::action("下一个编辑器", NextTab),
            MenuItem::action("上一个编辑器", PreviousTab),
        ]))]),
        Menu::new(WINDOW_MENU).items([
            MenuItem::action("最小化", Minimize),
            MenuItem::action("缩放", Zoom),
            MenuItem::separator(),
            MenuItem::action("全部置于顶层", BringAllToFront),
        ]),
    ]
}

