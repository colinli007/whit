//! Showing and hiding the side bar, and moving the keyboard between it and
//! the editor (`workbench-layout`「侧栏的显示与隐藏」「聚焦侧栏与编辑区」,
//! `explorer`「活动栏与侧栏视图」).
use gpui_kit::*;

use super::{SideView, Workbench};
use crate::{FocusEditor, FocusSideBar, ShowExplorer, ShowSearch, ShowSourceControl, ToggleSideBar, settings::ActivityBarLocation};

impl Workbench {
    /// Whether this window shows a side bar: a repository's, not hidden.
    pub(super) fn side_bar_shown(&self) -> bool {
        self.repository.as_ref().is_some_and(|repository| repository.side_bar_visible)
    }

    /// Gives the menus this window's side bar when it is the active window:
    /// after a repository opens or is left here.
    pub(super) fn sync_menu_check(&self, window: &Window, cx: &mut App) {
        if window.is_window_active() {
            crate::app_menus::set_side_bar_visible(self.side_bar_shown(), cx);
        }
    }

    /// Shows or hides the side bar; the menus' check follows. Hidden, it
    /// hands the keyboard to the editor, as VS Code's `setSideBarHidden`
    /// does with `focusPanelOrEditor`.
    fn set_side_bar_visible(&mut self, visible: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(repository) = self.repository.as_mut() else {
            return;
        };
        if repository.side_bar_visible == visible {
            return;
        }
        repository.side_bar_visible = visible;
        if !visible {
            self.focus_active_tab(window, cx);
        }
        crate::app_menus::set_side_bar_visible(visible, cx);
        self.sync_search_visible(cx);
        cx.notify();
    }

    /// ⌘B, 「查看 → 外观 → 主侧边栏」.
    pub(super) fn toggle_side_bar(&mut self, _: &ToggleSideBar, window: &mut Window, cx: &mut Context<Self>) {
        let visible = self.side_bar_shown();
        self.set_side_bar_visible(!visible, window, cx);
    }

    /// ⌘0: the side bar shown, the keyboard in its view, as ⇧⌘E or ⌃⇧G
    /// would put it.
    pub(super) fn focus_side_bar(&mut self, _: &FocusSideBar, window: &mut Window, cx: &mut Context<Self>) {
        match self.repository.as_ref().map(|repository| repository.side_view) {
            Some(SideView::Explorer) => self.show_explorer(&ShowExplorer, window, cx),
            Some(SideView::Search) => self.show_search(&ShowSearch, window, cx),
            Some(SideView::SourceControl) => self.show_source_control(&ShowSourceControl, window, cx),
            None => {}
        }
    }

    /// ⌘1: the keyboard in the active tab, or the editor area with none.
    pub(super) fn focus_editor(&mut self, _: &FocusEditor, window: &mut Window, cx: &mut Context<Self>) {
        self.focus_active_tab(window, cx);
    }

    /// Switches the side bar to `view`, showing it if hidden.
    pub(super) fn reveal_side_view(&mut self, view: SideView, window: &mut Window, cx: &mut Context<Self>) {
        self.set_side_bar_visible(true, window, cx);
        self.show_side_view(view, cx);
    }

    /// A click on an activity item. Upright left of the side bar, the active
    /// view's icon hides the side bar or shows it again, VS Code's
    /// `iconClickBehavior: "toggle"`; elsewhere the icons are in the side
    /// bar and the active one does nothing.
    pub(super) fn activity_clicked(&mut self, view: SideView, window: &mut Window, cx: &mut Context<Self>) {
        let Some(repository) = self.repository.as_ref() else {
            return;
        };
        let upright = Self::activity_bar_location(cx) == ActivityBarLocation::Default;
        if upright && repository.side_bar_visible && repository.side_view == view {
            self.set_side_bar_visible(false, window, cx);
        } else if view == SideView::Search {
            self.show_search(&ShowSearch, window, cx);
        } else {
            self.reveal_side_view(view, window, cx);
        }
    }
}
