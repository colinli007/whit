//! VS Code's search view in the side bar (`search`): what to look for, the
//! search itself and what it says about its results. `search_list` draws the
//! results, `search_replace` replaces them.
//!
//! The results answer the query, not the disk: they change when the query does,
//! when the user edits one of their files, or when one is deleted, and stay
//! put while a CLI rewrites files behind them (design 1).
//!
//! Searching goes after Zed's project search (`crates/project/src/
//! project_search.rs`, rewritten): workers hand batches to the view at its
//! pace, and open buffers stand in for their files.
use std::{
    collections::{BTreeSet, HashMap},
    ops::Range,
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use gpui_kit::component::{
    ActiveTheme as _, Icon, Sizable as _, h_flex,
    input::{Input, InputEvent, Textarea},
    tooltip::Tooltip,
    v_flex,
};
use gpui_kit::{TestSupportExt as _, prelude::FluentBuilder as _, *};

use super::{
    OpenAs, Workbench,
    file_buffer::{FileBuffer, FileBufferEvent, SaveError, SearchHighlights},
    scm_panel::{TITLE_ACTION_SIZE, icon_button},
    search_field::{Field, FieldInput},
    search_results::{Row, SearchResults},
};
use crate::{
    codicons::Codicon,
    search::{
        CompiledQuery, FileMatches, OpenFile, Position, Replacer, SearchQuery, escape_regex,
        typing_delay_factor,
    },
    session::{SavedSearch, SavedSearchHistory},
    theme::colors,
};

/// The view, its text fields and its results, for their keys.
pub const SEARCH_CONTEXT: &str = "Search";
pub const SEARCH_INPUT_CONTEXT: &str = "Search > Input";
pub const SEARCH_RESULTS_CONTEXT: &str = "SearchResults";

actions!(
    search,
    [
        ToggleCaseSensitive,
        ToggleWholeWord,
        ToggleRegex,
        TogglePreserveCase,
        ToggleDetails,
        FocusNextInput,
        FocusPreviousInput,
        InsertLineBreak,
        PreviousInHistory,
        NextInHistory,
        /// Esc in a field: stops the search, or leaves the replace box.
        Leave,
        Dismiss,
        Replace,
        ReplaceAllInRow,
        ReplaceAll,
        CopyRow,
        CopyRowPath,
        RestrictToFolder,
    ]
);

/// The view's keys, as VS Code binds them on macOS.
pub fn search_key_bindings() -> Vec<KeyBinding> {
    let mut bindings = vec![
        KeyBinding::new("alt-cmd-p", TogglePreserveCase, Some(SEARCH_CONTEXT)),
        KeyBinding::new("shift-cmd-j", ToggleDetails, Some(SEARCH_CONTEXT)),
        KeyBinding::new("alt-cmd-enter", ReplaceAll, Some(SEARCH_CONTEXT)),
        KeyBinding::new("cmd-down", FocusNextInput, Some(SEARCH_INPUT_CONTEXT)),
        KeyBinding::new("cmd-up", FocusPreviousInput, Some(SEARCH_INPUT_CONTEXT)),
        KeyBinding::new("tab", FocusNextInput, Some(SEARCH_INPUT_CONTEXT)),
        KeyBinding::new("shift-tab", FocusPreviousInput, Some(SEARCH_INPUT_CONTEXT)),
        KeyBinding::new("ctrl-enter", InsertLineBreak, Some(SEARCH_INPUT_CONTEXT)),
        KeyBinding::new("up", PreviousInHistory, Some(SEARCH_INPUT_CONTEXT)),
        KeyBinding::new("down", NextInHistory, Some(SEARCH_INPUT_CONTEXT)),
        KeyBinding::new("escape", Leave, Some(SEARCH_INPUT_CONTEXT)),
        KeyBinding::new("cmd-backspace", Dismiss, Some(SEARCH_RESULTS_CONTEXT)),
        KeyBinding::new("shift-cmd-1", Replace, Some(SEARCH_RESULTS_CONTEXT)),
        KeyBinding::new("shift-cmd-enter", ReplaceAllInRow, Some(SEARCH_RESULTS_CONTEXT)),
        KeyBinding::new("cmd-c", CopyRow, Some(SEARCH_RESULTS_CONTEXT)),
        KeyBinding::new("alt-shift-f", RestrictToFolder, Some(SEARCH_RESULTS_CONTEXT)),
    ];
    // The results take them too, over the window's keys for a tab's path.
    for context in [SEARCH_CONTEXT, SEARCH_RESULTS_CONTEXT] {
        bindings.extend([
            KeyBinding::new("alt-cmd-c", ToggleCaseSensitive, Some(context)),
            KeyBinding::new("alt-cmd-w", ToggleWholeWord, Some(context)),
            KeyBinding::new("alt-cmd-r", ToggleRegex, Some(context)),
        ]);
    }
    // On a file or folder it copies the path, on a match it toggles.
    bindings.push(KeyBinding::new("alt-cmd-c", CopyRowPath, Some(SEARCH_RESULTS_CONTEXT)));
    bindings
}

/// `search.searchOnTypeDebouncePeriod`.
const TYPING_DELAY: Duration = Duration::from_millis(300);
/// How long the results of the search before stay while one starts, so that
/// typing does not flash (`SearchModel._startStreamDelay`).
const KEEP_OLD_RESULTS: Duration = Duration::from_millis(150);
/// `_refreshResultsScheduler`: how often a running search's results show.
const SHOW_RESULTS_EVERY: Duration = Duration::from_millis(80);
/// A typed search shows its progress only past this.
const PROGRESS_DELAY: Duration = Duration::from_millis(300);
/// `SearchUIState.SlowSearch`: from then on 「刷新」 is 「取消搜索」.
const SLOW_SEARCH: Duration = Duration::from_millis(2000);
/// `FileMatchImpl._updateScheduler`: an edited file is searched again.
const REMATCH_DELAY: Duration = Duration::from_millis(250);
/// `addToSearchHistoryDelayer`: how long a typed search stands before it
/// counts as used.
const HISTORY_DELAY: Duration = Duration::from_millis(2000);

/// What the view asks of the window.
pub(super) enum SearchPanelEvent {
    /// Opens a result in its file, or with `preview` its replace preview.
    Open { path: Arc<Path>, range: Range<Position>, open_as: OpenAs, focus: bool, preview: bool },
    RevealInExplorer(Arc<Path>),
    /// Matches or their replacement changed, for the replace previews.
    Changed,
    /// The results went, for those of a new search or for none.
    Cleared,
    /// A file was replaced in and could not be saved.
    SaveFailed { path: Arc<Path>, error: SaveError },
}

/// One of the text fields, in the order ⌘↓ goes through them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum FieldName {
    Search,
    Replace,
    Include,
    Exclude,
}

