//! Blame in the editor, as VS Code 1.117's git extension shows it: at the end
//! of each line with a cursor, in the status bar, and in a hover with the
//! commit's details (specs `git-blame`, design 1–4).
//!
//! The file is blamed once as HEAD has it, and the editor's lines are mapped
//! onto HEAD's with a line diff, so moving the cursor and typing run no git.
//! A [`BlameStore`] per repository keeps the blames and commit details; a
//! [`GitBlame`] follows the active file tab's editor. Zed's `GitBlame`
//! (`crates/editor/src/git/blame.rs`) is likewise one per editor, following
//! its buffer and repository; this is a rewrite.
mod line_map;
mod template;

use std::{path::Path, sync::Arc, time::Duration};

use gpui_kit::component::input::{EditorState, RopeExt as _};
use gpui_kit::{TestSupportExt as _, prelude::FluentBuilder as _, *};

use super::{
    Workbench,
    spawn_git,
    blame_hover::{BlameHoverSource, HOVER_DELAY},
    relative_time,
};
use crate::{
    git::{self, Blame, BlameCommit, CommitDetails, log::GitLog},
    settings::SettingsStore,
    theme::colors,
};
use line_map::{LineMap, LineState, editor_text};
pub(crate) use template::short_hash;

/// Typing that pauses this long has the lines mapped again.
const EDIT_SETTLE: Duration = Duration::from_millis(200);
/// Files whose blame is kept.
const BLAME_CACHE: usize = 20;
/// VS Code's `_commitInformationCache` size.
const DETAILS_CACHE: usize = 100;
/// The blame decoration's `margin: 0 0 0 50px`.
const DECORATION_MARGIN: f32 = 50.;

enum Loading<T> {
    /// Held so the read is not dropped.
    Pending { _read: Task<()> },
    Done(Option<Arc<T>>),
}

/// The blames and commit details of one repository. A blame is of HEAD's
/// version, so they all go when HEAD moves.
pub(crate) struct BlameStore {
    root: Arc<Path>,
    /// The window's git log, shared with each file's blame.
    log: GitLog,
    head: Option<String>,
    ignore_whitespace: bool,
    /// Most recently used first.
    blames: Vec<(SharedString, Loading<Blame>)>,
    details: Vec<(SharedString, Loading<CommitDetails>)>,
    /// How many blames were read, for the tests that check what runs git.
    #[cfg(test)]
    pub(crate) blame_reads: usize,
}

impl BlameStore {
    pub(crate) fn new(root: Arc<Path>, log: GitLog, cx: &App) -> Self {
        Self {
            root,
            log,
            head: None,
            ignore_whitespace: SettingsStore::global(cx).values().blame_ignore_whitespace,
            blames: Vec::new(),
            details: Vec::new(),
            #[cfg(test)]
            blame_reads: 0,
        }
    }

    /// Takes the HEAD of a new snapshot and the whitespace setting; either
    /// changed, every blame is stale.
    pub(crate) fn set_head(&mut self, head: Option<String>, cx: &mut Context<Self>) {
        let ignore_whitespace = SettingsStore::global(cx).values().blame_ignore_whitespace;
        if self.head == head && self.ignore_whitespace == ignore_whitespace {
            return;
        }
        self.head = head;
        self.ignore_whitespace = ignore_whitespace;
        self.blames.clear();
        cx.notify();
    }

    /// `path`'s blame at HEAD, or `None` while it is read (the store
    /// notifies when it is in) or when it could not be.
    pub(crate) fn blame(&mut self, path: &SharedString, cx: &mut Context<Self>) -> Option<Arc<Blame>> {
        if let Some(ix) = self.blames.iter().position(|(own, _)| own == path) {
            let entry = self.blames.remove(ix);
            let blame = match &entry.1 {
                Loading::Done(blame) => blame.clone(),
                Loading::Pending { .. } => None,
            };
            self.blames.insert(0, entry);
            return blame;
        }
        let head = self.head.clone()?;
        #[cfg(test)]
        {
            self.blame_reads += 1;
        }
        let (root, file, ignore) = (self.root.clone(), path.clone(), self.ignore_whitespace);
        let read = spawn_git(cx.background_executor(), &self.log, move || {
            git::blame(&root, &head, &file, ignore)
        });
        let key = path.clone();
        let task = cx.spawn(async move |this, cx| {
            let blame = read.await;
            if let Err(error) = &blame {
                log::warn!("git blame failed: {error}");
            }
            this.update(cx, |this, cx| {
                if let Some((_, entry)) = this.blames.iter_mut().find(|(own, _)| *own == key) {
                    *entry = Loading::Done(blame.ok().map(Arc::new));
                    cx.notify();
                }
            })
            .ok();
        });
        self.blames.insert(0, (path.clone(), Loading::Pending { _read: task }));
        trim(&mut self.blames, BLAME_CACHE);
        None
    }

