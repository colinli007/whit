//! The window: the welcome page until a repository is open, then VS Code's
//! Source Control layout — the side bar, the diff editor and the status bar.
//! Each area renders from its own file; they share this one state.
mod activity_bar;
mod app_actions;
mod blame_hover;
mod branches;
mod commit;
mod compare;
mod confirm;
mod discard;
mod editor;
mod editor_group;
mod explorer;
mod explorer_create;
mod explorer_panel;
mod failure;
mod file_buffer;
mod git_blame;
mod image_diff;
mod image_preview;
mod list_selection;
mod markdown_links;
mod markdown_preview;
mod markdown_style;
mod markdown_tabs;
mod notices;
mod open_url;
mod output_tab;
mod outside_files;
mod quick_input;
mod recent_picker;
mod relative_time;
mod replace_preview;
mod revision;
mod save_conflict;
mod save_failure;
mod scm_actions;
mod scm_open;
mod scm_panel;
mod search_field;
mod search_list;
mod search_panel;
mod search_replace;
mod search_results;
mod search_view;
mod tab_actions;
mod tab_menu;
mod session;
mod settings_editor;
mod side_bar;
mod status_bar;
mod text_patch;
mod user_settings;
mod welcome;

#[cfg(test)]
mod tests;

use std::{
    collections::HashMap,
    convert::Infallible,
    path::{Path, PathBuf},
    sync::Arc,
};

use app_actions::Picked;
use futures_channel::oneshot;
use gpui_kit::component::{
    ActiveTheme as _, WindowExt as _,
    diff::{DiffFile, DiffMode, DiffRevealPosition, DiffState, DiffView, DiffViewState},
    input::TextareaState,
    notification::Notification,
    h_flex,
    resizable::{ResizableState, h_resizable, resizable_panel},
    v_flex,
};
use gpui_kit::{prelude::FluentBuilder as _, *};

use crate::session::{SavedWindow, SavedWorkspace};
use crate::{
    APP_NAME, AbortMerge, AbortRebase, About, Checkout, CloseActiveTab, CloseFolder, Commit,
    CommitAmend,
    CommitAndPush, CommitAndSync, CreateBranch, CreateBranchFrom, DeleteBranch, DeleteRemoteBranch,
    DiscardAll, Fetch, MergeBranch, OpenFileFolder, OpenFolder, OpenTerminal, PublishBranch, Pull, Push,
    ShowGitOutput,
    RebaseBranch, Refresh, RenameBranch, Save, StageAll, Sync, UnstageAll,
    git::{self, BranchStatus, ChangeGroup, ChangedFile, GitError, Head, Snapshot, StatusLetter, log::GitLog},
    workbench::{
        confirm::confirm,
        editor_group::{EditorGroup, Opened, OutputTab, TabKey},
        revision::RevisionView,
        git_blame::{BlameStore, GitBlame},
        explorer::{Decorations, Explorer},
        list_selection::ListSelection,
        file_buffer::{FileBuffer, FileBufferEvent, Reveal, SaveError, SaveOptions},
    },
    recent::RecentFolders,
    settings::SettingsStore,
    terminal,
    watcher::{self, Batch},
};

pub use explorer_panel::EXPLORER_CONTEXT;
pub use markdown_preview::markdown_preview_key_bindings;
pub use search_panel::search_key_bindings;
pub use quick_input::{AcceptPick, CancelPick, NavigateNext, NavigatePrevious, QUICK_NAVIGATE_CONTEXT};
pub use session::restore_or_open;
pub use settings_editor::{SETTINGS_EDITOR_CONTEXT, SETTINGS_SEARCH_CONTEXT};

/// The key context of the window while it has no tab, VS Code's
/// `!editorIsOpen`, where ⌘W closes the window.
pub const EDITOR_EMPTY_CONTEXT: &str = "EditorEmpty";

/// The key context of the commit message field, for its cmd-enter binding.
pub const COMMIT_MESSAGE_CONTEXT: &str = "CommitMessage > Input";

pub struct Workbench {
    focus_handle: FocusHandle,
    /// Every git command run for this window, VS Code's 「Git」 output.
    git_log: GitLog,
    /// The changes list in the sidebar. Its selected row shows VS Code's
    /// focused selection while the list has focus.
    scm_list_focus: FocusHandle,
    /// The side bar row or group header under the pointer, which shows its
    /// actions.
    scm_hovered_row: Option<SharedString>,
    /// The explorer's tree, for its keys and its focused selection.
    explorer_focus: FocusHandle,
    /// Whether the pointer is over the explorer's tree, which then shows its
    /// indent guides.
    explorer_hovered: bool,
    /// Whether the pointer is over the explorer's section, title and tree,
    /// which then shows the section's buttons.
    explorer_pane_hovered: bool,
    /// The word typed into the explorer so far, with the timer that clears
    /// it 800 milliseconds after the last key; replacing the timer cancels
    /// the one before, as VS Code's `Event.debounce`.
    explorer_typed: Option<(String, Task<()>)>,
    /// Whether the notice about a settings file that does not parse is up.
    settings_error_shown: bool,
    /// The editor area. It belongs to the window, not to the repository:
    /// it is there with no folder open, and a tab that shows no file of the
    /// repository stays when another folder opens.
    editors: Editors,
    /// Watches the folders of files open from outside the repository.
    outside_watcher: Option<outside_files::OutsideWatcher>,
    repository: Option<Repository>,
    /// Why the last folder could not be opened, shown on the welcome page.
    open_error: Option<SharedString>,
    opening: Task<()>,
    /// The picker or input box dropped from the top, with its dismissal
    /// subscription.
    quick_input: Option<(quick_input::QuickInput, Subscription)>,
    /// The title and edited dot last given to the window.
    chrome: Option<WindowChrome>,
    /// The side bar's and the editor's widths, the window's whatever folder
    /// it shows, kept while the side bar is hidden.
    side_bar_layout: Entity<ResizableState>,
    _activation: Subscription,
    _settings_observation: Subscription,
    /// Another window may record or forget a folder the welcome page lists.
    _recent_observation: Subscription,
}

/// How a gesture opens a tab: VS Code's editor options `preview` and
/// `preserveFocus`, which the gesture alone decides. Whether a look gives a
/// preview tab is `workbench.editor.enablePreview`'s to say, in `open_tab`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum OpenAs {
    /// A look: a single click, space, Enter in the changes list. A preview
    /// tab when previews are on; the keyboard stays in the list.
    Peek,
    /// For good: a double click, ⌘↓, a title bar's 「打开文件」. The keyboard
    /// goes to the tab.
    Open,
    /// For good, the keyboard staying where it is: git's 「打开文件」 from a
    /// change (`preview: false, preserveFocus: true`).
    Background,
}

/// What the window shows of the workbench in its title bar.
#[derive(Clone, Debug, PartialEq, Eq)]
struct WindowChrome {
    title: String,
    /// The close button's dot: a file has unsaved edits.
    edited: bool,
}

/// The side bar's width until it is dragged, VS Code's default.
const DEFAULT_SIDE_BAR_WIDTH: f32 = 300.;

/// Where a folder opens: here, or in a new window (⌘ on a recent folder).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OpenIn {
    ThisWindow,
    NewWindow,
}

/// Kept by the opening of a folder until it ends, however it does: the
/// repository shown, here or by another window, the folder not opened, the
/// window closed. Whoever holds the other end waits for the last one gone.
pub(crate) type Opening = async_channel::Sender<Infallible>;

/// Where 「打开文件」 was asked from, which decides where the keyboard goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OpenFrom {
    /// A row of the changes list, its button or its menu.
    ScmRow,
    /// A diff or revision tab's title bar.
    TitleBar,
}

/// The view the side bar shows, picked in the activity bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SideView {
    Explorer,
    Search,
    SourceControl,
}

struct Repository {
    root: PathBuf,
    side_view: SideView,
    /// Whether the side bar shows, VS Code's `sideBar.hidden` turned over.
    side_bar_visible: bool,
    explorer: Explorer,
    explorer_scroll: UniformListScrollHandle,
    /// Whether the folder's section in the explorer is folded away.
    explorer_collapsed: bool,
    /// The file 「选择以进行比较」 picked, relative to the root: the left side
    /// of the next comparison.
    compare_source: Option<String>,
    /// The box naming a new file or folder in the explorer, while it shows.
    creating: Option<explorer_create::Creating>,
    /// The git colors of the explorer, from the latest snapshot.
    decorations: Decorations,
    /// The versions of the image the active diff tab shows, or the last one
    /// shown, as `diff` holds one file.
    image_diff: Option<image_diff::ImageDiff>,
    /// The diff of each open diff tab whose file left its group, read with
    /// the snapshot: the group's two sides, the same now.
    unchanged: HashMap<TabKey, ChangedFile>,
    message: Entity<TextareaState>,
    load_state: LoadState,
    snapshot: Option<Snapshot>,
    search: Entity<search_panel::SearchPanel>,
    _search_subscriptions: [Subscription; 2],
    collapsed_groups: Vec<ChangeGroup>,
    /// The changes list's selection, its own as in VS Code.
    scm_selection: ListSelection<scm_panel::Row>,
    /// The changes list's scrolling, which brings a selected row into view.
    scm_scroll: ScrollHandle,
    /// The active tab the list last followed: VS Code's `scm.autoReveal`
    /// selects a tab's row when the active tab changes, not on every
    /// refresh, which would undo the user's selection.
    revealed_tab: Option<TabKey>,
    /// The repository change in progress; only one runs at a time.
    operation: Option<RunningOperation>,
    /// Flows waiting to start their change once the one in progress ends.
    idle_waiters: Vec<oneshot::Sender<()>>,
    /// The message tab git's editor waits on, while a commit is written.
    commit_editor: Option<commit::CommitEditor>,
    /// ↑ and ↓ going through the committed messages in the commit field.
    history_browse: Option<commit::HistoryBrowse>,
    /// Replacing this task cancels a refresh still in flight, so only the
    /// latest refresh can ever update the view.
    refresh_task: Task<()>,
    /// The trimmed comparison of a diff tab's patch being made, with the
    /// tab and the patch.
    trimming: Option<(TabKey, Arc<str>, Task<()>)>,
    /// The blames and commit details read so far.
    blame_store: Entity<BlameStore>,
    /// The blame of the active file tab, when it is a file git tracks.
    blame: Option<ActiveBlame>,
    /// Owns the file watcher and takes in its batches; dropped with the
    /// repository, which stops the watching.
    _watching: Task<()>,
}

/// What the active file tab's blame follows.
struct BlameTarget {
    editor: Entity<gpui_kit::component::input::EditorState>,
    /// Relative to the root.
    path: SharedString,
    head: String,
    /// The file's staged patch, which changes with its index version.
    staged: Option<Arc<str>>,
}

struct ActiveBlame {
    blame: Entity<GitBlame>,
    /// The status bar follows the cursor's blame.
    _observation: Subscription,
}

/// The tabs of the editor area and what its file tabs hold.
struct Editors {
    group: EditorGroup,
    /// Holds the file of one diff tab at a time, the active one's or the
    /// last one shown; every diff tab and commit tab shares it, as VS Code's
    /// editor group has one diff editor that changes input. It belongs to
    /// the window, as the editor area does.
    diff: Entity<DiffState>,
    /// The buffer of every file tab, by its absolute path.
    buffers: HashMap<Arc<Path>, OpenBuffer>,
    /// The tab under the pointer, which shows its close button.
    hovered_tab: Option<TabKey>,
    /// Where a dragged tab would go: the side of the tab the pointer is
    /// over. Drawn only while a drag goes on.
    drop_target: Option<editor::DropTarget>,
    /// The tab bar's horizontal scrolling, which keeps the active tab in view.
    tab_scroll: ScrollHandle,
    /// The settings page, while its tab is open.
    settings: Option<OpenSettingsEditor>,
    /// What each commit tab shows, by the commit's hash.
    commits: HashMap<SharedString, CommitView>,
    /// The stored version each revision tab shows, by its tab.
    revisions: HashMap<TabKey, Entity<RevisionView>>,
    /// The 「Git」 log and command output tabs.
    outputs: HashMap<OutputTab, Entity<output_tab::OutputView>>,
    /// The diff or commit tab the repository's diff shows, with the patch
    /// it shows it with.
    diff_shown: Option<(TabKey, Arc<str>)>,
    /// The view state of each diff and commit tab the diff left, with the
    /// patch it was taken on. VS Code keeps one per input and drops it with
    /// the input, so a tab closed and opened again starts fresh.
    diff_views: HashMap<TabKey, (Arc<str>, DiffViewState)>,
    /// With `diffEditor.ignoreTrimWhitespace` on, each diff tab's file
    /// compared trimmed, by the patch it was made from.
    trimmed: HashMap<TabKey, Trimmed>,
    /// What each 「解决保存冲突」 tab compares, by its file.
    conflicts: HashMap<Arc<Path>, save_conflict::SaveConflictView>,
    /// What each 「Replace Preview」 tab is waiting for, by its file.
    previews: HashMap<Arc<Path>, replace_preview::ReplacePreviewView>,
    /// What each comparison tab shows, by its tab.
    compares: HashMap<TabKey, compare::CompareView>,
    _diff_observation: Subscription,
}

