//! The menu bar (`workbench-layout`「菜单栏」「没有窗口时的菜单」).
use gpui_kit::{OwnedMenu, OwnedMenuItem};

use super::*;

/// A menu's items as written in the spec: a name, `-` for a separator,
/// `name ▸ [...]` for a submenu, `name ✓` when checked.
fn items(menu: &OwnedMenu) -> Vec<String> {
    menu.items
        .iter()
        .map(|item| match item {
            OwnedMenuItem::Separator => "-".to_owned(),
            OwnedMenuItem::Submenu(submenu) => format!("{} ▸ {:?}", submenu.name, items(submenu)),
            OwnedMenuItem::SystemMenu(menu) => format!("{} ▸", menu.name),
            OwnedMenuItem::Action { name, checked: true, .. } => format!("{name} ✓"),
            OwnedMenuItem::Action { name, .. } => name.clone(),
        })
        .collect()
}

fn menus(cx: &mut TestAppContext) -> Vec<(String, Vec<String>)> {
    cx.update(|cx| cx.get_menus())
        .expect("menus set")
        .iter()
        .map(|menu| (menu.name.to_string(), items(menu)))
        .collect()
}

/// The keys an action is bound to, as gpui parses them.
fn keys(action: &dyn Action, cx: &mut TestAppContext) -> Vec<String> {
    cx.update(|cx| {
        cx.key_bindings()
            .borrow()
            .bindings_for_action(action)
            .map(|binding| {
                binding
                    .keystrokes()
                    .iter()
                    .map(|key| key.as_keystroke().unparse(cx.platform_info().os))
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .collect()
    })
}

#[gpui_kit::test]
async fn the_menus_follow_vs_code_s(cx: &mut TestAppContext) {
    let _harness = open_window(None, cx);
    let menus = menus(cx);
    let names: Vec<&str> = menus.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["Whit", "文件", "编辑", "选择", "查看", "转到", "窗口"]);
    let menu = |name: &str| menus.iter().find(|(menu, _)| menu == name).unwrap().1.clone();
    assert_eq!(
        menu("Whit"),
        [
            "关于 Whit", "-", "首选项 ▸ [\"设置\"]", "-", "服务 ▸", "-", "隐藏 Whit", "隐藏其他",
            "全部显示", "-", "退出 Whit",
        ]
    );
    assert_eq!(
        menu("文件"),
        [
            "新建窗口",
            "-",
            "打开...",
            "打开文件夹...",
            "打开最近的文件 ▸ [\"重新打开已关闭的编辑器\", \"-\", \"更多...\", \"-\", \"清除最近打开的…\"]",
            "-",
            "保存",
            "全部保存",
            "-",
            "关闭编辑器",
            "关闭文件夹 [⌘K F]",
            "关闭窗口",
        ]
    );
    assert_eq!(menu("编辑"), ["撤消", "恢复", "-", "剪切", "复制", "粘贴", "-", "在文件中查找", "在文件中替换"]);
    assert_eq!(menu("选择"), ["全选"]);
    assert_eq!(
        menu("查看"),
        ["外观 ▸ [\"主侧边栏\"]", "-", "资源管理器", "搜索", "源代码管理"]
    );
    assert_eq!(menu("转到"), ["切换编辑器 ▸ [\"下一个编辑器\", \"上一个编辑器\"]"]);
    assert_eq!(menu("窗口"), ["最小化", "缩放", "-", "全部置于顶层"]);

    for (action, key) in [
        (Box::new(crate::Hide) as Box<dyn Action>, "cmd-h"),
        (Box::new(crate::HideOthers), "alt-cmd-h"),
        (Box::new(crate::Minimize), "cmd-m"),
        (Box::new(crate::CloseWindow), "shift-cmd-w"),
        (Box::new(crate::CloseFolder), "cmd-k f"),
        (Box::new(crate::SaveAll), "alt-cmd-s"),
        (Box::new(crate::ToggleSideBar), "cmd-b"),
        (Box::new(crate::OpenRecent), "ctrl-r"),
        (Box::new(crate::OpenFileFolder), "cmd-o"),
        (Box::new(crate::FindInFiles), "shift-cmd-f"),
        (Box::new(crate::ReplaceInFiles), "shift-cmd-h"),
        (Box::new(crate::ShowSearch), "shift-cmd-f"),
    ] {
        let key = cx.update(|cx| {
            key.split(' ')
                .map(|part| Keystroke::parse(part).unwrap().unparse(cx.platform_info().os))
                .collect::<Vec<_>>()
                .join(" ")
        });
        let bound = keys(action.as_ref(), cx);
        assert!(bound.contains(&key), "{key}: {bound:?}");
    }
    // VS Code has no key for refreshing, nor on macOS for opening a folder.
    assert!(keys(&Refresh, cx).is_empty());
    assert!(keys(&crate::OpenFolder, cx).is_empty());
}

/// The recent folders show in their submenu, newest first, the path from `~`.
#[gpui_kit::test]
async fn opening_a_folder_lists_it_in_open_recent(cx: &mut TestAppContext) {
    let repository = repository_with_changes(&["a.txt"]);
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.wait_for(&[(Changes, "a.txt")], cx).await;
    let root = canonical(repository.path());
    let shown = crate::recent::display_path(&root, dirs::home_dir().as_deref());
    let file = menus(cx).into_iter().find(|(name, _)| name == "文件").unwrap().1;
    let open_recent = file.iter().find(|item| item.starts_with("打开最近的文件")).unwrap();
    assert!(
        open_recent.contains(&format!("\"重新打开已关闭的编辑器\", \"-\", {shown:?}, \"-\", \"更多...\"")),
        "{open_recent}"
    );
}

/// Actions that cannot act are not listened for, so the menus show them as
/// unavailable; and a window's own listener answers before the app's.
#[gpui_kit::test]
async fn what_cannot_act_is_unavailable(cx: &mut TestAppContext) {
    let harness = open_window(None, cx);
    let available = |action: &dyn Action, harness: &Harness, cx: &mut TestAppContext| {
        harness.update(cx, |window, cx| {
            window.render_frame(cx);
            window.is_action_available(action, cx)
        })
    };
    assert!(!available(&CloseFolder, &harness, cx));
    assert!(!available(&crate::Save, &harness, cx));
    assert!(!available(&crate::CloseActiveTab, &harness, cx));
    assert!(available(&crate::Minimize, &harness, cx));

    let repository = repository_with_changes(&["a.txt"]);
    let view = harness.view.clone();
    let folder = repository.path().to_path_buf();
    harness.update(cx, |window, cx| view.update(cx, |view, cx| view.open_folder(folder, window, cx)));
    harness.wait_for(&[(Changes, "a.txt")], cx).await;
    assert!(available(&CloseFolder, &harness, cx));

    // The window's About answers; the app's, which opens a window for it,
    // does not run too.
    harness.update(cx, |window, cx| window.dispatch_action(Box::new(crate::About), cx));
    cx.run_until_parked();
    assert!(cx.has_pending_prompt());
    assert_eq!(cx.update(|cx| cx.windows().len()), 1);
    cx.simulate_prompt_answer("确定");
}

/// `open-repository`「从菜单打开最近的文件夹」.
#[gpui_kit::test]
async fn a_recent_folder_from_the_menu_opens_here(cx: &mut TestAppContext) {
    let harness = open_window(None, cx);
    let repository = repository_with_changes(&["a.txt"]);
    let path = canonical(repository.path());
    harness.update(cx, |window, cx| {
        window.dispatch_action(Box::new(crate::OpenRecentFolder { path }), cx)
    });
    harness.wait_for(&[(Changes, "a.txt")], cx).await;
    assert_eq!(cx.update(|cx| cx.windows().len()), 1);
}

/// `open-repository`「清除最近打开」: asked first, then the list is empty
/// and the submenu keeps its other items.
#[gpui_kit::test]
async fn clearing_the_recent_folders(cx: &mut TestAppContext) {
    let repository = repository_with_changes(&["a.txt"]);
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.wait_for(&[(Changes, "a.txt")], cx).await;
    harness.update(cx, |window, cx| window.dispatch_action(Box::new(crate::ClearRecent), cx));
    cx.run_until_parked();
    assert_eq!(
        cx.pending_prompt(),
        Some(("是否要清除最近打开的所有文件和工作区?".to_owned(), "此操作不可逆!".to_owned()))
    );
    cx.simulate_prompt_answer("清除");
    cx.run_until_parked();
    assert!(harness.recent(cx).is_empty());
    let file = menus(cx).into_iter().find(|(name, _)| name == "文件").unwrap().1;
    assert!(file.contains(
        &"打开最近的文件 ▸ [\"重新打开已关闭的编辑器\", \"-\", \"更多...\", \"-\", \"清除最近打开的…\"]".to_owned()
    ));
}
