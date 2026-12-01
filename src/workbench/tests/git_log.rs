//! The window's git log, and the tabs that show it.
use super::*;
use editor_group::OutputTab;
use core::prelude::v1::test;

#[gpui_kit::test]
async fn opening_a_repository_logs_its_commands(cx: &mut TestAppContext) {
    let repository = repository_with_changes(&["a.txt"]);
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.wait_for(&[(Changes, "a.txt")], cx).await;
    let logged = harness.logged(cx);
    assert!(logged.iter().any(|command| command.contains(" rev-parse --show-toplevel")), "{logged:?}");
    assert!(logged.iter().any(|command| command.contains(" status --porcelain=v2")), "{logged:?}");
}

#[gpui_kit::test]
async fn each_window_logs_its_own_commands(cx: &mut TestAppContext) {
    let first_repository = repository_with_changes(&["a.txt"]);
    let second_repository = repository_with_changes(&["b.txt"]);
    let first = open_window(Some(first_repository.path().to_path_buf()), cx);
    first.wait_for(&[(Changes, "a.txt")], cx).await;
    let second = open_window(Some(second_repository.path().to_path_buf()), cx);
    second.wait_for(&[(Changes, "b.txt")], cx).await;

    first.click_row_action(file_row_id(Changes, "a.txt"), "stage-changes-a.txt", cx);
    first.wait_until_idle(cx).await;
    first.wait_for(&[(Staged, "a.txt")], cx).await;
    let staged = |command: &String| command.contains(" add --all -- a.txt");
    assert!(first.logged(cx).iter().any(staged));
    assert!(!second.logged(cx).iter().any(staged));
}

impl Harness {
    fn output_text(&self, tab: OutputTab, cx: &mut TestAppContext) -> String {
        self.view.read_with(cx, |view, cx| {
            view.editors.outputs.get(&tab).expect("an output tab").read(cx).value(cx)
        })
    }
}

#[gpui_kit::test]
async fn the_git_log_opens_and_follows_what_runs(cx: &mut TestAppContext) {
    let repository = repository_with_changes(&["a.txt"]);
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.wait_for(&[(Changes, "a.txt")], cx).await;

    harness.dispatch(crate::ShowGitOutput, cx);
    cx.run_until_parked();
    let log = TabKey::Output(OutputTab::GitLog);
    assert_eq!(harness.active_tab(cx), Some(log.clone()));
    let opened = harness.output_text(OutputTab::GitLog, cx);
    assert!(opened.contains(" [info] > git "), "{opened}");
    assert!(opened.contains(" status --porcelain=v2"), "{opened}");

    // Staging appends its command below what was there.
    harness.click_row_action(file_row_id(Changes, "a.txt"), "stage-changes-a.txt", cx);
    harness.wait_until_idle(cx).await;
    harness.wait_for(&[(Staged, "a.txt")], cx).await;
    cx.run_until_parked();
    let followed = harness.output_text(OutputTab::GitLog, cx);
    assert!(followed.starts_with(&opened));
    assert!(followed[opened.len()..].contains(" add --all -- a.txt"), "{followed}");

    // Read-only: typing changes nothing and marks nothing unsaved.
    harness.type_text("typed", cx);
    let after_typing = harness.output_text(OutputTab::GitLog, cx);
    assert!(!after_typing.contains("typed"));
    assert!(!harness.has_element("tab-git-log-dirty", cx));

    // Opened again, it is the same tab.
    harness.dispatch(crate::ShowGitOutput, cx);
    cx.run_until_parked();
    let logs = harness.view.read_with(cx, |view, _| {
        view.editors.group.tabs().iter().filter(|key| **key == log).count()
    });
    assert_eq!(logs, 1);
}