/// A diff tab's patch compared with its lines trimmed.
struct Trimmed {
    /// The patch it was made from; another one makes it stale.
    patch: Arc<str>,
    /// The trimmed patch and file, `None` for a file without two text sides.
    shown: Option<(Arc<str>, DiffFile)>,
}

/// What a diff tab shows with `diffEditor.ignoreTrimWhitespace`.
enum TrimmedDiff {
    /// The setting is off, or the tab is not a text diff tab.
    Off,
    Ready(Option<(Arc<str>, DiffFile)>),
    /// Being made: what the tab shows stays until it is ready.
    Pending,
}

/// A commit tab's commit, read once: a commit does not change.
struct CommitView {
    details: Option<Arc<git::CommitDetails>>,
    /// Its changes, or why they could not be read.
    patch: Option<Result<Arc<git::CommitPatch>, SharedString>>,
    /// The file to scroll to once the changes are shown.
    reveal: Option<SharedString>,
    _load: Task<()>,
}

struct OpenSettingsEditor {
    editor: Entity<settings_editor::SettingsEditor>,
    _subscription: Subscription,
}

struct OpenBuffer {
    buffer: Entity<FileBuffer>,
    _subscriptions: [Subscription; 2],
}

impl Editors {
    fn new(cx: &mut Context<Workbench>) -> Self {
        let diff = cx.new(|cx| {
            // VS Code's `hideUnchangedRegions` folds no region shorter
            // than 3 lines (`minimumLineCount`) and reveals 20 lines a click
            // (`revealLineCount`).
            DiffState::new(Vec::new(), cx)
                .with_mode(DiffMode::Split)
                .with_context_lines(None)
                .with_min_collapsed_lines(3)
                .with_expansion_lines(20)
        });
        let diff_observation = cx.observe(&diff, |_, _, cx| cx.notify());
        Self {
            group: EditorGroup::default(),
            diff,
            buffers: HashMap::new(),
            hovered_tab: None,
            drop_target: None,
            tab_scroll: ScrollHandle::new(),
            settings: None,
            commits: HashMap::new(),
            compares: HashMap::new(),
            revisions: HashMap::new(),
            outputs: HashMap::new(),
            diff_shown: None,
            diff_views: HashMap::new(),
            trimmed: HashMap::new(),
            conflicts: HashMap::new(),
            previews: HashMap::new(),
            _diff_observation: diff_observation,
        }
    }

    /// Lays the diff out as the `diffEditor.*` settings say. Each setter
    /// returns at once when its value is the same.
    fn apply_diff_settings(&self, cx: &mut App) {
        let values = SettingsStore::global(cx).values().clone();
        self.diff.update(cx, |diff, cx| {
            let mode = if values.diff_render_side_by_side {
                DiffMode::Split
            } else {
                DiffMode::Unified
            };
            diff.set_mode(mode, cx);
            // `renderSideBySideInlineBreakpoint`, at VS Code's default.
            diff.set_inline_breakpoint(Some(px(900.)), cx);
            diff.set_inline_when_narrow(values.diff_use_inline_view_when_space_is_limited, cx);
            // `hideUnchangedRegions.contextLineCount`, at VS Code's default.
            diff.set_context_lines(values.diff_hide_unchanged_regions.then_some(3), cx);
        });
    }

    /// Shows a commit tab's files in the diff, and scrolls to the file it
    /// was opened for (`commit-diff`), on its first showing and whenever it
    /// is asked for another file.
    fn show_commit(&mut self, hash: &SharedString, cx: &mut App) {
        let Some(Ok(commit)) = self.commits.get(hash).and_then(|view| view.patch.clone()) else {
            return;
        };
        let key = TabKey::Commit { hash: hash.clone() };
        self.show_in_diff(key, &commit.patch, || commit.files.clone(), cx);
        if let Some(path) = self.commits.get_mut(hash).and_then(|view| view.reveal.take()) {
            self.diff.update(cx, |diff, cx| diff.scroll_to_file(&path, cx));
        }
    }

    /// Shows `patch`, the content of the tab `key`, as VS Code's diff editor
    /// takes a new input: the tab left keeps its view state while it stays
    /// open, a tab shown before gets its own back, moved with the text if
    /// its patch changed meanwhile, and the same tab with a new patch updates
    /// in place. Returns whether the tab starts fresh.
    fn show_in_diff(
        &mut self,
        key: TabKey,
        patch: &Arc<str>,
        files: impl FnOnce() -> Vec<DiffFile>,
        cx: &mut App,
    ) -> bool {
        if let Some((shown, shown_patch)) = &self.diff_shown
            && *shown == key
        {
            if shown_patch != patch {
                let saved = self.diff.read(cx).view_state(cx);
                self.diff
                    .update(cx, |diff, cx| diff.show(files(), DiffView::Restore(saved), cx));
                self.diff_shown = Some((key, patch.clone()));
            }
            return false;
        }
        self.leave_diff(cx);
        let (files, view) = match self.diff_views.remove(&key) {
            // The files it was taken with restore it exactly.
            Some((saved_patch, saved)) if saved_patch == *patch => {
                (saved.files().to_vec(), DiffView::Restore(saved))
            }
            Some((_, saved)) => (files(), DiffView::Restore(saved)),
            None => (files(), DiffView::Fresh),
        };
        let fresh = matches!(view, DiffView::Fresh);
        self.diff.update(cx, |diff, cx| diff.show(files, view, cx));
        self.diff_shown = Some((key, patch.clone()));
        fresh
    }

    /// Keeps the view state of the tab the diff shows before the diff shows
    /// something else; a closed tab is no longer the one shown.
    fn leave_diff(&mut self, cx: &App) {
        if let Some((shown, patch)) = self.diff_shown.take() {
            let saved = self.diff.read(cx).view_state(cx);
            self.diff_views.insert(shown, (patch, saved));
        }
    }

    /// Empties the diff, which then shows no tab.
    fn clear_diff(&mut self, cx: &mut App) {
        self.leave_diff(cx);
        self.diff
            .update(cx, |diff, cx| diff.show(Vec::new(), DiffView::Fresh, cx));
    }

    /// The buffer of the active tab, when that is a file tab.
    fn active_buffer(&self) -> Option<&Entity<FileBuffer>> {
        match self.group.active()? {
            TabKey::File(path) => self.buffers.get(path).map(|open| &open.buffer),
            TabKey::Diff { .. }
            | TabKey::Revision { .. }
            | TabKey::Commit { .. }
            | TabKey::Compare { .. }
            | TabKey::Settings
            | TabKey::SaveConflict(_)
            | TabKey::ReplacePreview(_)
            | TabKey::Output(_) => None,
        }
    }

    /// The view of the active tab, when that is a revision tab.
    fn active_revision(&self) -> Option<&Entity<RevisionView>> {
        self.revisions.get(self.group.active()?)
    }

    /// Closes `key` and drops what it held.
    fn close(&mut self, key: &TabKey) {
        self.group.close(key);
        self.tab_gone(key);
    }

    /// Drops what a closed or replaced tab held.
    fn tab_gone(&mut self, key: &TabKey) {
        match key {
            TabKey::File(path) => {
                self.buffers.remove(path);
            }
            TabKey::Settings => self.settings = None,
            TabKey::Commit { hash } => {
                self.commits.remove(hash);
                self.diff_views.remove(key);
            }
            TabKey::Revision { .. } => {
                self.revisions.remove(key);
            }
            TabKey::Output(output) => {
                self.outputs.remove(output);
            }
            TabKey::Diff { .. } => {
                self.diff_views.remove(key);
                self.trimmed.remove(key);
            }
            TabKey::SaveConflict(path) => {
                self.conflicts.remove(path);
                self.diff_views.remove(key);
            }
            TabKey::ReplacePreview(path) => {
                self.previews.remove(path);
                self.diff_views.remove(key);
            }
            TabKey::Compare { .. } => {
                self.compares.remove(key);
                self.diff_views.remove(key);
                self.trimmed.remove(key);
            }
        }
        if self.hovered_tab.as_ref() == Some(key) {
            self.hovered_tab = None;
        }
        if self.diff_shown.as_ref().is_some_and(|(shown, _)| shown == key) {
            self.diff_shown = None;
        }
    }

    /// Scrolls the active tab into view.
    fn scroll_to_active(&self) {
        if let Some(ix) = self
            .group
            .active()
            .and_then(|active| self.group.tabs().iter().position(|tab| tab == active))
        {
            self.tab_scroll.scroll_to_item(ix);
        }
    }
}

enum LoadState {
    Loading,
    Loaded,
    Failed(SharedString),
}

struct RunningOperation {
    operation: Operation,
    /// What a checkout goes to, which the status bar names at once: VS
    /// Code's `Checkout(refLabel)`.
    target: Option<SharedString>,
    _task: Task<()>,
}

/// Repository changes; at most one runs at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Operation {
    Stage,
    Unstage,
    Discard,
    Ignore,
    Commit,
    Pull,
    Push,
    Publish,
    Sync,
    Fetch,
    Checkout,
    CreateBranch,
    RenameBranch,
    DeleteBranch,
    DeleteRemoteBranch,
    Merge,
    Rebase,
    ContinueRebase,
    AbortMerge,
    AbortRebase,
}

impl Operation {
    /// VS Code's `Sync`, `Push` and `Pull`, publishing being a push: what
    /// spins the status bar's sync item and the sync and publish buttons.
    /// Fetching talks to a remote too, but spins nothing.
    fn is_sync(self) -> bool {
        matches!(
            self,
            Operation::Pull | Operation::Push | Operation::Publish | Operation::Sync
        )
    }

    /// The operations VS Code's status bar items watch, which leave them
    /// unclickable while they run: checking out, committing, syncing.
    fn locks_status_bar(self) -> bool {
        matches!(self, Operation::Checkout | Operation::Commit) || self.is_sync()
    }
}

/// What follows a successful commit.
#[derive(Clone, Copy, PartialEq, Eq)]
enum AfterCommit {
    Nothing,
    Push,
    Sync,
}

impl Repository {
    fn files(&self) -> &[ChangedFile] {
        self.snapshot
            .as_ref()
            .map_or(&[], |snapshot| snapshot.files.as_slice())
    }

    fn branch(&self) -> Option<&BranchStatus> {
        self.snapshot.as_ref().map(|snapshot| &snapshot.branch)
    }

    fn file(&self, group: ChangeGroup, path: &str) -> Option<&ChangedFile> {
        self.files()
            .iter()
            .find(|changed| changed.group == group && changed.file.path().as_ref() == path)
    }

    /// The changed file `active` shows, when that is a diff tab: its change,
    /// or both sides unchanged once the file left the group.
    fn diff_of(&self, active: Option<&TabKey>) -> Option<&ChangedFile> {
        let key = active?;
        match key {
            TabKey::Diff { group, path } => self
                .file(*group, path)
                .or_else(|| self.unchanged.get(key)),
            TabKey::File(_)
            | TabKey::Revision { .. }
            | TabKey::Commit { .. }
            | TabKey::Compare { .. }
            | TabKey::Settings
            | TabKey::SaveConflict(_)
            | TabKey::ReplacePreview(_)
            | TabKey::Output(_) => None,
        }
    }

    /// `path` relative to the root, `/`-separated, when it is inside.
    fn relative(&self, path: &Path) -> Option<String> {
        let relative = path.strip_prefix(&self.root).ok()?;
        Some(
            relative
                .components()
                .map(|part| part.as_os_str().to_string_lossy())
                .collect::<Vec<_>>()
                .join("/"),
        )
    }

    fn group_files(&self, group: ChangeGroup) -> impl Iterator<Item = &ChangedFile> {
        self.files()
            .iter()
            .filter(move |changed| changed.group == group)
    }

    fn is_busy(&self) -> bool {
        self.operation.is_some()
    }

    /// Whether a commit runs, its editor's wait included.
    fn is_committing(&self) -> bool {
        self.operation
            .as_ref()
            .is_some_and(|running| running.operation == Operation::Commit)
    }

    /// Whether the change in progress syncs: pulls, pushes or publishes.
    fn is_syncing(&self) -> bool {
        self.operation
            .as_ref()
            .is_some_and(|running| running.operation.is_sync())
    }

    /// Shows the active diff tab's file in the diff; a file tab leaves the
    /// diff as it is. The first time a tab shows, the diff goes to its first
    /// change, VS Code's `revealFirstDiff`.
    fn show_active_diff(
        &self,
        active: Option<&TabKey>,
        trimmed: Option<(Arc<str>, DiffFile)>,
        editors: &mut Editors,
        cx: &mut App,
    ) {
        if matches!(
            active,
            Some(
                TabKey::File(_)
                    | TabKey::Revision { .. }
                    | TabKey::Commit { .. }
                    | TabKey::Compare { .. }
                    | TabKey::Settings
                    | TabKey::SaveConflict(_)
                    | TabKey::ReplacePreview(_)
                    | TabKey::Output(_)
            )
        ) {
            return;
        }
        let shown = active.and_then(|key| Some((key.clone(), self.diff_of(Some(key))?.clone())));
        let Some((key, changed)) = shown else {
            editors.clear_diff(cx);
            return;
        };
        let (patch, file) = trimmed.unwrap_or_else(|| (changed.patch.clone(), changed.file.clone()));
        let fresh = editors.show_in_diff(key, &patch, || vec![file], cx);
        if fresh {
            editors.diff.update(cx, |diff, cx| diff.go_to_first_change(cx));
        }
    }
}

