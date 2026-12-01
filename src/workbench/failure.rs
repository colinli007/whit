//! How a failed git change is reported: VS Code's one `catch` around every
//! git command (`CommandCenter.createCommand` in `extensions/git/dist/
//! main.js`). [`failure_notice`] works out the words and the buttons from
//! the error alone; [`Workbench::report_failure`] only shows them.
use std::sync::LazyLock;

use gpui_kit::component::{WindowExt as _, notification::Notification};
use gpui_kit::*;
use regex::Regex;

use super::{
    Workbench,
    confirm::confirm,
    notices::{NoticeButton, with_buttons},
};
use crate::{
    ShowSourceControl,
    git::{FailureCode, GitError},
};

/// How a notice shows: VS Code's modal error box, or a notification.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum FailureStyle {
    Modal,
    Warning,
    Information,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum FailureButton {
    OpenGitLog,
    ShowCommandOutput,
    LearnMore,
    ShowChanges,
}

impl FailureButton {
    fn label(self) -> &'static str {
        match self {
            FailureButton::OpenGitLog => "打开 GIT 日志",
            FailureButton::ShowCommandOutput => "显示命令输出",
            FailureButton::LearnMore => "了解详细信息",
            FailureButton::ShowChanges => "显示更改",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct FailureNotice {
    pub style: FailureStyle,
    pub message: String,
    pub buttons: Vec<FailureButton>,
}

/// Where VS Code's 「了解详细信息」 about git's identity goes.
const SETUP_GIT: &str = "https://aka.ms/vscode-setup-git";

/// What a failure says, and with which buttons, as VS Code says it.
pub(super) fn failure_notice(error: &GitError) -> FailureNotice {
    let (stdout, stderr) = match error {
        GitError::CommandFailed { stdout, stderr, .. } => (stdout.as_str(), stderr.as_str()),
        _ => ("", ""),
    };
    let mut buttons = vec![FailureButton::OpenGitLog];
    if !stderr.is_empty() {
        buttons.push(FailureButton::ShowCommandOutput);
    }
    let notice = |style, message: &str, buttons| FailureNotice {
        style,
        message: message.to_owned(),
        buttons,
    };
    match error {
        GitError::Conflict => notice(
            FailureStyle::Warning,
            "存在合并冲突。请先解决这些问题，然后再提交更改。",
            vec![FailureButton::ShowChanges],
        ),
        GitError::StashConflict => notice(
            FailureStyle::Warning,
            "应用储藏时存在合并冲突。请先解决这些问题，然后再提交更改。",
            vec![FailureButton::ShowChanges],
        ),
        GitError::EmptyCommitMessage => notice(
            FailureStyle::Information,
            "由于提交消息为空，已取消提交操作。",
            Vec::new(),
        ),
        GitError::DirtyWorkTree => notice(FailureStyle::Modal, "在签出前，请清理仓库工作树。", buttons),
        _ => match error.code() {
            Some(FailureCode::PushRejected) => notice(
                FailureStyle::Modal,
                "无法推送 refs 到远端。您可以试着运行“拉取”功能，整合您的更改。",
                buttons,
            ),
            Some(FailureCode::AuthenticationFailed) => {
                static REMOTE: LazyLock<Regex> =
                    LazyLock::new(|| Regex::new("(?i)Authentication failed for '(.*)'").unwrap());
                let message = match REMOTE.captures(stderr) {
                    Some(remote) => format!("未能对 git remote 进行身份验证:\n\n{}", &remote[1]),
                    None => "未能对 git remote 进行身份验证。".to_owned(),
                };
                notice(FailureStyle::Modal, &message, buttons)
            }
            Some(FailureCode::NoUserNameConfigured) => {
                buttons.push(FailureButton::LearnMore);
                notice(
                    FailureStyle::Modal,
                    "请确保已在 Git 中配置你的 \"user.name\" 和 \"user.email\"。",
                    buttons,
                )
            }
            // Whit's own: git could not ask for credentials, as Whit keeps
            // it from asking, where VS Code answers through its askpass.
            Some(FailureCode::PromptsDisabled) => notice(
                FailureStyle::Modal,
                "Git: 需要认证，请在终端中完成 git 认证配置后重试。",
                buttons,
            ),
            _ => notice(FailureStyle::Modal, &default_message(error, stdout, stderr), buttons),
        },
    }
}

/// VS Code's words for any other failure: one line of git's output, its
/// error output first, `error: ` and husky's line taken off; the last line
/// when git also wrote to its standard output, else the first.
fn default_message(error: &GitError, stdout: &str, stderr: &str) -> String {
    static ERROR_PREFIX: LazyLock<Regex> = LazyLock::new(|| Regex::new("(?mi)^error: ").unwrap());
    static HUSKY: LazyLock<Regex> = LazyLock::new(|| Regex::new("(?mi)^> husky.*$").unwrap());
    let reason;
    let text = if !stderr.is_empty() {
        stderr
    } else if !stdout.is_empty() {
        stdout
    } else {
        reason = error.to_string();
        &reason
    };
    let text = ERROR_PREFIX.replace(text, "");
    let text = HUSKY.replace(&text, "");
    let lines: Vec<&str> = text.split(['\r', '\n']).filter(|line| !line.is_empty()).collect();
    let line = if stdout.is_empty() { lines.first() } else { lines.last() };
    match line {
        Some(line) => format!("Git: {line}"),
        None => "Git 错误".to_owned(),
    }
}

impl Workbench {
    /// Shows a failure as [`failure_notice`] words it.
    pub(super) fn report_failure(&mut self, error: GitError, window: &mut Window, cx: &mut Context<Self>) {
        let notice = failure_notice(&error);
        let workbench = cx.entity().downgrade();
        match notice.style {
            FailureStyle::Information => {
                window.push_notification(Notification::info(notice.message), cx)
            }
            FailureStyle::Warning => {
                let buttons = notice
                    .buttons
                    .into_iter()
                    .map(|button| {
                        NoticeButton::new("failure-show-changes", button.label(), move |_, window, cx| {
                            window.dispatch_action(Box::new(ShowSourceControl), cx)
                        })
                    })
                    .collect();
                let warning = with_buttons(Notification::warning(notice.message), workbench, buttons)
                    // A warning hides as warnings do, buttons or not.
                    .autohide(true);
                window.push_notification(warning, cx);
            }
            FailureStyle::Modal => {
                let mut answers: Vec<&str> = notice.buttons.iter().map(|button| button.label()).collect();
                answers.push("取消");
                let answer = confirm(window, PromptLevel::Critical, &notice.message, None, &answers, cx);
                let buttons = notice.buttons;
                cx.spawn_in(window, async move |this, cx| {
                    let Some(button) = answer.await.and_then(|index| buttons.get(index).copied()) else {
                        return;
                    };
                    let acted = this.update_in(cx, |this, window, cx| match button {
                        FailureButton::OpenGitLog => this.open_git_log(window, cx),
                        FailureButton::ShowCommandOutput => {
                            if let GitError::CommandFailed { command, stderr, .. } = &error {
                                this.open_command_output(command, stderr, window, cx)
                            }
                        }
                        FailureButton::LearnMore => cx.open_url(SETUP_GIT),
                        FailureButton::ShowChanges => {}
                    });
                    if let Err(error) = acted {
                        log::warn!("view released before acting on a failure: {error:#}");
                    }
                })
                .detach();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;
    use FailureButton::*;

    fn failed(stdout: &str, stderr: &str) -> GitError {
        failed_with(stdout, stderr, None)
    }

    fn failed_with(stdout: &str, stderr: &str, code: Option<FailureCode>) -> GitError {
        GitError::CommandFailed {
            command: "git commit".into(),
            stdout: stdout.into(),
            stderr: stderr.into(),
            code,
        }
    }

    fn message(error: &GitError) -> String {
        failure_notice(error).message
    }

    #[test]
    fn the_line_shown_of_a_failure() {
        // Only stderr: its first line.
        assert_eq!(message(&failed("", "lint failed\nsecond\n")), "Git: lint failed");
        // stdout too: the last line, of stderr still.
        assert_eq!(message(&failed("out\n", "first\nlast\n")), "Git: last");
        // Only stdout.
        assert_eq!(message(&failed("nothing to commit\nworking tree clean\n", "")), "Git: working tree clean");
        // The first `error: ` goes, anywhere at a line's start, any case.
        assert_eq!(message(&failed("", "hint: x\nERROR: refused\n")), "Git: hint: x");
        assert_eq!(message(&failed("", "error: refused\nerror: again\n")), "Git: refused");
        // Husky's line and empty lines go.
        assert_eq!(message(&failed("", "\n> husky - pre-commit hook\n\nlint failed\n")), "Git: lint failed");
        // Not git's own failure: the reason.
        let trash = GitError::Io(std::io::Error::other("无法移到废纸篓"));
        assert_eq!(message(&trash), "Git: 无法移到废纸篓");
        assert_eq!(failure_notice(&trash).buttons, [OpenGitLog]);
        // Nothing at all.
        assert_eq!(message(&failed("", "\n\n")), "Git 错误");
    }

    #[test]
    fn the_buttons_of_a_failure() {
        let notice = failure_notice(&failed("", "fatal: refusing to merge unrelated histories\n"));
        assert_eq!(notice.style, FailureStyle::Modal);
        assert_eq!(notice.message, "Git: fatal: refusing to merge unrelated histories");
        assert_eq!(notice.buttons, [OpenGitLog, ShowCommandOutput]);
        // No error output, no command output to show.
        assert_eq!(failure_notice(&failed("out\n", "")).buttons, [OpenGitLog]);
    }

    #[test]
    fn failures_vs_code_words_itself() {
        let rejected = failed_with("", "error: failed to push some refs to 'x'\n", Some(FailureCode::PushRejected));
        assert_eq!(
            failure_notice(&rejected),
            FailureNotice {
                style: FailureStyle::Modal,
                message: "无法推送 refs 到远端。您可以试着运行“拉取”功能，整合您的更改。".into(),
                buttons: vec![OpenGitLog, ShowCommandOutput],
            }
        );

        let stderr = "remote: Invalid token\nfatal: Authentication failed for 'https://example.com/a.git/'\n";
        let refused = failed_with("", stderr, Some(FailureCode::AuthenticationFailed));
        assert_eq!(message(&refused), "未能对 git remote 进行身份验证:\n\nhttps://example.com/a.git/");
        let refused = failed_with("", "remote: authentication failed\n", Some(FailureCode::AuthenticationFailed));
        assert_eq!(message(&refused), "未能对 git remote 进行身份验证。");

        let stderr = "fatal: could not read Username for 'https://example.com': terminal prompts disabled\n";
        let prompts = failed_with("", stderr, Some(FailureCode::PromptsDisabled));
        assert_eq!(message(&prompts), "Git: 需要认证，请在终端中完成 git 认证配置后重试。");

        let who = failed_with("", "*** Please tell me who you are.\n", Some(FailureCode::NoUserNameConfigured));
        let notice = failure_notice(&who);
        assert_eq!(notice.message, "请确保已在 Git 中配置你的 \"user.name\" 和 \"user.email\"。");
        assert_eq!(notice.buttons, [OpenGitLog, ShowCommandOutput, LearnMore]);

        // VS Code words a rename's taken or bad name itself; elsewhere they
        // are any other failure.
        let exists = failed_with("", "fatal: A branch named 'dev' already exists.\n", Some(FailureCode::BranchAlreadyExists));
        assert_eq!(message(&exists), "Git: fatal: A branch named 'dev' already exists.");
    }

    #[test]
    fn conflicts_warn_and_show_the_changes() {
        for (error, words) in [
            (GitError::Conflict, "存在合并冲突。请先解决这些问题，然后再提交更改。"),
            (GitError::StashConflict, "应用储藏时存在合并冲突。请先解决这些问题，然后再提交更改。"),
        ] {
            let notice = failure_notice(&error);
            assert_eq!(notice.style, FailureStyle::Warning);
            assert_eq!(notice.message, words);
            assert_eq!(notice.buttons, [ShowChanges]);
        }
        let empty = failure_notice(&GitError::EmptyCommitMessage);
        assert_eq!((empty.style, empty.buttons), (FailureStyle::Information, Vec::new()));
    }
}
