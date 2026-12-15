//! What the tabs' context menu and their keys do (`file-editor`「标签右键菜
//! 单」「批量关闭标签」「复制路径与显示位置」): each command acts on the tab
//! its menu was opened for, or on the active tab from the keyboard, as VS
//! Code passes `{groupId, editorIndex}` to the same command.
use std::path::{Path, PathBuf};

use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::*;

use super::{
    OpenAs, SideView, Workbench,
    editor_group::{ClosedTab, TabKey},
    quick_input::{self, PickGroup, PickItem, PickList, PickMode},
    tab_menu::{Scheme, TabCommand, scheme},
};
use crate::{
    codicons::Codicon, file_icons,
    CloseActiveTab, CloseAllTabs, CloseAllTabsInGroup, CloseOtherTabs, CloseSavedTabs, CopyPath,
    CopyRelativePath, KeepTab, OpenMarkdownPreview, RevealInFinder, TogglePinTab,
};

/// What the path keys act on.
enum PathTarget {
    /// A file or folder of the explorer, by its absolute path.
    Explorer(PathBuf),
    Tab(TabKey),
}

/// 「在 Finder 中显示」: Finder opens the folder with `path` selected. The test
/// platform has no Finder (its `reveal_path` is unimplemented), so under
/// test the paths gather in [`RevealedInFinder`] instead.
pub(super) fn show_in_finder(path: &Path, cx: &mut App) {
    #[cfg(test)]
    cx.default_global::<RevealedInFinder>().0.push(path.to_path_buf());
    #[cfg(not(test))]
    cx.reveal_path(path);
}

/// The paths shown in Finder so far, under test.
#[cfg(test)]
#[derive(Default)]
pub(super) struct RevealedInFinder(pub(super) Vec<PathBuf>);

#[cfg(test)]
impl Global for RevealedInFinder {}

impl TabCommand {
    /// The action whose key the menu shows next to the item; 「关闭右侧标签页」
    /// and 「在资源管理器视图中显示」 have none.
    fn action(self) -> Option<Box<dyn Action>> {
        Some(match self {
            Self::Close => Box::new(CloseActiveTab),
            Self::CloseOthers => Box::new(CloseOtherTabs),
            Self::CloseSaved => Box::new(CloseSavedTabs),
            Self::CloseAll => Box::new(CloseAllTabsInGroup),
            Self::CopyPath => Box::new(CopyPath),
            Self::CopyRelativePath => Box::new(CopyRelativePath),
            Self::OpenPreview => Box::new(OpenMarkdownPreview),
            Self::RevealInFinder => Box::new(RevealInFinder),
            Self::KeepOpen => Box::new(KeepTab),
            Self::Pin | Self::Unpin => Box::new(TogglePinTab),
            Self::CloseRight | Self::RevealInExplorer => return None,
        })
    }
}

/// A tab's context menu: `sections` from `tab_menu`, each item run on
/// `target`. Its key shows through the action, its click runs on `target`.
pub(super) fn tab_context_menu(
    mut menu: PopupMenu,
    this: &WeakEntity<Workbench>,
    target: &TabKey,
    sections: &[Vec<(TabCommand, bool)>],
) -> PopupMenu {
    for (ix, section) in sections.iter().enumerate() {
        if ix > 0 {
            menu = menu.separator();
        }
        for &(command, enabled) in section {
            let (this, target) = (this.clone(), target.clone());
            let mut item = PopupMenuItem::new(command.label())
                .disabled(!enabled)
                .on_click(move |_, window, cx| {
                    if let Some(this) = this.upgrade() {
                        this.update(cx, |this, cx| this.run_tab_command(command, &target, window, cx));
                    }
                });
            if let Some(action) = command.action() {
                item = item.action(action);
            }
            menu = menu.item(item);
        }
    }
    menu
}

/// How a batch close asks about unsaved edits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ask {
    /// Each file in turn, its tab brought forward, as VS Code's
    /// `handleCloseConfirmation`.
    EachInTurn,
    /// All in one dialog, as VS Code's `closeAllEditors`.
    AllAtOnce,
}