/// The paths an operation on `changed` must name: a rename has two.
fn paths_of(changed: &ChangedFile) -> Vec<String> {
    let path = changed.file.path().to_string();
    match changed.file.original_path() {
        Some(original) if original.as_str() != path => vec![path, original.to_string()],
        _ => vec![path],
    }
}

/// The diff of each of `left`, diff tabs whose file left its group, as the
/// group's sides show it now. One that cannot be read shows nothing.
fn unchanged_diffs(
    root: &Path,
    left: Vec<(ChangeGroup, SharedString)>,
) -> HashMap<TabKey, ChangedFile> {
    left.into_iter()
        .filter_map(|(group, path)| match git::unchanged(root, group, &path) {
            Ok(changed) => Some((TabKey::Diff { group, path }, changed?)),
            Err(error) => {
                log::warn!("could not read {path} in {group:?}: {error}");
                None
            }
        })
        .collect()
}

/// The size of a new window, before it is fitted to the screen.
const WINDOW_SIZE: Size<Pixels> = size(px(1280.), px(800.));
/// How far a new window steps down and right off one already there, as VS
/// Code's `ensureNoOverlap` in `windowsStateHandler.ts`.
const WINDOW_CASCADE: Pixels = px(30.);

impl Workbench {
    /// Opens a window on `folder`, or on the welcome page. As in VS Code it
    /// is centered on the screen, stepped off any window whose left or top
    /// edge it would share so it does not hide one exactly.
    pub fn open_window(folder: Option<PathBuf>, cx: &mut App) -> Result<(AnyWindowHandle, Entity<Self>)> {
        Self::open_window_with(folder, None, None, cx)
    }

    /// Opens a window on `folder`: where `saved` was if it is still on a
    /// display, otherwise centred off the other windows. `opening` is kept
    /// until the folder is open.
    pub(crate) fn open_window_with(
        folder: Option<PathBuf>,
        saved: Option<&SavedWindow>,
        opening: Option<Opening>,
        cx: &mut App,
    ) -> Result<(AnyWindowHandle, Entity<Self>)> {
        let (window_bounds, display_id) = match saved.and_then(|saved| session::restored_bounds(saved, cx)) {
            Some(restored) => restored,
            None => (WindowBounds::Windowed(Self::cascaded_bounds(cx)), None),
        };
        let options = WindowOptions {
            titlebar: Some(TitlebarOptions {
                title: Some(APP_NAME.into()),
                ..Default::default()
            }),
            window_bounds: Some(window_bounds),
            display_id,
            ..Default::default()
        };
        let saved_tabs = saved.map(|saved| (saved.tabs.clone(), saved.active));
        gpui_kit::open_window(options, cx, |window, cx| {
            cx.new(|cx| {
                let mut view = Self::new(None, window, cx);
                if let Some(folder) = folder {
                    view.open_folder_in(folder, OpenIn::ThisWindow, opening, window, cx);
                }
                if let Some((tabs, active)) = saved_tabs {
                    view.restore_tabs(&tabs, active, window, cx);
                }
                view
            })
        })
    }

    /// A new window's frame: centred, moved down and right until it shares
    /// no edge with another window's.
    fn cascaded_bounds(cx: &mut App) -> Bounds<Pixels> {
        let taken: Vec<Point<Pixels>> = cx
            .windows()
            .into_iter()
            .filter_map(|handle| {
                handle
                    .update(cx, |_, window, _| window.bounds().origin)
                    .ok()
            })
            .collect();
        let mut bounds = Bounds::centered(None, WINDOW_SIZE, cx);
        let shares_an_edge = |origin: Point<Pixels>| {
            taken.iter().any(|taken| {
                taken.x.round() == origin.x.round() || taken.y.round() == origin.y.round()
            })
        };
        while shares_an_edge(bounds.origin) {
            bounds.origin += point(WINDOW_CASCADE, WINDOW_CASCADE);
        }
        bounds
    }

    /// ⌘Q: goes through the windows in turn, bringing forward each one with
    /// unsaved edits to ask about them, and quits once all are saved or
    /// given up. Cancelling in any window keeps the app running. After Zed's
    /// `quit` in `crates/zed/src/zed.rs`.
    pub fn quit(cx: &mut App) {
        // Run after the dispatch that asked, which holds its window: only
        // then can that window be asked too.
        cx.spawn(async move |cx| {
            let windows = cx.update(|cx| {
                cx.windows()
                    .into_iter()
                    .filter_map(|handle| {
                        let root = handle.downcast::<base::Root>()?;
                        let workbench = root.read(cx).ok()?.view().clone().downcast().ok()?;
                        Some((root, workbench))
                    })
                    .collect::<Vec<(WindowHandle<base::Root>, Entity<Self>)>>()
            });
            for (root, workbench) in windows {
                let confirmed = root.update(cx, |_, window, cx| {
                    workbench.update(cx, |workbench, cx| {
                        if !workbench.dirty_files(None, cx).is_empty() {
                            window.activate_window();
                        }
                        workbench.confirm_unsaved_files(window, cx)
                    })
                });
                // A window closed meanwhile has nothing left to ask about.
                if let Ok(confirmed) = confirmed
                    && !confirmed.await
                {
                    return;
                }
            }
            cx.update(|cx| {
                Self::save_all_windows(cx);
                cx.quit()
            });
        })
        .detach();
    }