/// How the last search ended, which the line above the results tells.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Outcome {
    /// Nothing searched for, or cleared.
    None,
    Running,
    Done { limited: bool },
    Cancelled,
    /// 「全部替换」 done: what it did.
    Replaced(String),
}

/// Ends the threads of a search when it is dropped: dropping the task alone
/// would leave them running (design 3).
#[derive(Default)]
struct Cancelled(Arc<AtomicBool>);

impl Drop for Cancelled {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

struct RunningSearch {
    query: Arc<CompiledQuery>,
    /// What was found since the list last took it in.
    found: Arc<Mutex<Vec<FileMatches>>>,
    /// The results of the search before still show.
    waiting: bool,
    progress: bool,
    slow: bool,
    _cancelled: Cancelled,
    _tasks: [Task<()>; 3],
}

/// A file with a tab, as the window last told.
struct OpenTab {
    path: Arc<Path>,
    buffer: Entity<FileBuffer>,
    _edits: Subscription,
}

pub(super) struct SearchPanel {
    pub(super) root: Arc<Path>,
    /// Only read while drawing, for the git colors and the folder's state.
    pub(super) workbench: WeakEntity<Workbench>,
    pub(super) search: Field,
    pub(super) replace: Field,
    pub(super) include: Field,
    pub(super) exclude: Field,
    case_sensitive: bool,
    whole_word: bool,
    regex: bool,
    preserve_case: bool,
    open_editors_only: bool,
    use_excludes: bool,
    pub(super) replace_shown: bool,
    details_shown: bool,
    /// The results list had the keyboard last, rather than a field.
    results_last: bool,
    pub(super) results: SearchResults,
    pub(super) results_focus: FocusHandle,
    /// Takes the keyboard on a click between the fields, for the view's keys
    /// to go on working.
    view_focus: FocusHandle,
    pub(super) scroll: UniformListScrollHandle,
    pub(super) hovered_row: Option<usize>,
    pub(super) list_hovered: bool,
    /// The query the list's results are of.
    pub(super) shown_query: Option<Arc<CompiledQuery>>,
    pub(super) replacer: Replacer,
    /// The match the editor was last taken to.
    pub(super) current: Option<(Arc<Path>, Range<Position>)>,
    pub(super) outcome: Outcome,
    /// What is wrong with the expression or the patterns.
    error: Option<SharedString>,
    running: Option<RunningSearch>,
    typing: Option<Task<()>>,
    remember: Option<Task<()>>,
    rematching: HashMap<Arc<Path>, Task<()>>,
    tabs: Vec<OpenTab>,
    /// The side bar shows this view: its matches are lit in the editors.
    visible: bool,
    /// The next search does not end until a test lets it.
    #[cfg(test)]
    pub(super) held: Option<futures_channel::oneshot::Receiver<()>>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<SearchPanelEvent> for SearchPanel {}

impl SearchPanel {
    pub fn new(
        root: &Path,
        saved: SavedSearch,
        workbench: WeakEntity<Workbench>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let history = saved.history;
        let search = Field::lines(&saved.pattern, history.search, "搜索", window, cx);
        let replace = Field::lines(&saved.replacement, history.replace, "替换", window, cx);
        let include =
            Field::line(&saved.include, history.include, "例如 *.ts, src/**/include", window, cx);
        let exclude =
            Field::line(&saved.exclude, history.exclude, "例如 *.ts, src/**/exclude", window, cx);
        let results_focus = cx.focus_handle();
        let mut subscriptions = vec![cx.on_focus(&results_focus, window, |this, _, cx| {
            this.results_last = true;
            cx.notify();
        })];
        use FieldName::{Exclude, Include, Replace, Search};
        for (name, field) in
            [(Search, &search), (Replace, &replace), (Include, &include), (Exclude, &exclude)]
        {
            let on_event = move |this: &mut Self, event: &InputEvent, window: &mut Window, cx: &mut Context<Self>| {
                this.field_event(name, event, window, cx)
            };
            subscriptions.push(field.subscribe(window, cx, on_event));
        }
        let root: Arc<Path> = root.into();
        let mut panel = Self {
            results: SearchResults::new(root.clone(), saved.tree),
            root,
            workbench,
            search,
            replace,
            include,
            exclude,
            case_sensitive: saved.case_sensitive,
            whole_word: saved.whole_word,
            regex: saved.regex,
            preserve_case: saved.preserve_case,
            open_editors_only: saved.open_editors_only,
            use_excludes: saved.use_excludes,
            replace_shown: saved.replace_shown,
            details_shown: saved.details_shown,
            results_last: false,
            results_focus,
            view_focus: cx.focus_handle(),
            scroll: UniformListScrollHandle::new(),
            hovered_row: None,
            list_hovered: false,
            shown_query: None,
            replacer: Replacer::new("", &SearchQuery::default(), false),
            current: None,
            outcome: Outcome::None,
            error: None,
            running: None,
            typing: None,
            remember: None,
            rematching: HashMap::new(),
            tabs: Vec::new(),
            visible: false,
            #[cfg(test)]
            held: None,
            _subscriptions: subscriptions,
        };
        panel.read_replacement(cx);
        panel
    }

    /// The view for the next launch. What it found is not kept.
    pub fn saved(&self, cx: &App) -> SavedSearch {
        let used = |field: &Field| field.history.used().to_vec();
        SavedSearch {
            pattern: self.search.text(cx),
            case_sensitive: self.case_sensitive,
            whole_word: self.whole_word,
            regex: self.regex,
            replacement: self.replace.text(cx),
            preserve_case: self.preserve_case,
            include: self.include.text(cx),
            exclude: self.exclude.text(cx),
            open_editors_only: self.open_editors_only,
            use_excludes: self.use_excludes,
            replace_shown: self.replace_shown,
            details_shown: self.details_shown,
            tree: self.results.is_tree(),
            history: SavedSearchHistory {
                search: used(&self.search),
                replace: used(&self.replace),
                include: used(&self.include),
                exclude: used(&self.exclude),
            },
        }
    }