#[gpui_kit::test]
async fn a_command_output_tab_shows_the_command_and_its_errors(cx: &mut TestAppContext) {
    let repository = repository_with_changes(&["a.txt"]);
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.wait_for(&[(Changes, "a.txt")], cx).await;

    harness.update(cx, |window, cx| {
        harness.view.update(cx, |view, cx| {
            view.open_command_output("git commit --file -", "lint failed\n", window, cx)
        })
    });
    cx.run_until_parked();
    let Some(TabKey::Output(tab @ OutputTab::CommandOutput(_))) = harness.active_tab(cx) else {
        panic!("a command output tab");
    };
    assert_eq!(harness.output_text(tab, cx), "> git commit --file -\nlint failed\n");
    let title = harness.view.read_with(cx, |view, cx| view.tab_label(&TabKey::Output(tab), cx).title);
    assert!(title.starts_with("git-error-"), "{title}");
    harness.type_text("typed", cx);
    assert_eq!(harness.output_text(tab, cx), "> git commit --file -\nlint failed\n");
}

/// A repository whose `origin` has a commit it lacks, and one of its own.
fn behind_and_ahead() -> (TempDir, TempDir) {
    let repository = repository_with_changes(&["a.txt"]);
    let path = repository.path();
    commit_all(path);
    let remote = add_remote(path);
    let other = crate::git::fixtures::clone_of(remote.path());
    write(other.path(), "b.txt", "b\n");
    commit_all(other.path());
    git(other.path(), &["push", "--quiet"]);
    write(path, "c.txt", "c\n");
    commit_all(path);
    (repository, remote)
}

#[gpui_kit::test]
async fn a_rejected_push_says_to_pull_and_opens_the_log(cx: &mut TestAppContext) {
    let (repository, _remote) = behind_and_ahead();
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.wait_for(&[], cx).await;

    harness.dispatch(crate::Push, cx);
    harness.wait_until_idle(cx).await;
    assert_eq!(
        cx.pending_prompt().map(|prompt| prompt.0).as_deref(),
        Some("无法推送 refs 到远端。您可以试着运行“拉取”功能，整合您的更改。")
    );
    cx.simulate_prompt_answer("打开 GIT 日志");
    cx.run_until_parked();
    assert_eq!(harness.active_tab(cx), Some(TabKey::Output(OutputTab::GitLog)));
    let log = harness.output_text(OutputTab::GitLog, cx);
    let lines: Vec<&str> = log.lines().collect();
    let push = lines.iter().rposition(|line| line.contains(" [info] > git ") && line.contains(" push [")).expect("the push is logged");
    assert!(lines[push + 1..].iter().any(|line| line.contains("[rejected]")), "{log}");
}

#[gpui_kit::test]
async fn without_a_name_to_commit_with_it_says_how_to_set_one(cx: &mut TestAppContext) {
    let repository = repository_with_changes(&["a.txt"]);
    let path = repository.path();
    // This machine's own git knows who the user is: the hook answers as git
    // does when it does not.
    git(path, &["config", "core.hooksPath", ".git/hooks"]);
    write(
        path,
        ".git/hooks/pre-commit",
        "#!/bin/sh\nprintf 'Author identity unknown\\n\\n*** Please tell me who you are.\\n' >&2\nexit 1\n",
    );
    std::process::Command::new("chmod")
        .args(["+x", ".git/hooks/pre-commit"])
        .current_dir(path)
        .status()
        .expect("chmod");
    git(path, &["add", "a.txt"]);
    let harness = open_window(Some(path.to_path_buf()), cx);
    harness.wait_for(&[(Staged, "a.txt")], cx).await;

    harness.type_message("change", cx);
    harness.press("cmd-enter", cx);
    harness.wait_until_idle(cx).await;
    assert_eq!(
        cx.pending_prompt().map(|prompt| prompt.0).as_deref(),
        Some("请确保已在 Git 中配置你的 \"user.name\" 和 \"user.email\"。")
    );
    cx.simulate_prompt_answer("了解详细信息");
    cx.run_until_parked();
    assert_eq!(cx.opened_url().as_deref(), Some("https://aka.ms/vscode-setup-git"));
}