    pub fn new(
        initial_folder: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);
        // A picker closes when the window loses focus, as in VS Code. Changes
        // made elsewhere arrive through the file watcher, not on returning.
        let activation = cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                // The menus show the active window's side bar.
                crate::app_menus::set_side_bar_visible(this.side_bar_shown(), cx);
            } else {
                this.dismiss_picker_on_blur(window, cx);
                this.save_session(window, cx);
            }
        });
        // The window's close button asks about unsaved edits first.
        let view_handle = cx.entity().downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            let Some(view) = view_handle.upgrade() else {
                return true;
            };
            view.update(cx, |view, cx| {
                let closing = view.may_close_window(window, cx);
                if closing {
                    view.window_closing(window, cx);
                }
                closing
            })
        });
        let mut view = Self {
            focus_handle,
            git_log: GitLog::default(),
            scm_list_focus: cx.focus_handle(),
            scm_hovered_row: None,
            explorer_focus: cx.focus_handle(),
            explorer_hovered: false,
            explorer_pane_hovered: false,
            explorer_typed: None,
            settings_error_shown: false,
            editors: Editors::new(cx),
            outside_watcher: None,
            repository: None,
            open_error: None,
            opening: Task::ready(()),
            quick_input: None,
            chrome: None,
            side_bar_layout: cx.new(|_| ResizableState::default()),
            _activation: activation,
            // Every setting is read from the store as the window renders.
            _settings_observation: cx.observe_global_in::<SettingsStore>(
                window,
                |this, window, cx| {
                    this.settings_error_changed(window, cx);
                    if let Some(repository) = &this.repository {
                        // `git.blame.ignoreWhitespace` makes every blame stale.
                        let head = repository.branch().and_then(|branch| branch.head_oid.clone());
                        repository
                            .blame_store
                            .update(cx, |store, cx| store.set_head(head, cx));
                    }
                    this.sync_blame(cx);
                    this.editors.apply_diff_settings(cx);
                    // VS Code keeps the preview tab when previews are turned
                    // off (`onDidChangeEditorPartOptions`).
                    if !SettingsStore::global(cx).values().enable_preview {
                        this.editors.group.keep_preview();
                    }
                    // `diffEditor.ignoreTrimWhitespace` changes what diff
                    // tabs show; the same content shows on unchanged.
                    if !SettingsStore::global(cx).values().diff_ignore_trim_whitespace {
                        this.editors.trimmed.clear();
                    }
                    this.show_active_tab(cx);
                    cx.notify();
                },
            ),
            _recent_observation: cx.observe_global::<RecentFolders>(|_, cx| cx.notify()),
        };
        view.editors.apply_diff_settings(cx);
        // A file broken before the start is told about once the window is up.
        cx.defer_in(window, |this, window, cx| this.settings_error_changed(window, cx));
        if let Some(folder) = initial_folder {
            view.open_folder(folder, window, cx);
        }
        view
    }

    /// 「打开...」, VS Code's `workbench.action.files.openFileFolder`: one
    /// dialog for files and folders, several at once, opened here.
    fn prompt_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let selection = cx.prompt_for_paths(Picked::options());
        self.opening = cx.spawn_in(window, async move |this, cx| {
            let Some(picked) = Picked::from_prompt(selection, cx.background_executor().clone()).await else {
                return;
            };
            if let Err(error) = this.update_in(cx, |this, window, cx| this.open_picked(picked, window, cx)) {
                log::warn!("view released before opening what was picked: {error:#}");
            }
        });
    }

    /// What 「打开...」 picked, as VS Code's `windowsMainService` opens it
    /// from a dialog: the first folder in this window, each other in a new
    /// one, the files in tabs here.
    fn open_picked(&mut self, picked: Picked, window: &mut Window, cx: &mut Context<Self>) {
        let mut folders = picked.folders.into_iter();
        if let Some(first) = folders.next() {
            self.open_folder(first, window, cx);
        }
        let others: Vec<_> = folders.collect();
        if !others.is_empty() {
            // After this window's update, which a new window cannot open in.
            cx.defer(move |cx| others.into_iter().for_each(|folder| Self::open_window_on(folder, cx)));
        }
        for file in picked.files {
            self.open_tab(TabKey::File(file.as_path().into()), OpenAs::Open, window, cx);
        }
    }

    fn prompt_open_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let selection = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("打开".into()),
        });
        self.opening = cx.spawn_in(window, async move |this, cx| {
            let folder = match selection.await {
                Ok(Ok(Some(paths))) => paths.into_iter().next(),
                Ok(Ok(None)) | Err(_) => None,
                Ok(Err(error)) => {
                    log::error!("folder prompt failed: {error:#}");
                    None
                }
            };
            let Some(folder) = folder else {
                return;
            };
            let opened =
                this.update_in(cx, |this, window, cx| this.open_folder(folder, window, cx));
            if let Err(error) = opened {
                log::warn!("view released before opening folder: {error:#}");
            }
        });
    }

    /// Opens `folder` in this window: its repository, once the root is found,
    /// or why it cannot be shown.
    fn open_folder(&mut self, folder: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.open_folder_in(folder, OpenIn::ThisWindow, None, window, cx)
    }

    /// The one way a folder opens (design 6): its repository's root found,
    /// a window already showing that root brought forward, otherwise the
    /// repository shown where `open_in` says, after the unsaved edits here.
    fn open_folder_in(
        &mut self,
        folder: PathBuf,
        open_in: OpenIn,
        opening: Option<Opening>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let resolve_root = spawn_git(cx.background_executor(), &self.git_log, move || {
            git::repository_root(&folder)
        });
        self.opening = cx.spawn_in(window, async move |this, cx| {
            let root = resolve_root.await;
            let shown = this.update_in(cx, |this, window, cx| match root {
                Ok(root) => this.show_root(root, open_in, opening, window, cx),
                Err(error) => this.show_open_failure(error.to_string().into(), window, cx),
            });
            if let Err(error) = shown {
                log::warn!("view released before showing repository: {error:#}");
            }
        });
    }

    /// Opens a folder from the recent list. One gone from disk is dropped
    /// from the list with VS Code's notice (`windowsMainService` removes a
    /// path that does not resolve, then tells why); one that is no
    /// repository any more says so, as opening it does.
    fn open_recent(&mut self, folder: PathBuf, open_in: OpenIn, window: &mut Window, cx: &mut Context<Self>) {
        let resolve_root = spawn_git(cx.background_executor(), &self.git_log, {
            let folder = folder.clone();
            move || folder.exists().then(|| git::repository_root(&folder))
        });
        self.opening = cx.spawn_in(window, async move |this, cx| {
            let root = resolve_root.await;
            let shown = this.update_in(cx, |this, window, cx| match root {
                Some(Ok(root)) => this.show_root(root, open_in, None, window, cx),
                Some(Err(error)) => this.show_open_failure(error.to_string().into(), window, cx),
                None => this.forget_missing(folder, window, cx),
            });
            if let Err(error) = shown {
                log::warn!("view released before opening a recent folder: {error:#}");
            }
        });
    }

    /// Shows the repository at `root`: a window already showing it comes
    /// forward instead, as VS Code focuses the window that has a folder.
    fn show_root(
        &mut self,
        root: PathBuf,
        open_in: OpenIn,
        opening: Option<Opening>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.repository.as_ref().is_some_and(|repository| repository.root == root) {
            return;
        }
        if let Some(other) = Self::window_showing(&root, window.window_handle(), cx) {
            if let Err(error) = other.update(cx, |_, window, _| window.activate_window()) {
                log::warn!("window gone before it came forward: {error:#}");
            }
            return;
        }
        if open_in == OpenIn::NewWindow {
            return Self::open_window_on(root, cx);
        }
        // Its state from last time, the files gone since left out off the
        // main thread (design 5).
        let saved = cx
            .try_global::<crate::SessionStore>()
            .and_then(|store| store.workspace(&root))
            .cloned();
        let saved = cx.background_spawn(async move { saved.map(SavedWorkspace::without_missing_files) });
        self.opening = cx.spawn_in(window, async move |this, cx| {
            let saved = saved.await;
            let shown = this.update_in(cx, |this, window, cx| {
                this.after_unsaved_files(
                    move |this, window, cx| {
                        this.show_repository(root, saved, window, cx);
                        drop(opening);
                    },
                    window,
                    cx,
                )
            });
            if let Err(error) = shown {
                log::warn!("view released before showing repository: {error:#}");
            }
        });
    }

    /// The windows, front to back, whether or not Whit is the active app:
    /// the platform's stacking order, minimized ones last. The test
    /// platform gives none: there, the active window, then the last opened
    /// first.
    fn windows_front_to_back(cx: &App) -> Vec<AnyWindowHandle> {
        cx.window_stack().unwrap_or_else(|| {
            let active = cx.active_window();
            let mut windows = cx.windows();
            windows.reverse();
            windows.sort_by_key(|handle| Some(*handle) != active);
            windows
        })
    }

    /// The windows but `except`, front to back, each with its workbench.
    /// `except` is the window being updated, which cannot be read.
    fn workbenches(
        except: Option<AnyWindowHandle>,
        cx: &App,
    ) -> impl Iterator<Item = (AnyWindowHandle, Entity<Self>)> {
        Self::windows_front_to_back(cx)
            .into_iter()
            .filter(move |handle| Some(*handle) != except)
            .filter_map(|handle| {
                let shell = handle.downcast::<base::Root>()?;
                let view = shell.read(cx).ok()?.view().clone().downcast::<Self>().ok()?;
                Some((handle, view))
            })
    }

    /// The root of the repository the window shows.
    fn root(&self) -> Option<&Path> {
        self.repository.as_ref().map(|repository| repository.root.as_path())
    }

    /// The other window showing the repository at `root`, if one does.
    fn window_showing(root: &Path, this: AnyWindowHandle, cx: &App) -> Option<AnyWindowHandle> {
        Self::workbenches(Some(this), cx)
            .find(|(_, view)| view.read(cx).root() == Some(root))
            .map(|(handle, _)| handle)
    }

    /// Why the folder cannot be shown, on the welcome page, once this
    /// window's repository is left.
    fn show_open_failure(&mut self, message: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        self.after_unsaved_files(
            move |this, window, cx| this.show_open_error(message, window, cx),
            window,
            cx,
        )
    }

    /// A recent folder gone from disk: out of the list, and VS Code's notice.
    fn forget_missing(&mut self, folder: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        cx.update_global::<RecentFolders, _>(|recent, _| recent.remove(&folder));
        let path = crate::recent::display_path(&folder, dirs::home_dir().as_deref());
        let answer = confirm(
            window,
            PromptLevel::Info,
            "路径不存在",
            Some(&format!("此计算机上不存在路径“{path}”。")),
            &["确定"],
            cx,
        );
        cx.background_spawn(answer).detach();
    }

    /// Watches the repository at `root` and takes in what changes.
    ///
    /// Not in unit tests    /// Watches the repository at `root` and takes in what changes.
    ///
    /// Not in unit tests: their scheduler is deterministic and refuses
    /// wake-ups from the watcher's thread, so they hand batches to
    /// `files_changed` themselves; the screenshot tests run the real one.
    #[cfg(test)]
    fn watch(&self, _: PathBuf, _: &mut Window, _: &mut Context<Self>) -> Task<()> {
        Task::ready(())
    }

    /// Watches the repository at `root` and takes in what changes.
    #[cfg(not(test))]
    fn watch(&self, root: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Task<()> {
        let dirs = spawn_git(cx.background_executor(), &self.git_log, {
            let root = root.clone();
            move || git::git_dirs(&root)
        });
        cx.spawn_in(window, async move |this, cx| {
            let dirs = dirs.await.unwrap_or_else(|error| {
                log::warn!("git folder unknown, watching the working tree only: {error}");
                Vec::new()
            });
            let (watcher, batches) = match watcher::RepositoryWatcher::new(&root, &dirs) {
                Ok(watching) => watching,
                Err(error) => {
                    log::error!("cannot watch {}: {error}", root.display());
                    return;
                }
            };
            while let Ok(batch) = batches.recv().await {
                if this
                    .update_in(cx, |this, window, cx| this.files_changed(&batch, window, cx))
                    .is_err()
                {
                    break;
                }
            }
            drop(watcher);
        })
    }

    /// Follows changes made on disk, by anyone: reads the changes again
    /// unless only ignored paths changed, and checks the open files that
    /// changed (design 5).
    fn files_changed(&mut self, batch: &Batch, window: &mut Window, cx: &mut Context<Self>) {
        let Some(repository) = self.repository.as_ref() else {
            return;
        };
        let effects = watcher::classify(batch, |path| {
            repository
                .snapshot
                .as_ref()
                .is_some_and(|snapshot| snapshot.is_ignored(path))
        });
        let changed_buffers: Vec<Entity<FileBuffer>> = self
            .editors
            .buffers
            .iter()
            .filter(|(path, _)| {
                effects.everything
                    || repository
                        .relative(path)
                        .is_some_and(|relative| effects.files.contains(&relative))
            })
            .map(|(_, open)| open.buffer.clone())
            .collect();
        for buffer in changed_buffers {
            buffer.update(cx, |buffer, cx| buffer.disk_changed(window, cx));
        }
        let root = repository.root.clone();
        let files = effects.files.clone();
        let everything = effects.everything;
        self.save_conflicts_changed(
            |path| {
                everything
                    || path
                        .strip_prefix(&root)
                        .is_ok_and(|relative| files.contains(&relative.to_string_lossy().into_owned()))
            },
            cx,
        );
        self.compares_changed(|path| everything || files.contains(path), cx);
        self.search_files_changed((!everything).then_some(&files), cx);
        // Folders on screen are read again; ones read before but folded away
        // are forgotten, to be read when expanded.
        let Some(repository) = self.repository.as_mut() else {
            return;
        };
        let changed: Vec<String> = if effects.everything {
            repository.explorer.shown_folders().map(str::to_owned).collect()
        } else {
            effects.folders.iter().cloned().collect()
        };
        let mut reread = Vec::new();
        for folder in changed {
            let shown = folder.is_empty() || repository.explorer.is_expanded(&folder);
            if shown {
                reread.push(folder);
            } else {
                repository.explorer.forget(&folder);
            }
        }
        if !reread.is_empty() {
            self.read_folders(reread, explorer_panel::AfterRead::Show, cx);
        }
        if effects.refresh {
            self.refresh(window, cx);
        }
    }

    /// Runs `then`, which drops the open repository, once the unsaved edits
    /// of its files are saved or given up; nothing happens when the user
    /// cancels. Files outside it keep their tabs and their edits.
    fn after_unsaved_files(
        &mut self,
        then: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let dirty = match self.repository.as_ref() {
            Some(repository) => self.dirty_files(Some(&repository.root), cx),
            None => Vec::new(),
        };
        let confirmed = self.confirm_unsaved(dirty, window, cx);
        cx.spawn_in(window, async move |this, cx| {
            if !confirmed.await {
                return;
            }
            if let Err(error) = this.update_in(cx, |this, window, cx| then(this, window, cx)) {
                log::warn!("view released before leaving the repository: {error:#}");
            }
        })
        .detach();
    }

    /// Closes the open repository's tabs: its diffs and its files. The
    /// tabs of other files and the settings stay.
    fn leave_repository(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Its state for when it opens again.
        self.save_workspace(cx);
        let Some(mut repository) = self.repository.take() else {
            return;
        };
        if let Some(images) = repository.image_diff.take() {
            images.release(cx);
        }
        let of_repository = |key: &TabKey| match key {
            TabKey::Diff { .. }
            | TabKey::Revision { .. }
            | TabKey::Commit { .. }
            | TabKey::Compare { .. }
            | TabKey::ReplacePreview(_) => true,
            TabKey::File(path) | TabKey::SaveConflict(path) => path.starts_with(&repository.root),
            // Git's output belongs to the window.
            TabKey::Settings | TabKey::Output(_) => false,
        };
        let gone: Vec<TabKey> = self
            .editors
            .group
            .tabs()
            .iter()
            .filter(|key| of_repository(key))
            .cloned()
            .collect();
        for key in &gone {
            self.editors.close(key);
        }
        // Their tabs cannot come back in another repository.
        self.editors.group.forget_closed(of_repository);
        self.editors.clear_diff(cx);
        self.show_active_tab(cx);
        // The side bar and these tabs are gone, the keyboard with them if it
        // was there: the tab that takes over gets it, as when one closes.
        self.focus_active_tab(window, cx);
    }

    /// Shows the repository at `root`, as it was left if `saved`: its tabs
    /// after those open here, its side bar's view and whether it showed.
    fn show_repository(
        &mut self,
        root: PathBuf,
        saved: Option<SavedWorkspace>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.leave_repository(window, cx);
        cx.update_global::<RecentFolders, _>(|recent, _| recent.record(&root));
        let message = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(1, 10)
                .placeholder(commit_placeholder(None))
        });
        let log = self.git_log.clone();
        let blame_store = cx.new(|cx| BlameStore::new(root.as_path().into(), log, cx));
        let watching = self.watch(root.clone(), window, cx);
        let saved_search = saved.as_ref().map(|saved| saved.search.clone()).unwrap_or_default();
        let (search, search_subscriptions) = search_view::search_panel(&root, saved_search, window, cx);
        self.repository = Some(Repository {
            root,
            side_view: saved.as_ref().map_or(SideView::SourceControl, |saved| saved.side_view.into()),
            side_bar_visible: saved.as_ref().is_none_or(|saved| saved.side_bar_visible),
            explorer: Explorer::default(),
            explorer_scroll: UniformListScrollHandle::new(),
            explorer_collapsed: false,
            compare_source: None,
            creating: None,
            decorations: Decorations::default(),
            image_diff: None,
            unchanged: HashMap::new(),
            message,
            load_state: LoadState::Loading,
            snapshot: None,
            search,
            _search_subscriptions: search_subscriptions,
            collapsed_groups: Vec::new(),
            scm_selection: ListSelection::default(),
            scm_scroll: ScrollHandle::new(),
            revealed_tab: None,
            operation: None,
            idle_waiters: Vec::new(),
            commit_editor: None,
            history_browse: None,
            refresh_task: Task::ready(()),
            trimming: None,
            blame_store,
            blame: None,
            _watching: watching,
        });
        self.open_error = None;
        self.sync_search_visible(cx);
        self.sync_menu_check(window, cx);
        // Files that were outside the old repository may be inside this one.
        self.follow_outside_files(window, cx);
        if let Some(saved) = saved {
            self.restore_tabs(&saved.tabs, saved.active, window, cx);
        }
        self.refresh(window, cx);
        self.read_folders(vec![String::new()], explorer_panel::AfterRead::Show, cx);
    }

    fn show_open_error(
        &mut self,
        message: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.leave_repository(window, cx);
        self.sync_menu_check(window, cx);
        self.follow_outside_files(window, cx);
        self.open_error = Some(message);
        cx.notify();
    }

    fn close_folder(&mut self, _: &CloseFolder, window: &mut Window, cx: &mut Context<Self>) {
        if self.repository.is_none() {
            return;
        }
        self.after_unsaved_files(
            |this, window, cx| {
                this.leave_repository(window, cx);
                this.sync_menu_check(window, cx);
                this.follow_outside_files(window, cx);
                this.open_error = None;
                cx.notify();
            },
            window,
            cx,
        );
    }

    fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(repository) = self.repository.as_mut() else {
            return;
        };
        let root = repository.root.clone();
        let shown_key = repository
            .snapshot
            .as_ref()
            .map(|snapshot| snapshot.key.to_string());
        // The diff tabs open now, and those whose file has left its group,
        // for when the snapshot comes back the same.
        let open_diffs: Vec<(ChangeGroup, SharedString)> = self
            .editors
            .group
            .tabs()
            .iter()
            .filter_map(|key| match key {
                TabKey::Diff { group, path } => Some((*group, path.clone())),
                _ => None,
            })
            .collect();
        let left_now: Vec<(ChangeGroup, SharedString)> = open_diffs
            .iter()
            .filter(|(group, path)| repository.file(*group, path).is_none())
            .cloned()
            .collect();
        let load = spawn_git(cx.background_executor(), &self.git_log, move || {
            let snapshot = git::load_snapshot(&root, shown_key.as_deref())
                .map_err(|error| SharedString::from(error.to_string()))?;
            let left = match &snapshot {
                Some(snapshot) => open_diffs
                    .into_iter()
                    .filter(|(group, path)| {
                        !snapshot
                            .files
                            .iter()
                            .any(|changed| changed.group == *group && changed.file.path() == path)
                    })
                    .collect(),
                None => left_now,
            };
            Ok((snapshot, unchanged_diffs(&root, left)))
        });
        repository.refresh_task = cx.spawn_in(window, async move |this, cx| {
            let snapshot = load.await;
            let applied = this.update_in(cx, |this, window, cx| {
                this.apply_snapshot(snapshot, window, cx)
            });
            if let Err(error) = applied {
                log::warn!("view released before refresh finished: {error:#}");
            }
        });
    }

    fn apply_snapshot(
        &mut self,
        loaded: Result<(Option<Snapshot>, HashMap<TabKey, ChangedFile>), SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(repository) = self.repository.as_mut() else {
            return;
        };
        match loaded {
            Ok((None, unchanged)) => {
                repository.load_state = LoadState::Loaded;
                repository.unchanged = unchanged;
                self.show_active_tab(cx);
            }
            Ok((Some(snapshot), unchanged)) => {
                let placeholder_changed =
                    repository.branch().map(|branch| &branch.head) != Some(&snapshot.branch.head);
                // VS Code fills the commit field once, when a merge or a
                // rebase stops: git's merge message, or the message of the
                // commit being rebased; never over what was typed.
                let stopped = snapshot.in_progress.is_some()
                    && repository
                        .snapshot
                        .as_ref()
                        .and_then(|shown| shown.in_progress)
                        != snapshot.in_progress;
                if stopped
                    && let Some(message) = snapshot.in_progress_message.clone()
                    && repository.message.read(cx).value().is_empty()
                {
                    repository
                        .message
                        .update(cx, |state, cx| state.set_value(message, window, cx));
                }
                repository.load_state = LoadState::Loaded;
                repository.decorations = Decorations::of(&snapshot);
                let head = snapshot.branch.head_oid.clone();
                repository
                    .blame_store
                    .update(cx, |store, cx| store.set_head(head, cx));
                repository.snapshot = Some(snapshot);
                repository.unchanged = unchanged;
                let rows = repository.scm_row_keys();
                repository.scm_selection.retain(&rows);
                if placeholder_changed {
                    let placeholder = commit_placeholder(repository.branch());
                    repository.message.update(cx, |state, cx| {
                        state.set_placeholder(placeholder, window, cx)
                    });
                }
                // Every tab stays, as with VS Code's `git.closeDiffOnOperation`
                // off: a diff tab whose file left its group shows its sides
                // unchanged, a stored version is read again.
                for view in self.editors.revisions.values() {
                    view.update(cx, |view, cx| view.load(window, cx));
                }
                self.show_active_tab(cx);
            }
            Err(message) => repository.load_state = LoadState::Failed(message),
        }
        cx.notify();
    }

    /// Shows the active tab's content and scrolls its tab into view.
    fn show_active_tab(&mut self, cx: &mut Context<Self>) {
        let active = self.editors.group.active().cloned();
        if let Some(repository) = self.repository.as_mut()
            && repository.revealed_tab != active
        {
            repository.revealed_tab = active.clone();
            if let Some(active) = &active {
                repository.reveal_row_of(active);
            }
        }
        if let Some(TabKey::SaveConflict(path)) = &active {
            self.show_save_conflict(path, cx);
        }
        if let Some(TabKey::ReplacePreview(path)) = &active {
            self.show_replace_preview(path, cx);
        }
        let trimmed = self.trimmed_diff(cx);
        if let Some(key @ TabKey::Compare { .. }) = &active {
            self.show_compare(key, trimmed, cx);
        } else if let Some(repository) = self.repository.as_mut() {
            let shown = self.editors.diff_shown.as_ref().map(|(key, _)| key);
            match (&active, trimmed) {
                (Some(TabKey::Commit { hash }), _) => self.editors.show_commit(hash, cx),
                // Until its trimmed comparison is ready, a tab showing keeps
                // what it shows, as VS Code waits for the diff to compute.
                (active, TrimmedDiff::Pending) if active.as_ref() == shown => {}
                (active, TrimmedDiff::Ready(trimmed)) => {
                    repository.show_active_diff(active.as_ref(), trimmed, &mut self.editors, cx)
                }
                (active, TrimmedDiff::Off | TrimmedDiff::Pending) => {
                    repository.show_active_diff(active.as_ref(), None, &mut self.editors, cx)
                }
            }
        }
        self.sync_image_diff(cx);
        self.editors.scroll_to_active();
        self.sync_blame(cx);
        self.sync_search_tabs(cx);
    }

    /// The patch tab `key` shows and its file, which a trimmed comparison
    /// is made from: a diff tab's change, a comparison once read.
    fn diff_source(&self, key: &TabKey) -> Option<(Arc<str>, DiffFile)> {
        match key {
            TabKey::Compare { .. } => self.editors.compares.get(key)?.content(),
            _ => {
                let changed = self.repository.as_ref()?.diff_of(Some(key))?;
                Some((changed.patch.clone(), changed.file.clone()))
            }
        }
    }

    /// What the active diff tab shows with `diffEditor.ignoreTrimWhitespace`
    /// on: its file compared trimmed, made in the background for that tab
    /// alone and kept while its patch stays the same (`worktree-diff`
    /// 「前导与尾随空白」).
    fn trimmed_diff(&mut self, cx: &mut Context<Self>) -> TrimmedDiff {
        if !SettingsStore::global(cx).values().diff_ignore_trim_whitespace {
            return TrimmedDiff::Off;
        }
        let Some(key) = self.editors.group.active().cloned() else {
            return TrimmedDiff::Off;
        };
        let Some((source_patch, source_file)) = self.diff_source(&key) else {
            return TrimmedDiff::Off;
        };
        let Some(repository) = self.repository.as_mut() else {
            return TrimmedDiff::Off;
        };
        if let Some(trimmed) = self.editors.trimmed.get(&key)
            && trimmed.patch == source_patch
        {
            return TrimmedDiff::Ready(trimmed.shown.clone());
        }
        if repository
            .trimming
            .as_ref()
            .is_some_and(|(trimming, patch, _)| *trimming == key && *patch == source_patch)
        {
            return TrimmedDiff::Pending;
        }
        let root = repository.root.clone();
        let read = spawn_git(cx.background_executor(), &self.git_log, move || {
            git::trimmed(&root, &source_file)
        });
        let (tab, patch) = (key.clone(), source_patch.clone());
        let task = cx.spawn(async move |this, cx| {
            let shown = match read.await {
                Ok(shown) => shown.map(|(patch, file)| (Arc::from(patch), file)),
                Err(error) => {
                    log::warn!("cannot compare {tab:?} trimmed: {error}");
                    None
                }
            };
            let updated = this.update(cx, |this, cx| {
                if let Some(repository) = this.repository.as_mut() {
                    repository.trimming = None;
                }
                if this.editors.group.tabs().contains(&tab) {
                    this.editors.trimmed.insert(tab, Trimmed { patch, shown });
                }
                this.show_active_tab(cx);
                cx.notify();
            });
            if let Err(error) = updated {
                log::warn!("view released before a trimmed comparison: {error:#}");
            }
        });
        repository.trimming = Some((key, source_patch, task));
        TrimmedDiff::Pending
    }

    /// Follows the active tab with blame: made for a file git tracks, kept
    /// up to date with the snapshot while it stays active, dropped otherwise
    /// (`git-blame`「适用范围」).
    fn sync_blame(&mut self, cx: &mut Context<Self>) {
        let target = self.blame_target(cx);
        let Some(repository) = self.repository.as_mut() else {
            return;
        };
        let Some(BlameTarget {
            editor,
            path,
            head,
            staged,
        }) = target
        else {
            repository.blame = None;
            return;
        };
        if let Some(active) = &repository.blame
            && active.blame.read(cx).editor() == &editor
        {
            active
                .blame
                .update(cx, |blame, cx| blame.set_repository(head, staged, cx));
            return;
        }
        let store = repository.blame_store.clone();
        let workbench = cx.entity().downgrade();
        let blame =
            cx.new(|cx| GitBlame::new(store, workbench, editor.clone(), path, head, staged, cx));
        let drawn = blame.downgrade();
        editor.update(cx, |editor, cx| {
            editor.set_line_end_renderer(
                move |row, _, cx| drawn.upgrade()?.read(cx).line_end(row, cx),
                cx,
            )
        });
        let observation = cx.observe(&blame, |_, _, cx| cx.notify());
        repository.blame = Some(ActiveBlame {
            blame,
            _observation: observation,
        });
    }

    /// The active file tab's editor, path, HEAD and staged patch, when it
    /// takes blame: a text file git tracks showing its source, in a repository with commits,
    /// with the line-end or the status bar blame turned on.
    fn blame_target(&self, cx: &App) -> Option<BlameTarget> {
        let values = SettingsStore::global(cx).values();
        if !values.blame_decoration_enabled && !values.blame_status_bar_enabled {
            return None;
        }
        let repository = self.repository.as_ref()?;
        let snapshot = repository.snapshot.as_ref()?;
        let head = snapshot.branch.head_oid.clone()?;
        let TabKey::File(abs_path) = self.editors.group.active()? else {
            return None;
        };
        let path = repository.relative(abs_path)?;
        let untracked = repository
            .file(ChangeGroup::Changes, &path)
            .is_some_and(|changed| changed.letter == StatusLetter::Untracked);
        if untracked || snapshot.is_ignored(&path) {
            return None;
        }
        let editor = self.editors.active_buffer()?.read(cx).visible_editor()?.clone();
        let staged = repository
            .file(ChangeGroup::Staged, &path)
            .map(|changed| changed.patch.clone());
        Some(BlameTarget {
            editor,
            path: path.into(),
            head,
            staged,
        })
    }

    /// The changed file of the active tab, when that is a diff tab.
    fn active_diff(&self) -> Option<&ChangedFile> {
        self.repository.as_ref()?.diff_of(self.editors.group.active())
    }

    /// The file tab of `path`, relative to the open repository's root.
    fn file_key(&self, path: &str) -> Option<TabKey> {
        let repository = self.repository.as_ref()?;
        Some(TabKey::File(repository.root.join(path).into()))
    }

    /// 「打开文件」 of a change: its file tab, `path` relative to the root,
    /// opened for good to edit what is on disk.
    /// 「打开文件」, git's `openFile`: the file at the place the active tab
    /// shows it, when that tab shows the same file (`file-editor`「打开文件时
    /// 带上位置」). Asked from the changes list, the keyboard stays there
    /// (`preserveFocus`); from a title bar, the file takes it.
    fn open_changed_file(&mut self, path: &str, from: OpenFrom, window: &mut Window, cx: &mut Context<Self>) {
        let Some(key) = self.file_key(path) else {
            return;
        };
        let position = self.position_of(path, cx);
        let open_as = match from {
            OpenFrom::ScmRow => OpenAs::Background,
            OpenFrom::TitleBar => OpenAs::Open,
        };
        self.open_tab(key.clone(), open_as, window, cx);
        self.show_conflict_source(path, window, cx);
        if let TabKey::File(file) = &key
            && let Some(open) = self.editors.buffers.get(file)
        {
            let buffer = open.buffer.clone();
            if let Some(position) = position {
                buffer.update(cx, |buffer, cx| buffer.reveal(Reveal::Diff(position), window, cx));
            }
        }
    }

    /// A conflicted file opened from source control shows its source, where
    /// the conflict's marks are: git's `override: false` for such a file,
    /// which passes `workbench.editorAssociations` over.
    fn show_conflict_source(&mut self, path: &str, window: &mut Window, cx: &mut Context<Self>) {
        let file = self
            .repository
            .as_ref()
            .filter(|repository| repository.file(ChangeGroup::Merge, path).is_some())
            .map(|repository| repository.root.join(path));
        if let Some(file) = file {
            self.set_previewed(&file, false, window, cx);
        }
    }

    /// Where the active tab is in `path`, when it shows that file: the diff's
    /// right side, or a stored version. The line numbers are its own, as VS
    /// Code carries them over without mapping.
    fn position_of(&self, path: &str, cx: &App) -> Option<DiffRevealPosition> {
        match self.editors.group.active()? {
            TabKey::Diff { path: shown, .. } if shown.as_ref() == path => {
                self.editors.diff.read(cx).reveal_position(cx)
            }
            TabKey::Revision { path: shown, .. } if shown.as_ref() == path => {
                self.editors.active_revision()?.read(cx).reveal_position(cx)
            }
            _ => None,
        }
    }

    /// VS Code's `git.viewCommit`: `hash` against its first parent in a
    /// commit tab, scrolled to `reveal` (relative to the root) when given.
    pub(super) fn open_commit(
        &mut self,
        hash: SharedString,
        reveal: Option<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(repository) = self.repository.as_ref() else {
            return;
        };
        match self.editors.commits.get_mut(&hash) {
            Some(view) => view.reveal = reveal,
            None => {
                let root = repository.root.clone();
                let commit = hash.clone();
                let read = spawn_git(cx.background_executor(), &self.git_log, move || {
                    let details = git::commit_details(&root, &commit)?;
                    let parent = details.parents.first().map(String::as_str);
                    let patch = git::commit_patch(&root, &commit, parent)?;
                    Ok::<_, GitError>((details, patch))
                });
                let loaded = hash.clone();
                let load = cx.spawn(async move |this, cx| {
                    let read = read.await;
                    this.update(cx, |this, cx| {
                        let Some(view) = this.editors.commits.get_mut(&loaded) else {
                            return;
                        };
                        match read {
                            Ok((details, patch)) => {
                                view.details = Some(Arc::new(details));
                                view.patch = Some(Ok(Arc::new(patch)));
                            }
                            Err(error) => view.patch = Some(Err(error.to_string().into())),
                        }
                        this.show_active_tab(cx);
                        cx.notify();
                    })
                    .ok();
                });
                self.editors.commits.insert(
                    hash.clone(),
                    CommitView {
                        details: None,
                        patch: None,
                        reveal,
                        _load: load,
                    },
                );
            }
        }
        self.open_tab(TabKey::Commit { hash }, OpenAs::Open, window, cx);
    }

    /// Opens `key` in a tab as the gesture asks, and shows it.
    fn open_tab(&mut self, key: TabKey, open_as: OpenAs, window: &mut Window, cx: &mut Context<Self>) {
        self.open_tab_with_suffix(key, open_as, None, window, cx)
    }

    /// Opens what a change opens, as VS Code's `git.openChange`: its diff,
    /// or one side alone (see `scm_open`).
    fn open_change(
        &mut self,
        changed: &ChangedFile,
        open_as: OpenAs,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(repository) = self.repository.as_ref() else {
            return;
        };
        let target = scm_open::open_target(changed, &repository.root);
        self.open_tab_with_suffix(target.key, open_as, target.suffix, window, cx);
        self.show_conflict_source(changed.file.path(), window, cx);
    }

    /// [`Self::open_tab`], a new tab titled with `suffix` after its name.
    pub(super) fn open_tab_with_suffix(
        &mut self,
        key: TabKey,
        open_as: OpenAs,
        suffix: Option<&'static str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let TabKey::Revision { path, rev } = &key
            && !self.editors.revisions.contains_key(&key)
        {
            let Some(repository) = self.repository.as_ref() else {
                return;
            };
            let view = RevisionView::open(
                repository.root.clone(),
                self.git_log.clone(),
                path.clone(),
                *rev,
                window,
                cx,
            );
            self.editors.revisions.insert(key.clone(), view);
        }
        if let TabKey::File(path) = &key
            && !self.editors.buffers.contains_key(path)
        {
            // A 「解决保存冲突」 tab may hold the file's edits.
            let buffer = match self.editors.conflicts.get(path) {
                Some(view) => view.buffer().clone(),
                None => self.open_buffer(path.clone(), window, cx),
            };
            let pinned = key.clone();
            let notice = path.to_string_lossy().into_owned();
            let subscriptions = [
                // A file read in becomes text, which blame follows.
                cx.observe(&buffer, |this, _, cx| {
                    this.sync_blame(cx);
                    cx.notify();
                }),
                cx.subscribe_in(&buffer, window, move |this, _, event, window, cx| match event {
                    // VS Code keeps a preview tab once its file has unsaved edits.
                    FileBufferEvent::Dirtied => {
                        this.editors.group.keep(&pinned);
                        cx.notify();
                    }
                    // Saved or reverted, a notice about saving it is done
                    // (VS Code's `onFileSavedOrReverted`).
                    FileBufferEvent::Synced => {
                        window.remove_notification1::<notices::SaveNotice>(notice.clone(), cx)
                    }
                    // The search view follows it.
                    FileBufferEvent::Edited => {}
                    FileBufferEvent::OpenLink(target) => this.open_link(target.clone(), window, cx),
                }),
            ];
            self.editors.buffers.insert(
                path.clone(),
                OpenBuffer {
                    buffer,
                    _subscriptions: subscriptions,
                },
            );
        }
        // VS Code's `pinned = !enablePreview || options.pinned`: a look gives
        // a preview tab only while previews are on.
        let preview = open_as == OpenAs::Peek && SettingsStore::global(cx).values().enable_preview;
        if let Opened::Replaced(replaced) = self.editors.group.open_with_suffix(key, preview, suffix) {
            self.editors.tab_gone(&replaced);
        }
        self.show_active_tab(cx);
        if open_as == OpenAs::Open {
            self.focus_active_tab(window, cx);
        }
        self.reveal_active_file(cx);
        self.follow_outside_files(window, cx);
        cx.notify();
    }

    pub(super) fn activate_tab(&mut self, key: &TabKey, window: &mut Window, cx: &mut Context<Self>) {
        self.editors.group.activate(key);
        self.show_active_tab(cx);
        self.focus_active_tab(window, cx);
        self.reveal_active_file(cx);
        cx.notify();
    }

    /// Hands the keyboard to the active tab's content, as VS Code does when
    /// a tab is picked or takes over: a file's editor, the settings page, or
    /// the window for a diff, which takes no keyboard. Left where it was,
    /// it would stay with content no longer drawn, out of every key binding.
    fn focus_active_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.editors.group.active() {
            Some(TabKey::File(_)) => {
                if let Some(buffer) = self.editors.active_buffer().cloned() {
                    buffer.update(cx, |buffer, cx| buffer.focus(window, cx));
                }
            }
            Some(TabKey::Settings) => {
                if let Some(open) = &self.editors.settings {
                    let focus = open.editor.focus_handle(cx);
                    window.focus(&focus, cx);
                }
            }
            // Read-only, its text still takes a selection to copy.
            Some(TabKey::Revision { .. }) => {
                if let Some(view) = self.editors.active_revision().cloned() {
                    view.update(cx, |view, cx| view.focus(window, cx));
                }
            }
            Some(TabKey::Output(output)) => {
                if let Some(view) = self.editors.outputs.get(output) {
                    let editor = view.read(cx).editor().clone();
                    editor.update(cx, |editor, cx| editor.focus(window, cx));
                }
            }
            Some(
                TabKey::Diff { .. }
                | TabKey::Commit { .. }
                | TabKey::Compare { .. }
                | TabKey::SaveConflict(_)
                | TabKey::ReplacePreview(_),
            )
            | None => window.focus(&self.focus_handle, cx),
        }
    }

    /// 「固定」, ⌘K ⇧Enter: `key` goes to the sticky tabs.
    fn stick_tab(&mut self, key: &TabKey, cx: &mut Context<Self>) {
        self.editors.group.stick(key);
        self.editors.scroll_to_active();
        cx.notify();
    }

    /// 「取消固定」, the pin's button, ⌘K ⇧Enter on a sticky tab.
    fn unstick_tab(&mut self, key: &TabKey, cx: &mut Context<Self>) {
        self.editors.group.unstick(key);
        self.editors.scroll_to_active();
        cx.notify();
    }

    /// 「启用预览编辑器」: `workbench.editor.enablePreview` turned over.
    fn toggle_preview_editors(
        &mut self,
        _: &crate::TogglePreviewEditors,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let preview = SettingsStore::global(cx).values().enable_preview;
        self.write_setting("workbench.editor.enablePreview", (!preview).into(), window, cx);
    }

    /// 「保持打开状态」: a preview tab stays when the next one opens.
    fn keep_tab(&mut self, key: &TabKey, cx: &mut Context<Self>) {
        self.editors.group.keep(key);
        cx.notify();
    }

    /// ⌘S: writes the active file tab back to its file.
    fn save(&mut self, _: &Save, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(TabKey::File(path)) = self.editors.group.active().cloned() {
            self.save_file(path, SaveOptions::default(), window, cx).detach();
        }
    }

    /// Saves the file tab of `path`, reporting a failure; resolves to whether
    /// the file was written.
    fn save_file(
        &mut self,
        path: Arc<Path>,
        options: SaveOptions,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<bool> {
        let Some(saving) = self.save_buffer(&path, options, cx) else {
            return Task::ready(false);
        };
        cx.spawn_in(window, async move |this, cx| match saving.await {
            Ok(()) => true,
            Err(error) => {
                let reported = this.update_in(cx, |this, window, cx| match error {
                    SaveError::Conflict => this.report_save_conflict(path, window, cx),
                    error => this.report_save_failure(path, &error, options, window, cx),
                });
                if let Err(error) = reported {
                    log::warn!("view released before a failed save was reported: {error:#}");
                }
                false
            }
        })
    }

    /// Saves `path`'s file, handing back why it could not be saved rather
    /// than telling the user; `None` when it is not open.
    pub(super) fn save_buffer(
        &self,
        path: &Path,
        options: SaveOptions,
        cx: &mut Context<Self>,
    ) -> Option<Task<Result<(), SaveError>>> {
        let buffer = self.buffer_of(path)?;
        Some(buffer.update(cx, |buffer, cx| buffer.save(options, cx)))
    }

    /// The buffer of `path`'s file, held by its tab or its 「解决保存冲突」 tab.
    fn buffer_of(&self, path: &Path) -> Option<Entity<FileBuffer>> {
        self.editors
            .buffers
            .get(path)
            .map(|open| open.buffer.clone())
            .or_else(|| self.editors.conflicts.get(path).map(|view| view.buffer().clone()))
    }

    /// Whether the window may close now; with unsaved edits it asks about
    /// them first and closes once they are saved or given up.
    fn may_close_window(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.dirty_files(None, cx).is_empty() {
            return true;
        }
        let confirmed = self.confirm_unsaved_files(window, cx);
        cx.spawn_in(window, async move |this, cx| {
            if !confirmed.await {
                return;
            }
            let closed = this.update_in(cx, |this, window, cx| {
                this.window_closing(window, cx);
                window.remove_window();
            });
            if let Err(error) = closed {
                log::warn!("window gone before it could close: {error:#}");
            }
        })
        .detach();
        false
    }

    /// ⌘W with no tab open: closes the window as its close button does.
    fn close_window(&mut self, _: &crate::CloseWindow, window: &mut Window, cx: &mut Context<Self>) {
        if self.may_close_window(window, cx) {
            self.window_closing(window, cx);
            window.remove_window();
        }
    }

    /// ⌘W: closes the active tab. A sticky one stays, as with VS Code's
    /// `preventPinnedEditorClose`: the most recently used ordinary tab
    /// becomes active instead.
    fn close_active_tab(&mut self, _: &CloseActiveTab, window: &mut Window, cx: &mut Context<Self>) {
        let Some(active) = self.editors.group.active().cloned() else {
            return;
        };
        if !self.editors.group.is_sticky(&active) {
            self.request_close_tab(active, window, cx);
            return;
        }
        let group = &self.editors.group;
        let other = group.most_recently_used().find(|key| !group.is_sticky(key)).cloned();
        if let Some(other) = other {
            self.activate_tab(&other, window, cx);
        }
    }

    /// ⌘K ⇧Enter: sticks the active tab, or unsticks it.
    fn toggle_pin_tab(&mut self, _: &crate::TogglePinTab, _: &mut Window, cx: &mut Context<Self>) {
        let Some(active) = self.editors.group.active().cloned() else {
            return;
        };
        if self.editors.group.is_sticky(&active) {
            self.unstick_tab(&active, cx);
        } else {
            self.stick_tab(&active, cx);
        }
    }

    /// Closes `key` at the user's request, first asking what to do with
    /// unsaved edits, as VS Code does.
    fn request_close_tab(&mut self, key: TabKey, window: &mut Window, cx: &mut Context<Self>) {
        let dirty = match &key {
            TabKey::File(path) => self
                .editors
                .buffers
                .get(path)
                .is_some_and(|open| open.buffer.read(cx).is_dirty(cx))
                .then(|| path.clone()),
            TabKey::Diff { .. }
            | TabKey::Revision { .. }
            | TabKey::Commit { .. }
            | TabKey::Compare { .. }
            | TabKey::Settings
            | TabKey::SaveConflict(_)
            | TabKey::ReplacePreview(_)
            | TabKey::Output(_) => None,
        };
        let Some(path) = dirty else {
            self.close_tab(&key, window, cx);
            return;
        };
        let confirmed = self.confirm_unsaved(vec![path], window, cx);
        cx.spawn_in(window, async move |this, cx| {
            if confirmed.await
                && let Err(error) =
                    this.update_in(cx, |this, window, cx| this.close_tab(&key, window, cx))
            {
                log::warn!("view released before closing a tab: {error:#}");
            }
        })
        .detach();
    }

    /// The files of the file tabs with unsaved edits, in tab order; only
    /// those inside `within` when given.
    fn dirty_files(&self, within: Option<&Path>, cx: &App) -> Vec<Arc<Path>> {
        self.editors
            .group
            .tabs()
            .iter()
            .filter_map(|key| match key {
                TabKey::File(path) => Some(path),
                TabKey::Diff { .. }
                | TabKey::Revision { .. }
                | TabKey::Commit { .. }
                | TabKey::Compare { .. }
                | TabKey::Settings
                | TabKey::SaveConflict(_)
                | TabKey::ReplacePreview(_)
                | TabKey::Output(_) => None,
            })
            .filter(|path| within.is_none_or(|within| path.starts_with(within)))
            .filter(|path| {
                self.editors
                    .buffers
                    .get(*path)
                    .is_some_and(|open| open.buffer.read(cx).is_dirty(cx))
            })
            .cloned()
            .collect()
    }

    /// Asks what to do with the unsaved edits of `paths` before they are
    /// dropped, with VS Code's dialogs: one file asks to save it, several
    /// list them and offer to save all. Resolves to whether to go on: saved
    /// (every save succeeded) or not saved, but not canceled.
    fn confirm_unsaved(
        &mut self,
        paths: Vec<Arc<Path>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<bool> {
        let answer = match paths.as_slice() {
            [] => return Task::ready(true),
            [path] => confirm(
                window,
                PromptLevel::Warning,
                &format!("是否要保存对 {} 的更改?", file_name(path)),
                Some(SAVE_CHANGES_DETAIL),
                &["保存", "不保存", "取消"],
                cx,
            ),
            paths => {
                let names: Vec<String> = paths.iter().map(|path| file_name(path)).collect();
                confirm(
                    window,
                    PromptLevel::Warning,
                    &format!("是否要保存对下列 {} 个文件的更改?", paths.len()),
                    Some(&format!("{}\n{SAVE_CHANGES_DETAIL}", file_names_message(&names))),
                    &["全部保存", "不保存", "取消"],
                    cx,
                )
            }
        };
        cx.spawn_in(window, async move |this, cx| match answer.await {
            Some(0) => {
                let saves = this.update_in(cx, |this, window, cx| {
                    paths
                        .into_iter()
                        .map(|path| this.save_file(path, SaveOptions::default(), window, cx))
                        .collect::<Vec<_>>()
                });
                let Ok(saves) = saves else {
                    return false;
                };
                let mut saved = true;
                for save in saves {
                    saved &= save.await;
                }
                saved
            }
            Some(_) => true,
            None => false,
        })
    }

    /// Asks about every file tab with unsaved edits before they all go:
    /// quitting, closing the window.
    fn confirm_unsaved_files(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Task<bool> {
        let dirty = self.dirty_files(None, cx);
        self.confirm_unsaved(dirty, window, cx)
    }

    /// Closes `key`. Closing the active tab hands the keyboard to the tab
    /// that takes over.
    fn close_tab(&mut self, key: &TabKey, window: &mut Window, cx: &mut Context<Self>) {
        let was_active = self.editors.group.active() == Some(key);
        self.editors.close(key);
        self.commit_editor_closed(key);
        self.show_active_tab(cx);
        if was_active {
            self.focus_active_tab(window, cx);
            self.reveal_active_file(cx);
        }
        self.follow_outside_files(window, cx);
        cx.notify();
    }

    fn toggle_group(&mut self, group: ChangeGroup, cx: &mut Context<Self>) {
        let Some(repository) = self.repository.as_mut() else {
            return;
        };
        if let Some(ix) = repository.collapsed_groups.iter().position(|g| *g == group) {
            repository.collapsed_groups.remove(ix);
        } else {
            repository.collapsed_groups.push(group);
        }
        cx.notify();
    }

    /// Runs `work` in the background as the one repository change in
    /// progress and refreshes once it is done. The result is handed back
    /// rather than reported, for flows that answer some failures themselves.
    /// `None` when another change is still running or nothing is open.
    fn start_operation(
        &mut self,
        operation: Operation,
        work: impl FnOnce(&Path) -> Result<(), GitError> + Send + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<oneshot::Receiver<Result<(), GitError>>> {
        self.start_awaited_operation(operation, move |root| async move { work(&root) }, window, cx)
    }

    /// [`Self::start_operation`] for work that awaits what it waits on, as
    /// a commit awaits git while git waits on the message editor.
    fn start_awaited_operation<F>(
        &mut self,
        operation: Operation,
        work: impl FnOnce(PathBuf) -> F,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<oneshot::Receiver<Result<(), GitError>>>
    where
        F: Future<Output = Result<(), GitError>> + Send + 'static,
    {
        let repository = self.repository.as_mut()?;
        if repository.is_busy() {
            return None;
        }
        let work = work(repository.root.clone());
        let log = self.git_log.clone();
        let (done, result) = oneshot::channel();
        let task = cx.spawn_in(window, async move |this, cx| {
            let outcome = cx.background_spawn(log.scoped(work)).await;
            let finished = this.update_in(cx, |this, window, cx| {
                if let Some(repository) = this.repository.as_mut() {
                    repository.operation = None;
                    // Every waiter tries again; the first to start wins and
                    // the rest wait anew.
                    for waiter in repository.idle_waiters.drain(..) {
                        let _ = waiter.send(());
                    }
                }
                this.refresh(window, cx);
                cx.notify();
            });
            if let Err(error) = finished {
                log::warn!("view released during {operation:?}: {error:#}");
            }
            if done.send(outcome).is_err() {
                log::warn!("nobody awaited the result of {operation:?}");
            }
        });
        repository.operation = Some(RunningOperation {
            operation,
            target: None,
            _task: task,
        });
        cx.notify();
        Some(result)
    }

    /// Runs `work` like [`Self::start_operation`], then calls `then` on
    /// success or reports the failure.
    fn run_operation(
        &mut self,
        operation: Operation,
        work: impl FnOnce(&Path) -> Result<(), GitError> + Send + 'static,
        then: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.run_awaited_operation(operation, move |root| async move { work(&root) }, then, window, cx);
    }

    /// [`Self::run_operation`] for work that awaits what it waits on.
    fn run_awaited_operation<F>(
        &mut self,
        operation: Operation,
        work: impl FnOnce(PathBuf) -> F,
        then: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) where
        F: Future<Output = Result<(), GitError>> + Send + 'static,
    {
        let Some(result) = self.start_awaited_operation(operation, work, window, cx) else {
            return;
        };
        cx.spawn_in(window, async move |this, cx| {
            // A closed repository drops the work and its sender with it.
            let Ok(result) = result.await else {
                return;
            };
            let finished = this.update_in(cx, |this, window, cx| match result {
                Ok(()) => then(this, window, cx),
                Err(error) => this.report_failure(error, window, cx),
            });
            if let Err(error) = finished {
                log::warn!("view released after {operation:?}: {error:#}");
            }
        })
        .detach();
    }

    fn stage(&mut self, files: Vec<Vec<String>>, window: &mut Window, cx: &mut Context<Self>) {
        let paths: Vec<String> = files.into_iter().flatten().collect();
        // Without paths, `git add --all` would take the whole tree.
        if paths.is_empty() {
            return;
        }
        self.run_operation(
            Operation::Stage,
            move |root| git::stage(root, &paths),
            |_, _, _| {},
            window,
            cx,
        );
    }

    fn unstage(&mut self, files: Vec<Vec<String>>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(has_commits) = self
            .repository
            .as_ref()
            .and_then(|repository| repository.branch())
            .map(|branch| branch.has_commits())
        else {
            return;
        };
        let paths: Vec<String> = files.into_iter().flatten().collect();
        if paths.is_empty() {
            return;
        }
        self.run_operation(
            Operation::Unstage,
            move |root| git::unstage(root, &paths, has_commits),
            |_, _, _| {},
            window,
            cx,
        );
    }

    /// The files of a group, as the group header's buttons act on them.
    fn group_files(&self, group: ChangeGroup) -> Vec<ChangedFile> {
        self.repository
            .as_ref()
            .map(|repository| repository.group_files(group).cloned().collect())
            .unwrap_or_default()
    }

    fn group_paths(&self, group: ChangeGroup) -> Vec<Vec<String>> {
        self.group_files(group).iter().map(paths_of).collect()
    }

    /// Pushes to the upstream, or publishes a branch that has none.
    fn push(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(branch) = self.repository.as_ref().and_then(Repository::branch) else {
            return;
        };
        if branch.upstream.is_some() {
            self.run_operation(Operation::Push, git::push, |_, _, _| {}, window, cx);
            return;
        }
        match &branch.head {
            Head::Branch(name) => {
                // VS Code asks first, unless told not to again.
                if !cx.global::<crate::ScmState>().confirm_branch_publish() {
                    self.publish(window, cx);
                    return;
                }
                let answer = confirm(
                    window,
                    PromptLevel::Warning,
                    &format!("分支“{name}”没有远程分支。是否要发布此分支?"),
                    None,
                    &["确定", "确定，且不再询问", "取消"],
                    cx,
                );
                cx.spawn_in(window, async move |this, cx| {
                    let Some(answer) = answer.await else {
                        return;
                    };
                    let published = this.update_in(cx, |this, window, cx| {
                        if answer == 1 {
                            cx.update_global::<crate::ScmState, _>(|scm, _| {
                                scm.stop_confirming_branch_publish()
                            });
                        }
                        this.publish(window, cx)
                    });
                    if let Err(error) = published {
                        log::warn!("view released before publishing: {error:#}");
                    }
                })
                .detach();
            }
            Head::Detached { .. } => window.push_notification(
                Notification::warning("请签出一个分支以推送到远程。"),
                cx,
            ),
        }
    }

    /// Pulls then pushes after asking, as VS Code does; a branch without an
    /// upstream is published instead.
    fn sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(branch) = self.repository.as_ref().and_then(Repository::branch) else {
            return;
        };
        let Some(upstream) = branch.upstream.clone() else {
            self.push(window, cx);
            return;
        };
        if !SettingsStore::global(cx).values().confirm_sync {
            self.start_sync(window, cx);
            return;
        }
        // VS Code names the upstream's remote and its branch there.
        let (remote, branch) = upstream.name.split_once('/').unwrap_or(("", &upstream.name));
        let answer = confirm(
            window,
            PromptLevel::Warning,
            &format!("此操作将从“{remote}/{branch}”中拉取并向其推送提交。"),
            None,
            &["确定", "确定，且不再显示", "取消"],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            let answer = answer.await;
            let started = this.update_in(cx, |this, window, cx| match answer {
                Some(0) => this.start_sync(window, cx),
                // Not remembered, VS Code's `await update(...)` throws to
                // the command's failure box and the sync does not run.
                Some(_) => match this.try_write_setting("git.confirmSync", false.into(), cx) {
                    Ok(()) => this.start_sync(window, cx),
                    Err(refusal) => this.report_failure(
                        GitError::Io(std::io::Error::other(refusal.message())),
                        window,
                        cx,
                    ),
                },
                None => {}
            });
            if let Err(error) = started {
                log::warn!("view released before syncing: {error:#}");
            }
        })
        .detach();
    }

    fn start_sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.run_operation(
            Operation::Sync,
            |root| {
                git::pull(root)?;
                git::push(root)
            },
            |_, _, _| {},
            window,
            cx,
        );
    }

    /// Opens the repository root in the terminal; does nothing on the
    /// welcome page, where there is no folder to open.
    /// Where ⇧⌘C starts the terminal, in VS Code's `openNativeConsole`
    /// order: the folder open here, else the active file tab's folder, else
    /// nowhere in particular.
    fn terminal_folder(&self) -> Option<PathBuf> {
        if let Some(repository) = self.repository.as_ref() {
            return Some(repository.root.clone());
        }
        match self.editors.group.active() {
            Some(TabKey::File(path)) => path.parent().map(Path::to_path_buf),
            _ => None,
        }
    }

    /// ⇧⌘C: a Ghostty window, VS Code's 「打开新的外部终端」.
    fn open_terminal(&mut self, _: &OpenTerminal, window: &mut Window, cx: &mut Context<Self>) {
        let folder = self.terminal_folder();
        let opened = cx.background_spawn(async move { terminal::open(folder.as_deref()) });
        cx.spawn_in(window, async move |this, cx| {
            let Err(error) = opened.await else {
                return;
            };
            let reported = this.update_in(cx, |_, window, cx| {
                window.push_notification(
                    Notification::error(error)
                        .title("无法打开终端")
                        .autohide(false),
                    cx,
                )
            });
            if let Err(error) = reported {
                log::warn!("view released before reporting the terminal failure: {error:#}");
            }
        })
        .detach();
    }

    /// VS Code's About dialog: the product, its version (the first line of
    /// VS Code's detail; Whit has no commit or runtimes to list), and
    /// 「复制」 to copy that, 「确定」 to close it.
    pub(crate) fn about(&mut self, _: &About, window: &mut Window, cx: &mut Context<Self>) {
        const DETAIL: &str = concat!("版本: ", env!("CARGO_PKG_VERSION"));
        let answer = confirm(window, PromptLevel::Info, APP_NAME, Some(DETAIL), &["复制", "确定"], cx);
        cx.spawn(async move |_, cx| {
            if answer.await == Some(0) {
                cx.update(|cx| cx.write_to_clipboard(ClipboardItem::new_string(DETAIL.to_owned())));
            }
        })
        .detach();
    }

    fn render_repository(
        &self,
        repository: &Repository,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        v_flex()
            .size_full()
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .children(self.render_activity_bar(repository, cx))
                    .child(
                        div().flex_1().min_w_0().h_full().map(|this| {
                            if !repository.side_bar_visible {
                                // Hidden, the side bar takes no room; its
                                // width waits in the layout's state.
                                return this.child(self.render_editor(cx));
                            }
                            this.child(
                            h_resizable("workbench-panels")
                                .with_state(&self.side_bar_layout)
                                // One panel for either view, so switching
                                // keeps the width. Fixed like VS Code's side
                                // bar (`LayoutPriority.Low` in a grid with
                                // `proportionalLayout: false`): a window
                                // resize goes entirely to the editor. Its
                                // minimum is VS Code's `minimumWidth = 170`.
                                .child(
                                    resizable_panel()
                                        // VS Code keeps one width for all
                                        // windows (`sideBar.size`).
                                        .size(px(cx
                                            .try_global::<crate::SessionStore>()
                                            .and_then(crate::SessionStore::side_bar_width)
                                            .unwrap_or(DEFAULT_SIDE_BAR_WIDTH)))
                                        .size_range(px(170.)..Pixels::MAX)
                                        .fixed()
                                        .child(self.render_side_bar(repository, window, cx)),
                                )
                                .child(
                                    resizable_panel().child(self.render_editor(cx)),
                                ),
                            )
                        }),
                    ),
            )
            .child(self.render_status_bar(repository, cx))
    }
}

