//! 放弃更改: VS Code's `git.clean` / `git.cleanAll` dialogs, and the run.
//!
//! What is asked depends on what goes: tracked changes are restored from the
//! index, deleted files come back, untracked files move to the Trash. With
//! both tracked and untracked files, VS Code offers to discard only the
//! tracked ones.

use std::path::Path;

use gpui_kit::*;

use super::{Operation, Repository, Workbench, confirm::confirm, file_name, paths_of};
use crate::git::{self, ChangedFile, StatusLetter};

/// The question asked before discarding, with its buttons (the cancel one
/// not included) in VS Code's order and what each discards.
#[derive(Debug, PartialEq, Eq)]
struct DiscardDialog {
    message: String,
    detail: Option<String>,
    buttons: Vec<(String, Scope)>,
}

/// Which of the files a button discards.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Scope {
    All,
    /// The untracked files stay.
    Tracked,
}

/// The end of VS Code's mixed `git.cleanAll` question, written into its
/// source as is, so English in every language.
const IRREVERSIBLE_UNTRANSLATED: &str =
    "\n\nThis is IRREVERSIBLE!\nYour current working set will be FOREVER LOST if you proceed.";

fn is_untracked(changed: &ChangedFile) -> bool {
    changed.letter == StatusLetter::Untracked
}

fn name_of(changed: &ChangedFile) -> String {
    file_name(Path::new(changed.file.path().as_ref()))
}

/// VS Code's `getDiscardUntrackedChangesDialogDetails` with the Trash on:
/// the question, where the files can be found again, and the button. The
/// question's second argument, the warning used without the Trash, stays
/// empty.
fn untracked_question(untracked: &[&ChangedFile]) -> (String, &'static str) {
    match untracked {
        [only] => (
            format!("是否确实要删除以下未跟踪的文件： '{}'？{}", name_of(only), ""),
            "您可以从回收站还原此文件。",
        ),
        files => (
            format!("是否确实要删除 {} 个未跟踪的文件? {}", files.len(), ""),
            "您可以从回收站还原这些文件。",
        ),
    }
}

/// The dialog for discarding `files`, worded and put together as VS Code's
/// `_cleanAll`, `_cleanUntrackedChanges` and `_cleanTrackedChanges` do.
fn discard_dialog(files: &[ChangedFile]) -> DiscardDialog {
    let (untracked, tracked): (Vec<&ChangedFile>, Vec<&ChangedFile>) =
        files.iter().partition(|changed| is_untracked(changed));
    if tracked.is_empty() {
        let (message, detail) = untracked_question(&untracked);
        return DiscardDialog {
            message,
            detail: Some(detail.to_owned()),
            buttons: vec![("移动到回收站".to_owned(), Scope::All)],
        };
    }
    if !untracked.is_empty() {
        let (question, restore) = untracked_question(&untracked);
        // The several-files translation lost the original's leading blank
        // line; VS Code shows it that way.
        let (tracked_question, tracked_button) = match tracked.as_slice() {
            [only] => (
                format!("\n\n是否确实要放弃“{}”中的更改?", name_of(only)),
                "放弃 1 个已跟踪的文件".to_owned(),
            ),
            tracked => (
                format!("是否确实要放弃 {} 文件中的所有更改？", tracked.len()),
                format!("放弃所有 {} 个跟踪的文件", tracked.len()),
            ),
        };
        return DiscardDialog {
            message: format!("{question} {restore}{tracked_question}{IRREVERSIBLE_UNTRANSLATED}"),
            detail: None,
            buttons: vec![
                (tracked_button, Scope::Tracked),
                (format!("放弃所有 {} 个文件", files.len()), Scope::All),
            ],
        };
    }
    let restoring = tracked
        .iter()
        .all(|changed| changed.letter == StatusLetter::Deleted);
    let (message, button) = match (tracked.as_slice(), restoring) {
        ([only], true) => (
            format!("是否确实要还原“{}”?", name_of(only)),
            "还原文件".to_owned(),
        ),
        (files, true) => (
            format!("是否确定要还原全部 {} 个文件?", files.len()),
            format!("还原所有 {} 文件", files.len()),
        ),
        ([only], false) => (
            format!("是否确实要放弃“{}”中的更改?", name_of(only)),
            "放弃文件".to_owned(),
        ),
        (files, false) => (
            format!(
                "是否确实要放弃 {} 个文件中的全部更改?\n\n此操作不可撤消!\n如果继续操作，你当前的工作集将永久丢失。",
                files.len()
            ),
            format!("放弃所有 {} 个文件", files.len()),
        ),
    };
    DiscardDialog {
        message,
        detail: None,
        buttons: vec![(button, Scope::All)],
    }
}

impl Workbench {
    /// Asks before discarding `files`, then restores the tracked ones and
    /// moves the untracked ones to the Trash.
    pub(super) fn discard(
        &mut self,
        files: Vec<ChangedFile>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if files.is_empty() || self.repository.as_ref().is_none_or(Repository::is_busy) {
            return;
        }
        let dialog = discard_dialog(&files);
        let mut answers: Vec<&str> = dialog
            .buttons
            .iter()
            .map(|(label, _)| label.as_str())
            .collect();
        answers.push("取消");
        let answer = confirm(
            window,
            PromptLevel::Warning,
            &dialog.message,
            dialog.detail.as_deref(),
            &answers,
            cx,
        );
        let scopes: Vec<Scope> = dialog.buttons.iter().map(|&(_, scope)| scope).collect();
        cx.spawn_in(window, async move |this, cx| {
            let Some(answer) = answer.await else {
                return;
            };
            let (untracked, tracked): (Vec<_>, Vec<_>) =
                files.iter().partition(|changed| is_untracked(changed));
            let tracked: Vec<String> = tracked.into_iter().flat_map(paths_of).collect();
            let untracked: Vec<String> = if scopes[answer] == Scope::Tracked {
                Vec::new()
            } else {
                untracked
                    .iter()
                    .map(|changed| changed.file.path().to_string())
                    .collect()
            };
            let started = this.update_in(cx, |this, window, cx| {
                this.run_operation(
                    Operation::Discard,
                    move |root| git::discard(root, &tracked, &untracked),
                    |_, _, _| {},
                    window,
                    cx,
                )
            });
            if let Err(error) = started {
                log::warn!("view released before discarding: {error:#}");
            }
        })
        .detach();
    }
}
