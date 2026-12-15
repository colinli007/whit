//! The window around its search view (`search`): the commands that show it,
//! what its results open, and what it has to know of the tabs and the disk.
use std::{collections::BTreeSet, path::Path};

use gpui_kit::component::v_flex;
use gpui_kit::*;

use super::{
    Repository, SideView, Workbench,
    editor_group::TabKey,
    file_buffer::{Reveal, SaveError, SaveOptions},
    search_panel::{SearchPanel, SearchPanelEvent},
};
use crate::{
    FindInFiles, FocusNextSearchResult, FocusPreviousSearchResult, ReplaceInFiles, ShowSearch, session::SavedSearch,
};

/// The context of an editor's find bar in the component library.
const FIND_BAR_CONTEXT: &str = "SearchPanel";

/// The search view of the folder `root`, and the window following it.
pub(super) fn search_panel(
    root: &Path,
    saved: SavedSearch,
    window: &mut Window,
    cx: &mut Context<Workbench>,
) -> (Entity<SearchPanel>, [Subscription; 2]) {
    let workbench = cx.weak_entity();
    let panel = cx.new(|cx| SearchPanel::new(root, saved, workbench, window, cx));
    let subscriptions = [
        cx.subscribe_in(&panel, window, Workbench::search_event),
        // The title row's buttons are drawn here.
        cx.observe(&panel, |_, _, cx| cx.notify()),
    ];
    (panel, subscriptions)
}

impl Workbench {
    pub(super) fn render_search(&self, repository: &Repository, cx: &mut Context<Self>) -> impl IntoElement {
        let actions = repository.search.update(cx, |search, cx| search.title_actions(cx));
        let theme = gpui_kit::component::ActiveTheme::theme(&**cx);
        let (sidebar, border) = (theme.sidebar, theme.sidebar_border);
        v_flex()
            .size_full()
            .bg(sidebar)
            .border_r_1()
            .border_color(border)
            .child(self.side_bar_title(repository, "搜索", Some(actions), cx))
            .child(div().flex_1().min_h_0().child(repository.search.clone()))
    }

