//! 提交, in the order of VS Code's `smartCommit`: unsaved files first, then
//! staging everything when nothing is, then an empty commit when there is
//! nothing at all; an empty message is written in git's own editor, which is
//! Whit (see `git_editor`). A rebase that stopped goes on instead.
use std::{ffi::OsString, path::Path, sync::Arc};

use gpui_kit::component::{
    WindowExt as _,
    button::Button,
    input::{self, Position},
    notification::Notification,
};
use gpui_kit::*;

use super::{
    file_buffer::SaveOptions,
    OpenAs,
    AfterCommit, Operation, Repository, Workbench,
    confirm::ask,
    editor_group::TabKey,
    file_name,
};
use crate::{
    ClearCommitMessage, ShowNextCommitMessage, ShowPreviousCommitMessage,
    git::{self, ChangeGroup, CommitOptions, InProgress},
    git_editor::{EditReply, EditRequest},
    scm_state::ScmState,
    settings::SettingsStore,
};

/// The commit message tab git waits on, and the answer it waits for.
pub(super) struct CommitEditor {
    tab: TabKey,
    reply: EditReply,
}

/// What git needs to run Whit as its editor, and the listening that lasts
/// as long as the commit.
struct EditorEnvironment {
    variables: Vec<(&'static str, OsString)>,
    #[cfg(not(test))]
    _server: crate::git_editor::EditorServer,
}

/// Going through the committed messages with ↑ and ↓: which one the field
/// shows, and what was typed before, which ↓ past the newest brings back.
pub(super) struct HistoryBrowse {
    index: usize,
    draft: String,
}

/// What the flow knows of the repository when it starts.
struct Groups {
    has_staged: bool,
    has_changes: bool,
}

/// A commit asked for, and what it needs to go through VS Code's checks.
struct CommitFlow {
    root: std::path::PathBuf,
    message: String,
    amend: bool,
    after: AfterCommit,
    /// The unsaved files to ask about, with their paths relative to the root.
    dirty: Vec<(Arc<Path>, String)>,
    groups: Groups,
    merging: bool,
}

/// The commit itself, once the flow decided it.
pub(super) struct CommitRun {
    pub message: String,
    pub options: CommitOptions,
    /// Smart commit: everything, untracked files too.
    pub stage_everything: bool,
    /// Staged files just saved, staged again so their saved text goes in.
    pub restage: Vec<String>,
    pub after: AfterCommit,
}

impl Workbench {
    /// ⌘Enter, ✓ and the commit button and menu items.
    pub(super) fn commit(
        &mut self,
        amend: bool,
        after: AfterCommit,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(repository) = self.repository.as_ref() else {
            return;
        };
        if repository.is_busy() {
            return;
        }
        let in_progress = repository.snapshot.as_ref().and_then(|snapshot| snapshot.in_progress);
        // VS Code's `Repository.commit` continues a rebase that stopped.
        if in_progress == Some(InProgress::Rebase) {
            self.continue_in_progress(window, cx);
            return;
        }
        let root = repository.root.clone();
        let message = repository.message.read(cx).value().to_string();
        let staged: Vec<String> = repository
            .group_files(ChangeGroup::Staged)
            .map(|changed| changed.file.path().to_string())
            .collect();
        let groups = Groups {
            has_staged: !staged.is_empty(),
            has_changes: repository.group_files(ChangeGroup::Changes).next().is_some(),
        };
        // The repository's unsaved files; only the staged ones when something
        // is staged, the rest not being committed anyway.
        let dirty: Vec<(Arc<Path>, String)> = self
            .dirty_files(Some(&root), cx)
            .into_iter()
            .filter_map(|path| Some((path.clone(), repository.relative(&path)?)))
            .filter(|(_, relative)| staged.is_empty() || staged.contains(relative))
            .collect();
        let flow = CommitFlow {
            root,
            message,
            amend,
            after,
            dirty,
            groups,
            merging: in_progress == Some(InProgress::Merge),
        };
        cx.spawn_in(window, async move |this, cx| {
            commit_flow(&this, cx, flow).await;
        })
        .detach();
    }