    fn query(&self, cx: &App) -> SearchQuery {
        SearchQuery {
            pattern: self.search.text(cx),
            case_sensitive: self.case_sensitive,
            whole_word: self.whole_word,
            regex: self.regex,
            include: self.include.text(cx),
            exclude: self.exclude.text(cx),
            open_editors_only: self.open_editors_only,
            use_excludes: self.use_excludes,
        }
    }

    pub(super) fn field(&self, name: FieldName) -> &Field {
        match name {
            FieldName::Search => &self.search,
            FieldName::Replace => &self.replace,
            FieldName::Include => &self.include,
            FieldName::Exclude => &self.exclude,
        }
    }

    fn field_mut(&mut self, name: FieldName) -> &mut Field {
        match name {
            FieldName::Search => &mut self.search,
            FieldName::Replace => &mut self.replace,
            FieldName::Include => &mut self.include,
            FieldName::Exclude => &mut self.exclude,
        }
    }

    /// The fields on screen, from the top.
    fn shown_fields(&self) -> Vec<FieldName> {
        let mut names = vec![FieldName::Search];
        names.extend(self.replace_shown.then_some(FieldName::Replace));
        if self.details_shown {
            names.extend([FieldName::Include, FieldName::Exclude]);
        }
        names
    }

    fn focused_field(&self, window: &Window, cx: &App) -> Option<FieldName> {
        self.shown_fields().into_iter().find(|name| self.field(*name).is_focused(window, cx))
    }

    fn field_event(&mut self, name: FieldName, event: &InputEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            InputEvent::Change => self.typed(name, cx),
            InputEvent::PressEnter { .. } => {
                self.remember_fields(cx);
                match name {
                    // VS Code's Enter in the replace box only searches anew.
                    FieldName::Replace if !self.results.is_empty() => {}
                    _ => self.start(false, cx),
                }
            }
            InputEvent::Focus | InputEvent::Blur => {
                let focused = matches!(event, InputEvent::Focus);
                self.results_last &= !focused;
                self.field(name).show_placeholder(focused, window, cx);
                cx.notify();
            }
        }
    }