    /// The details of `hash`, or `None` while they are read (the store
    /// notifies when they are in).
    pub(crate) fn details(&mut self, hash: &SharedString, cx: &mut Context<Self>) -> Option<Arc<CommitDetails>> {
        if let Some(ix) = self.details.iter().position(|(own, _)| own == hash) {
            let entry = self.details.remove(ix);
            let details = match &entry.1 {
                Loading::Done(details) => details.clone(),
                Loading::Pending { .. } => None,
            };
            self.details.insert(0, entry);
            return details;
        }
        let (root, commit) = (self.root.clone(), hash.clone());
        let read = spawn_git(cx.background_executor(), &self.log, move || {
            git::commit_details(&root, &commit)
        });
        let key = hash.clone();
        let task = cx.spawn(async move |this, cx| {
            let details = read.await;
            this.update(cx, |this, cx| {
                if let Some((_, entry)) = this.details.iter_mut().find(|(own, _)| *own == key) {
                    *entry = Loading::Done(details.ok().map(Arc::new));
                    cx.notify();
                }
            })
            .ok();
        });
        self.details.insert(0, (hash.clone(), Loading::Pending { _read: task }));
        trim(&mut self.details, DETAILS_CACHE);
        None
    }
}

/// Drops the least recently used finished entries past `limit`; one still
/// being read stays, so its result is not read twice.
fn trim<T>(entries: &mut Vec<(SharedString, Loading<T>)>, limit: usize) {
    while entries.len() > limit {
        match entries.iter().rposition(|(_, entry)| matches!(entry, Loading::Done(_))) {
            Some(ix) => {
                entries.remove(ix);
            }
            None => break,
        }
    }
}

/// What a line shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum LineBlame {
    Commit(Arc<BlameCommit>),
    /// An unstaged or unsaved change: 「尚未提交」.
    Uncommitted,
    /// A change the index has as it is: 「尚未提交(暂存)」.
    Staged,
}

impl LineBlame {
    /// The line-end or status bar text, `template` filling a commit's.
    pub(crate) fn text(&self, template: &str) -> String {
        match self {
            LineBlame::Commit(commit) => template::format(template, commit, relative_time::now()),
            LineBlame::Uncommitted => "尚未提交".to_owned(),
            LineBlame::Staged => "尚未提交(暂存)".to_owned(),
        }
    }
}

/// The HEAD and index versions of the file, as the editor holds text.
struct Versions {
    head: Option<String>,
    index: Option<String>,
}

/// The blame of the active file tab's editor.
pub(crate) struct GitBlame {
    store: Entity<BlameStore>,
    /// Acts for the hover's links: opening the commit, the settings.
    workbench: WeakEntity<Workbench>,
    editor: Entity<EditorState>,
    root: Arc<Path>,
    /// Relative to the root, `/`-separated.
    path: SharedString,
    head: String,
    /// This file's staged patch: with HEAD the same, the index version
    /// changes only with it.
    staged: Option<Arc<str>>,
    versions: Option<Arc<Versions>>,
    versions_task: Task<()>,
    /// The editor version the lines were mapped at, and the map.
    map: Option<(u64, Arc<LineMap>)>,
    map_task: Task<()>,
    blame: Option<Arc<Blame>>,
    /// The editor version and the cursors' rows last seen: a new version is
    /// an edit, the same version with other rows a cursor move.
    seen_version: u64,
    seen_rows: Vec<u32>,
    /// Whether a cursor moved since the tab was shown.
    moved: bool,
    /// 「尚未提交」 waits for the cursor to move after an edit.
    uncommitted_hidden: bool,
    _subscriptions: [Subscription; 3],
}