    /// Commits, with the message given or, empty, in git's editor; staging
    /// everything first or the saved files that are staged.
    pub(super) fn start_commit(&mut self, run: CommitRun, window: &mut Window, cx: &mut Context<Self>) {
        let CommitRun {
            message,
            options,
            stage_everything,
            restage,
            after,
        } = run;
        let given = message.clone();
        let editor = if message.trim().is_empty() {
            match self.commit_editor_environment(window, cx) {
                Ok(environment) => Some(environment),
                Err(error) => {
                    self.report_failure(git::GitError::Io(error), window, cx);
                    return;
                }
            }
        } else {
            None
        };
        self.run_awaited_operation(
            Operation::Commit,
            move |root| async move {
                if stage_everything {
                    git::stage_all(&root)?;
                }
                if !restage.is_empty() {
                    git::stage(&root, &restage)?;
                }
                match &editor {
                    Some(editor) => git::commit_in_editor(&root, &editor.variables, options).await,
                    None => git::commit(&root, &given, options),
                }
            },
            move |this, window, cx| {
                if let Some(repository) = this.repository.as_mut() {
                    // What was typed goes into the history; a message written
                    // in the editor is git's, not the field's.
                    if !message.trim().is_empty() {
                        let root = repository.root.clone();
                        cx.update_global::<ScmState, _>(|scm, _| scm.record_message(&root, &message));
                    }
                    repository.history_browse = None;
                    repository
                        .message
                        .update(cx, |state, cx| state.set_value("", window, cx));
                }
                match after {
                    AfterCommit::Nothing => {}
                    AfterCommit::Push => this.push(window, cx),
                    AfterCommit::Sync => this.sync(window, cx),
                }
            },
            window,
            cx,
        );
    }