impl Workbench {
    /// The side bar: the chosen view, above the activity bar's row when
    /// that is at the bottom.
    fn render_side_bar(
        &self,
        repository: &Repository,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let (sidebar, sidebar_border) = {
            let theme = cx.theme();
            (theme.sidebar, theme.sidebar_border)
        };
        let view = match repository.side_view {
            SideView::Explorer => self
                .render_explorer(repository, window, cx)
                .into_any_element(),
            SideView::Search => self.render_search(repository, cx).into_any_element(),
            SideView::SourceControl => self
                .render_scm_panel(repository, window, cx)
                .into_any_element(),
        };
        let footer = self.render_activity_footer(repository, cx);
        v_flex()
            .id("side-bar")
            .test_support()
            .size_full()
            .child(div().flex_1().min_h_0().child(view))
            .when_some(footer, |this, footer| {
                this.child(
                    div()
                        .bg(sidebar)
                        .border_r_1()
                        .border_color(sidebar_border)
                        .child(footer),
                )
            })
    }
}

impl Workbench {
    /// The window's title and dot as the workbench is now: VS Code's macOS
    /// title, `${activeEditorShort}${separator}${rootName}` with ` — ` between
    /// the parts there are, the app's name with none; the dot while any
    /// file has unsaved edits (`workingCopyService.hasDirty`).
    fn window_chrome(&self, cx: &App) -> WindowChrome {
        let editor = self
            .editors
            .group
            .active()
            .map(|active| self.tab_label(active, cx).title.to_string());
        let root = self.repository.as_ref().map(|repository| folder_name(&repository.root));
        let parts: Vec<String> = editor.into_iter().chain(root).collect();
        WindowChrome {
            title: if parts.is_empty() {
                APP_NAME.to_owned()
            } else {
                parts.join(" — ")
            },
            edited: !self.dirty_files(None, cx).is_empty(),
        }
    }

