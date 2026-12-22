//! Whit: VS Code's Source Control view as a standalone app. The binary
//! only opens the window; everything else lives here, so the off-screen
//! screenshot tests in `tests/visual.rs` can drive the same window.
pub mod app_menus;
mod codicons;
mod file_icons;
mod git;
pub mod git_editor;
mod json_file;
mod recent;
mod scm_state;
mod search;
mod session;
mod settings;
mod settings_search;
mod terminal;
mod theme;
mod watcher;
mod workbench;

use std::{borrow::Cow, path::PathBuf};

use async_channel::Receiver;
use gpui_kit::base::actions::Confirm;
use gpui_kit::*;
use serde::Deserialize;
pub use recent::RecentFolders;
pub use session::SessionStore;
pub use workbench::restore_or_open;
pub use scm_state::ScmState;
pub use settings::SettingsStore;
pub use workbench::Workbench;

actions!(
    whit,
    [
        About,
        NewWindow,
        OpenFileFolder,
        OpenFolder,
        CloseFolder,
        Refresh,
        OpenTerminal,
        Save,
        CloseActiveTab,
        Quit,
        OpenUserSettingsJson,
        OpenSettings,
        FocusSettingsSearch,
        FocusSettingsList,
        ShowSettingMenu,
        ShowExplorer,
        ShowSearch,
        FindInFiles,
        ReplaceInFiles,
        /// 「在文件夹中查找...」, in the explorer.
        FindInFolder,
        FocusNextSearchResult,
        FocusPreviousSearchResult,
        ShowSourceControl,
        Commit,
        CommitAmend,
        ClearCommitMessage,
        ShowPreviousCommitMessage,
        ShowNextCommitMessage,
        CommitAndPush,
        CommitAndSync,
        Pull,
        Push,
        Sync,
        Fetch,
        Checkout,
        CreateBranch,
        CreateBranchFrom,
        RenameBranch,
        DeleteBranch,
        DeleteRemoteBranch,
        MergeBranch,
        RebaseBranch,
        PublishBranch,
        ShowGitOutput,
        AbortMerge,
        AbortRebase,
        StageAll,
        UnstageAll,
        DiscardAll,
        GoToNextChange,
        GoToPreviousChange,
        ToggleInlineView,
        ToggleUseInlineViewWhenSpaceIsLimited,
        StageDiffFile,
        UnstageDiffFile,
        CloseWindow,
        CloseOtherTabs,
        CloseSavedTabs,
        CloseAllTabsInGroup,
        CloseAllTabs,
        KeepTab,
        TogglePinTab,
        NextTab,
        PreviousTab,
        OpenTabAt1,
        OpenTabAt2,
        OpenTabAt3,
        OpenTabAt4,
        OpenTabAt5,
        OpenTabAt6,
        OpenTabAt7,
        OpenTabAt8,
        OpenTabAt9,
        LastTab,
        ShowRecentTabs,
        ShowLeastRecentTabs,
        ShowOpenTabs,
        ReopenClosedTab,
        MoveTabLeft,
        MoveTabRight,
        SaveAll,
        CopyPath,
        CopyRelativePath,
        RevealInFinder,
        TogglePreviewEditors,
        OpenMarkdownPreview,
        ConfigureEditors,
        Hide,
        HideOthers,
        ShowAll,
        BringAllToFront,
        Minimize,
        Zoom,
        ToggleSideBar,
        FocusSideBar,
        FocusEditor,
        OpenRecent,
        ClearRecent,
    ]
);

/// A folder of the 「打开最近的文件」 submenu.
#[derive(Clone, PartialEq, Eq, Deserialize, Action)]
#[action(namespace = whit, no_json)]
pub struct OpenRecentFolder {
    pub path: PathBuf,
}

pub const APP_NAME: &str = "Whit";

/// The file icons, the codicons, and the component library's own assets,
/// its icons drawn as the codicons VS Code draws in their place.
pub struct AppAssets;

impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        let codicon = codicons::for_component_icon(path);
        let path = codicon.as_deref().unwrap_or(path);
        match file_icons::FileIconAssets::get(path).or_else(|| codicons::CodiconAssets::get(path)) {
            Some(icon) => Ok(Some(icon.data)),
            None => gpui_kit::assets::Assets.load(path),
        }
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        gpui_kit::assets::Assets.list(path)
    }
}

/// Registers what the window relies on. UI tests call it too, so they drive
/// the same key bindings and actions as the menus and shortcuts.
pub fn init(cx: &mut App) {
    gpui_kit::init(cx);
    theme::init(cx);
    cx.bind_keys([
        KeyBinding::new("cmd-shift-n", NewWindow, None),
        // VS Code's `compare.nextChange` and `compare.previousChange`, on
        // whenever a diff shows (`textCompareEditorVisible`), wherever the
        // keyboard is.
        KeyBinding::new("alt-f5", GoToNextChange, None),
        KeyBinding::new("alt-shift-f5", GoToPreviousChange, None),
        // VS Code on macOS: ⌘O is 「打开...」, 「打开文件夹...」 has no key.
        KeyBinding::new("cmd-o", OpenFileFolder, None),
        // VS Code's `workbench.action.terminal.openNativeConsole`; ⌘J is its
        // panel toggle, which Whit has no panel for, and ⌘R is nothing.
        KeyBinding::new("shift-cmd-c", OpenTerminal, None),
        KeyBinding::new("ctrl-r", OpenRecent, None),
        KeyBinding::new("cmd-k f", CloseFolder, None),
        KeyBinding::new("shift-cmd-w", CloseWindow, None),
        KeyBinding::new("cmd-h", Hide, None),
        KeyBinding::new("alt-cmd-h", HideOthers, None),
        KeyBinding::new("cmd-m", Minimize, None),
        KeyBinding::new("cmd-b", ToggleSideBar, None),
        KeyBinding::new("cmd-0", FocusSideBar, None),
        KeyBinding::new("cmd-1", FocusEditor, None),
        KeyBinding::new("cmd-q", Quit, None),
        KeyBinding::new("cmd-s", Save, None),
        KeyBinding::new("cmd-w", CloseActiveTab, None),
        // VS Code's `workbench.action.closeWindow` on ⌘W while no editor is
        // open (`!editorIsOpen`).
        KeyBinding::new("cmd-w", CloseWindow, Some(workbench::EDITOR_EMPTY_CONTEXT)),
        // `workbench.action.pinEditor` and `unpinEditor`.
        KeyBinding::new("cmd-k shift-enter", TogglePinTab, None),
        KeyBinding::new("cmd-k enter", KeepTab, None),
        // VS Code's `nextEditor`, `previousEditor`, `openEditorAtIndex1`…
        // and `lastEditorInGroup` on macOS.
        KeyBinding::new("alt-cmd-right", NextTab, None),
        KeyBinding::new("cmd-}", NextTab, None),
        KeyBinding::new("alt-cmd-left", PreviousTab, None),
        KeyBinding::new("cmd-{", PreviousTab, None),
        KeyBinding::new("ctrl-1", OpenTabAt1, None),
        KeyBinding::new("ctrl-2", OpenTabAt2, None),
        KeyBinding::new("ctrl-3", OpenTabAt3, None),
        KeyBinding::new("ctrl-4", OpenTabAt4, None),
        KeyBinding::new("ctrl-5", OpenTabAt5, None),
        KeyBinding::new("ctrl-6", OpenTabAt6, None),
        KeyBinding::new("ctrl-7", OpenTabAt7, None),
        KeyBinding::new("ctrl-8", OpenTabAt8, None),
        KeyBinding::new("ctrl-9", OpenTabAt9, None),
        KeyBinding::new("ctrl-0", LastTab, None),
        KeyBinding::new("cmd-9", LastTab, None),
        KeyBinding::new("cmd-k shift-cmd-left", MoveTabLeft, None),
        KeyBinding::new("cmd-k shift-cmd-right", MoveTabRight, None),
        KeyBinding::new("shift-cmd-t", ReopenClosedTab, None),
        // The editor picker: ⌃Tab and ⌃⇧Tab open it, and while it is up
        // (VS Code's `inEditorsPicker`) go down and up its rows.
        KeyBinding::new("ctrl-tab", ShowRecentTabs, None),
        KeyBinding::new("ctrl-shift-tab", ShowLeastRecentTabs, None),
        KeyBinding::new("ctrl-tab", workbench::NavigateNext, Some(workbench::QUICK_NAVIGATE_CONTEXT)),
        KeyBinding::new(
            "ctrl-shift-tab",
            workbench::NavigatePrevious,
            Some(workbench::QUICK_NAVIGATE_CONTEXT),
        ),
        KeyBinding::new("enter", workbench::AcceptPick, Some(workbench::QUICK_NAVIGATE_CONTEXT)),
        KeyBinding::new("escape", workbench::CancelPick, Some(workbench::QUICK_NAVIGATE_CONTEXT)),
        // A picker takes ⌘Enter and ⌥Enter too, the keys held saying where
        // to open (VS Code's `onKeyMods`).
        KeyBinding::new("cmd-enter", Confirm { secondary: false }, Some("Command")),
        KeyBinding::new("alt-enter", Confirm { secondary: false }, Some("Command")),
        KeyBinding::new("alt-cmd-s", SaveAll, None),
        KeyBinding::new("alt-cmd-t", CloseOtherTabs, None),
        KeyBinding::new("cmd-k u", CloseSavedTabs, None),
        KeyBinding::new("cmd-k w", CloseAllTabsInGroup, None),
        KeyBinding::new("cmd-k cmd-w", CloseAllTabs, None),
        // VS Code's `copyFilePath`, `copyRelativeFilePath` and
        // `revealFileInOS` take these keys outside a text editor
        // (`!editorFocus`) and the ⌘K chords inside one.
        KeyBinding::new("alt-cmd-c", CopyPath, Some("!Input")),
        KeyBinding::new("alt-shift-cmd-c", CopyRelativePath, Some("!Input")),
        KeyBinding::new("alt-cmd-r", RevealInFinder, Some("!Input")),
        KeyBinding::new("cmd-k alt-cmd-c", CopyPath, Some("Input")),
        KeyBinding::new("cmd-k alt-shift-cmd-c", CopyRelativePath, Some("Input")),
        KeyBinding::new("cmd-k r", RevealInFinder, Some("Input")),
        KeyBinding::new("cmd-,", OpenSettings, None),
        KeyBinding::new(
            "cmd-f",
            FocusSettingsSearch,
            Some(workbench::SETTINGS_EDITOR_CONTEXT),
        ),
        // VS Code's `settings.action.focusSettingsFile` (↓ in the search box)
        // and `settings.action.showContextMenu` (⇧F9). Registered after the
        // text field's own bindings, so ↓ wins over moving the caret.
        KeyBinding::new("down", FocusSettingsList, Some(workbench::SETTINGS_SEARCH_CONTEXT)),
        KeyBinding::new(
            "shift-f9",
            ShowSettingMenu,
            Some(workbench::SETTINGS_EDITOR_CONTEXT),
        ),
        KeyBinding::new("shift-cmd-v", OpenMarkdownPreview, None),
        KeyBinding::new("cmd-shift-e", ShowExplorer, None),
        KeyBinding::new("ctrl-shift-g", ShowSourceControl, None),
        // Registered after the text field's own bindings, so in the commit
        // message it wins over the field's cmd-enter, which inserts a newline.
        KeyBinding::new("cmd-enter", Commit, Some(workbench::COMMIT_MESSAGE_CONTEXT)),
        // VS Code's `scm.clearInput`, `scm.viewPreviousCommit` and
        // `scm.viewNextCommit`; each hands the key back to the field when its
        // condition does not hold (a selection, the cursor elsewhere).
        KeyBinding::new("escape", ClearCommitMessage, Some(workbench::COMMIT_MESSAGE_CONTEXT)),
        KeyBinding::new("up", ShowPreviousCommitMessage, Some(workbench::COMMIT_MESSAGE_CONTEXT)),
        KeyBinding::new("down", ShowNextCommitMessage, Some(workbench::COMMIT_MESSAGE_CONTEXT)),
        KeyBinding::new("cmd-shift-f", FindInFiles, None),
        KeyBinding::new("cmd-shift-h", ReplaceInFiles, None),
        // Never in effect: VS Code's 「查看 → 搜索」 shows the key of 「在文件中
        // 查找」, though it does less.
        KeyBinding::new("cmd-shift-f", ShowSearch, Some("Never")),
        KeyBinding::new("f4", FocusNextSearchResult, None),
        KeyBinding::new("shift-f4", FocusPreviousSearchResult, None),
        KeyBinding::new("alt-shift-f", FindInFolder, Some(workbench::EXPLORER_CONTEXT)),
    ]);
    cx.bind_keys(workbench::search_key_bindings());
    cx.bind_keys(workbench::markdown_preview_key_bindings());
    app_menus::refresh(cx);
    // The submenu of recent folders follows the list.
    cx.observe_global::<RecentFolders>(app_menus::refresh).detach();
    // Both act on the app's windows, so they run after the dispatch that
    // asked, which holds its window until it returns.
    cx.on_action(|_: &NewWindow, cx| {
        cx.defer(|cx| {
            if let Err(error) = Workbench::open_window(None, cx) {
                log::error!("failed to open a new window: {error:#}");
            }
        })
    });
    cx.on_action(|_: &Quit, cx| Workbench::quit(cx));
    cx.on_action(|_: &Hide, cx| cx.hide());
    cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
    cx.on_action(|_: &ShowAll, cx| cx.unhide_other_apps());
    // With a window, its workbench answers these first; with none, as VS
    // Code's `fallbackMenuHandlers`, they open one.
    cx.on_action(|_: &OpenFileFolder, cx| Workbench::open_file_folder_without_window(cx));
    cx.on_action(|_: &OpenFolder, cx| Workbench::open_folder_without_window(cx));
    cx.on_action(|_: &OpenRecent, cx| {
        Workbench::in_new_window(cx, |this, window, cx| this.open_recent_picker(window, cx))
    });
    cx.on_action(|action: &OpenRecentFolder, cx| {
        let path = action.path.clone();
        cx.defer(move |cx| Workbench::open_recent_without_window(path, cx))
    });
    cx.on_action(|_: &About, cx| cx.defer(|cx| Workbench::in_new_window(cx, |this, window, cx| this.about(&About, window, cx))));
    cx.on_action(|_: &ClearRecent, cx| {
        cx.defer(|cx| Workbench::in_new_window(cx, |this, window, cx| this.clear_recent(&ClearRecent, window, cx)))
    });
}

/// What the app does around its windows: it keeps running with none, as
/// VS Code does on macOS, and the Dock icon's menu offers a new window
/// (VS Code's `app.dock.setMenu`).
pub fn install_app_handlers(cx: &mut App) {
    cx.set_dock_menu(vec![MenuItem::action("新建窗口", NewWindow)]);
}

/// Opens the `whit://` links and `file://` addresses handed to the app, those
/// that came first once the windows are `restored`: a file's window is found
/// by its repository, and tabs coming back would take the file's place. VS
/// Code too hands files to a window once it is ready (`sendWhenReady`).
pub fn open_urls(urls: Receiver<String>, restored: impl Future<Output = ()> + 'static, cx: &mut App) {
    cx.spawn(async move |cx| {
        restored.await;
        while let Ok(url) = urls.recv().await {
            cx.update(|cx| Workbench::open_url(&url, cx));
        }
    })
    .detach();
}

/// The Dock icon clicked with no window shown: a welcome page, as VS Code's
/// `app.on("activate")` opens an empty window. gpui calls it only then.
pub fn reopen(cx: &mut App) {
    if let Err(error) = Workbench::open_window(None, cx) {
        log::error!("failed to open a window: {error:#}");
    }
}