    /// Listens for git's editor request, which opens the message in a tab.
    #[cfg(not(test))]
    fn commit_editor_environment(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> std::io::Result<EditorEnvironment> {
        let (server, requests) = crate::git_editor::EditorServer::start()?;
        let variables = server.variables(&std::env::current_exe()?);
        cx.spawn_in(window, async move |this, cx| {
            while let Ok(request) = requests.recv().await {
                let opened =
                    this.update_in(cx, |this, window, cx| this.open_commit_editor(request, window, cx));
                if opened.is_err() {
                    return;
                }
            }
        })
        .detach();
        Ok(EditorEnvironment {
            variables,
            _server: server,
        })
    }

    /// Unit tests run no listening thread, which their scheduler refuses:
    /// the editor leaves git's file as it is, and tests hand requests to
    /// `open_commit_editor` themselves.
    #[cfg(test)]
    fn commit_editor_environment(
        &mut self,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> std::io::Result<EditorEnvironment> {
        Ok(EditorEnvironment {
            variables: vec![("GIT_EDITOR", "true".into())],
        })
    }

    /// Opens the file git waits on in a tab kept open, as VS Code's
    /// `git.useEditorAsCommitInput` does; closing it answers git.
    pub(super) fn open_commit_editor(
        &mut self,
        request: EditRequest,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(repository) = self.repository.as_mut() else {
            return;
        };
        let tab = TabKey::File(request.path.as_path().into());
        repository.commit_editor = Some(CommitEditor {
            tab: tab.clone(),
            reply: request.reply,
        });
        self.open_tab(tab, OpenAs::Open, window, cx);
    }

    /// Answers git once its message tab closed.
    pub(super) fn commit_editor_closed(&mut self, key: &TabKey) {
        if let Some(repository) = self.repository.as_mut()
            && repository
                .commit_editor
                .as_ref()
                .is_some_and(|editor| &editor.tab == key)
            && let Some(editor) = repository.commit_editor.take()
        {
            editor.reply.done();
        }
    }
}

async fn commit_flow(
    this: &WeakEntity<Workbench>,
    cx: &mut AsyncWindowContext,
    flow: CommitFlow,
) -> Option<()> {
    let CommitFlow {
        root,
        message,
        amend,
        after,
        dirty,
        mut groups,
        merging,
    } = flow;
    // 1. Unsaved files: saved, the staged ones staged again with the commit.
    let mut restage = Vec::new();
    if !dirty.is_empty() {
        let question = match dirty.as_slice() {
            [(path, _)] => format!(
                "以下文件具有未保存的更改；如果继续，则提交内容将不包含这些更改: {}。\n\n你想在提交之前保存它吗?",
                file_name(path)
            ),
            files => format!("当前有 {} 个文件尚未保存。\n\n您要在提交之前保存吗?", files.len()),
        };
        let answer = ask(
            this,
            cx,
            PromptLevel::Warning,
            &question,
            None,
            &["保存所有和提交更改", "提交更改", "取消"],
        )
        .await?;
        if answer == 0 {
            let saves = this
                .update_in(cx, |this, window, cx| {
                    dirty
                        .iter()
                        .map(|(path, _)| this.save_file(path.clone(), SaveOptions::default(), window, cx))
                        .collect::<Vec<_>>()
                })
                .ok()?;
            for save in saves {
                if !save.await {
                    return None;
                }
            }
            if groups.has_staged {
                restage = dirty.into_iter().map(|(_, relative)| relative).collect();
            } else {
                // Saved, a file may be a change now: read the groups again.
                let log = this.read_with(cx, |this, _| this.git_log.clone()).ok()?;
                let snapshot = super::spawn_git(cx.background_executor(), &log, move || {
                    git::load_snapshot(&root, None)
                })
                .await
                    .ok()
                    .flatten()?;
                groups.has_changes = snapshot
                    .files
                    .iter()
                    .any(|changed| changed.group == ChangeGroup::Changes);
            }
        }
    }

    // 2. Nothing staged: VS Code commits everything, asks first, or, told
    // never to ask, commits nothing.
    let mut stage_everything = false;
    if groups.has_changes && !groups.has_staged && !amend {
        let settings = this
            .update(cx, |_, cx| SettingsStore::global(cx).values().clone())
            .ok()?;
        if settings.enable_smart_commit {
            stage_everything = true;
        } else if !settings.suggest_smart_commit {
            return None;
        } else {
            let answer = ask(
                this,
                cx,
                PromptLevel::Info,
                "没有可提交的暂存更改。\n\n是否要暂存所有更改并直接提交?",
                None,
                &["是", "始终", "从不", "取消"],
            )
            .await?;
            match answer {
                0 => stage_everything = true,
                1 => {
                    // Remembered or not, this commit goes ahead.
                    // Not remembered, VS Code says nothing (an `update` not
                    // awaited).
                    this.update_in(cx, |this, _, cx| {
                        let _ = this.try_write_setting("git.enableSmartCommit", true.into(), cx);
                    })
                    .ok()?;
                    stage_everything = true;
                }
                _ => {
                    this.update_in(cx, |this, _, cx| {
                        let _ = this.try_write_setting("git.suggestSmartCommit", false.into(), cx);
                        // Unstaged changes no longer count: the button disables.
                        cx.notify();
                    })
                    .ok()?;
                    return None;
                }
            }
        }
    }

    // 3. Nothing at all: VS Code offers an empty commit.
    if !groups.has_staged && !stage_everything && !amend && !merging {
        this.update_in(cx, |_, window, cx| offer_empty_commit(message, after, window, cx))
            .ok()?;
        return None;
    }

    // 4. The commit, the message empty going to the editor.
    let options = CommitOptions {
        amend,
        allow_empty: false,
    };
    let run = CommitRun {
        message,
        options,
        stage_everything,
        restage,
        after,
    };
    this.update_in(cx, |this, window, cx| this.start_commit(run, window, cx))
        .ok()
}

/// 「没有要提交的更改。」 with VS Code's 「创建空提交」.
fn offer_empty_commit(
    message: String,
    after: AfterCommit,
    window: &mut Window,
    cx: &mut Context<Workbench>,
) {
    let workbench = cx.entity().downgrade();
    let notification = Notification::info("没有要提交的更改。").action(move |_, _, cx| {
        let workbench = workbench.clone();
        let message = message.clone();
        let notification = cx.entity().downgrade();
        Button::new("create-empty-commit")
            .label("创建空提交")
            .on_click(move |_, window, cx| {
                if let Some(notification) = notification.upgrade() {
                    notification.update(cx, |notification, cx| notification.dismiss(window, cx));
                }
                if let Some(workbench) = workbench.upgrade() {
                    let options = CommitOptions {
                        amend: false,
                        allow_empty: true,
                    };
                    let run = CommitRun {
                        message: message.clone(),
                        options,
                        stage_everything: false,
                        restage: Vec::new(),
                        after,
                    };
                    workbench.update(cx, |workbench, cx| workbench.start_commit(run, window, cx));
                }
            })
    });
    window.push_notification(notification, cx);
}

impl Workbench {
    /// Esc: clears the field, unless text is selected, which Esc unselects.
    ///
    /// These keys are bound over the field's own; when VS Code's condition
    /// does not hold they hand the field its own action, as `propagate`
    /// does not fall back to the field's binding.
    pub(super) fn clear_commit_message(
        &mut self,
        _: &ClearCommitMessage,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(repository) = self.repository.as_mut() else {
            return;
        };
        if !repository.message.read(cx).selected_range().is_empty() {
            // Unselected, the cursor where it is, as Esc does in VS Code.
            repository.message.update(cx, |state, cx| {
                let cursor = state.cursor_position();
                state.set_cursor_position(cursor, window, cx)
            });
            return;
        }
        repository.history_browse = None;
        repository
            .message
            .update(cx, |state, cx| state.set_value("", window, cx));
    }

    /// ↑ with the cursor first in the field: the message committed before
    /// the one shown, the cursor first again so ↑ goes on.
    pub(super) fn show_previous_commit_message(
        &mut self,
        _: &ShowPreviousCommitMessage,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(repository) = self.repository.as_mut() else {
            return;
        };
        let field = repository.message.read(cx);
        if !field.selected_range().is_empty() || field.cursor() != 0 {
            // Monaco's ↑ on the first line goes to its start, from where
            // the next ↑ goes back in the history; the field's stays put.
            let on_first_line = field.cursor_position().line == 0;
            if field.selected_range().is_empty() && on_first_line {
                window.dispatch_action(Box::new(input::MoveToStart), cx);
            } else {
                window.dispatch_action(Box::new(input::MoveUp), cx);
            }
            return;
        }
        let value = field.value().to_string();
        let history = ScmState::global(cx).history(&repository.root).to_vec();
        // A browse goes on while the field shows what it put there; typing
        // starts another from what was typed.
        let browse = match repository.history_browse.take() {
            Some(browse) if history.get(browse.index) == Some(&value) => browse,
            _ => HistoryBrowse {
                index: history.len(),
                draft: value,
            },
        };
        let Some(index) = browse.index.checked_sub(1) else {
            repository.history_browse = Some(browse);
            return;
        };
        repository.history_browse = Some(HistoryBrowse { index, ..browse });
        repository.message.update(cx, |state, cx| {
            state.set_value(history[index].clone(), window, cx);
            state.set_cursor_position(Position::new(0, 0), window, cx);
        });
    }

    /// ↓ with the cursor last in the field: the message committed after the
    /// one shown, past the newest what was typed before; the cursor last.
    pub(super) fn show_next_commit_message(
        &mut self,
        _: &ShowNextCommitMessage,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(repository) = self.repository.as_mut() else {
            return;
        };
        let field = repository.message.read(cx);
        let value = field.value().to_string();
        if !field.selected_range().is_empty() || field.cursor() != value.len() {
            // And ↓ on the last line to its end, as Monaco's.
            let last_line = value.matches('\n').count() as u32;
            if field.selected_range().is_empty() && field.cursor_position().line == last_line {
                window.dispatch_action(Box::new(input::MoveToEnd), cx);
            } else {
                window.dispatch_action(Box::new(input::MoveDown), cx);
            }
            return;
        }
        let history = ScmState::global(cx).history(&repository.root).to_vec();
        let Some(browse) = repository
            .history_browse
            .take()
            .filter(|browse| history.get(browse.index) == Some(&value))
        else {
            window.dispatch_action(Box::new(input::MoveDown), cx);
            return;
        };
        let shown = match history.get(browse.index + 1) {
            Some(next) => {
                let shown = next.clone();
                repository.history_browse = Some(HistoryBrowse {
                    index: browse.index + 1,
                    ..browse
                });
                shown
            }
            None => browse.draft,
        };
        repository
            .message
            .update(cx, |state, cx| state.set_value(shown, window, cx));
        // The cursor last, so ↓ goes on.
        window.dispatch_action(Box::new(input::MoveToEnd), cx);
    }
}

impl Repository {
    /// Whether git waits on a message tab.
    #[cfg(test)]
    pub(super) fn awaits_commit_message(&self) -> bool {
        self.commit_editor.is_some()
    }
}