    /// The user changed a field: the search follows once typing pauses; a
    /// replacement shows in the results without a search.
    fn typed(&mut self, name: FieldName, cx: &mut Context<Self>) {
        if name == FieldName::Replace {
            let task = cx.spawn(async move |this, cx| {
                cx.background_executor().timer(REMATCH_DELAY).await;
                this.update(cx, |this, cx| this.replacement_changed(cx)).ok();
            });
            self.typing = Some(task);
            return;
        }
        let query = self.query(cx);
        self.error = match query.pattern.is_empty() {
            true => None,
            false => CompiledQuery::new(query.clone()).err().map(Into::into),
        };
        cx.notify();
        if self.error.is_some() {
            // What is being typed is not an expression yet.
            self.typing = None;
            return;
        }
        let delay = match name {
            FieldName::Search => TYPING_DELAY * typing_delay_factor(&query),
            _ => TYPING_DELAY,
        };
        self.typing = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            this.update(cx, |this, cx| this.start(true, cx)).ok();
        }));
    }

    fn replacement_changed(&mut self, cx: &mut Context<Self>) {
        self.typing = None;
        self.read_replacement(cx);
        cx.emit(SearchPanelEvent::Changed);
        cx.notify();
    }

    pub(super) fn read_replacement(&mut self, cx: &App) {
        self.replacer = Replacer::new(&self.replace.text(cx), &self.query(cx), self.preserve_case);
    }

    /// Counts what the fields hold as used.
    fn remember_fields(&mut self, cx: &App) {
        self.remember = None;
        for name in [FieldName::Search, FieldName::Replace, FieldName::Include, FieldName::Exclude] {
            let text = self.field(name).text(cx);
            self.field_mut(name).history.add(&text);
        }
    }

    /// Searches for what the fields say, dropping a search still going on.
    pub(super) fn start(&mut self, typed: bool, cx: &mut Context<Self>) {
        self.typing = None;
        self.running = None;
        self.error = None;
        cx.notify();
        let query = self.query(cx);
        if query.pattern.is_empty() {
            self.forget_results(cx);
            return;
        }
        let query = match CompiledQuery::new(query) {
            Ok(query) => Arc::new(query),
            Err(error) => {
                self.error = Some(error.into());
                return;
            }
        };
        self.remember = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(HISTORY_DELAY).await;
            this.update(cx, |this, cx| this.remember_fields(cx)).ok();
        }));

        let found = Arc::new(Mutex::new(Vec::new()));
        let cancelled = Cancelled::default();
        let work = cx.background_spawn({
            let (query, found, cancelled) = (query.clone(), found.clone(), cancelled.0.clone());
            let (root, open_files) = (self.root.clone(), self.open_files(cx));
            #[cfg(test)]
            let held = self.held.take();
            async move {
                let ended = query.run(&root, &open_files, &cancelled, &|file| {
                    found.lock().unwrap_or_else(|error| error.into_inner()).push(file)
                });
                #[cfg(test)]
                if let Some(held) = held {
                    held.await.ok();
                }
                ended
            }
        });
        let finish = cx.spawn(async move |this, cx| {
            let ended = work.await;
            this.update(cx, |this, cx| this.finish(ended, cx)).ok();
        });
        let show = cx.spawn(async move |this, cx| {
            let mut pause = KEEP_OLD_RESULTS;
            loop {
                cx.background_executor().timer(pause).await;
                pause = SHOW_RESULTS_EVERY;
                if this.update(cx, |this, cx| this.take_found(cx)).is_err() {
                    break;
                }
            }
        });
        let time = cx.spawn(async move |this, cx| {
            let mark = |this: &WeakEntity<Self>, cx: &mut AsyncApp, mark: fn(&mut RunningSearch)| {
                this.update(cx, |this, cx| {
                    this.running.as_mut().map(mark);
                    cx.notify();
                })
            };
            cx.background_executor().timer(PROGRESS_DELAY).await;
            mark(&this, cx, |running| running.progress = true).ok();
            cx.background_executor().timer(SLOW_SEARCH - PROGRESS_DELAY).await;
            mark(&this, cx, |running| running.slow = true).ok();
        });
        self.running = Some(RunningSearch {
            query,
            found,
            waiting: true,
            progress: !typed,
            slow: false,
            _cancelled: cancelled,
            _tasks: [finish, show, time],
        });
    }

    /// The files with a tab inside the folder, as their editors have them.
    fn open_files(&self, cx: &App) -> Vec<OpenFile> {
        let tabs = self.tabs.iter().filter(|tab| tab.path.starts_with(&self.root));
        let files = tabs.map(|tab| OpenFile {
            path: tab.path.clone(),
            text: tab.buffer.read(cx).editor().map(|editor| editor.read(cx).value().as_ref().into()),
        });
        files.collect()
    }

    /// Takes in what the running search found since the last time; the first
    /// time instead of the results before.
    fn take_found(&mut self, cx: &mut Context<Self>) {
        let Some(running) = self.running.as_mut() else { return };
        let found = std::mem::take(&mut *running.found.lock().unwrap_or_else(|error| error.into_inner()));
        if std::mem::take(&mut running.waiting) {
            let query = running.query.clone();
            cx.emit(SearchPanelEvent::Cleared);
            self.results.clear();
            self.rematching.clear();
            self.current = None;
            self.hovered_row = None;
            self.shown_query = Some(query);
            self.outcome = Outcome::Running;
            self.read_replacement(cx);
            self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        } else if found.is_empty() {
            return;
        }
        self.results.add(found);
        self.results_changed(cx);
    }

    fn finish(&mut self, ended: Result<bool, String>, cx: &mut Context<Self>) {
        self.take_found(cx);
        self.running = None;
        match ended {
            Ok(limited) => self.outcome = Outcome::Done { limited },
            Err(error) => {
                self.forget_results(cx);
                self.error = Some(error.into());
            }
        }
        cx.notify();
    }

    /// Stops the search, keeping what it found. Whether there was one.
    pub(super) fn cancel(&mut self, cx: &mut Context<Self>) -> bool {
        self.typing = None;
        self.take_found(cx);
        let running = self.running.take().is_some();
        if running {
            self.outcome = Outcome::Cancelled;
            cx.notify();
        }
        running
    }

    /// What the list shows changed: the editors' highlights and the replace
    /// previews follow.
    pub(super) fn results_changed(&mut self, cx: &mut Context<Self>) {
        self.light_matches(cx);
        cx.emit(SearchPanelEvent::Changed);
        cx.notify();
    }

    pub(super) fn forget_results(&mut self, cx: &mut Context<Self>) {
        cx.emit(SearchPanelEvent::Cleared);
        self.running = None;
        self.results.clear();
        self.rematching.clear();
        self.current = None;
        self.shown_query = None;
        self.outcome = Outcome::None;
        self.results_changed(cx);
    }

    /// The window's file tabs changed.
    pub fn set_tabs(&mut self, tabs: Vec<(Arc<Path>, Entity<FileBuffer>)>, cx: &mut Context<Self>) {
        let same = tabs.len() == self.tabs.len()
            && tabs.iter().zip(&self.tabs).all(|((_, buffer), tab)| *buffer == tab.buffer);
        if same {
            return;
        }
        let tabs = tabs.into_iter().map(|(path, buffer)| {
            let edits = cx.subscribe(&buffer, {
                let path = path.clone();
                move |this, _, event, cx| {
                    if matches!(event, FileBufferEvent::Edited) {
                        this.rematch_later(path.clone(), cx);
                    }
                }
            });
            OpenTab { path, buffer, _edits: edits }
        });
        self.tabs = tabs.collect();
        self.light_matches(cx);
    }

    /// An edited file among the results is searched again, as it is in its
    /// editor, once typing pauses.
    fn rematch_later(&mut self, path: Arc<Path>, cx: &mut Context<Self>) {
        let Some(query) = self.shown_query.clone().filter(|_| self.results.file(&path).is_some()) else {
            return;
        };
        let task = cx.spawn({
            let path = path.clone();
            async move |this, cx| {
                cx.background_executor().timer(REMATCH_DELAY).await;
                let text = this.update(cx, |this, cx| {
                    let tab = this.tabs.iter().find(|tab| tab.path == path)?;
                    Some(tab.buffer.read(cx).editor()?.read(cx).value())
                });
                let Ok(Some(text)) = text else { return };
                let matches = cx.background_spawn(async move { query.search_text(&text) }).await;
                this.update(cx, |this, cx| {
                    this.results.update_file(&path, matches);
                    this.results_changed(cx);
                })
                .ok();
            }
        });
        self.rematching.insert(path, task);
    }

    /// Something changed on disk: results of files that are gone go too, the
    /// others stay as they were found.
    pub fn disk_changed(&mut self, changed: Option<&BTreeSet<String>>, cx: &mut Context<Self>) {
        let is_changed = |path: &Path| match (changed, path.strip_prefix(&self.root)) {
            (Some(changed), Ok(path)) => changed.contains(path.to_string_lossy().as_ref()),
            _ => true,
        };
        let paths = self.results.files().map(|file| file.path.clone());
        let paths: Vec<Arc<Path>> = paths.filter(|path| is_changed(path)).collect();
        if paths.is_empty() {
            return;
        }
        let gone = cx.background_spawn(async move {
            paths.into_iter().filter(|path| !path.exists()).collect::<Vec<_>>()
        });
        cx.spawn(async move |this, cx| {
            let gone = gone.await;
            if !gone.is_empty() {
                this.update(cx, |this, cx| {
                    this.results.remove_files(&gone);
                    this.results_changed(cx);
                })
                .ok();
            }
        })
        .detach();
    }

    /// The side bar shows this view or another one, or none.
    pub fn set_visible(&mut self, visible: bool, cx: &mut Context<Self>) {
        if self.visible != visible {
            self.visible = visible;
            self.light_matches(cx);
        }
    }

    /// Lights the matches in every file with a tab, while the view shows.
    pub(super) fn light_matches(&self, cx: &mut Context<Self>) {
        for tab in &self.tabs {
            let file = self.results.file(&tab.path).filter(|_| self.visible);
            let current = self.current.as_ref().filter(|(path, _)| *path == tab.path);
            let highlights = file.map(|file| SearchHighlights {
                matches: file.matches.iter().map(|found| found.range.clone()).collect(),
                current: current.map(|(_, range)| range.clone()),
            });
            tab.buffer.update(cx, |buffer, cx| {
                buffer.set_search_highlights(highlights.unwrap_or_default(), cx)
            });
        }
    }

    /// Takes the keyboard as VS Code's `SearchView.focus`: the results if they
    /// had it last, else the search box.
    pub fn focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.results_last && !self.results.is_empty() {
            true => window.focus(&self.results_focus, cx),
            false => self.search.focus_and_select(window, cx),
        }
    }

    /// 「在文件中查找」 and 「在文件中替换」: `selected` comes from the editor.
    pub fn find(&mut self, replace: bool, selected: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.replace_shown = replace;
        if let Some(selected) = selected.filter(|text| !text.is_empty()) {
            let pattern = if self.regex { escape_regex(&selected) } else { selected };
            self.search.set_text(&pattern, window, cx);
            self.start(true, cx);
        }
        self.search.focus_and_select(window, cx);
        cx.notify();
    }

    /// 「在文件夹中查找...」: searches only `folder`, a path under the root.
    pub fn find_in_folder(&mut self, folder: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.set_pattern(FieldName::Include, &super::search_list::folder_pattern(folder), window, cx);
        self.search.focus_and_select(window, cx);
    }

    /// Sets a file pattern for the user, shows it and searches.
    pub(super) fn set_pattern(&mut self, name: FieldName, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.details_shown = true;
        self.field(name).set_text(text, window, cx);
        self.start(false, cx);
    }

    /// 「清除搜索结果」: the search with its results; with no search to clear,
    /// the file patterns.
    fn clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let fields_empty = self.search.text(cx).is_empty() && self.replace.text(cx).is_empty();
        let cleared: &[FieldName] = match fields_empty {
            true => &[FieldName::Include, FieldName::Exclude],
            false => &[FieldName::Search, FieldName::Replace],
        };
        for name in cleared {
            self.field(*name).set_text("", window, cx);
        }
        self.typing = None;
        self.error = None;
        self.forget_results(cx);
        self.read_replacement(cx);
        self.search.focus_and_select(window, cx);
    }

    fn can_clear(&self, cx: &App) -> bool {
        let fields = [&self.search, &self.replace, &self.include, &self.exclude];
        self.outcome != Outcome::None || fields.into_iter().any(|field| !field.text(cx).is_empty())
    }

    /// 「在所有文件中再次搜索」.
    fn search_everywhere(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.include.set_text("", window, cx);
        self.exclude.set_text("", window, cx);
        self.open_editors_only = false;
        self.start(false, cx);
    }

    fn toggle(&mut self, toggle: Toggle, cx: &mut Context<Self>) {
        let on = self.toggle_mut(toggle);
        *on = !*on;
        match toggle {
            Toggle::PreserveCase => self.replacement_changed(cx),
            _ => self.start(false, cx),
        }
    }

    fn toggle_mut(&mut self, toggle: Toggle) -> &mut bool {
        match toggle {
            Toggle::CaseSensitive => &mut self.case_sensitive,
            Toggle::WholeWord => &mut self.whole_word,
            Toggle::Regex => &mut self.regex,
            Toggle::PreserveCase => &mut self.preserve_case,
            Toggle::OpenEditorsOnly => &mut self.open_editors_only,
            Toggle::UseExcludes => &mut self.use_excludes,
        }
    }

    fn is_on(&self, toggle: Toggle) -> bool {
        match toggle {
            Toggle::CaseSensitive => self.case_sensitive,
            Toggle::WholeWord => self.whole_word,
            Toggle::Regex => self.regex,
            Toggle::PreserveCase => self.preserve_case,
            Toggle::OpenEditorsOnly => self.open_editors_only,
            Toggle::UseExcludes => self.use_excludes,
        }
    }

    fn toggle_replace(&mut self, cx: &mut Context<Self>) {
        self.replace_shown = !self.replace_shown;
        cx.emit(SearchPanelEvent::Changed);
        cx.notify();
    }

    fn toggle_details(&mut self, _: &ToggleDetails, window: &mut Window, cx: &mut Context<Self>) {
        self.details_shown = !self.details_shown;
        match self.details_shown {
            true => self.include.focus_and_select(window, cx),
            false => self.search.focus_and_select(window, cx),
        }
        cx.notify();
    }

    fn focus_next_input(&mut self, _: &FocusNextInput, window: &mut Window, cx: &mut Context<Self>) {
        let fields = self.shown_fields();
        let at = self.focused_field(window, cx).and_then(|name| fields.iter().position(|field| *field == name));
        match at.and_then(|at| fields.get(at + 1)) {
            Some(next) => self.field(*next).focus_and_select(window, cx),
            None => self.focus_results(window, cx),
        }
    }

    pub(super) fn focus_previous_input(&mut self, _: &FocusPreviousInput, window: &mut Window, cx: &mut Context<Self>) {
        let fields = self.shown_fields();
        let previous = match self.focused_field(window, cx) {
            Some(name) => fields.iter().position(|field| *field == name).and_then(|at| at.checked_sub(1)),
            // From the results.
            None => Some(fields.len() - 1),
        };
        if let Some(previous) = previous {
            self.field(fields[previous]).focus_and_select(window, cx);
        }
    }

    /// The keyboard to the results, on a row.
    fn focus_results(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(first) = self.results.rows().first().cloned() else { return };
        if self.results.selection.focus().is_none() {
            self.results.selection.select(first);
        }
        window.focus(&self.results_focus, cx);
        cx.notify();
    }

    fn insert_line_break(&mut self, _: &InsertLineBreak, window: &mut Window, cx: &mut Context<Self>) {
        let Some(name) = self.focused_field(window, cx) else { return };
        if let FieldInput::Lines(input) = &self.field(name).input {
            input.update(cx, |input, cx| input.insert("\n", window, cx));
        }
    }

    fn previous_in_history(&mut self, _: &PreviousInHistory, window: &mut Window, cx: &mut Context<Self>) {
        self.browse_history(false, window, cx)
    }

    fn next_in_history(&mut self, _: &NextInHistory, window: &mut Window, cx: &mut Context<Self>) {
        self.browse_history(true, window, cx)
    }

    /// ↑ and ↓ in a field: what was used before or after, or just the cursor
    /// in text of several lines.
    fn browse_history(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) {
        use gpui_kit::component::input::{MoveDown, MoveUp};
        let Some(name) = self.focused_field(window, cx) else { return };
        if !self.field(name).is_at(forward, cx) {
            let step: Box<dyn Action> = if forward { Box::new(MoveDown) } else { Box::new(MoveUp) };
            window.dispatch_action(step, cx);
            return;
        }
        let field = self.field_mut(name);
        let changed = if forward { field.show_next(window, cx) } else { field.show_previous(window, cx) };
        if changed {
            self.typed(name, cx);
        }
    }

    fn leave(&mut self, _: &Leave, window: &mut Window, cx: &mut Context<Self>) {
        if self.focused_field(window, cx) == Some(FieldName::Replace) {
            self.replace_shown = false;
            cx.emit(SearchPanelEvent::Changed);
            cx.notify();
            self.search.focus_and_select(window, cx);
        } else if self.cancel(cx) {
            self.search.focus_and_select(window, cx);
        }
    }

    fn toggle_tree(&mut self, cx: &mut Context<Self>) {
        self.results.set_tree(!self.results.is_tree());
        cx.notify();
    }

    /// The view's buttons, for the side bar's title row.
    pub fn title_actions(&self, cx: &mut Context<Self>) -> AnyElement {
        let empty = self.results.is_empty();
        let refresh = match self.running.as_ref().is_some_and(|running| running.slow) {
            true => icon_button("search-cancel", Codicon::SearchStop, TITLE_ACTION_SIZE, false)
                .tooltip("取消搜索")
                .on_click(cx.listener(|this, _, _, cx| {
                    this.cancel(cx);
                })),
            false => {
                let disabled = self.search.text(cx).is_empty();
                icon_button("search-refresh", Codicon::Refresh, TITLE_ACTION_SIZE, disabled)
                    .tooltip("刷新")
                    .on_click(cx.listener(|this, _, _, cx| this.start(false, cx)))
            }
        };
        let clear = icon_button("search-clear", Codicon::ClearAll, TITLE_ACTION_SIZE, !self.can_clear(cx))
            .tooltip("清除搜索结果")
            .on_click(cx.listener(|this, _, window, cx| this.clear(window, cx)));
        // Drawn as the list is now, not as it would be.
        let (icon, label) = match self.results.is_tree() {
            true => (Codicon::ListTree, "以列表形式查看"),
            false => (Codicon::ListFlat, "以树形式查看"),
        };
        let tree = icon_button("search-view-mode", icon, TITLE_ACTION_SIZE, empty)
            .tooltip(label)
            .on_click(cx.listener(|this, _, _, cx| this.toggle_tree(cx)));
        let fold = match empty || self.results.can_collapse() {
            true => icon_button("search-collapse-all", Codicon::CollapseAll, TITLE_ACTION_SIZE, empty)
                .tooltip("全部折叠")
                .on_click(cx.listener(|this, _, _, cx| {
                    this.results.collapse_deepest();
                    cx.notify();
                })),
            false => icon_button("search-expand-all", Codicon::ExpandAll, TITLE_ACTION_SIZE, false)
                .tooltip("全部展开")
                .on_click(cx.listener(|this, _, _, cx| {
                    this.results.expand_all();
                    cx.notify();
                })),
        };
        h_flex()
            .flex_none()
            .pl(px(4.))
            // As the source control view's: 12px from the edge less the border.
            .pr(px(11.))
            .gap(px(4.))
            .children([refresh, clear, tree, fold])
            .into_any_element()
    }

    /// The line above the results, with its links.
    pub(super) fn message(&self, cx: &App) -> Option<Message> {
        let (files, matches) = (self.results.file_count(), self.results.match_count());
        let mut message = Message::default();
        match &self.outcome {
            Outcome::None => return None,
            Outcome::Replaced(text) => message.text(text),
            Outcome::Running if matches == 0 => return None,
            _ if matches > 0 => {
                message.text(&match (files, matches) {
                    (1, 1) => format!("{matches} 个结果，包含于 {files} 个文件中"),
                    _ => format!("{files} 文件中有 {matches} 个结果"),
                });
                if !self.use_excludes {
                    message.text(&format!(" - {} (", "已禁止排除设置和忽略文件"));
                    message.link("启用", Link::UseExcludes);
                    message.text(")");
                }
                if self.open_editors_only {
                    message.text(&format!(" - {} (", "仅在打开的文件中搜索"));
                    message.link("禁用", Link::AllFiles);
                    message.text(")");
                }
            }
            Outcome::Cancelled => {
                message.text("在找到结果前取消了搜索 - ");
                message.link("再次搜索", Link::SearchAgain);
            }
            _ => {
                let (include, exclude) = (self.include.text(cx), self.exclude.text(cx));
                let limited = self.open_editors_only || !include.is_empty() || !exclude.is_empty();
                message.text(&nothing_found(&include, &exclude, self.open_editors_only));
                if limited {
                    message.text(" - ");
                    message.link("在所有文件中再次搜索", Link::SearchEverywhere);
                }
            }
        }
        Some(message)
    }

    pub(super) fn follow(&mut self, link: Link, window: &mut Window, cx: &mut Context<Self>) {
        match link {
            Link::SearchAgain => self.start(false, cx),
            Link::SearchEverywhere => self.search_everywhere(window, cx),
            Link::UseExcludes | Link::AllFiles => {
                self.details_shown = true;
                self.toggle(if link == Link::UseExcludes { Toggle::UseExcludes } else { Toggle::OpenEditorsOnly }, cx)
            }
        }
    }

    fn render_message(&self, message: Message, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (link, text) = (cx.theme().link, SharedString::from(message.text));
        let ranges: Vec<Range<usize>> = message.links.iter().map(|(range, _)| range.clone()).collect();
        let lit = ranges.iter().map(|range| (range.clone(), HighlightStyle::color(link)));
        let links: Vec<Link> = message.links.iter().map(|(_, link)| *link).collect();
        let this = cx.entity();
        div()
            .id("search-message")
            .test_support()
            .aria_label(text.clone())
            .px(px(22.))
            .pb(px(8.))
            .line_height(px(18.2))
            .text_color(colors::search_results_info())
            .child(
                InteractiveText::new("search-message-text", StyledText::new(text).with_highlights(lit))
                    .on_click(ranges, move |ix, window, cx| {
                        this.update(cx, |this, cx| this.follow(links[ix], window, cx))
                    }),
            )
    }

    /// The text box with its toggles over its right end.
    fn render_field(&self, name: FieldName, toggles: &[Toggle], window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let field = self.field(name);
        let (label, lowest) = match name {
            FieldName::Search => ("搜索: 键入搜索词，然后按 Enter 进行搜索", 26.),
            FieldName::Replace => ("替换: 键入待替换词，然后按 Enter 进行预览", 26.),
            FieldName::Include => ("包含的文件", 25.),
            FieldName::Exclude => ("排除的文件", 25.),
        };
        let invalid = name == FieldName::Search && self.error.is_some();
        let border = match (invalid, field.is_focused(window, cx)) {
            (true, _) => colors::input_error_border(),
            (false, true) => colors::focus_border(),
            (false, false) => transparent_black(),
        };
        // The frame is ours: the component's own draws its text at the
        // library's insets, and takes no toggles in a box of several lines.
        let input = match &field.input {
            FieldInput::Lines(state) => {
                Textarea::new(state).small().appearance(false).text_size(px(13.)).line_height(px(20.)).aria_label(label).into_any_element()
            }
            FieldInput::Line(state) => {
                Input::new(state).small().appearance(false).text_size(px(13.)).line_height(px(20.)).aria_label(label).into_any_element()
            }
        };
        let toggles_width = toggles.len() as f32 * 22. + 2.;
        div()
            .id(SharedString::from(format!("search-field-{}", name.key())))
            .test_support()
            .relative()
            .w_full()
            .min_h(px(lowest))
            .flex()
            .items_center()
            .rounded(px(4.))
            .border_1()
            .border_color(border)
            .bg(colors::input_background())
            .text_size(px(13.))
            .pr(px(toggles_width))
            .child(div().flex_1().min_w_0().child(input))
            .child(
                h_flex()
                    .absolute()
                    .top(px(if name.is_pattern() { 1.5 } else { 2. }))
                    .right(px(1.))
                    .gap(px(2.))
                    .children(toggles.iter().map(|toggle| self.render_toggle(name, *toggle, cx))),
            )
            .into_any_element()
    }

    /// A click leaves the keyboard in the toggle's `field`.
    fn render_toggle(&self, field: FieldName, toggle: Toggle, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let on = self.is_on(toggle);
        let (id, icon, tooltip) = toggle.look();
        div()
            .id(id)
            .test_support()
            .aria_label(tooltip.clone())
            .aria_selected(on)
            .size(px(20.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(3.))
            .border_1()
            .border_color(if on { colors::input_option_active_border() } else { transparent_black() })
            .cursor_pointer()
            .map(|this| match on {
                true => this.bg(colors::action_bar_toggled_background()),
                false => this.hover(|style| style.bg(colors::input_option_hover())),
            })
            .child(Icon::new(icon).size(px(16.)).text_color(match on {
                true => colors::input_option_active_foreground(),
                false => cx.theme().foreground,
            }))
            .tooltip(move |window, cx| Tooltip::new(tooltip.clone()).build(window, cx))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.field(field).focus(window, cx);
                this.toggle(toggle, cx)
            }))
    }

    /// The fields above the results, VS Code's `.search-widgets-container`.
    fn render_fields(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let hover = colors::toolbar_hover();
        let chevron = if self.replace_shown { Codicon::ChevronDown } else { Codicon::ChevronRight };
        let twistie = div()
            .id("search-toggle-replace")
            .test_support()
            .aria_label("切换替换")
            .w(px(16.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(4.))
            .cursor_pointer()
            .hover(move |style| style.bg(hover))
            .child(Icon::new(chevron).size(px(16.)))
            .tooltip(|window, cx| Tooltip::new("切换替换").build(window, cx))
            .on_click(cx.listener(|this, _, _, cx| this.toggle_replace(cx)));

        let error = self.error.clone().map(|error| {
            div()
                .id("search-error")
                .test_support()
                .aria_label(error.clone())
                .mt(px(-1.))
                .p(px(4.8))
                .text_size(px(12.))
                .line_height(px(17.))
                .border_1()
                .border_color(colors::input_error_border())
                .bg(colors::input_error_background())
                .child(error)
        });
        let can_replace = self.can_replace();
        let replace = self.replace_shown.then(|| {
            let label = match can_replace {
                true => with_key("全部替换", "⌥⌘Enter"),
                false => "全部替换(提交搜索以启用)".into(),
            };
            h_flex()
                .mt(px(6.))
                .gap(px(4.))
                .items_start()
                .child(
                    div().flex_1().min_w_0().child(self.render_field(
                        FieldName::Replace,
                        &[Toggle::PreserveCase],
                        window,
                        cx,
                    )),
                )
                .child(
                    icon_button("search-replace-all", Codicon::ReplaceAll, TITLE_ACTION_SIZE, !can_replace)
                        .mt(px(1.5))
                        .tooltip(label)
                        .on_click(cx.listener(|this, _, window, cx| this.replace_all(&ReplaceAll, window, cx))),
                )
        });
        let find = h_flex()
            .items_stretch()
            .gap(px(2.))
            .child(twistie)
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(self.render_field(
                        FieldName::Search,
                        &[Toggle::CaseSensitive, Toggle::WholeWord, Toggle::Regex],
                        window,
                        cx,
                    ))
                    .children(error)
                    .children(replace),
            );

        let more = div()
            .id("search-more")
            .test_support()
            .aria_label("切换搜索详细信息")
            .absolute()
            .top_0()
            .right(px(-2.))
            .w(px(25.))
            .h(px(16.))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .child(Icon::new(Codicon::Ellipsis).size(px(16.)))
            .tooltip(|window, cx| Tooltip::new(with_key("切换搜索详细信息", "⇧⌘J")).build(window, cx))
            .on_click(cx.listener(|this, _, window, cx| this.toggle_details(&ToggleDetails, window, cx)));
        let patterns = self.details_shown.then(|| {
            let heading = |text: &'static str| {
                div().pt(px(4.)).text_size(px(11.)).line_height(px(18.2)).truncate().child(text)
            };
            v_flex()
                .pb(px(4.))
                .child(heading("包含的文件"))
                .child(self.render_field(FieldName::Include, &[Toggle::OpenEditorsOnly], window, cx))
                .child(heading("排除的文件"))
                .child(self.render_field(FieldName::Exclude, &[Toggle::UseExcludes], window, cx))
        });
        let details =
            div().relative().ml(px(18.)).min_h(px(13.)).children(patterns).child(more);

        v_flex().ml(px(2.)).mr(px(11.)).py(px(6.)).child(find).child(details)
    }
}

