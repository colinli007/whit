//! 提交 in VS Code's order (`source-control`「提交」「提交前保存」「提交信息
//! 编辑器」「变基进行中的提交」).
use std::io::{BufRead as _, BufReader};

use super::*;
use crate::git_editor::{EditReply, EditRequest};

impl Harness {
    fn type_in(&self, path: &str, text: &str, cx: &mut TestAppContext) {
        let view = self.view.clone();
        let key = self.file_tab(path);
        self.update(cx, |window, cx| {
            view.update(cx, |view, cx| view.open_tab(key, OpenAs::Open, window, cx))
        });
        cx.run_until_parked();
        let editor = self.view.read_with(cx, |view, cx| {
            view.editors.buffers[&*self.file_path(path)]
                .buffer
                .read(cx)
                .editor()
                .cloned()
                .expect("text")
        });
        self.update(cx, |window, cx| {
            editor.update(cx, |editor, cx| editor.focus(window, cx));
            window.render_frame(cx);
            window.input(text, cx);
        });
        cx.run_until_parked();
    }

    pub(super) fn is_dirty(&self, path: &str, cx: &mut TestAppContext) -> bool {
        let path = self.file_path(path);
        self.view.read_with(cx, |view, cx| {
            view.editors.buffers[&path].buffer.read(cx).is_dirty(cx)
        })
    }
}

fn head_message(path: &Path) -> String {
    git_output(path, &["log", "-1", "--format=%B"]).trim().to_owned()
}

fn head_files(path: &Path) -> String {
    git_output(path, &["show", "--name-only", "--format=", "HEAD"])
        .trim()
        .to_owned()
}

#[gpui_kit::test]
async fn saving_before_committing(cx: &mut TestAppContext) {
    // 「保存后提交」: nothing staged, so every unsaved file of the repository
    // is asked about, then smart commit takes the saved text.
    let repository = repository_with_changes(&["a.txt"]);
    let path = repository.path();
    let harness = open_window(Some(path.to_path_buf()), cx);
    harness.wait_for(&[(Changes, "a.txt")], cx).await;
    harness.type_in("a.txt", "x", cx);

    harness.type_message("fix", cx);
    harness.press("cmd-enter", cx);
    cx.run_until_parked();
    let (message, _) = cx.pending_prompt().expect("asks about the unsaved file");
    assert_eq!(
        message,
        "以下文件具有未保存的更改；如果继续，则提交内容将不包含这些更改: a.txt。\n\n你想在提交之前保存它吗?"
    );
    cx.simulate_prompt_answer("保存所有和提交更改");
    cx.run_until_parked();
    cx.simulate_prompt_answer("是");
    cx.run_until_parked();
    harness.wait_until_idle(cx).await;
    harness.wait_for(&[], cx).await;
    assert_eq!(head_message(path), "fix");
    assert_eq!(git_output(path, &["show", "HEAD:a.txt"]), "xafter\n");
}

#[gpui_kit::test]
async fn committing_without_saving(cx: &mut TestAppContext) {
    // 「不保存直接提交」: with something staged, only the staged unsaved
    // files are asked about.
    let repository = repository_with_changes(&["a.txt", "b.txt", "c.txt"]);
    let path = repository.path();
    git(path, &["add", "a.txt", "b.txt"]);
    let harness = open_window(Some(path.to_path_buf()), cx);
    harness
        .wait_for(&[(Staged, "a.txt"), (Staged, "b.txt"), (Changes, "c.txt")], cx)
        .await;
    harness.type_in("b.txt", "x", cx);
    harness.type_in("c.txt", "y", cx);

    harness.type_message("only staged", cx);
    harness.press("cmd-enter", cx);
    cx.run_until_parked();
    let (message, _) = cx.pending_prompt().expect("asks about the staged file");
    assert!(message.contains(": b.txt。"), "{message}");
    cx.simulate_prompt_answer("提交更改");
    cx.run_until_parked();
    harness.wait_until_idle(cx).await;
    assert_eq!(head_files(path), "a.txt\nb.txt");
    assert_eq!(git_output(path, &["show", "HEAD:b.txt"]), "after\n");
    assert!(harness.is_dirty("b.txt", cx));
}

