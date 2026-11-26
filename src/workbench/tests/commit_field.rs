//! The commit field's keys (`source-control`「提交信息输入框的键盘操作」)
//! and pushing a branch with no upstream (「没有上游时推送」).
use super::*;
use crate::ScmState;

fn history(harness: &Harness, cx: &mut TestAppContext) -> Vec<String> {
    let root = harness.root(cx).expect("a repository");
    cx.read(|cx| cx.global::<ScmState>().history(&root).to_vec())
}

#[gpui_kit::test]
async fn escape_clears_the_field_unless_text_is_selected(cx: &mut TestAppContext) {
    // 「Esc 清空」.
    let repository = repository_with_changes(&["a.txt"]);
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.wait_for(&[(Changes, "a.txt")], cx).await;

    harness.type_message("wip", cx);
    harness.press("cmd-a", cx);
    harness.press("escape", cx);
    assert_eq!(harness.message(cx), "wip", "Esc unselects first");
    harness.press("escape", cx);
    assert_eq!(harness.message(cx), "");
}

#[gpui_kit::test]
async fn up_and_down_go_through_the_committed_messages(cx: &mut TestAppContext) {
    // 「翻看提交过的信息」, the messages committed from the field.
    let repository = repository_with_changes(&["a.txt", "b.txt"]);
    let path = repository.path();
    git(path, &["add", "a.txt"]);
    let harness = open_window(Some(path.to_path_buf()), cx);
    harness.wait_for(&[(Staged, "a.txt"), (Changes, "b.txt")], cx).await;
    harness.type_message("feat: a", cx);
    harness.press("cmd-enter", cx);
    harness.wait_until_idle(cx).await;
    git(path, &["add", "b.txt"]);
    harness.press("cmd-r", cx);
    harness.wait_for(&[(Staged, "b.txt")], cx).await;
    harness.type_message("fix: b", cx);
    harness.press("cmd-enter", cx);
    harness.wait_until_idle(cx).await;
    assert_eq!(history(&harness, cx), ["feat: a", "fix: b"]);

    harness.type_message("draft", cx);
    // The cursor is after 「draft」: ↑ only moves it to the start.
    harness.press("up", cx);
    assert_eq!(harness.message(cx), "draft");
    harness.press("up", cx);
    assert_eq!(harness.message(cx), "fix: b");
    harness.press("up", cx);
    assert_eq!(harness.message(cx), "feat: a");
    // The cursor stays first, so ↓ first moves it to the end.
    harness.press("down", cx);
    harness.press("down", cx);
    assert_eq!(harness.message(cx), "fix: b");
    harness.press("down", cx);
    assert_eq!(harness.message(cx), "draft", "past the newest, what was typed");
}

#[gpui_kit::test]
async fn pushing_without_an_upstream_asks_to_publish(cx: &mut TestAppContext) {
    let repository = repository_with_changes(&["a.txt"]);
    let path = repository.path();
    let _remote = add_remote(path);
    git(path, &["checkout", "--quiet", "-b", "feature"]);
    let harness = open_window(Some(path.to_path_buf()), cx);
    harness.wait_for(&[(Changes, "a.txt")], cx).await;

    harness.dispatch(crate::Push, cx);
    cx.run_until_parked();
    let (message, _) = cx.pending_prompt().expect("asks first");
    assert_eq!(message, "分支“feature”没有远程分支。是否要发布此分支?");
    cx.simulate_prompt_answer("取消");
    cx.run_until_parked();
    harness.wait_until_idle(cx).await;
    let upstream = |path: &Path| {
        std::process::Command::new("git")
            .current_dir(path)
            .args(["rev-parse", "--abbrev-ref", "feature@{upstream}"])
            .output()
            .unwrap()
            .status
            .success()
    };
    assert!(!upstream(path), "canceled, nothing is published");

    harness.dispatch(crate::Push, cx);
    cx.run_until_parked();
    cx.simulate_prompt_answer("确定，且不再询问");
    cx.run_until_parked();
    harness.wait_until_idle(cx).await;
    assert!(upstream(path));
    cx.read(|cx| assert!(!cx.global::<ScmState>().confirm_branch_publish()));

    // Not asked again.
    git(path, &["checkout", "--quiet", "-b", "second"]);
    harness.press("cmd-r", cx);
    harness.wait_until_idle(cx).await;
    harness.dispatch(crate::Push, cx);
    cx.run_until_parked();
    assert!(!cx.has_pending_prompt());
}

#[gpui_kit::test]
async fn the_field_waits_while_committing(cx: &mut TestAppContext) {
    // 「提交中的输入框」. Parking would wait for the commit itself, so the
    // commit starts here at once, as the flow ends by starting it.
    let repository = repository_with_changes(&["a.txt"]);
    let path = repository.path();
    git(path, &["add", "a.txt"]);
    let harness = open_window(Some(path.to_path_buf()), cx);
    harness.wait_for(&[(Staged, "a.txt")], cx).await;
    harness.type_message("fix", cx);

    let view = harness.view.clone();
    harness.update(cx, |window, cx| {
        view.update(cx, |view, cx| {
            let run = crate::workbench::commit::CommitRun {
                message: "fix".into(),
                options: crate::git::CommitOptions::default(),
                stage_everything: false,
                restage: Vec::new(),
                after: AfterCommit::Nothing,
            };
            view.start_commit(run, window, cx)
        })
    });
    harness.update(cx, |window, cx| {
        window.render_frame(cx);
        window.input("x", cx);
    });
    assert_eq!(harness.message(cx), "fix", "no typing while committing");
    assert!(harness.shows_element("scm-progress", cx), "the progress bar runs");

    harness.wait_until_idle(cx).await;
    assert!(!harness.shows_element("scm-progress", cx));
    harness.type_message("next", cx);
    assert_eq!(harness.message(cx), "next");
}