    fn search_event(
        &mut self,
        _: &Entity<SearchPanel>,
        event: &SearchPanelEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            SearchPanelEvent::Open { path, range, open_as, focus, preview } => {
                if *preview {
                    self.open_replace_preview(path.clone(), range.clone(), *open_as, window, cx);
                } else {
                    self.open_tab(TabKey::File(path.clone()), *open_as, window, cx);
                    if let Some(buffer) = self.buffer_of(path) {
                        buffer.update(cx, |buffer, cx| buffer.reveal(Reveal::Match(range.clone()), window, cx));
                    }
                }
                if *focus {
                    self.focus_active_tab(window, cx);
                }
            }
            SearchPanelEvent::RevealInExplorer(path) => {
                let Some(path) = self.repository.as_ref().and_then(|repository| repository.relative(path)) else {
                    return;
                };
                self.show_side_view(SideView::Explorer, cx);
                window.focus(&self.explorer_focus, cx);
                self.reveal_in_explorer(path, cx);
            }
            SearchPanelEvent::Changed => self.replace_previews_changed(false, window, cx),
            SearchPanelEvent::Cleared => self.replace_previews_changed(true, window, cx),
            SearchPanelEvent::SaveFailed { path, error } => match error {
                SaveError::Conflict => self.report_save_conflict(path.clone(), window, cx),
                error => self.report_save_failure(path.clone(), error, SaveOptions::default(), window, cx),
            },
        }
    }

    /// The file tabs, in their order, for the search view to read them from
    /// their editors and light its matches there.
    pub(super) fn sync_search_tabs(&self, cx: &mut Context<Self>) {
        let Some(repository) = self.repository.as_ref() else {
            return;
        };
        let tabs = self.editors.group.tabs().iter().filter_map(|key| match key {
            TabKey::File(path) => Some((path.clone(), self.editors.buffers.get(path)?.buffer.clone())),
            _ => None,
        });
        let tabs = tabs.collect();
        repository.search.update(cx, |search, cx| search.set_tabs(tabs, cx));
    }

    /// Tells the search view whether the side bar shows it.
    pub(super) fn sync_search_visible(&self, cx: &mut Context<Self>) {
        if let Some(repository) = self.repository.as_ref() {
            let visible = repository.side_bar_visible && repository.side_view == SideView::Search;
            repository.search.update(cx, |search, cx| search.set_visible(visible, cx));
        }
    }

    /// `changed` files on disk, relative to the root, or any of them.
    pub(super) fn search_files_changed(&self, changed: Option<&BTreeSet<String>>, cx: &mut Context<Self>) {
        if let Some(repository) = self.repository.as_ref() {
            repository.search.update(cx, |search, cx| search.disk_changed(changed, cx));
        }
    }

    /// 「查看 → 搜索」, the activity bar's icon and ⌘0: the view as it is.
    pub(super) fn show_search(&mut self, _: &ShowSearch, window: &mut Window, cx: &mut Context<Self>) {
        let Some(search) = self.repository.as_ref().map(|repository| repository.search.clone()) else {
            return;
        };
        self.reveal_side_view(SideView::Search, window, cx);
        search.update(cx, |search, cx| search.focus(window, cx));
    }

    /// ⇧⌘F.
    pub(super) fn find_in_files(&mut self, _: &FindInFiles, window: &mut Window, cx: &mut Context<Self>) {
        self.find_from_editor(false, window, cx)
    }

    /// ⇧⌘H.
    pub(super) fn replace_in_files(&mut self, _: &ReplaceInFiles, window: &mut Window, cx: &mut Context<Self>) {
        self.find_from_editor(true, window, cx)
    }

    fn find_from_editor(&mut self, replace: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(search) = self.repository.as_ref().map(|repository| repository.search.clone()) else {
            return;
        };
        let text = self.text_to_find(window, cx);
        self.reveal_side_view(SideView::Search, window, cx);
        search.update(cx, |search, cx| search.find(replace, text, window, cx));
    }

    /// What the find bar holds while it is typed in, else what is selected in
    /// the active tab's editor (a diff's right side included).
    fn text_to_find(&self, window: &Window, cx: &App) -> Option<String> {
        let editor = match self.editors.group.active()? {
            TabKey::File(_) => self.editors.active_buffer()?.read(cx).visible_editor()?.clone(),
            TabKey::Revision { .. } => self.editors.active_revision()?.read(cx).editor()?.clone(),
            TabKey::Output(output) => self.editors.outputs.get(output)?.read(cx).editor().clone(),
            TabKey::Settings => return None,
            _ => return Some(self.editors.diff.read(cx).selected_text(cx)),
        };
        let editor = editor.read(cx);
        let finding = window.context_stack().iter().any(|context| context.contains(FIND_BAR_CONTEXT));
        Some(match finding {
            true => editor.search_session().query.to_string(),
            false => editor.selected_text().to_string(),
        })
    }

    pub(super) fn has_search_results(&self, cx: &App) -> bool {
        self.repository.as_ref().is_some_and(|repository| repository.search.read(cx).has_results())
    }

    /// F4.
    pub(super) fn focus_next_search_result(
        &mut self,
        _: &FocusNextSearchResult,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_search_result(true, window, cx)
    }

    /// ⇧F4.
    pub(super) fn focus_previous_search_result(
        &mut self,
        _: &FocusPreviousSearchResult,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_search_result(false, window, cx)
    }

    fn open_search_result(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(search) = self.repository.as_ref().map(|repository| repository.search.clone()) else {
            return;
        };
        self.reveal_side_view(SideView::Search, window, cx);
        search.update(cx, |search, cx| search.open_beside(forward, cx));
    }

    /// 「在文件夹中查找...」 of the explorer's focused folder; on a file the
    /// key does nothing.
    pub(super) fn find_in_focused_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let folder = self.repository.as_ref().and_then(|repository| {
            let explorer = &repository.explorer;
            let is_dir = explorer.rows()[explorer.focused_ix()?].is_dir;
            is_dir.then(|| explorer.target().map(str::to_owned)).flatten()
        });
        if let Some(folder) = folder {
            self.find_in_folder(&folder, window, cx);
        }
    }

    pub(super) fn find_in_folder(&mut self, folder: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(search) = self.repository.as_ref().map(|repository| repository.search.clone()) else {
            return;
        };
        self.reveal_side_view(SideView::Search, window, cx);
        search.update(cx, |search, cx| search.find_in_folder(folder, window, cx));
    }
}