/// A tooltip with the command's key after it, as VS Code writes them.
pub(super) fn with_key(label: &str, key: &str) -> SharedString {
    format!("{label} ({key})").into()
}

/// VS Code's words for a search that found nothing.
fn nothing_found(include: &str, exclude: &str, open_editors_only: bool) -> String {
    match (include, exclude, open_editors_only) {
        ("", "", false) => "找不到结果。请检查配置的排除项，并查看 gitignore 文件".into(),
        (include, "", false) => format!("“{include}”中未找到任何结果"),
        ("", exclude, false) => format!("除“{exclude}”外，未找到任何结果"),
        (include, exclude, false) => format!("在“{include}”中找不到结果(“{exclude}”除外)"),
        ("", "", true) => "未在打开的编辑器中找到结果。请检查配置的排除项，并查看 gitignore 文件".into(),
        (include, "", true) => format!("未在打开的编辑器中找到与“{include}”匹配的结果"),
        ("", exclude, true) => format!("未在打开的编辑器中找到结果(“{exclude}”除外)"),
        (include, exclude, true) => {
            format!("未在打开的编辑器中找到与“{include}”匹配的结果(“{exclude}”除外)")
        }
    }
}

/// What a link in the message does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Link {
    SearchAgain,
    SearchEverywhere,
    UseExcludes,
    AllFiles,
}

