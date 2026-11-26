//! 放弃更改: VS Code's four dialogs, and untracked files going to the Trash.
use super::*;
use crate::git::fixtures::Trashed;

/// Opens the dialog for the row of `path` and returns its message and detail.
fn ask_to_discard(harness: &Harness, path: &str, cx: &mut TestAppContext) -> (String, String) {
    harness.click_row_action(
        file_row_id(Changes, path),
        format!("discard-changes-{path}"),
        cx,
    );
    cx.pending_prompt().expect("a confirmation")
}

/// Opens the dialog of the 更改 group's 放弃所有更改.
fn ask_to_discard_all(harness: &Harness, cx: &mut TestAppContext) -> (String, String) {
    harness.click_row_action("scm-group-changes".into(), "discard-all-changes", cx);
    cx.pending_prompt().expect("a confirmation")
}

#[gpui_kit::test]
async fn one_tracked_file(cx: &mut TestAppContext) {
    let repository = repository_with_changes(&["a.txt"]);
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.wait_for(&[(Changes, "a.txt")], cx).await;

    let (message, _) = ask_to_discard(&harness, "a.txt", cx);
    assert_eq!(message, "是否确实要放弃“a.txt”中的更改?");
    cx.simulate_prompt_answer("放弃文件");
    harness.wait_until_idle(cx).await;
    assert_eq!(
        std::fs::read_to_string(repository.path().join("a.txt")).unwrap(),
        "before\n"
    );
}

#[gpui_kit::test]
async fn several_tracked_files(cx: &mut TestAppContext) {
    let repository = repository_with_changes(&["a.txt", "b.txt", "c.txt"]);
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness
        .wait_for(&[(Changes, "a.txt"), (Changes, "b.txt"), (Changes, "c.txt")], cx)
        .await;

    let (message, _) = ask_to_discard_all(&harness, cx);
    assert_eq!(
        message,
        "是否确实要放弃 3 个文件中的全部更改?\n\n此操作不可撤消!\n如果继续操作，你当前的工作集将永久丢失。"
    );
    // Escape picks the cancel button.
    cx.simulate_prompt_answer("取消");
    cx.run_until_parked();
    assert_eq!(
        std::fs::read_to_string(repository.path().join("a.txt")).unwrap(),
        "after\n"
    );

    ask_to_discard_all(&harness, cx);
    cx.simulate_prompt_answer("放弃所有 3 个文件");
    harness.wait_until_idle(cx).await;
    harness.wait_for(&[], cx).await;
}

#[gpui_kit::test]
async fn deleted_files_are_restored(cx: &mut TestAppContext) {
    let repository = repository_with_changes(&["a.txt", "b.txt"]);
    let path = repository.path();
    std::fs::remove_file(path.join("a.txt")).unwrap();
    std::fs::remove_file(path.join("b.txt")).unwrap();
    let harness = open_window(Some(path.to_path_buf()), cx);
    harness
        .wait_for(&[(Changes, "a.txt"), (Changes, "b.txt")], cx)
        .await;

    let (message, _) = ask_to_discard(&harness, "a.txt", cx);
    assert_eq!(message, "是否确实要还原“a.txt”?");
    cx.simulate_prompt_answer("取消");
    cx.run_until_parked();

    let (message, _) = ask_to_discard_all(&harness, cx);
    assert_eq!(message, "是否确定要还原全部 2 个文件?");
    cx.simulate_prompt_answer("还原所有 2 文件");
    harness.wait_until_idle(cx).await;
    assert!(path.join("a.txt").exists() && path.join("b.txt").exists());
}

#[gpui_kit::test]
async fn untracked_files_move_to_the_trash(cx: &mut TestAppContext) {
    let repository = new_repository();
    let path = repository.path();
    write(path, "kept.txt", "k\n");
    commit_all(path);
    let first = Trashed::new("one");
    let second = Trashed::new("two");
    write(path, first.name(), "1\n");
    write(path, second.name(), "2\n");
    let harness = open_window(Some(path.to_path_buf()), cx);
    harness
        .wait_for(&[(Changes, first.name()), (Changes, second.name())], cx)
        .await;

    let (message, detail) = ask_to_discard(&harness, first.name(), cx);
    assert_eq!(
        message,
        format!("是否确实要删除以下未跟踪的文件： '{}'？", first.name())
    );
    assert_eq!(detail, "您可以从回收站还原此文件。");
    cx.simulate_prompt_answer("取消");
    cx.run_until_parked();

    let (message, detail) = ask_to_discard_all(&harness, cx);
    assert_eq!(message, "是否确实要删除 2 个未跟踪的文件? ");
    assert_eq!(detail, "您可以从回收站还原这些文件。");
    cx.simulate_prompt_answer("移动到回收站");
    harness.wait_until_idle(cx).await;
    harness.wait_for(&[], cx).await;
    assert_eq!(std::fs::read_to_string(first.in_trash()).unwrap(), "1\n");
    assert_eq!(std::fs::read_to_string(second.in_trash()).unwrap(), "2\n");
}

#[gpui_kit::test]
async fn mixed_files_can_keep_the_untracked_ones(cx: &mut TestAppContext) {
    let repository = repository_with_changes(&["a.txt"]);
    let path = repository.path();
    let untracked = Trashed::new("mixed");
    write(path, untracked.name(), "u\n");
    let harness = open_window(Some(path.to_path_buf()), cx);
    harness
        .wait_for(&[(Changes, "a.txt"), (Changes, untracked.name())], cx)
        .await;

    let (message, _) = ask_to_discard_all(&harness, cx);
    assert_eq!(
        message,
        format!(
            "是否确实要删除以下未跟踪的文件： '{}'？ 您可以从回收站还原此文件。\n\n\
             是否确实要放弃“a.txt”中的更改?\n\n\
             This is IRREVERSIBLE!\nYour current working set will be FOREVER LOST if you proceed.",
            untracked.name()
        )
    );
    cx.simulate_prompt_answer("放弃 1 个已跟踪的文件");
    harness.wait_until_idle(cx).await;
    harness.wait_for(&[(Changes, untracked.name())], cx).await;
    assert_eq!(
        std::fs::read_to_string(path.join("a.txt")).unwrap(),
        "before\n"
    );

    write(path, "a.txt", "after\n");
    harness.press("cmd-r", cx);
    harness
        .wait_for(&[(Changes, "a.txt"), (Changes, untracked.name())], cx)
        .await;
    ask_to_discard_all(&harness, cx);
    cx.simulate_prompt_answer("放弃所有 2 个文件");
    harness.wait_until_idle(cx).await;
    harness.wait_for(&[], cx).await;
    assert!(untracked.in_trash().exists());
}