impl GitBlame {
    pub(crate) fn new(
        store: Entity<BlameStore>,
        workbench: WeakEntity<Workbench>,
        editor: Entity<EditorState>,
        path: SharedString,
        head: String,
        staged: Option<Arc<str>>,
        cx: &mut Context<Self>,
    ) -> Self {
        let root = store.read(cx).root.clone();
        let (seen_version, seen_rows) = cursor_rows(editor.read(cx));
        let subscriptions = [
            cx.observe(&editor, |this, editor, cx| this.editor_changed(editor, cx)),
            cx.observe(&store, |this, _, cx| this.store_changed(cx)),
            cx.observe_global::<SettingsStore>(|this, cx| this.redraw(cx)),
        ];
        let mut blame = Self {
            store,
            workbench,
            editor,
            root,
            path,
            head,
            staged,
            versions: None,
            versions_task: Task::ready(()),
            map: None,
            map_task: Task::ready(()),
            blame: None,
            seen_version,
            seen_rows,
            moved: false,
            uncommitted_hidden: false,
            _subscriptions: subscriptions,
        };
        blame.read_versions(cx);
        blame.store_changed(cx);
        blame
    }

    pub(crate) fn editor(&self) -> &Entity<EditorState> {
        &self.editor
    }

    pub(crate) fn path(&self) -> &SharedString {
        &self.path
    }

    /// Takes a new snapshot's HEAD and this file's staged patch.
    pub(crate) fn set_repository(&mut self, head: String, staged: Option<Arc<str>>, cx: &mut Context<Self>) {
        if self.head == head && self.staged == staged {
            return;
        }
        self.head = head;
        self.staged = staged;
        self.read_versions(cx);
    }

    fn read_versions(&mut self, cx: &mut Context<Self>) {
        let (root, head, path) = (self.root.clone(), self.head.clone(), self.path.clone());
        let log = self.store.read(cx).log.clone();
        let read = spawn_git(cx.background_executor(), &log, move || {
            let revisions = git::revisions(&root, &head, &path)?;
            Ok::<_, git::GitError>(Versions {
                head: revisions.head.and_then(editor_text),
                index: revisions.index.and_then(editor_text),
            })
        });
        self.versions_task = cx.spawn(async move |this, cx| {
            let versions = read.await;
            this.update(cx, |this, cx| match versions {
                Ok(versions) => {
                    this.versions = Some(Arc::new(versions));
                    this.map_lines(cx);
                }
                Err(error) => log::warn!("reading the HEAD and index versions failed: {error}"),
            })
            .ok();
        });
    }

    /// Maps the editor's lines onto HEAD's, in the background.
    fn map_lines(&mut self, cx: &mut Context<Self>) {
        let Some(versions) = self.versions.clone() else {
            return;
        };
        let editor = self.editor.read(cx);
        let version = editor.version();
        let text = editor.text().to_string();
        let compute = cx.background_spawn(async move {
            LineMap::compute(versions.head.as_deref(), versions.index.as_deref(), &text)
        });
        self.map_task = cx.spawn(async move |this, cx| {
            let map = compute.await;
            this.update(cx, |this, cx| {
                this.map = Some((version, Arc::new(map)));
                this.redraw(cx);
            })
            .ok();
        });
    }

    fn editor_changed(&mut self, editor: Entity<EditorState>, cx: &mut Context<Self>) {
        let (version, rows) = cursor_rows(editor.read(cx));
        if version != self.seen_version {
            self.uncommitted_hidden = true;
            self.map_task = cx.spawn(async move |this, cx| {
                cx.background_executor().timer(EDIT_SETTLE).await;
                this.update(cx, |this, cx| this.map_lines(cx)).ok();
            });
        } else if rows != self.seen_rows {
            self.moved = true;
            self.uncommitted_hidden = false;
        } else {
            return;
        }
        self.seen_version = version;
        self.seen_rows = rows;
        // The editor draws itself after this; the status bar follows here.
        cx.notify();
    }