/// A line of text with links in it.
#[derive(Debug, Default)]
pub(super) struct Message {
    pub text: String,
    pub links: Vec<(Range<usize>, Link)>,
}

impl Message {
    fn text(&mut self, text: &str) {
        self.text.push_str(text);
    }

    fn link(&mut self, text: &str, link: Link) {
        let start = self.text.len();
        self.text.push_str(text);
        self.links.push((start..self.text.len(), link));
    }
}

impl FieldName {
    fn key(self) -> &'static str {
        match self {
            Self::Search => "search",
            Self::Replace => "replace",
            Self::Include => "include",
            Self::Exclude => "exclude",
        }
    }

    fn is_pattern(self) -> bool {
        matches!(self, Self::Include | Self::Exclude)
    }
}

/// The switches at the fields' right ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Toggle {
    CaseSensitive,
    WholeWord,
    Regex,
    PreserveCase,
    OpenEditorsOnly,
    UseExcludes,
}

impl Toggle {
    fn look(self) -> (&'static str, Codicon, SharedString) {
        match self {
            Self::CaseSensitive => ("search-case", Codicon::CaseSensitive, with_key("区分大小写", "⌥⌘C")),
            Self::WholeWord => ("search-word", Codicon::WholeWord, with_key("全字匹配", "⌥⌘W")),
            Self::Regex => ("search-regex", Codicon::Regex, with_key("使用正则表达式", "⌥⌘R")),
            Self::PreserveCase => ("search-preserve-case", Codicon::PreserveCase, with_key("保留大小写", "⌥⌘P")),
            Self::OpenEditorsOnly => ("search-open-editors", Codicon::Book, "仅在打开的编辑器中搜索".into()),
            Self::UseExcludes => ("search-excludes", Codicon::Exclude, "使用“排除设置”与“忽略文件”".into()),
        }
    }
}

