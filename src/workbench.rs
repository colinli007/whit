//! The window: the welcome page until a repository is open, then VS Code's
//! Source Control layout — the side bar, the diff editor and the status bar.
//! Each area renders from its own file; they share this one state.
mod activity_bar;
mod blame_hover;
mod branches;
mod commit;
mod confirm;
mod discard;
mod editor;
mod editor_group;
mod explorer;
mod explorer_panel;
mod file_buffer;
mod git_blame;
mod image_diff;
mod image_preview;
mod outside_files;
mod quick_input;
mod relative_time;
mod revision;
mod scm_actions;
mod scm_open;
mod scm_panel;
mod scm_selection;
mod settings_editor;
mod status_bar;
mod user_settings;
mod welcome;

#[cfg(test)]
mod tests;

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
};

use futures_channel::oneshot;
use gpui_kit::component::{
    ActiveTheme as _, WindowExt as _,
    button::Button,
    diff::{DiffFile, DiffMode, DiffRevealPosition, DiffState, DiffView, DiffViewState},
    input::TextareaState,
    notification::Notification,
    h_flex,
    resizable::{h_resizable, resizable_panel},
    v_flex,
};
use gpui_kit::{prelude::FluentBuilder as _, *};

use crate::{
    APP_NAME, AbortMerge, AbortRebase, About, Checkout, CloseActiveTab, CloseFolder, Commit,
    CommitAmend,
    CommitAndPush, CommitAndSync, CreateBranch, CreateBranchFrom, DeleteBranch, DeleteRemoteBranch,
    DiscardAll, Fetch, MergeBranch, OpenFolder, OpenTerminal, PublishBranch, Pull, Push,
    RebaseBranch, Refresh, RenameBranch, Save, StageAll, Sync, UnstageAll,
    git::{self, BranchStatus, ChangeGroup, ChangedFile, GitError, Head, Snapshot, StatusLetter},
    workbench::{
        confirm::confirm,
        editor_group::{EditorGroup, Opened, TabKey},
        revision::RevisionView,
        git_blame::{BlameStore, GitBlame},
        explorer::{Decorations, Explorer},
        file_buffer::{FileBuffer, FileBufferEvent, SaveError},
    },
    recent::RecentFolders,
    settings::SettingsStore,
    terminal,
    watcher::{self, Batch},
};

pub use settings_editor::SETTINGS_EDITOR_CONTEXT;

/// The key context of the commit message field, for its cmd-enter binding.
pub const COMMIT_MESSAGE_CONTEXT: &str = "CommitMessage > Input";

pub struct Workbench {
    focus_handle: FocusHandle,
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
    /// Whether the notice about a settings file that does not parse is up.
    settings_error_shown: bool,
    /// The editor area. It belongs to the window, not to the repository:
    /// it is there with no folder open, and a tab that shows no file of the
    /// repository stays when another folder opens.
    editors: Editors,
    /// Watches the folders of files open from outside the repository.
    outside_watcher: Option<outside_files::OutsideWatcher>,
    /// Whether the welcome page lists every recent folder or only the first ten.
    show_all_recent: bool,
    repository: Option<Repository>,
    /// Why the last folder could not be opened, shown on the welcome page.
    open_error: Option<SharedString>,
    opening: Task<()>,
    /// The picker or input box dropped from the top, with its dismissal
    /// subscription.
    quick_input: Option<(quick_input::QuickInput, Subscription)>,
    _activation: Subscription,
    _settings_observation: Subscription,
    /// Another window may record or forget a folder the welcome page lists.
    _recent_observation: Subscription,
}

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
    SourceControl,
}

