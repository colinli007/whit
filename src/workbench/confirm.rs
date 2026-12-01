//! The one way to ask with a native dialog.
//!
//! gpui only binds Escape to a `PromptButton::Cancel`, and a `&str` answer
//! becomes one only when it reads "cancel"; so a dialog built from Chinese
//! labels has no cancel button and ignores Escape. Every dialog goes through
//! here, where the last answer is made the cancel button, like VS Code's
//! `cancelId`, and the buttons are laid out as VS Code lays out every dialog
//! on macOS (`workbench-layout`「确认框的按钮排列」).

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
    let (buttons, order) = layout(answers);
    #[cfg(test)]
    SHOWN_LEVELS.with_borrow_mut(|levels| levels.push(level));
    let answer = window.prompt(level, message, detail, &buttons, cx);
    async move {
        let shown = answer.await.ok()?;
        order.get(shown).copied().filter(|&index| index != cancel)
    }
}

#[cfg(test)]
thread_local! {
    /// The level of every dialog shown, which the test platform drops.
    static SHOWN_LEVELS: std::cell::RefCell<Vec<PromptLevel>> = const {
        std::cell::RefCell::new(Vec::new())
    };
}

/// The level of the last dialog shown on this thread.
#[cfg(test)]
pub(super) fn last_level() -> Option<PromptLevel> {
    SHOWN_LEVELS.with_borrow(|levels| levels.last().copied())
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

/// The dialog's buttons in the order shown, with each one's index among
/// `answers`, whose last one is the cancel button. As Electron's main process
/// does on macOS for VS Code (`massageMessageBoxOptions` in `out/main.js`),
/// the cancel button moves next to the first, default one when more than one
/// other answer is offered; NSAlert lays the first button out rightmost.
fn layout(answers: &[&str]) -> (Vec<PromptButton>, Vec<usize>) {
    let cancel = answers.len().saturating_sub(1);
    let mut order: Vec<usize> = (0..answers.len()).collect();
    if cancel > 1 {
        order.pop();
        order.insert(1, cancel);
    }
    let buttons = order
        .iter()
        .map(|&index| {
            let label = answers[index].to_owned();
            if index == cancel {
                PromptButton::cancel(label)
            } else {
                PromptButton::new(label)
            }
        })
        .collect();
    (buttons, order)
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    fn labels(buttons: &[PromptButton]) -> Vec<String> {
        buttons.iter().map(|button| button.label().to_string()).collect()
    }

    #[test]
    fn one_answer_keeps_cancel_last() {
        let (buttons, order) = layout(&["放弃文件", "取消"]);
        assert_eq!(labels(&buttons), ["放弃文件", "取消"]);
        assert!(!buttons[0].is_cancel());
        assert!(buttons[1].is_cancel());
        assert_eq!(order, [0, 1]);
    }

    #[test]
    fn cancel_follows_the_default_button() {
        let (buttons, order) = layout(&["保存", "不保存", "取消"]);
        assert_eq!(labels(&buttons), ["保存", "取消", "不保存"]);
        assert!(buttons[1].is_cancel());
        // Picking the button shown third answers 「不保存」.
        assert_eq!(order, [0, 2, 1]);
    }

    #[test]
    fn the_others_keep_their_order_after_cancel() {
        let (buttons, order) = layout(&["储藏并签出", "迁移更改", "强制签出", "取消"]);
        assert_eq!(labels(&buttons), ["储藏并签出", "取消", "迁移更改", "强制签出"]);
        assert_eq!(order, [0, 3, 1, 2]);
    }

    #[test]
    fn a_single_answer_dismisses_the_dialog() {
        let (buttons, order) = layout(&["好"]);
        assert!(buttons[0].is_cancel());
        assert_eq!(order, [0]);
    }
}
