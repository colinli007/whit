//! Hiding the side bar and moving the keyboard (`workbench-layout`「侧栏的显示
//! 与隐藏」「聚焦侧栏与编辑区」, `explorer`「活动栏与侧栏视图」).
use gpui_kit::OwnedMenuItem;

use super::*;
use crate::settings::ActivityBarLocation;

impl Harness {
    fn side_bar_shown(&self, cx: &mut TestAppContext) -> bool {
        self.update(cx, |window, cx| {
            window.render_frame(cx);
            window.try_find("side-bar").is_some()
        })
    }

    fn side_bar_width(&self, cx: &mut TestAppContext) -> Pixels {
        self.view.read_with(cx, |view, cx| view.side_bar_layout.read(cx).sizes()[0])
    }

    fn view_shown(&self, cx: &mut TestAppContext) -> SideView {
        self.view.read_with(cx, |view, _| view.repository.as_ref().unwrap().side_view)
    }
}

/// Whether 「查看 → 外观 → 主侧边栏」 is checked.
fn side_bar_checked(cx: &mut TestAppContext) -> bool {
    let menus = cx.update(|cx| cx.get_menus()).expect("menus");
    let view = menus.iter().find(|menu| menu.name == "查看").unwrap();
    let OwnedMenuItem::Submenu(appearance) = &view.items[0] else {
        panic!("外观 first")
    };
    matches!(appearance.items[0], OwnedMenuItem::Action { checked: true, .. })
}

async fn with_a_file(cx: &mut TestAppContext) -> (TempDir, Harness) {
    let repository = repository_with_changes(&["a.txt"]);
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.wait_for(&[(Changes, "a.txt")], cx).await;
    harness.update(cx, |window, _| window.activate_window());
    harness.open_file("a.txt", cx);
    (repository, harness)
}

/// 「隐藏侧栏」「再次显示」「主侧边栏的勾选」.
#[gpui_kit::test]
async fn cmd_b_hides_and_shows_the_side_bar(cx: &mut TestAppContext) {
    let (_repository, harness) = with_a_file(cx).await;
    harness.press("cmd-shift-e", cx);
    assert!(harness.explorer_focused(cx));
    let width = harness.side_bar_width(cx);
    assert!(side_bar_checked(cx));

    harness.press("cmd-b", cx);
    assert!(!harness.side_bar_shown(cx));
    assert!(harness.file_focused("a.txt", cx), "the keyboard goes to the editor");
    assert!(!side_bar_checked(cx));

    harness.press("cmd-b", cx);
    assert!(harness.side_bar_shown(cx));
    assert_eq!(harness.view_shown(cx), SideView::Explorer);
    assert_eq!(harness.side_bar_width(cx), width);
    assert!(side_bar_checked(cx));
}

/// 「用快捷键切换视图时显示侧栏」.
#[gpui_kit::test]
async fn a_view_s_key_shows_the_side_bar(cx: &mut TestAppContext) {
    let (_repository, harness) = with_a_file(cx).await;
    harness.press("cmd-b", cx);
    harness.press("ctrl-shift-g", cx);
    assert!(harness.side_bar_shown(cx));
    assert_eq!(harness.view_shown(cx), SideView::SourceControl);
}

/// 「⌘0 聚焦资源管理器」「⌘1 回到编辑器」.
#[gpui_kit::test]
async fn cmd_0_and_cmd_1_move_the_keyboard(cx: &mut TestAppContext) {
    let (_repository, harness) = with_a_file(cx).await;
    harness.press("cmd-shift-e", cx);
    harness.press("cmd-1", cx);
    assert!(harness.file_focused("a.txt", cx));
    harness.press("cmd-0", cx);
    assert!(harness.explorer_focused(cx));
    // Hidden, ⌘0 shows it first.
    harness.press("cmd-b", cx);
    harness.press("cmd-0", cx);
    assert!(harness.side_bar_shown(cx));
    assert!(harness.explorer_focused(cx));
}

/// 「点击当前视图的图标收起侧栏」「侧栏隐藏时点击另一个图标」.
#[gpui_kit::test]
async fn the_active_icon_toggles_the_side_bar(cx: &mut TestAppContext) {
    let (_repository, harness) = with_a_file(cx).await;
    harness.click("activity-scm", cx);
    assert!(!harness.side_bar_shown(cx));
    harness.update(cx, |window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("activity-scm").selected(), Some(false), "no view marked");
    });
    harness.click("activity-scm", cx);
    assert!(harness.side_bar_shown(cx));

    harness.click("activity-scm", cx);
    harness.click("activity-explorer", cx);
    assert!(harness.side_bar_shown(cx));
    assert_eq!(harness.view_shown(cx), SideView::Explorer);
}

/// 「顶部活动栏点击当前图标」.
#[gpui_kit::test]
async fn the_active_icon_on_top_does_nothing(cx: &mut TestAppContext) {
    let (_repository, harness) = with_a_file(cx).await;
    harness.write_settings("{ \"workbench.activityBar.location\": \"top\" }", cx);
    harness.click("activity-scm", cx);
    assert!(harness.side_bar_shown(cx));
    assert_eq!(cx.update(|cx| SettingsStore::global(cx).values().activity_bar_location), ActivityBarLocation::Top);
}