impl Workbench {
    fn run_tab_command(&mut self, command: TabCommand, target: &TabKey, window: &mut Window, cx: &mut Context<Self>) {
        match command {
            // A sticky tab closes from its menu.
            TabCommand::Close => self.request_close_tab(target.clone(), window, cx),
            TabCommand::CloseOthers => self.close_others(target, window, cx),
            TabCommand::CloseRight => self.close_right(target, window, cx),
            TabCommand::CloseSaved => self.close_saved(window, cx),
            TabCommand::CloseAll => self.close_all(Ask::EachInTurn, window, cx),
            TabCommand::CopyPath => self.copy_path(target, false, cx),
            TabCommand::CopyRelativePath => self.copy_path(target, true, cx),
            TabCommand::OpenPreview => {
                if let Some(path) = self.disk_path(target) {
                    self.open_markdown_preview(path.into(), None, window, cx);
                }
            }
            TabCommand::RevealInFinder => self.reveal_in_finder(target, cx),
            TabCommand::RevealInExplorer => self.reveal_tab_in_explorer(target, window, cx),
            TabCommand::KeepOpen => self.keep_tab(target, cx),
            TabCommand::Pin => self.stick_tab(target, cx),
            TabCommand::Unpin => self.unstick_tab(target, cx),
        }
    }

    /// 「关闭其他」: every tab but `target`, which is kept.
    fn close_others(&mut self, target: &TabKey, window: &mut Window, cx: &mut Context<Self>) {
        self.editors.group.keep(target);
        let others = self.editors.group.tabs().iter().filter(|key| *key != target).cloned().collect();
        self.close_tabs(others, Ask::EachInTurn, window, cx);
    }

    /// 「关闭右侧标签页」: the tabs right of `target`; the active one is kept.
    fn close_right(&mut self, target: &TabKey, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(active) = self.editors.group.active().cloned() {
            self.editors.group.keep(&active);
        }
        let tabs = self.editors.group.tabs();
        let Some(ix) = tabs.iter().position(|key| key == target) else {
            return;
        };
        let right = tabs[ix + 1..].to_vec();
        self.close_tabs(right, Ask::EachInTurn, window, cx);
    }

    /// 「关闭已保存」: the tabs without unsaved edits, asking nothing.
    fn close_saved(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let saved = self
            .editors
            .group
            .tabs()
            .iter()
            .filter(|key| !self.is_dirty_tab(key, cx))
            .cloned()
            .collect();
        self.close_tabs(saved, Ask::EachInTurn, window, cx);
    }

    /// 「全部关闭」 (⌘K W) and 「关闭所有编辑器」 (⌘K ⌘W).
    fn close_all(&mut self, ask: Ask, window: &mut Window, cx: &mut Context<Self>) {
        let all = self.editors.group.tabs().to_vec();
        self.close_tabs(all, ask, window, cx);
    }

    fn is_dirty_tab(&self, key: &TabKey, cx: &App) -> bool {
        match key {
            TabKey::File(path) => self
                .editors
                .buffers
                .get(path)
                .is_some_and(|open| open.buffer.read(cx).is_dirty(cx)),
            _ => false,
        }
    }

    /// Closes `targets` but the sticky ones, once their unsaved edits are
    /// saved or given up; a cancel anywhere closes none (VS Code's
    /// `closeEditors` with `excludeSticky`).
    fn close_tabs(&mut self, targets: Vec<TabKey>, ask: Ask, window: &mut Window, cx: &mut Context<Self>) {
        let group = &self.editors.group;
        let targets: Vec<TabKey> = targets.into_iter().filter(|key| !group.is_sticky(key)).collect();
        // The most recently used first, as VS Code goes through them.
        let dirty: Vec<TabKey> = group
            .most_recently_used()
            .filter(|key| targets.contains(key) && self.is_dirty_tab(key, cx))
            .cloned()
            .collect();
        cx.spawn_in(window, async move |this, cx| {
            let confirmed = match ask {
                Ask::EachInTurn => {
                    let mut confirmed = true;
                    for key in dirty {
                        confirmed = Self::confirm_closing(&this, cx, vec![key]).await;
                        if !confirmed {
                            break;
                        }
                    }
                    confirmed
                }
                Ask::AllAtOnce => Self::confirm_closing(&this, cx, dirty).await,
            };
            if !confirmed {
                return;
            }
            let closed = this.update_in(cx, |this, window, cx| {
                for key in &targets {
                    if this.editors.group.tabs().contains(key) {
                        this.close_tab(key, window, cx);
                    }
                }
            });
            if let Err(error) = closed {
                log::warn!("view released before closing tabs: {error:#}");
            }
        })
        .detach();
    }

    /// Brings the first of `tabs` forward and asks about the unsaved edits
    /// of all; whether to go on.
    async fn confirm_closing(this: &WeakEntity<Self>, cx: &mut AsyncWindowContext, tabs: Vec<TabKey>) -> bool {
        let Some(first) = tabs.first().cloned() else {
            return true;
        };
        let paths = tabs
            .iter()
            .filter_map(|key| match key {
                TabKey::File(path) => Some(path.clone()),
                _ => None,
            })
            .collect();
        let confirmed = this.update_in(cx, |this, window, cx| {
            this.activate_tab(&first, window, cx);
            this.confirm_unsaved(paths, window, cx)
        });
        match confirmed {
            Ok(confirmed) => confirmed.await,
            Err(_) => false,
        }
    }