    /// Gives the window its title and dot, when they changed. Every input
    /// of them redraws the window, so the render is where they all meet.
    fn sync_window_chrome(&mut self, window: &mut Window, cx: &App) {
        let chrome = self.window_chrome(cx);
        if self.chrome.as_ref() == Some(&chrome) {
            return;
        }
        if self.chrome.as_ref().is_none_or(|shown| shown.title != chrome.title) {
            window.set_window_title(&chrome.title);
        }
        if self.chrome.as_ref().is_none_or(|shown| shown.edited != chrome.edited) {
            window.set_window_edited(chrome.edited);
        }
        self.chrome = Some(chrome);
    }
}

impl Render for Workbench {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_window_chrome(window, cx);
        div()
            .relative()
            .size_full()
            .track_focus(&self.focus_handle)
            .when(self.editors.group.tabs().is_empty(), |this| {
                this.key_context(EDITOR_EMPTY_CONTEXT)
            })
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .text_size(px(13.))
            .on_action(cx.listener(|this, _: &OpenFileFolder, window, cx| this.prompt_open(window, cx)))
            .on_action(
                cx.listener(|this, _: &OpenFolder, window, cx| this.prompt_open_folder(window, cx)),
            )
            // An action only listened for while it can act shows as
            // unavailable in the menus, its key doing nothing, as in VS Code.
            .when(self.repository.is_some(), |this| {
                this.on_action(cx.listener(Self::close_folder))
                    .on_action(cx.listener(Self::toggle_side_bar))
                    .on_action(cx.listener(Self::focus_side_bar))
                    .on_action(cx.listener(Self::find_in_files))
                    .on_action(cx.listener(Self::replace_in_files))
                    .on_action(cx.listener(Self::show_search))
            })
            .when(self.has_search_results(cx), |this| {
                this.on_action(cx.listener(Self::focus_next_search_result))
                    .on_action(cx.listener(Self::focus_previous_search_result))
            })
            .on_action(cx.listener(Self::focus_editor))
            .when(self.can_preview_active(cx), |this| {
                this.on_action(cx.listener(Self::open_active_preview))
            })
            .when(self.editors.active_buffer().is_some(), |this| {
                this.on_action(cx.listener(Self::save))
            })
            .when(!self.editors.group.tabs().is_empty(), |this| {
                this.on_action(cx.listener(Self::close_active_tab))
            })
            .on_action(cx.listener(Self::minimize))
            .on_action(cx.listener(Self::clear_recent))
            .on_action(cx.listener(|this, _: &crate::OpenRecent, window, cx| this.open_recent_picker(window, cx)))
            .on_action(cx.listener(|this, action: &crate::OpenRecentFolder, window, cx| {
                this.open_recent(action.path.clone(), OpenIn::ThisWindow, window, cx)
            }))
            .on_action(cx.listener(Self::close_window))
            .on_action(cx.listener(Self::toggle_pin_tab))
            .on_action(cx.listener(Self::close_other_tabs))
            .on_action(cx.listener(Self::close_saved_tabs))
            .on_action(cx.listener(Self::close_all_tabs_in_group))
            .on_action(cx.listener(Self::close_all_tabs))
            .on_action(cx.listener(Self::keep_active_tab))
            .on_action(cx.listener(Self::copy_active_path))
            .on_action(cx.listener(Self::copy_active_relative_path))
            .on_action(cx.listener(Self::reveal_active_in_finder))
            .on_action(cx.listener(Self::toggle_preview_editors))
            .on_action(cx.listener(Self::next_tab))
            .on_action(cx.listener(Self::previous_tab))
            .on_action(cx.listener(Self::last_tab))
            .on_action(cx.listener(|this, _: &crate::OpenTabAt1, w, cx| this.open_tab_at(1, w, cx)))
            .on_action(cx.listener(|this, _: &crate::OpenTabAt2, w, cx| this.open_tab_at(2, w, cx)))
            .on_action(cx.listener(|this, _: &crate::OpenTabAt3, w, cx| this.open_tab_at(3, w, cx)))
            .on_action(cx.listener(|this, _: &crate::OpenTabAt4, w, cx| this.open_tab_at(4, w, cx)))
            .on_action(cx.listener(|this, _: &crate::OpenTabAt5, w, cx| this.open_tab_at(5, w, cx)))
            .on_action(cx.listener(|this, _: &crate::OpenTabAt6, w, cx| this.open_tab_at(6, w, cx)))
            .on_action(cx.listener(|this, _: &crate::OpenTabAt7, w, cx| this.open_tab_at(7, w, cx)))
            .on_action(cx.listener(|this, _: &crate::OpenTabAt8, w, cx| this.open_tab_at(8, w, cx)))
            .on_action(cx.listener(|this, _: &crate::OpenTabAt9, w, cx| this.open_tab_at(9, w, cx)))
            .on_action(cx.listener(Self::move_tab_left))
            .on_action(cx.listener(Self::move_tab_right))
            .on_action(cx.listener(Self::save_all))
            .on_action(cx.listener(Self::reopen_closed_tab))
            .on_action(cx.listener(Self::show_recent_tabs))
            .on_action(cx.listener(Self::show_least_recent_tabs))
            .on_action(cx.listener(Self::show_open_tabs))
            .on_action(cx.listener(|this, _: &crate::ConfigureEditors, window, cx| {
                this.open_settings_with(Some("workbench.editor"), window, cx)
            }))
            .on_action(cx.listener(Self::open_user_settings_json))
            .on_action(cx.listener(Self::open_settings))
            .on_action(cx.listener(Self::show_explorer))
            .on_action(cx.listener(Self::show_source_control))
            .on_action(cx.listener(|this, _: &Refresh, window, cx| this.refresh(window, cx)))
            .on_action(cx.listener(Self::open_terminal))
            .on_action(cx.listener(Self::about))
            .on_action(cx.listener(Self::clear_commit_message))
            .on_action(cx.listener(Self::show_previous_commit_message))
            .on_action(cx.listener(Self::show_next_commit_message))
            .on_action(cx.listener(Self::go_to_next_change))
            .on_action(cx.listener(Self::go_to_previous_change))
            .on_action(cx.listener(Self::toggle_inline_view))
            .on_action(cx.listener(Self::toggle_use_inline_view_when_space_is_limited))
            .on_action(cx.listener(Self::stage_diff_file))
            .on_action(cx.listener(Self::unstage_diff_file))
            .on_action(cx.listener(|this, _: &Commit, window, cx| {
                this.commit(false, AfterCommit::Nothing, window, cx)
            }))
            .on_action(cx.listener(|this, _: &CommitAmend, window, cx| {
                this.commit(true, AfterCommit::Nothing, window, cx)
            }))
            .on_action(cx.listener(|this, _: &CommitAndPush, window, cx| {
                this.commit(false, AfterCommit::Push, window, cx)
            }))
            .on_action(cx.listener(|this, _: &CommitAndSync, window, cx| {
                this.commit(false, AfterCommit::Sync, window, cx)
            }))
            .on_action(cx.listener(|this, _: &Pull, window, cx| {
                this.run_operation(Operation::Pull, git::pull, |_, _, _| {}, window, cx)
            }))
            .on_action(cx.listener(|this, _: &Push, window, cx| this.push(window, cx)))
            .on_action(cx.listener(|this, _: &Sync, window, cx| this.sync(window, cx)))
            .on_action(cx.listener(|this, _: &Fetch, window, cx| {
                this.run_operation(Operation::Fetch, git::fetch, |_, _, _| {}, window, cx)
            }))
            .on_action(cx.listener(|this, _: &Checkout, window, cx| this.checkout(window, cx)))
            .on_action(cx.listener(|this, _: &CreateBranch, window, cx| {
                this.create_branch(false, window, cx)
            }))
            .on_action(cx.listener(|this, _: &CreateBranchFrom, window, cx| {
                this.create_branch(true, window, cx)
            }))
            .on_action(
                cx.listener(|this, _: &RenameBranch, window, cx| this.rename_branch(window, cx)),
            )
            .on_action(cx.listener(|this, _: &DeleteBranch, window, cx| {
                this.delete_branch(false, window, cx)
            }))
            .on_action(cx.listener(|this, _: &DeleteRemoteBranch, window, cx| {
                this.delete_branch(true, window, cx)
            }))
            .on_action(
                cx.listener(|this, _: &MergeBranch, window, cx| this.merge_branch(window, cx)),
            )
            .on_action(
                cx.listener(|this, _: &RebaseBranch, window, cx| this.rebase_branch(window, cx)),
            )
            .on_action(cx.listener(|this, _: &PublishBranch, window, cx| this.publish(window, cx)))
            .on_action(cx.listener(|this, _: &ShowGitOutput, window, cx| this.open_git_log(window, cx)))
            .on_action(cx.listener(|this, _: &AbortMerge, window, cx| {
                this.abort_in_progress(git::InProgress::Merge, window, cx)
            }))
            .on_action(cx.listener(|this, _: &AbortRebase, window, cx| {
                this.abort_in_progress(git::InProgress::Rebase, window, cx)
            }))
            .on_action(cx.listener(|this, _: &StageAll, window, cx| {
                this.stage(this.group_paths(ChangeGroup::Changes), window, cx)
            }))
            .on_action(cx.listener(|this, _: &UnstageAll, window, cx| {
                this.unstage(this.group_paths(ChangeGroup::Staged), window, cx)
            }))
            .on_action(cx.listener(|this, _: &DiscardAll, window, cx| {
                let files = this.group_files(ChangeGroup::Changes);
                this.discard(files, window, cx)
            }))
            .map(|this| match self.repository.as_ref() {
                Some(repository) => this.child(self.render_repository(repository, window, cx)),
                None => this.child(self.render_editor(cx)),
            })
            .when_some(self.quick_input.as_ref(), |this, (quick_input, _)| {
                this.child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .right_0()
                        .flex()
                        .justify_center()
                        .child(quick_input.view()),
                )
            })
    }
}