    fn store_changed(&mut self, cx: &mut Context<Self>) {
        let path = self.path.clone();
        let blame = self.store.update(cx, |store, cx| store.blame(&path, cx));
        let same = match (&blame, &self.blame) {
            (Some(new), Some(old)) => Arc::ptr_eq(new, old),
            (None, None) => true,
            _ => false,
        };
        if !same {
            self.blame = blame;
            self.redraw(cx);
        }
    }

    /// Something the editor does not know of changed what it shows.
    fn redraw(&mut self, cx: &mut Context<Self>) {
        self.editor.update(cx, |_, cx| cx.notify());
        cx.notify();
    }

    /// The rows that show blame: each cursor's, except a lone cursor at the
    /// very start that has not moved, which is where a file opens.
    fn shown_rows(&self, cx: &App) -> &[u32] {
        let editor = self.editor.read(cx);
        let untouched = !self.moved
            && self.seen_rows == [0]
            && editor.cursor_offsets() == [0]
            && editor.selected_range().is_empty();
        if untouched { &[] } else { &self.seen_rows }
    }

    /// What `row` shows, when it shows anything.
    fn line(&self, row: u32, cx: &App) -> Option<LineBlame> {
        let (version, map) = self.map.as_ref()?;
        // While the map is behind an edit, the lines may not match it.
        if *version != self.editor.read(cx).version() {
            return None;
        }
        match map.line(row)? {
            LineState::Committed(line) => Some(LineBlame::Commit(self.blame.as_ref()?.at(line)?.clone())),
            LineState::Staged => Some(LineBlame::Staged),
            LineState::Unstaged => (!self.uncommitted_hidden).then_some(LineBlame::Uncommitted),
        }
    }

    /// The hover of a line that shows a commit.
    pub(crate) fn hover(&self, commit: Arc<BlameCommit>) -> BlameHoverSource {
        BlameHoverSource {
            commit,
            path: self.path.clone(),
            store: self.store.clone(),
            workbench: self.workbench.clone(),
        }
    }

    /// The main cursor's line, for the status bar.
    pub(crate) fn primary(&self, cx: &App) -> Option<LineBlame> {
        if self.shown_rows(cx).is_empty() {
            return None;
        }
        let editor = self.editor.read(cx);
        let row = editor.text().offset_to_position(editor.cursor()).line;
        self.line(row, cx)
    }

    /// The text after `row`'s end, as the editor asks for it each draw.
    pub(crate) fn line_end(&self, row: usize, cx: &App) -> Option<AnyElement> {
        let values = SettingsStore::global(cx).values();
        if !values.blame_decoration_enabled || !self.shown_rows(cx).contains(&(row as u32)) {
            return None;
        }
        let blame = self.line(row as u32, cx)?;
        let text = blame.text(&values.blame_decoration_template);
        // A commit's text has VS Code's hover; 「尚未提交」 has none.
        let hover = match &blame {
            LineBlame::Commit(commit) if !values.blame_decoration_disable_hover => {
                Some(self.hover(commit.clone()))
            }
            _ => None,
        };
        Some(
            div()
                .pl(px(DECORATION_MARGIN))
                .child(
                    div()
                        .id(("blame-line-end", row))
                        .test_support()
                        .aria_label(text.clone())
                        .text_color(colors::blame_decoration())
                        .whitespace_nowrap()
                        .child(text)
                        .when_some(hover, |this, hover| {
                            this.hoverable_tooltip(hover.builder())
                                .tooltip_show_delay(HOVER_DELAY)
                        }),
                )
                .into_any_element(),
        )
    }
}

/// The editor's version and its cursors' rows, sorted, each once.
fn cursor_rows(editor: &EditorState) -> (u64, Vec<u32>) {
    let text = editor.text();
    let mut rows: Vec<u32> = editor
        .cursor_offsets()
        .into_iter()
        .map(|offset| text.offset_to_position(offset).line)
        .collect();
    rows.sort_unstable();
    rows.dedup();
    (editor.version(), rows)
}
