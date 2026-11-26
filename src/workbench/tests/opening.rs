//! What a change opens (`worktree-diff`「点击文件打开 diff」): a diff when
//! it has two sides, one side alone otherwise, titled as VS Code titles it.
use super::*;
use editor_group::Rev;

fn revision(path: &str, rev: Rev) -> TabKey {
    TabKey::Revision {
        path: path.into(),
        rev,
    }
}

/// Every kind of change but a conflict: modified, renamed and new staged,
/// untracked, deleted.
fn changes_of_every_kind() -> TempDir {
    let repository = new_repository();
    let path = repository.path();
    write(path, "a.txt", "before\n");
    write(path, "old.txt", "moved\n");
    write(path, "gone.txt", "gone\n");
    commit_all(path);
    write(path, "a.txt", "after\n");
    git(path, &["mv", "old.txt", "new.txt"]);
    write(path, "added.txt", "staged\n");
    git(path, &["add", "added.txt"]);
    write(path, "untracked.txt", "u\n");
    std::fs::remove_file(path.join("gone.txt")).unwrap();
    repository
}

#[gpui_kit::test]
async fn each_change_opens_its_own_kind_of_tab(cx: &mut TestAppContext) {
    let repository = changes_of_every_kind();
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness
        .wait_for(
            &[
                (Staged, "added.txt"),
                (Staged, "new.txt"),
                (Changes, "a.txt"),
                (Changes, "gone.txt"),
                (Changes, "untracked.txt"),
            ],
            cx,
        )
        .await;
    // Nothing opens with the repository (「打开仓库」).
    assert!(harness.tabs(cx).is_empty());
    assert_eq!(
        harness.label("diff-message", cx).as_deref(),
        Some("在左侧选择一个文件")
    );

    let cases = [
        (Changes, "a.txt", diff_tab(Changes, "a.txt"), "a.txt (工作树)"),
        (Staged, "new.txt", diff_tab(Staged, "new.txt"), "new.txt (索引)"),
        (
            Changes,
            "untracked.txt",
            harness.file_tab("untracked.txt"),
            "untracked.txt (未跟踪)",
        ),
        (
            Staged,
            "added.txt",
            revision("added.txt", Rev::Index),
            "added.txt (索引)",
        ),
        (
            Changes,
            "gone.txt",
            revision("gone.txt", Rev::Head),
            "gone.txt (已删除)",
        ),
    ];
    for (group, path, key, title) in cases {
        // Opened for good, so each stays to be looked at below.
        harness.double_click(file_row_id(group, path), cx);
        assert_eq!(harness.active_tab(cx), Some(key.clone()), "{path}");
        assert_eq!(harness.label(tab_id(&key), cx).as_deref(), Some(title));
    }

    // The stored versions show their text.
    let text = |key: &TabKey, cx: &mut TestAppContext| {
        harness.view.read_with(cx, |view, cx| {
            let view = view.editors.revisions[key].read(cx);
            view.editor().map(|editor| editor.read(cx).value().to_string())
        })
    };
    assert_eq!(text(&revision("added.txt", Rev::Index), cx).as_deref(), Some("staged\n"));
    assert_eq!(text(&revision("gone.txt", Rev::Head), cx).as_deref(), Some("gone\n"));
}

#[gpui_kit::test]
async fn a_stored_version_is_read_only(cx: &mut TestAppContext) {
    let repository = changes_of_every_kind();
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.wait_for(&[
        (Staged, "added.txt"),
        (Staged, "new.txt"),
        (Changes, "a.txt"),
        (Changes, "gone.txt"),
        (Changes, "untracked.txt"),
    ], cx).await;
    let gone = revision("gone.txt", Rev::Head);
    harness.click(file_row_id(Changes, "gone.txt"), cx);
    // Picked in the tab bar, the tab hands the keyboard to its editor.
    harness.click(tab_id(&gone), cx);
    cx.run_until_parked();

    // Its editor has the keyboard but takes no typing.
    harness.update(cx, |window, cx| {
        window.render_frame(cx);
        window.input("x", cx);
        window.render_frame(cx);
    });
    let value = harness.view.read_with(cx, |view, cx| {
        view.editors.revisions[&gone].read(cx).editor().unwrap().read(cx).value().to_string()
    });
    assert_eq!(value, "gone\n");
    harness.update(cx, |window, cx| {
        window.render_frame(cx);
        assert!(window.try_find(format!("{}-dirty", tab_id(&gone))).is_none());
    });
}