/// Runs git `work` in the background, with `log` recording its commands:
/// every background task that runs git starts here, so the window's log
/// misses none.
pub(super) fn spawn_git<R: Send + 'static>(
    executor: &BackgroundExecutor,
    log: &GitLog,
    work: impl FnOnce() -> R + Send + 'static,
) -> Task<R> {
    let log = log.clone();
    executor.spawn(async move { log.scope(work) })
}

/// VS Code's commit message placeholder, naming the branch to commit on.
fn commit_placeholder(branch: Option<&BranchStatus>) -> String {
    match branch {
        Some(branch) => format!("消息(⌘Enter 在“{}”提交)", branch.head.name()),
        None => "消息(⌘Enter 待提交)".to_owned(),
    }
}

/// What VS Code's save confirmation says below its question.
const SAVE_CHANGES_DETAIL: &str = "如果不保存，你的更改将丢失。";
/// How many files a dialog names, VS Code's `MAX_CONFIRM_FILES`.
const MAX_CONFIRM_FILES: usize = 10;

/// The files a dialog asks about, one a line, as VS Code's
/// `getFileNamesMessage`: the first ten, a line for the rest, and an empty
/// line to end.
fn file_names_message(names: &[String]) -> String {
    let mut lines: Vec<String> = names.iter().take(MAX_CONFIRM_FILES).cloned().collect();
    match names.len().saturating_sub(MAX_CONFIRM_FILES) {
        0 => {}
        1 => lines.push("...1 个其他文件未显示".to_owned()),
        more => lines.push(format!("...{more} 个其他文件未显示")),
    }
    lines.push(String::new());
    lines.join("\n")
}

/// The last part of `path`, as dialogs and notices name a file.
fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

fn folder_name(root: &Path) -> String {
    root.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| root.display().to_string())
}
