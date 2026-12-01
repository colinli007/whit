//! What the menus do beyond one window (`workbench-layout`「菜单栏」「没有窗口时
//! 的菜单」): a folder or a dialog opened with no window to show it in, and
//! ⌘M, which gpui's keymap answers before AppKit's menu does.
use std::path::PathBuf;

use gpui_kit::*;

use super::{Workbench, confirm::confirm};
use crate::{ClearRecent, Minimize, RecentFolders};

/// What 「打开...」's dialog picked, folders apart from files.
pub(super) struct Picked {
    pub folders: Vec<PathBuf>,
    pub files: Vec<PathBuf>,
}

impl Picked {
    /// VS Code's `pickFileFolder`: files and folders, several at once.
    pub fn options() -> PathPromptOptions {
        PathPromptOptions {
            files: true,
            directories: true,
            multiple: true,
            prompt: Some("打开".into()),
        }
    }

    /// The dialog's answer, sorted on `executor` (a look at each path on
    /// disk); none when it was cancelled.
    pub async fn from_prompt<E>(
        selection: impl Future<Output = std::result::Result<Result<Option<Vec<PathBuf>>>, E>>,
        executor: BackgroundExecutor,
    ) -> Option<Self> {
        let paths = match selection.await {
            Ok(Ok(Some(paths))) => paths,
            Ok(Ok(None)) | Err(_) => return None,
            Ok(Err(error)) => {
                log::error!("open prompt failed: {error:#}");
                return None;
            }
        };
        let (folders, files) = executor.spawn(async move { paths.into_iter().partition(|path| path.is_dir()) }).await;
        Some(Self { folders, files })
    }
}

impl Workbench {
    /// 「打开...」 with no window: what was picked opens in a new one.
    pub(crate) fn open_file_folder_without_window(cx: &mut App) {
        let selection = cx.prompt_for_paths(Picked::options());
        let executor = cx.background_executor().clone();
        cx.spawn(async move |cx| {
            if let Some(picked) = Picked::from_prompt(selection, executor).await {
                cx.update(|cx| Self::in_new_window(cx, move |this, window, cx| this.open_picked(picked, window, cx)));
            }
        })
        .detach();
    }

    /// 「打开文件夹...」 with no window: the folder picked opens in a new one.
    pub(crate) fn open_folder_without_window(cx: &mut App) {
        let selection = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("打开".into()),
        });
        cx.spawn(async move |cx| {
            let Ok(Ok(Some(paths))) = selection.await else {
                return;
            };
            if let Some(folder) = paths.into_iter().next() {
                cx.update(|cx| Self::open_window_on(folder, cx));
            }
        })
        .detach();
    }

    /// A recent folder from the menu with no window: opened as from a new
    /// window's welcome page, so one gone from disk is told about there.
    pub(crate) fn open_recent_without_window(folder: PathBuf, cx: &mut App) {
        Self::in_new_window(cx, move |this, window, cx| {
            this.open_recent(folder, super::OpenIn::ThisWindow, window, cx)
        });
    }

    /// Opens `folder` in a new window.
    pub(crate) fn open_window_on(folder: PathBuf, cx: &mut App) {
        if let Err(error) = Self::open_window(Some(folder), cx) {
            log::error!("failed to open a window: {error:#}");
        }
    }

    /// Runs `then` in a new welcome page window: a dialog the menus ask for
    /// with no window, which gpui shows in one.
    pub(crate) fn in_new_window(
        cx: &mut App,
        then: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        match Self::open_window(None, cx) {
            Ok((handle, view)) => {
                let shown = handle.update(cx, |_, window, cx| view.update(cx, |this, cx| then(this, window, cx)));
                if let Err(error) = shown {
                    log::warn!("window gone before its dialog: {error:#}");
                }
            }
            Err(error) => log::error!("failed to open a window: {error:#}"),
        }
    }

    /// 「清除最近打开的…」, after VS Code's confirmation.
    pub(crate) fn clear_recent(&mut self, _: &ClearRecent, window: &mut Window, cx: &mut Context<Self>) {
        let answer = confirm(
            window,
            PromptLevel::Warning,
            "是否要清除最近打开的所有文件和工作区?",
            Some("此操作不可逆!"),
            &["清除", "取消"],
            cx,
        );
        cx.spawn(async move |_, cx| {
            if answer.await == Some(0) {
                cx.update(|cx| cx.update_global::<RecentFolders, _>(|recent, _| recent.clear()));
            }
        })
        .detach();
    }

    pub(super) fn minimize(&mut self, _: &Minimize, window: &mut Window, _: &mut Context<Self>) {
        window.minimize_window();
    }
}