#[gpui_kit::test]
async fn saving_a_staged_file_commits_its_saved_text(cx: &mut TestAppContext) {
    let repository = repository_with_changes(&["a.txt"]);
    let path = repository.path();
    git(path, &["add", "a.txt"]);
    let harness = open_window(Some(path.to_path_buf()), cx);
    harness.wait_for(&[(Staged, "a.txt")], cx).await;
    harness.type_in("a.txt", "x", cx);

    harness.type_message("saved", cx);
    harness.press("cmd-enter", cx);
    cx.run_until_parked();
    cx.simulate_prompt_answer("保存所有和提交更改");
    cx.run_until_parked();
    harness.wait_until_idle(cx).await;
    assert_eq!(git_output(path, &["show", "HEAD:a.txt"]), "xafter\n");
}

#[gpui_kit::test]
async fn an_empty_commit_is_offered(cx: &mut TestAppContext) {
    // 「创建空提交」.
    let repository = new_repository();
    let path = repository.path();
    write(path, "a.txt", "a\n");
    commit_all(path);
    let harness = open_window(Some(path.to_path_buf()), cx);
    harness.wait_for(&[], cx).await;

    harness.type_message("chore: trigger ci", cx);
    harness.press("cmd-enter", cx);
    cx.run_until_parked();
    assert_eq!(harness.notification_count(cx), 1);
    // Past the notification's slide-in, which runs on the simulated clock.
    cx.executor().advance_clock(Duration::from_secs(1));
    harness.click("create-empty-commit", cx);
    cx.run_until_parked();
    harness.wait_until_idle(cx).await;
    assert_eq!(head_message(path), "chore: trigger ci");
    assert_eq!(head_files(path), "");
    assert_eq!(harness.message(cx), "");
}

#[gpui_kit::test]
async fn an_editor_left_empty_cancels_the_commit(cx: &mut TestAppContext) {
    // 「不写信息就关闭」: git gives the commit up, which only informs. (The
    // test editor leaves git's file as it is.)
    // Git, awaited, wakes the window from a thread of its own when it exits.
    cx.executor().allow_parking();
    let repository = repository_with_changes(&["a.txt"]);
    let path = repository.path();
    git(path, &["add", "a.txt"]);
    let harness = open_window(Some(path.to_path_buf()), cx);
    harness.wait_for(&[(Staged, "a.txt")], cx).await;

    harness.click("commit", cx);
    cx.run_until_parked();
    harness.wait_until_idle(cx).await;
    assert_eq!(harness.notification_count(cx), 1);
    assert_eq!(git_output(path, &["rev-list", "--count", "HEAD"]).trim(), "1");
    harness.wait_for(&[(Staged, "a.txt")], cx).await;
    // The commit awaited git across polls, and is in the log all the same.
    assert!(harness.logged(cx).iter().any(|command| command.ends_with(" commit")));
}

#[gpui_kit::test]
async fn amending_in_the_editor_keeps_the_message(cx: &mut TestAppContext) {
    // 「修改上次提交但不改信息」.
    // Git, awaited, wakes the window from a thread of its own when it exits.
    cx.executor().allow_parking();
    let repository = new_repository();
    let path = repository.path();
    write(path, "a.txt", "a\n");
    git(path, &["add", "a.txt"]);
    git(path, &["commit", "--quiet", "--message", "feat"]);
    write(path, "c.txt", "c\n");
    git(path, &["add", "c.txt"]);
    let harness = open_window(Some(path.to_path_buf()), cx);
    harness.wait_for(&[(Staged, "c.txt")], cx).await;

    harness.dispatch(crate::CommitAmend, cx);
    cx.run_until_parked();
    harness.wait_until_idle(cx).await;
    assert_eq!(git_output(path, &["rev-list", "--count", "HEAD"]).trim(), "1");
    assert_eq!(head_message(path), "feat");
    assert_eq!(head_files(path), "a.txt\nc.txt");
}