struct Repository {
    root: PathBuf,
    side_view: SideView,
    explorer: Explorer,
    explorer_scroll: UniformListScrollHandle,
    /// Whether the folder's section in the explorer is folded away.
    explorer_collapsed: bool,
    /// The git colors of the explorer, from the latest snapshot.
    decorations: Decorations,
    /// Holds the file of one diff tab at a time, the active one's or the
    /// last one shown; every diff tab and commit tab shares it, as VS Code's
    /// editor group has one diff editor that changes input.
    diff: Entity<DiffState>,
    /// The versions of the image the active diff tab shows, or the last one
    /// shown, as `diff` holds one file.
    image_diff: Option<image_diff::ImageDiff>,
    /// The diff of each open diff tab whose file left its group, read with
    /// the snapshot: the group's two sides, the same now.
    unchanged: HashMap<TabKey, ChangedFile>,
    message: Entity<TextareaState>,
    load_state: LoadState,
    snapshot: Option<Snapshot>,
    collapsed_groups: Vec<ChangeGroup>,
    /// The changes list's selection, its own as in VS Code.
    scm_selection: scm_selection::ScmSelection,
    /// The changes list's scrolling, which brings a selected row into view.
    scm_scroll: ScrollHandle,
    /// The active tab the list last followed: VS Code's `scm.autoReveal`
    /// selects a tab's row when the active tab changes, not on every
    /// refresh, which would undo the user's selection.
    revealed_tab: Option<TabKey>,
    /// The repository change in progress; only one runs at a time.
    operation: Option<RunningOperation>,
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
    _diff_observation: Subscription,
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
#[derive(Default)]
struct Editors {
    group: EditorGroup,
    /// The buffer of every file tab, by its absolute path.
    buffers: HashMap<Arc<Path>, OpenBuffer>,
    /// The tab under the pointer, which shows its close button.
    hovered_tab: Option<TabKey>,
    /// The tab bar's horizontal scrolling, which keeps the active tab in view.
    tab_scroll: ScrollHandle,
    /// The settings page, while its tab is open.
    settings: Option<OpenSettingsEditor>,
    /// What each commit tab shows, by the commit's hash.
    commits: HashMap<SharedString, CommitView>,
    /// The stored version each revision tab shows, by its tab.
    revisions: HashMap<TabKey, Entity<RevisionView>>,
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
    /// The buffer of the active tab, when that is a file tab.
    fn active_buffer(&self) -> Option<&Entity<FileBuffer>> {
        match self.group.active()? {
            TabKey::File(path) => self.buffers.get(path).map(|open| &open.buffer),
            TabKey::Diff { .. } | TabKey::Revision { .. } | TabKey::Commit { .. } | TabKey::Settings => {
                None
            }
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
            TabKey::Diff { .. } => {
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
    _task: Task<()>,
}

/// Repository changes, named for their failure notifications.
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
    fn label(self) -> &'static str {
        match self {
            Operation::Stage => "暂存",
            Operation::Unstage => "取消暂存",
            Operation::Discard => "放弃更改",
            Operation::Ignore => "添加到 .gitignore",
            Operation::Commit => "提交",
            Operation::Pull => "拉取",
            Operation::Push => "推送",
            Operation::Publish => "发布分支",
            Operation::Sync => "同步",
            Operation::Fetch => "抓取",
            Operation::Checkout => "签出",
            Operation::CreateBranch => "创建分支",
            Operation::RenameBranch => "重命名分支",
            Operation::DeleteBranch => "删除分支",
            Operation::DeleteRemoteBranch => "删除远程分支",
            Operation::Merge => "合并",
            Operation::Rebase => "变基",
            Operation::ContinueRebase => "继续变基",
            Operation::AbortMerge => "中止合并",
            Operation::AbortRebase => "中止变基",
        }
    }

    fn is_remote(self) -> bool {
        matches!(
            self,
            Operation::Pull
                | Operation::Push
                | Operation::Publish
                | Operation::Sync
                | Operation::Fetch
                | Operation::DeleteRemoteBranch
        )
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
            TabKey::File(_) | TabKey::Revision { .. } | TabKey::Commit { .. } | TabKey::Settings => {
                None
            }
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

    /// Whether the change in progress talks to a remote.
    fn is_syncing(&self) -> bool {
        self.operation
            .as_ref()
            .is_some_and(|running| running.operation.is_remote())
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

    /// Shows the active diff tab's file in the diff; a file tab leaves the
    /// diff as it is. The first time a tab shows, the diff goes to its first
    /// change, VS Code's `revealFirstDiff`.
    fn show_active_diff(
        &mut self,
        active: Option<&TabKey>,
        trimmed: Option<(Arc<str>, DiffFile)>,
        editors: &mut Editors,
        cx: &mut App,
    ) {
        if matches!(
            active,
            Some(
                TabKey::File(_) | TabKey::Revision { .. } | TabKey::Commit { .. } | TabKey::Settings
            )
        ) {
            return;
        }
        let shown = active.and_then(|key| Some((key.clone(), self.diff_of(Some(key))?.clone())));
        let Some((key, changed)) = shown else {
            self.leave_diff(editors, cx);
            self.diff
                .update(cx, |diff, cx| diff.show(Vec::new(), DiffView::Fresh, cx));
            return;
        };
        let (patch, file) = trimmed.unwrap_or_else(|| (changed.patch.clone(), changed.file.clone()));
        let fresh = self.show_in_diff(key, &patch, || vec![file], editors, cx);
        if fresh {
            self.diff.update(cx, |diff, cx| diff.go_to_first_change(cx));
        }
    }

    /// Shows a commit tab's files in the diff, and scrolls to the file it
    /// was opened for (`commit-diff`), on its first showing and whenever it
    /// is asked for another file.
    fn show_commit(&mut self, hash: &SharedString, editors: &mut Editors, cx: &mut App) {
        let Some(Ok(commit)) = editors.commits.get(hash).and_then(|view| view.patch.clone()) else {
            return;
        };
        let key = TabKey::Commit { hash: hash.clone() };
        self.show_in_diff(key, &commit.patch, || commit.files.clone(), editors, cx);
        if let Some(path) = editors.commits.get_mut(hash).and_then(|view| view.reveal.take()) {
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
        editors: &mut Editors,
        cx: &mut App,
    ) -> bool {
        if let Some((shown, shown_patch)) = &editors.diff_shown
            && *shown == key
        {
            if shown_patch != patch {
                let saved = self.diff.read(cx).view_state(cx);
                self.diff
                    .update(cx, |diff, cx| diff.show(files(), DiffView::Restore(saved), cx));
                editors.diff_shown = Some((key, patch.clone()));
            }
            return false;
        }
        self.leave_diff(editors, cx);
        let (files, view) = match editors.diff_views.remove(&key) {
            // The files it was taken with restore it exactly.
            Some((saved_patch, saved)) if saved_patch == *patch => {
                (saved.files().to_vec(), DiffView::Restore(saved))
            }
            Some((_, saved)) => (files(), DiffView::Restore(saved)),
            None => (files(), DiffView::Fresh),
        };
        let fresh = matches!(view, DiffView::Fresh);
        self.diff.update(cx, |diff, cx| diff.show(files, view, cx));
        editors.diff_shown = Some((key, patch.clone()));
        fresh
    }

    /// Keeps the view state of the tab the diff shows before the diff shows
    /// something else; a closed tab is no longer the one shown.
    fn leave_diff(&self, editors: &mut Editors, cx: &App) {
        if let Some((shown, patch)) = editors.diff_shown.take() {
            let saved = self.diff.read(cx).view_state(cx);
            editors.diff_views.insert(shown, (patch, saved));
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
    pub fn open_window(folder: Option<PathBuf>, cx: &mut App) -> Result<()> {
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
        let options = WindowOptions {
            titlebar: Some(TitlebarOptions {
                title: Some(APP_NAME.into()),
                ..Default::default()
            }),
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            ..Default::default()
        };
        gpui_kit::open_window(options, cx, |window, cx| {
            cx.new(|cx| Self::new(folder, window, cx))
        })?;
        Ok(())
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
            cx.update(|cx| cx.quit());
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
            if !window.is_window_active() {
                this.dismiss_picker_on_blur(window, cx);
            }
        });
        // The window's close button asks about unsaved edits first.
        let view_handle = cx.entity().downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            let Some(view) = view_handle.upgrade() else {
                return true;
            };
            view.update(cx, |view, cx| {
                if view.dirty_files(None, cx).is_empty() {
                    return true;
                }
                let confirmed = view.confirm_unsaved_files(window, cx);
                cx.spawn_in(window, async move |_, cx| {
                    if confirmed.await
                        && let Err(error) = cx.update(|window, _| window.remove_window())
                    {
                        log::warn!("window gone before it could close: {error:#}");
                    }
                })
                .detach();
                false
            })
        });
        let mut view = Self {
            focus_handle,
            scm_list_focus: cx.focus_handle(),
            scm_hovered_row: None,
            explorer_focus: cx.focus_handle(),
            explorer_hovered: false,
            settings_error_shown: false,
            editors: Editors::default(),
            outside_watcher: None,
            show_all_recent: false,
            repository: None,
            open_error: None,
            opening: Task::ready(()),
            quick_input: None,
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
                    if let Some(repository) = &this.repository {
                        repository.apply_diff_settings(cx);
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
        // A file broken before the start is told about once the window is up.
        cx.defer_in(window, |this, window, cx| this.settings_error_changed(window, cx));
        if let Some(folder) = initial_folder {
            view.open_folder(folder, window, cx);
        }
        view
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

    fn open_folder(&mut self, folder: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let resolve_root = cx.background_spawn(async move { git::repository_root(&folder) });
        self.opening = cx.spawn_in(window, async move |this, cx| {
            let root = resolve_root.await;
            let shown = this.update_in(cx, |this, window, cx| match root {
                Ok(root) => this.after_unsaved_files(
                    move |this, window, cx| this.show_repository(root, window, cx),
                    window,
                    cx,
                ),
                Err(error) => {
                    let message = SharedString::from(error.to_string());
                    this.after_unsaved_files(
                        move |this, window, cx| this.show_open_error(message, window, cx),
                        window,
                        cx,
                    )
                }
            });
            if let Err(error) = shown {
                log::warn!("view released before showing repository: {error:#}");
            }
        });
    }

    /// Opens a folder from the recent list, offering to forget it when it
    /// cannot be opened any more.
    fn open_recent(&mut self, folder: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        let resolve_root = cx.background_spawn({
            let folder = folder.clone();
            async move {
                if folder.is_dir() {
                    git::repository_root(&folder).map_err(|error| error.to_string())
                } else {
                    Err("该文件夹已不存在".to_owned())
                }
            }
        });
        self.opening = cx.spawn_in(window, async move |this, cx| {
            let root = resolve_root.await;
            let shown = this.update_in(cx, |this, window, cx| match root {
                Ok(root) => this.after_unsaved_files(
                    move |this, window, cx| this.show_repository(root, window, cx),
                    window,
                    cx,
                ),
                Err(reason) => this.offer_to_forget(folder, reason, window, cx),
            });
            if let Err(error) = shown {
                log::warn!("view released before opening a recent folder: {error:#}");
            }
        });
    }

    fn offer_to_forget(
        &mut self,
        folder: PathBuf,
        reason: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let answer = confirm(
            window,
            PromptLevel::Warning,
            &format!("无法打开 {}", folder.display()),
            Some(&format!("{reason}。是否从最近打开的列表中移除？")),
            &["移除", "保留"],
            cx,
        );
        cx.spawn(async move |_, cx| {
            if answer.await.is_none() {
                return;
            }
            cx.update(|cx| {
                cx.update_global::<RecentFolders, _>(|recent, _| recent.remove(&folder))
            });
        })
        .detach();
    }

    /// Watches the repository at `root` and takes in what changes.
    ///
    /// Not in unit tests: their scheduler is deterministic and refuses
    /// wake-ups from the watcher's thread, so they hand batches to
    /// `files_changed` themselves; the screenshot tests run the real one.
    #[cfg(test)]
    fn watch(_: PathBuf, _: &mut Window, _: &mut Context<Self>) -> Task<()> {
        Task::ready(())
    }

    /// Watches the repository at `root` and takes in what changes.
    #[cfg(not(test))]
    fn watch(root: PathBuf, window: &mut Window, cx: &mut Context<Self>) -> Task<()> {
        let dirs = cx.background_spawn({
            let root = root.clone();
            async move { git::git_dirs(&root) }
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
            self.read_folders(reread, None, cx);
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
    fn leave_repository(&mut self, cx: &mut Context<Self>) {
        let Some(mut repository) = self.repository.take() else {
            return;
        };
        if let Some(images) = repository.image_diff.take() {
            images.release(cx);
        }
        let gone: Vec<TabKey> = self
            .editors
            .group
            .tabs()
            .iter()
            .filter(|key| match key {
                TabKey::Diff { .. } | TabKey::Revision { .. } | TabKey::Commit { .. } => true,
                TabKey::File(path) => path.starts_with(&repository.root),
                TabKey::Settings => false,
            })
            .cloned()
            .collect();
        for key in &gone {
            self.editors.close(key);
        }
        self.show_active_tab(cx);
    }

    fn show_repository(&mut self, root: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.leave_repository(cx);
        window.set_window_title(&folder_name(&root));
        cx.update_global::<RecentFolders, _>(|recent, _| recent.record(&root));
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
        let message = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(1, 10)
                .placeholder(commit_placeholder(None))
        });
        let diff_observation = cx.observe(&diff, |_, _, cx| cx.notify());
        let blame_store = cx.new(|cx| BlameStore::new(root.as_path().into(), cx));
        let watching = Self::watch(root.clone(), window, cx);
        self.repository = Some(Repository {
            root,
            side_view: SideView::SourceControl,
            explorer: Explorer::default(),
            explorer_scroll: UniformListScrollHandle::new(),
            explorer_collapsed: false,
            decorations: Decorations::default(),
            diff,
            image_diff: None,
            unchanged: HashMap::new(),
            message,
            load_state: LoadState::Loading,
            snapshot: None,
            collapsed_groups: Vec::new(),
            scm_selection: scm_selection::ScmSelection::default(),
            scm_scroll: ScrollHandle::new(),
            revealed_tab: None,
            operation: None,
            commit_editor: None,
            history_browse: None,
            refresh_task: Task::ready(()),
            trimming: None,
            blame_store,
            blame: None,
            _watching: watching,
            _diff_observation: diff_observation,
        });
        if let Some(repository) = &self.repository {
            repository.apply_diff_settings(cx);
        }
        self.open_error = None;
        // Files that were outside the old repository may be inside this one.
        self.follow_outside_files(window, cx);
        self.refresh(window, cx);
        self.read_folders(vec![String::new()], None, cx);
    }

    fn show_open_error(
        &mut self,
        message: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.set_window_title(APP_NAME);
        self.leave_repository(cx);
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
                this.leave_repository(cx);
                this.follow_outside_files(window, cx);
                window.set_window_title(APP_NAME);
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
        let load = cx.background_spawn(async move {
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
        let trimmed = self.trimmed_diff(cx);
        if let Some(repository) = self.repository.as_mut() {
            let shown = self.editors.diff_shown.as_ref().map(|(key, _)| key);
            match (&active, trimmed) {
                (Some(TabKey::Commit { hash }), _) => {
                    repository.show_commit(hash, &mut self.editors, cx)
                }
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
        let Some(repository) = self.repository.as_mut() else {
            return TrimmedDiff::Off;
        };
        let Some(changed) = repository.diff_of(Some(&key)).cloned() else {
            return TrimmedDiff::Off;
        };
        if let Some(trimmed) = self.editors.trimmed.get(&key)
            && trimmed.patch == changed.patch
        {
            return TrimmedDiff::Ready(trimmed.shown.clone());
        }
        if repository
            .trimming
            .as_ref()
            .is_some_and(|(trimming, patch, _)| *trimming == key && *patch == changed.patch)
        {
            return TrimmedDiff::Pending;
        }
        let root = repository.root.clone();
        let file = changed.file.clone();
        let read = cx.background_spawn(async move { git::trimmed(&root, &file) });
        let (tab, patch) = (key.clone(), changed.patch.clone());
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
        repository.trimming = Some((key, changed.patch, task));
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
    /// takes blame: a text file git tracks, in a repository with commits,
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
        let editor = self.editors.active_buffer()?.read(cx).editor()?.clone();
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
        self.open_tab(key.clone(), false, window, cx);
        if let TabKey::File(file) = &key
            && let Some(open) = self.editors.buffers.get(file)
        {
            let buffer = open.buffer.clone();
            if let Some(position) = position {
                buffer.update(cx, |buffer, cx| buffer.reveal(position, cx));
            }
        }
        if from == OpenFrom::ScmRow {
            window.focus(&self.scm_list_focus, cx);
        }
    }

    /// Where the active tab is in `path`, when it shows that file: the diff's
    /// right side, or a stored version. The line numbers are its own, as VS
    /// Code carries them over without mapping.
    fn position_of(&self, path: &str, cx: &App) -> Option<DiffRevealPosition> {
        match self.editors.group.active()? {
            TabKey::Diff { path: shown, .. } if shown.as_ref() == path => {
                self.repository.as_ref()?.diff.read(cx).reveal_position(cx)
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
                let read = cx.background_spawn(async move {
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
        self.open_tab(TabKey::Commit { hash }, false, window, cx);
    }

    /// Opens `key` in a tab, as a preview tab or for good, and shows it.
    fn open_tab(&mut self, key: TabKey, preview: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.open_tab_with_suffix(key, preview, None, window, cx)
    }

    /// Opens what a change opens, as VS Code's `git.openChange`: its diff,
    /// or one side alone (see `scm_open`).
    fn open_change(
        &mut self,
        changed: &ChangedFile,
        preview: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(repository) = self.repository.as_ref() else {
            return;
        };
        let target = scm_open::open_target(changed, &repository.root);
        self.open_tab_with_suffix(target.key, preview, target.suffix, window, cx)
    }

    /// [`Self::open_tab`], a new tab titled with `suffix` after its name.
    fn open_tab_with_suffix(
        &mut self,
        key: TabKey,
        preview: bool,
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
            let view = RevisionView::open(repository.root.clone(), path.clone(), *rev, window, cx);
            self.editors.revisions.insert(key.clone(), view);
        }
        if let TabKey::File(path) = &key
            && !self.editors.buffers.contains_key(path)
        {
            let buffer = FileBuffer::open(path.clone(), window, cx);
            let pinned = key.clone();
            let subscriptions = [
                // A file read in becomes text, which blame follows.
                cx.observe(&buffer, |this, _, cx| {
                    this.sync_blame(cx);
                    cx.notify();
                }),
                // VS Code keeps a preview tab once its file has unsaved edits.
                cx.subscribe(&buffer, move |this, _, event, cx| match event {
                    FileBufferEvent::Dirtied => {
                        this.editors.group.pin(&pinned);
                        cx.notify();
                    }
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
        // Opened for good, a file takes the keyboard, as in VS Code; a
        // preview leaves it in the list it was opened from.
        if !preview && let TabKey::File(path) = &key {
            let buffer = self.editors.buffers[path].buffer.clone();
            buffer.update(cx, |buffer, cx| buffer.focus(window, cx));
        }
        if let Opened::Replaced(replaced) = self.editors.group.open_with_suffix(key, preview, suffix) {
            self.editors.tab_gone(&replaced);
        }
        self.show_active_tab(cx);
        self.reveal_active_file(cx);
        self.follow_outside_files(window, cx);
        cx.notify();
    }

    fn activate_tab(&mut self, key: &TabKey, window: &mut Window, cx: &mut Context<Self>) {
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
            Some(TabKey::Diff { .. } | TabKey::Commit { .. }) | None => {
                window.focus(&self.focus_handle, cx)
            }
        }
    }

    fn pin_tab(&mut self, key: &TabKey, cx: &mut Context<Self>) {
        self.editors.group.pin(key);
        cx.notify();
    }

    /// ⌘S: writes the active file tab back to its file.
    fn save(&mut self, _: &Save, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(TabKey::File(path)) = self.editors.group.active().cloned() {
            self.save_file(path, false, window, cx).detach();
        }
    }

    /// Saves the file tab of `path`, reporting a failure; resolves to whether
    /// the file was written.
    fn save_file(
        &mut self,
        path: Arc<Path>,
        overwrite: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<bool> {
        let Some(buffer) = self
            .editors
            .buffers
            .get(&path)
            .map(|open| open.buffer.clone())
        else {
            return Task::ready(false);
        };
        let saving = buffer.update(cx, |buffer, cx| buffer.save(overwrite, cx));
        cx.spawn_in(window, async move |this, cx| match saving.await {
            Ok(()) => true,
            Err(error) => {
                let reported = this.update_in(cx, |this, window, cx| {
                    this.report_save_error(path, error, window, cx)
                });
                if let Err(error) = reported {
                    log::warn!("view released before a failed save was reported: {error:#}");
                }
                false
            }
        })
    }

    /// VS Code's notice for a failed save; a file changed on disk since it
    /// was read offers to overwrite it.
    fn report_save_error(
        &mut self,
        path: Arc<Path>,
        error: SaveError,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let name = file_name(&path);
        let notification = match error {
            SaveError::Conflict => {
                let workbench = cx.entity().downgrade();
                Notification::error(format!(
                    "无法保存“{name}”：文件内容较新。请用你的更改覆盖文件内容，或放弃保存。"
                ))
                .action(move |_, _, cx| {
                    let workbench = workbench.clone();
                    let path = path.clone();
                    let notification = cx.entity().downgrade();
                    Button::new("save-overwrite")
                        .label("覆盖")
                        .on_click(move |_, window, cx| {
                            if let Some(notification) = notification.upgrade() {
                                notification.update(cx, |notification, cx| {
                                    notification.dismiss(window, cx)
                                });
                            }
                            if let Some(workbench) = workbench.upgrade() {
                                workbench.update(cx, |workbench, cx| {
                                    workbench.save_file(path.clone(), true, window, cx).detach()
                                });
                            }
                        })
                })
            }
            SaveError::Io(reason) => {
                Notification::error(format!("无法保存“{name}”：{reason}")).autohide(false)
            }
        };
        window.push_notification(notification, cx);
    }

    /// ⌘W: closes the active tab.
    fn close_active_tab(&mut self, _: &CloseActiveTab, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(active) = self.editors.group.active().cloned() {
            self.request_close_tab(active, window, cx);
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
            TabKey::Diff { .. } | TabKey::Revision { .. } | TabKey::Commit { .. } | TabKey::Settings => {
                None
            }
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
                TabKey::Diff { .. } | TabKey::Revision { .. } | TabKey::Commit { .. } | TabKey::Settings => {
                    None
                }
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
                &format!("是否要保存对“{}”的更改？", file_name(path)),
                Some("如果不保存，你的更改将丢失。"),
                &["保存", "不保存", "取消"],
                cx,
            ),
            paths => {
                let names: Vec<String> = paths.iter().map(|path| file_name(path)).collect();
                confirm(
                    window,
                    PromptLevel::Warning,
                    &format!("是否要保存对下列 {} 个文件的更改？", paths.len()),
                    Some(&format!("{}\n\n如果不保存，你的更改将丢失。", names.join("\n"))),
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
                        .map(|path| this.save_file(path, false, window, cx))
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
        let (done, result) = oneshot::channel();
        let task = cx.spawn_in(window, async move |this, cx| {
            let outcome = cx.background_spawn(work).await;
            let finished = this.update_in(cx, |this, window, cx| {
                if let Some(repository) = this.repository.as_mut() {
                    repository.operation = None;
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
                Err(error) => report_failure(operation, &error, window, cx),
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
            Head::Detached(_) => window.push_notification(
                Notification::warning("当前处于分离头指针状态，没有可推送的分支"),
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
        let answer = confirm(
            window,
            PromptLevel::Info,
            &format!(
                "此操作将从“{}”拉取提交，并将本地提交推送到该分支。",
                upstream.name
            ),
            None,
            &["确定", "确定，且不再显示", "取消"],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            let answer = answer.await;
            let started = this.update_in(cx, |this, window, cx| match answer {
                Some(0) => this.start_sync(window, cx),
                Some(_) => {
                    this.write_setting("git.confirmSync", false.into(), window, cx);
                    this.start_sync(window, cx)
                }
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
    fn open_terminal(&mut self, _: &OpenTerminal, window: &mut Window, cx: &mut Context<Self>) {
        let Some(repository) = self.repository.as_ref() else {
            return;
        };
        let root = repository.root.clone();
        let opened = cx.background_spawn(async move { terminal::open(&root) });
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

    fn about(&mut self, _: &About, window: &mut Window, cx: &mut Context<Self>) {
        // Its only button dismisses it, as Escape does.
        let answer = confirm(
            window,
            PromptLevel::Info,
            APP_NAME,
            Some(concat!("版本 ", env!("CARGO_PKG_VERSION"))),
            &["好"],
            cx,
        );
        cx.background_spawn(answer).detach();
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
                        div().flex_1().min_w_0().h_full().child(
                            h_resizable("workbench-panels")
                                // One panel for either view, so switching
                                // keeps the width. Fixed like VS Code's side
                                // bar (`LayoutPriority.Low` in a grid with
                                // `proportionalLayout: false`): a window
                                // resize goes entirely to the editor. Its
                                // minimum is VS Code's `minimumWidth = 170`.
                                .child(
                                    resizable_panel()
                                        .size(px(300.))
                                        .size_range(px(170.)..Pixels::MAX)
                                        .fixed()
                                        .child(self.render_side_bar(repository, window, cx)),
                                )
                                .child(
                                    resizable_panel().child(self.render_editor(cx)),
                                ),
                        ),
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
            SideView::SourceControl => self
                .render_scm_panel(repository, window, cx)
                .into_any_element(),
        };
        let footer = self.render_activity_footer(repository, cx);
        v_flex()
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

impl Render for Workbench {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .relative()
            .size_full()
            .track_focus(&self.focus_handle)
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .text_size(px(13.))
            .on_action(
                cx.listener(|this, _: &OpenFolder, window, cx| this.prompt_open_folder(window, cx)),
            )
            .on_action(cx.listener(Self::close_folder))
            .on_action(cx.listener(Self::save))
            .on_action(cx.listener(Self::close_active_tab))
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

fn report_failure(operation: Operation, error: &GitError, window: &mut Window, cx: &mut App) {
    // Closing the editor with no message is no failure: VS Code's
    // `EmptyCommitMessage` only informs.
    if matches!(error, GitError::EmptyCommitMessage) {
        window.push_notification(Notification::info(error.to_string()), cx);
        return;
    }
    let message = if error.needs_authentication() {
        format!("需要认证，请在终端中完成 git 认证配置后重试。\n\n{error}")
    } else {
        error.to_string()
    };
    window.push_notification(
        Notification::error(message)
            .title(format!("{}失败", operation.label()))
            .autohide(false),
        cx,
    );
}

/// VS Code's commit message placeholder, naming the branch to commit on.
fn commit_placeholder(branch: Option<&BranchStatus>) -> String {
    match branch.map(|branch| &branch.head) {
        Some(Head::Branch(name)) => format!("消息(⌘Enter 在\"{name}\"提交)"),
        _ => "消息(⌘Enter 提交)".to_owned(),
    }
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