    /// The file a tab shows on disk: a diff's right side, a version's file.
    pub(super) fn disk_path(&self, key: &TabKey) -> Option<PathBuf> {
        match key {
            TabKey::File(path) | TabKey::SaveConflict(path) => Some(path.to_path_buf()),
            TabKey::Diff { path, .. } | TabKey::Revision { path, .. } | TabKey::Compare { right: path, .. } => {
                Some(self.repository.as_ref()?.root.join(path.as_ref()))
            }
            // VS Code gives the preview a resource of its own, on no disk.
            TabKey::Commit { .. } | TabKey::Settings | TabKey::Output(_) | TabKey::ReplacePreview(_) => None,
        }
    }

    /// 「复制路径」 and 「复制相对路径」 of a tab's file.
    fn copy_path(&mut self, key: &TabKey, relative: bool, cx: &mut Context<Self>) {
        if let Some(path) = self.disk_path(key) {
            self.copy_path_of(&path, relative, cx);
        }
    }

    /// 「复制路径」 and 「复制相对路径」: the whole path, never from `~` (VS
    /// Code's `noPrefix`), or the path from the repository's root, `/`
    /// between its parts (`explorer.copyRelativePathSeparator`'s `auto` on
    /// macOS), whole for a file outside it.
    pub(super) fn copy_path_of(&mut self, path: &Path, relative: bool, cx: &mut Context<Self>) {
        let inside = relative
            .then(|| self.repository.as_ref()?.relative(path))
            .flatten();
        let text = inside.unwrap_or_else(|| path.to_string_lossy().into_owned());
        cx.write_to_clipboard(ClipboardItem::new_string(text));
    }

    /// 「在 Finder 中显示」, for a file on disk.
    fn reveal_in_finder(&mut self, key: &TabKey, cx: &mut Context<Self>) {
        if scheme(key) == Some(Scheme::File)
            && let Some(path) = self.disk_path(key)
        {
            show_in_finder(&path, cx);
        }
    }

    /// What ⌥⌘C, ⌥⇧⌘C and ⌥⌘R act on: the explorer's focused row (a
    /// chain's active segment) while the tree has the keyboard, else the
    /// active tab's file, as VS Code's `getResourceForCommand` takes the
    /// focused list's element before the active editor's.
    fn path_target(&self, window: &Window) -> Option<PathTarget> {
        if self.explorer_focus.is_focused(window)
            && let Some(repository) = self.repository.as_ref()
            && let Some(target) = repository.explorer.target()
        {
            return Some(PathTarget::Explorer(repository.root.join(target)));
        }
        self.editors.group.active().cloned().map(PathTarget::Tab)
    }

    /// 「在资源管理器视图中显示」: the explorer, with the file selected when it
    /// is one of the folder's on disk; a `git:` file or one outside only
    /// brings the explorer up, as VS Code selects only what is inside the
    /// workspace.
    fn reveal_tab_in_explorer(&mut self, key: &TabKey, window: &mut Window, cx: &mut Context<Self>) {
        let Some(repository) = self.repository.as_ref() else {
            return;
        };
        let inside = (scheme(key) == Some(Scheme::File))
            .then(|| repository.relative(&self.disk_path(key)?))
            .flatten();
        self.show_side_view(SideView::Explorer, cx);
        window.focus(&self.explorer_focus, cx);
        if let Some(path) = inside {
            self.reveal_in_explorer(path, cx);
        }
    }

    // The keys, on the active tab.

    pub(super) fn close_other_tabs(&mut self, _: &CloseOtherTabs, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(active) = self.editors.group.active().cloned() {
            self.close_others(&active, window, cx);
        }
    }

    pub(super) fn close_saved_tabs(&mut self, _: &CloseSavedTabs, window: &mut Window, cx: &mut Context<Self>) {
        self.close_saved(window, cx);
    }

    pub(super) fn close_all_tabs_in_group(
        &mut self,
        _: &CloseAllTabsInGroup,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_all(Ask::EachInTurn, window, cx);
    }

    pub(super) fn close_all_tabs(&mut self, _: &CloseAllTabs, window: &mut Window, cx: &mut Context<Self>) {
        self.close_all(Ask::AllAtOnce, window, cx);
    }

    pub(super) fn keep_active_tab(&mut self, _: &KeepTab, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(active) = self.editors.group.active().cloned() {
            self.keep_tab(&active, cx);
        }
    }