#[gpui_kit::test]
async fn the_message_tab_answers_git_when_closed(cx: &mut TestAppContext) {
    // 「在编辑器里写提交信息」, from the window's side: git's request opens the
    // file in a tab kept open, and closing the tab answers.
    let repository = repository_with_changes(&["a.txt"]);
    let path = repository.path();
    let message_file = path.join(".git/COMMIT_EDITMSG");
    std::fs::write(&message_file, "\n# Please enter the commit message\n").unwrap();
    let harness = open_window(Some(path.to_path_buf()), cx);
    harness.wait_for(&[(Changes, "a.txt")], cx).await;

    let (reply, git_side) = EditReply::pair().unwrap();
    let view = harness.view.clone();
    let request = EditRequest {
        path: message_file.clone(),
        reply,
    };
    harness.update(cx, |window, cx| {
        view.update(cx, |view, cx| view.open_commit_editor(request, window, cx))
    });
    cx.run_until_parked();
    let tab = TabKey::File(message_file.as_path().into());
    assert_eq!(harness.active_tab(cx), Some(tab.clone()));
    assert!(!harness.is_preview(&tab, cx));

    harness.press("cmd-w", cx);
    cx.run_until_parked();
    let mut answer = String::new();
    BufReader::new(git_side).read_line(&mut answer).unwrap();
    assert_eq!(answer, "ok\n");
    harness.view.read_with(cx, |view, _| {
        assert!(!view.repository.as_ref().unwrap().awaits_commit_message())
    });
}

#[gpui_kit::test]
async fn closing_the_folder_gives_the_commit_up(cx: &mut TestAppContext) {
    let repository = repository_with_changes(&["a.txt"]);
    let path = repository.path();
    let message_file = path.join(".git/COMMIT_EDITMSG");
    std::fs::write(&message_file, "fix\n").unwrap();
    let harness = open_window(Some(path.to_path_buf()), cx);
    harness.wait_for(&[(Changes, "a.txt")], cx).await;
    let (reply, git_side) = EditReply::pair().unwrap();
    let view = harness.view.clone();
    let request = EditRequest {
        path: message_file,
        reply,
    };
    harness.update(cx, |window, cx| {
        view.update(cx, |view, cx| view.open_commit_editor(request, window, cx))
    });
    cx.run_until_parked();

    harness.dispatch(crate::CloseFolder, cx);
    cx.run_until_parked();
    // The connection closed without an answer: the helper fails, git stops.
    let mut answer = String::new();
    BufReader::new(git_side).read_line(&mut answer).unwrap();
    assert_eq!(answer, "");
}

/// `main` and `dev` both changed `a.txt`; rebasing `main` onto `dev` stops
/// on main's commit 「feat: login」.
fn stopped_rebase() -> TempDir {
    let repository = new_repository();
    let path = repository.path();
    write(path, "a.txt", "1\n");
    commit_all(path);
    git(path, &["checkout", "--quiet", "-b", "dev"]);
    write(path, "a.txt", "dev\n");
    commit_all(path);
    git(path, &["checkout", "--quiet", "main"]);
    write(path, "a.txt", "main\n");
    git(path, &["commit", "--quiet", "--all", "--message", "feat: login"]);
    let rebase = std::process::Command::new("git")
        .current_dir(path)
        .args(["rebase", "dev"])
        .output()
        .expect("git runs");
    assert!(!rebase.status.success(), "the rebase stops on the conflict");
    repository
}

#[gpui_kit::test]
async fn a_stopped_rebase_goes_on_from_the_commit_field(cx: &mut TestAppContext) {
    // 「变基停在冲突上」 and 「解决冲突后按 ⌘Enter」.
    let repository = stopped_rebase();
    let path = repository.path();
    let harness = open_window(Some(path.to_path_buf()), cx);
    harness.wait_for(&[(ChangeGroup::Merge, "a.txt")], cx).await;
    assert_eq!(harness.message(cx), "feat: login");

    write(path, "a.txt", "both\n");
    git(path, &["add", "a.txt"]);
    harness.refresh(cx);
    harness.wait_for(&[(Staged, "a.txt")], cx).await;
    // ⌘Enter in the commit field, which keeps the prefilled message.
    harness.type_message("", cx);
    harness.press("cmd-enter", cx);
    cx.run_until_parked();
    harness.wait_until_idle(cx).await;
    // Rebased, not committed on the detached HEAD.
    assert!(!path.join(".git/rebase-merge").exists());
    assert_eq!(
        git_output(path, &["log", "--format=%s", "-2"]).trim(),
        "feat: login\ncommit"
    );
    assert_eq!(
        git_output(path, &["rev-parse", "--abbrev-ref", "HEAD"]).trim(),
        "main"
    );
}