impl Render for SearchPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let progress = self.running.as_ref().is_some_and(|running| running.progress);
        let limited = self.outcome == Outcome::Done { limited: true };
        let message = self.message(cx).map(|message| self.render_message(message, cx));
        let warning = limited.then(|| {
            let text = "结果集仅包含所有匹配项的子集。请使你的搜索更加具体以减少结果。";
            h_flex()
                .id("search-limit")
                .test_support()
                .aria_label(text)
                .items_start()
                .gap(px(4.))
                .px(px(22.))
                .pb(px(8.))
                .line_height(px(18.2))
                .text_color(colors::search_results_info())
                .child(Icon::new(Codicon::Warning).size(px(16.)).flex_none())
                .child(div().flex_1().min_w_0().child(text))
        });
        v_flex()
            .id("search-view")
            .test_support()
            .key_context(SEARCH_CONTEXT)
            .track_focus(&self.view_focus)
            .size_full()
            .on_action(cx.listener(|this, _: &ToggleCaseSensitive, _, cx| this.toggle(Toggle::CaseSensitive, cx)))
            .on_action(cx.listener(|this, _: &ToggleWholeWord, _, cx| this.toggle(Toggle::WholeWord, cx)))
            .on_action(cx.listener(|this, _: &ToggleRegex, _, cx| this.toggle(Toggle::Regex, cx)))
            .on_action(cx.listener(|this, _: &TogglePreserveCase, _, cx| this.toggle(Toggle::PreserveCase, cx)))
            .on_action(cx.listener(Self::toggle_details))
            .on_action(cx.listener(Self::focus_next_input))
            .on_action(cx.listener(Self::focus_previous_input))
            .on_action(cx.listener(Self::insert_line_break))
            .on_action(cx.listener(Self::previous_in_history))
            .on_action(cx.listener(Self::next_in_history))
            .on_action(cx.listener(Self::leave))
            .on_action(cx.listener(Self::replace_all))
            .when(progress, |this| this.child(super::scm_panel::progress_bar("search-progress", 0.)))
            .child(self.render_fields(window, cx))
            // `.messages` is drawn 5px up into the fields' padding.
            .child(v_flex().mt(px(-5.)).children(message).children(warning))
            .child(div().flex_1().min_h_0().child(self.render_results(window, cx)))
    }
}

impl SearchPanel {
    /// Whether 「全部替换」 has all there is to replace.
    pub(super) fn can_replace(&self) -> bool {
        !self.results.is_empty() && self.running.is_none()
    }

    pub(super) fn buffer_of(&self, path: &Path) -> Option<Entity<FileBuffer>> {
        self.tabs.iter().find(|tab| *tab.path == *path).map(|tab| tab.buffer.clone())
    }

    /// Whether F4 and 「消除」 have something to act on.
    pub fn has_results(&self) -> bool {
        !self.results.is_empty()
    }

    /// The row the keyboard or the last click is on.
    pub(super) fn focused_row(&self) -> Option<Row> {
        self.results.selection.focus().cloned()
    }
}
