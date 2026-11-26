//! The one way to ask with a native dialog.
//!
//! gpui only binds Escape to a `PromptButton::Cancel`, and a `&str` answer
//! becomes one only when it reads "cancel"; so a dialog built from Chinese
//! labels has no cancel button and ignores Escape. Every dialog goes through
//! here, where the last answer is made the cancel button, like VS Code's
//! `cancelId`.

use std::future::Future;

use gpui_kit::{App, AsyncWindowContext, PromptButton, PromptLevel, WeakEntity, Window};

use super::Workbench;

/// Shows a dialog whose last answer cancels it, and resolves to the index of
/// any other answer picked, or `None` when it is canceled (its last button,
/// Escape, or the window going away).
pub(super) fn confirm(
    window: &mut Window,
    level: PromptLevel,
    message: &str,
    detail: Option<&str>,
    answers: &[&str],
    cx: &mut App,
) -> impl Future<Output = Option<usize>> + use<> {
    let cancel = answers.len().saturating_sub(1);
    let answer = window.prompt(level, message, detail, &buttons(answers), cx);
    async move { answer.await.ok().filter(|&index| index != cancel) }
}

/// [`confirm`] from a flow that awaits each answer in turn, like VS Code's
/// `await window.showWarningMessage(...)`; `None` also when the view is gone.
pub(super) async fn ask(
    this: &WeakEntity<Workbench>,
    cx: &mut AsyncWindowContext,
    level: PromptLevel,
    message: &str,
    detail: Option<&str>,
    answers: &[&str],
) -> Option<usize> {
    let answer = this
        .update_in(cx, |_, window, cx| {
            confirm(window, level, message, detail, answers, cx)
        })
        .ok()?;
    answer.await
}

/// The dialog's buttons: the last one is its cancel button.
fn buttons(answers: &[&str]) -> Vec<PromptButton> {
    let cancel = answers.len().saturating_sub(1);
    answers
        .iter()
        .enumerate()
        .map(|(index, &label)| {
            if index == cancel {
                PromptButton::cancel(label.to_owned())
            } else {
                PromptButton::new(label.to_owned())
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    #[test]
    fn the_last_answer_is_the_cancel_button() {
        let buttons = buttons(&["放弃文件", "取消"]);
        assert!(!buttons[0].is_cancel());
        assert!(buttons[1].is_cancel());
        assert_eq!(buttons[1].label().as_ref(), "取消");
    }

    #[test]
    fn a_single_answer_dismisses_the_dialog() {
        let buttons = buttons(&["好"]);
        assert!(buttons[0].is_cancel());
    }
}