    pub(super) fn copy_active_path(&mut self, _: &CopyPath, window: &mut Window, cx: &mut Context<Self>) {
        match self.path_target(window) {
            Some(PathTarget::Explorer(path)) => self.copy_path_of(&path, false, cx),
            Some(PathTarget::Tab(key)) => self.copy_path(&key, false, cx),
            None => {}
        }
    }

    pub(super) fn copy_active_relative_path(&mut self, _: &CopyRelativePath, window: &mut Window, cx: &mut Context<Self>) {
        match self.path_target(window) {
            Some(PathTarget::Explorer(path)) => self.copy_path_of(&path, true, cx),
            Some(PathTarget::Tab(key)) => self.copy_path(&key, true, cx),
            None => {}
        }
    }

    pub(super) fn reveal_active_in_finder(&mut self, _: &RevealInFinder, window: &mut Window, cx: &mut Context<Self>) {
        match self.path_target(window) {
            Some(PathTarget::Explorer(path)) => show_in_finder(&path, cx),
            Some(PathTarget::Tab(key)) => self.reveal_in_finder(&key, cx),
            None => {}
        }
    }
}

impl Workbench {
    /// ⌥⌘→ / ⇧⌘]: the next tab to the right, the first after the last.
    pub(super) fn next_tab(&mut self, _: &crate::NextTab, window: &mut Window, cx: &mut Context<Self>) {
        self.step_tab(1, window, cx);
    }

    /// ⌥⌘← / ⇧⌘[: the tab to the left, the last before the first.
    pub(super) fn previous_tab(&mut self, _: &crate::PreviousTab, window: &mut Window, cx: &mut Context<Self>) {
        self.step_tab(-1, window, cx);
    }

    fn step_tab(&mut self, step: isize, window: &mut Window, cx: &mut Context<Self>) {
        let tabs = self.editors.group.tabs();
        let Some(ix) = self.editors.group.active().and_then(|active| tabs.iter().position(|key| key == active)) else {
            return;
        };
        let next = tabs[(ix as isize + step).rem_euclid(tabs.len() as isize) as usize].clone();
        self.activate_tab(&next, window, cx);
    }

    /// ⌃1 … ⌃9: the tab at `index`, counted from 1; nothing past the last.
    pub(super) fn open_tab_at(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(key) = self.editors.group.tabs().get(index - 1).cloned() {
            self.activate_tab(&key, window, cx);
        }
    }

    /// ⌃0 / ⌘9: the last tab.
    pub(super) fn last_tab(&mut self, _: &crate::LastTab, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(key) = self.editors.group.tabs().last().cloned() {
            self.activate_tab(&key, window, cx);
        }
    }

    /// ⌘K ⇧⌘← / →: the active tab one place over, as dragging it there.
    fn move_active_tab(&mut self, step: isize, cx: &mut Context<Self>) {
        let group = &self.editors.group;
        let Some(active) = group.active().cloned() else {
            return;
        };
        let Some(ix) = group.tabs().iter().position(|key| *key == active) else {
            return;
        };
        let Some(to) = ix.checked_add_signed(step).filter(|to| *to < group.tabs().len()) else {
            return;
        };
        self.editors.group.move_to(&active, to);
        self.editors.scroll_to_active();
        cx.notify();
    }

    pub(super) fn move_tab_left(&mut self, _: &crate::MoveTabLeft, _: &mut Window, cx: &mut Context<Self>) {
        self.move_active_tab(-1, cx);
    }

    pub(super) fn move_tab_right(&mut self, _: &crate::MoveTabRight, _: &mut Window, cx: &mut Context<Self>) {
        self.move_active_tab(1, cx);
    }

    /// ⌥⌘S: every file tab with unsaved edits, each failure reported on its
    /// own.
    pub(super) fn save_all(&mut self, _: &crate::SaveAll, window: &mut Window, cx: &mut Context<Self>) {
        for path in self.dirty_files(None, cx) {
            self.save_file(path, super::SaveOptions::default(), window, cx).detach();
        }
    }

    /// ⇧⌘T: the tab closed last, back where it was; one already open again
    /// or whose file is gone is passed over for the one before it.
    pub(super) fn reopen_closed_tab(&mut self, _: &crate::ReopenClosedTab, window: &mut Window, cx: &mut Context<Self>) {
        let Some(closed) = self.editors.group.pop_closed() else {
            return;
        };
        let file = match &closed.key {
            TabKey::File(path) | TabKey::SaveConflict(path) => path.clone(),
            _ => return self.reopen_tab(closed, window, cx),
        };
        let exists = cx.background_spawn(async move { std::fs::metadata(&file).is_ok() });
        cx.spawn_in(window, async move |this, cx| {
            let exists = exists.await;
            let reopened = this.update_in(cx, |this, window, cx| {
                if exists {
                    this.reopen_tab(closed, window, cx)
                } else {
                    this.reopen_closed_tab(&crate::ReopenClosedTab, window, cx)
                }
            });
            if let Err(error) = reopened {
                log::warn!("view released before reopening a tab: {error:#}");
            }
        })
        .detach();
    }

