//! 「打开最近的文件」, VS Code's `workbench.action.openRecent` (⌃R): the recent
//! folders in a picker, with VS Code's buttons (`OpenRecentAction` in
//! `windowActions.ts`): 「从最近打开中删除」 on hover, or always a window icon
//! for a folder some window shows.
use std::{path::PathBuf, sync::Arc};

use gpui_kit::component::Icon;
use gpui_kit::*;

use super::{
    OpenIn, Workbench,
    quick_input::{self, PickButton, PickGroup, PickItem, PickList, PickSort},
};
use crate::{RecentFolders, codicons::Codicon, file_icons, recent::display_parts};

/// `windowActions#openRecentPlaceholderMac`.
const PLACEHOLDER: &str = "选中以打开(按 Cmd 键强制打开新窗口，或按 Option 键打开同一窗口)";

/// Takes `folder` out of the recent list; the row goes with it.
fn remove_button(icon: Codicon, tooltip: &'static str, always_visible: bool, folder: PathBuf) -> PickButton {
    PickButton {
        icon: Icon::new(icon),
        tooltip: tooltip.into(),
        always_visible,
        on_click: Arc::new(move |_, cx| {
            cx.update_global::<RecentFolders, _>(|recent, _| recent.remove(&folder));
            true
        }),
    }
}

impl Workbench {
    /// The roots shown by the windows: this one's, and the others'.
    fn shown_roots(&self, window: &Window, cx: &App) -> (Option<PathBuf>, Vec<PathBuf>) {
        let this = self.repository.as_ref().map(|repository| repository.root.clone());
        let others = cx
            .windows()
            .into_iter()
            .filter(|handle| *handle != window.window_handle())
            .filter_map(|handle| {
                let root = handle.downcast::<base::Root>()?;
                let view = root.read(cx).ok()?.view().clone().downcast::<Self>().ok()?;
                Some(view.read(cx).repository.as_ref()?.root.clone())
            })
            .collect();
        (this, others)
    }

    fn recent_list(&self, window: &Window, cx: &App) -> PickList<PathBuf> {
        let (this, others) = self.shown_roots(window, cx);
        let home = dirs::home_dir();
        let folders = cx.global::<RecentFolders>().folders();
        let items = folders
            .iter()
            .map(|folder| {
                let (name, parent) = display_parts(folder, home.as_deref());
                let button = if this.as_ref() == Some(folder) {
                    // `activeWindowOpenedRecentlyOpenedFolder`: VS Code's
                    // click handler leaves it alone.
                    PickButton {
                        icon: Icon::new(Codicon::WindowActive),
                        tooltip: "已在活动窗口中打开文件夹".into(),
                        always_visible: true,
                        on_click: Arc::new(|_, _| false),
                    }
                } else if others.contains(folder) {
                    remove_button(Codicon::Window, "已在窗口中打开文件夹", true, folder.clone())
                } else {
                    remove_button(Codicon::Close, "从最近打开中删除", false, folder.clone())
                };
                let item = PickItem::new(name)
                    .image(file_icons::folder_icon(false))
                    .description(parent)
                    .button(button);
                (item, folder.clone())
            })
            .collect();
        PickList {
            actions: Vec::new(),
            groups: vec![PickGroup { label: Some("文件夹".into()), items }],
            match_on_description: true,
            // The folder shown here is first: the next one is the likely pick.
            active: usize::from(this.is_some() && this.as_ref() == folders.first()),
            // VS Code's `openRecent` sets `sortByLabel: false`.
            sort: PickSort::Keep,
        }
    }

    /// ⌃R, 「更多...」: the picker, then the folder where the keys held say,
    /// ⌘ for a new window.
    pub(crate) fn open_recent_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let list = self.recent_list(window, cx);
        cx.spawn_in(window, async move |this, cx| {
            let Some(picked) = quick_input::pick(&this, cx, PLACEHOLDER, async { Ok(list) }).await else {
                return;
            };
            let open_in = if picked.modifiers.platform { OpenIn::NewWindow } else { OpenIn::ThisWindow };
            let opened = this.update_in(cx, |this, window, cx| this.open_recent(picked.value, open_in, window, cx));
            if let Err(error) = opened {
                log::warn!("view released before opening a recent folder: {error:#}");
            }
        })
        .detach();
    }
}