#[gpui_kit::test]
async fn an_open_file_keeps_its_title(cx: &mut TestAppContext) {
    // VS Code activates an open editor as it is: the title given when it
    // opened stays.
    let repository = changes_of_every_kind();
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.wait_for(&[
        (Staged, "added.txt"),
        (Staged, "new.txt"),
        (Changes, "a.txt"),
        (Changes, "gone.txt"),
        (Changes, "untracked.txt"),
    ], cx).await;
    let key = harness.file_tab("untracked.txt");
    let view = harness.view.clone();
    let opened = key.clone();
    harness.update(cx, |window, cx| {
        view.update(cx, |view, cx| view.open_tab(opened, false, window, cx))
    });
    assert_eq!(harness.label(tab_id(&key), cx).as_deref(), Some("untracked.txt"));
    harness.click(file_row_id(Changes, "untracked.txt"), cx);
    assert_eq!(harness.tabs(cx), std::slice::from_ref(&key));
    assert_eq!(harness.label(tab_id(&key), cx).as_deref(), Some("untracked.txt"));
}

#[gpui_kit::test]
async fn a_conflict_opens_the_file_to_edit(cx: &mut TestAppContext) {
    let repository = new_repository();
    let path = repository.path();
    write(path, "a.txt", "1\n");
    commit_all(path);
    git(path, &["checkout", "--quiet", "-b", "dev"]);
    write(path, "a.txt", "dev\n");
    commit_all(path);
    git(path, &["checkout", "--quiet", "main"]);
    write(path, "a.txt", "main\n");
    commit_all(path);
    let merge = std::process::Command::new("git")
        .current_dir(path)
        .args(["merge", "--quiet", "dev"])
        .output()
        .expect("git runs");
    assert!(!merge.status.success(), "the merge stops on the conflict");
    let harness = open_window(Some(path.to_path_buf()), cx);
    harness.wait_for(&[(ChangeGroup::Merge, "a.txt")], cx).await;

    harness.click(file_row_id(ChangeGroup::Merge, "a.txt"), cx);
    cx.run_until_parked();
    let key = harness.file_tab("a.txt");
    assert_eq!(harness.active_tab(cx), Some(key.clone()));
    assert_eq!(harness.label(tab_id(&key), cx).as_deref(), Some("a.txt (工作树)"));
    let text = harness.view.read_with(cx, |view, cx| {
        view.editors.buffers[&*harness.file_path("a.txt")]
            .buffer
            .read(cx)
            .editor()
            .map(|editor| editor.read(cx).value().to_string())
    });
    assert!(text.is_some_and(|text| text.starts_with("<<<<<<< HEAD\n")));
}

#[gpui_kit::test]
async fn a_stored_version_follows_the_repository(cx: &mut TestAppContext) {
    // worktree-diff「刷新」: the tab stays and shows the version as it is now.
    let repository = new_repository();
    let path = repository.path();
    write(path, "kept.txt", "k\n");
    commit_all(path);
    write(path, "added.txt", "one\n");
    git(path, &["add", "added.txt"]);
    let harness = open_window(Some(path.to_path_buf()), cx);
    harness.wait_for(&[(Staged, "added.txt")], cx).await;
    let key = revision("added.txt", Rev::Index);
    harness.click(file_row_id(Staged, "added.txt"), cx);
    cx.run_until_parked();

    write(path, "added.txt", "two\n");
    git(path, &["add", "added.txt"]);
    harness.press("cmd-r", cx);
    let view = harness.view.clone();
    let shown = key.clone();
    cx.wait_for(harness.handle, TIMEOUT, move |_, cx| {
        view.read(cx).editors.revisions[&shown]
            .read(cx)
            .editor()
            .is_some_and(|editor| editor.read(cx).value() == "two\n")
    })
    .await;
    assert_eq!(harness.tabs(cx), [key]);
}