    /// Opens what `closed` showed and puts its tab back in place.
    fn reopen_tab(&mut self, closed: ClosedTab, window: &mut Window, cx: &mut Context<Self>) {
        match &closed.key {
            TabKey::Settings => {
                self.show_settings_editor(window, cx);
            }
            TabKey::Commit { hash } => self.open_commit(hash.clone(), None, window, cx),
            // Its edits went with the file's tab.
            TabKey::SaveConflict(path) if self.buffer_of(path).is_none() => {
                return self.reopen_closed_tab(&crate::ReopenClosedTab, window, cx);
            }
            TabKey::SaveConflict(path) => {
                return self.compare_save_conflict(path.clone(), window, cx);
            }
            // Its results went with the tab.
            TabKey::ReplacePreview(_) => return self.reopen_closed_tab(&crate::ReopenClosedTab, window, cx),
            key => self.open_tab_with_suffix(key.clone(), OpenAs::Open, closed.suffix, window, cx),
        }
        self.editors.group.reopen(closed);
        self.show_active_tab(cx);
        self.focus_active_tab(window, cx);
        cx.notify();
    }
}

impl Workbench {
    /// The tabs from the most recently used, as VS Code's editor picker lists
    /// them: icon, title, folder; a preview tab's title in italics.
    fn recent_tabs(&self, cx: &App) -> PickList<TabKey> {
        let items = self
            .editors
            .group
            .most_recently_used()
            .map(|key| {
                let path = self.tab_path(key);
                let item = PickItem::new(self.tab_label(key, cx).title)
                    .italic(self.editors.group.is_preview(key));
                let item = match key {
                    TabKey::Settings => item.icon(Codicon::Settings),
                    TabKey::Commit { .. } => item.icon(Codicon::DiffMultiple),
                    _ => item.image(file_icons::icon_for(&path)),
                };
                let item = match path.rsplit_once('/') {
                    Some((folder, _)) if !matches!(key, TabKey::Commit { .. }) => {
                        item.description(folder.to_owned())
                    }
                    _ => item,
                };
                (item, key.clone())
            })
            .collect();
        PickList {
            actions: Vec::new(),
            groups: vec![PickGroup { label: None, items }],
            ..Default::default()
        }
    }

    fn pick_tab(&mut self, mode: PickMode, window: &mut Window, cx: &mut Context<Self>) {
        if self.editors.group.tabs().is_empty() {
            return;
        }
        let list = self.recent_tabs(cx);
        cx.spawn_in(window, async move |this, cx| {
            let picked = quick_input::pick_in(&this, cx, "", mode, async { Ok(list) }).await;
            if let Some(picked) = picked {
                let activated = this.update_in(cx, |this, window, cx| {
                    if this.editors.group.tabs().contains(&picked.value) {
                        this.activate_tab(&picked.value, window, cx);
                    }
                });
                if let Err(error) = activated {
                    log::warn!("view released before switching tabs: {error:#}");
                }
            }
        })
        .detach();
    }

    /// ⌃Tab: the tabs by recent use, the one before the active highlighted;
    /// letting go of ⌃ goes there (VS Code's
    /// `quickOpenPreviousRecentlyUsedEditorInGroup`).
    pub(super) fn show_recent_tabs(&mut self, _: &crate::ShowRecentTabs, window: &mut Window, cx: &mut Context<Self>) {
        self.pick_tab(PickMode::QuickNavigate { from_last: false }, window, cx);
    }

    /// ⌃⇧Tab: the same, the least recently used highlighted (VS Code's
    /// `quickOpenLeastRecentlyUsedEditorInGroup`).
    pub(super) fn show_least_recent_tabs(
        &mut self,
        _: &crate::ShowLeastRecentTabs,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.pick_tab(PickMode::QuickNavigate { from_last: true }, window, cx);
    }

    /// 「显示打开的编辑器」: the same list to filter by typing.
    pub(super) fn show_open_tabs(&mut self, _: &crate::ShowOpenTabs, window: &mut Window, cx: &mut Context<Self>) {
        self.pick_tab(PickMode::Search, window, cx);
    }
}
