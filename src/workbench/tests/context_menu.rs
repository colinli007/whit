//! The changes list's context menus (`source-control`「右键菜单」「右键菜单
//! 条目的行为」) and staging a conflicted file.
use super::*;
use editor_group::Rev;
use gpui_kit::test::ClickOptions;

/// Where an open context menu draws its items.
pub(super) const MENU: &str = "popup-menu";

impl Harness {
    pub(super) fn right_click(&self, id: SharedString, cx: &mut TestAppContext) {
        self.update(cx, |window, cx| {
            window.render_frame(cx);
            window.click_with_options(id, ClickOptions::new().with_button(MouseButton::Right), cx);
        });
        cx.run_until_parked();
    }

    /// The open menu's items, top to bottom, with a `-` for each separator
    /// between them.
    pub(super) fn menu_items(&self, labels: &[&str], cx: &mut TestAppContext) -> Vec<String> {
        let mut tops: Vec<(Pixels, String)> = self.update(cx, |window, cx| {
            window.render_frame(cx);
            let menu = window.within(MENU);
            labels
                .iter()
                .filter_map(|label| {
                    menu.try_find_by_label(label)
                        .map(|item| (item.bounds().origin.y, (*label).to_owned()))
                })
                .collect()
        });
        tops.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
        // Items sit 26 pixels apart; a separator adds its own height.
        let mut items = Vec::new();
        for (ix, (top, label)) in tops.iter().enumerate() {
            if ix > 0 && *top - tops[ix - 1].0 > px(30.) {
                items.push("-".to_owned());
            }
            items.push(label.clone());
        }
        items
    }

    pub(super) fn choose_from_menu(&self, label: &str, cx: &mut TestAppContext) {
        self.update(cx, |window, cx| {
            window.render_frame(cx);
            let target = window.within(MENU).find_by_label(label);
            let id = target.path().last().cloned().expect("item id");
            window.click(id, cx);
        });
        cx.run_until_parked();
    }
}

const FILE_ITEMS: &[&str] = &[
    "打开更改",
    "打开文件",
    "打开文件 (HEAD)",
    "放弃更改",
    "暂存更改",
    "取消暂存更改",
    "添加到 .gitignore",
    "在查找器中显示",
    "在资源管理器视图中显示",
];

const GROUP_ITEMS: &[&str] = &["放弃所有更改", "暂存所有更改", "取消暂存所有更改"];

#[gpui_kit::test]
async fn each_group_has_its_menus(cx: &mut TestAppContext) {
    let repository = repository_with_changes(&["a.txt", "s.txt"]);
    git(repository.path(), &["add", "s.txt"]);
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.wait_for(&[(Staged, "s.txt"), (Changes, "a.txt")], cx).await;

    harness.right_click(file_row_id(Changes, "a.txt"), cx);
    assert_eq!(
        harness.menu_items(FILE_ITEMS, cx),
        [
            "打开更改",
            "打开文件",
            "打开文件 (HEAD)",
            "-",
            "放弃更改",
            "暂存更改",
            "添加到 .gitignore",
            "-",
            "在查找器中显示",
            "在资源管理器视图中显示",
        ]
    );
    harness.press("escape", cx);

    harness.right_click(file_row_id(Staged, "s.txt"), cx);
    assert_eq!(
        harness.menu_items(FILE_ITEMS, cx),
        [
            "打开更改",
            "打开文件",
            "打开文件 (HEAD)",
            "-",
            "取消暂存更改",
            "-",
            "在查找器中显示",
            "在资源管理器视图中显示",
        ]
    );
    harness.press("escape", cx);

    harness.right_click("scm-group-staged".into(), cx);
    assert_eq!(harness.menu_items(GROUP_ITEMS, cx), ["取消暂存所有更改"]);
    harness.press("escape", cx);
    harness.right_click("scm-group-changes".into(), cx);
    assert_eq!(harness.menu_items(GROUP_ITEMS, cx), ["放弃所有更改", "暂存所有更改"]);
}

#[gpui_kit::test]
async fn a_conflicted_file_has_its_menu_and_asks_before_staging(cx: &mut TestAppContext) {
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
    let merged = std::process::Command::new("git")
        .current_dir(path)
        .args(["merge", "--quiet", "dev"])
        .output()
        .expect("git runs");
    assert!(!merged.status.success(), "the merge stops on the conflict");
    let harness = open_window(Some(path.to_path_buf()), cx);
    harness.wait_for(&[(ChangeGroup::Merge, "a.txt")], cx).await;

    harness.right_click(file_row_id(ChangeGroup::Merge, "a.txt"), cx);
    assert_eq!(
        harness.menu_items(FILE_ITEMS, cx),
        ["打开文件", "-", "暂存更改", "-", "在查找器中显示", "在资源管理器视图中显示"]
    );
    harness.press("escape", cx);

    // 「暂存仍有冲突标记的文件」: canceled, nothing is staged.
    harness.click_row_action(file_row_id(ChangeGroup::Merge, "a.txt"), "stage-merge-a.txt", cx);
    cx.run_until_parked();
    let (message, _) = cx.pending_prompt().expect("a confirmation");
    assert_eq!(message, "确定要暂存含有合并冲突的 a.txt 吗?");
    cx.simulate_prompt_answer("取消");
    cx.run_until_parked();
    harness.wait_for(&[(ChangeGroup::Merge, "a.txt")], cx).await;

    // 「冲突已解决的文件」: no question.
    write(path, "a.txt", "both\n");
    harness.click_row_action(file_row_id(ChangeGroup::Merge, "a.txt"), "stage-merge-a.txt", cx);
    cx.run_until_parked();
    assert!(!cx.has_pending_prompt());
    harness.wait_until_idle(cx).await;
    harness.wait_for(&[(Staged, "a.txt")], cx).await;
}

#[gpui_kit::test]
async fn the_menu_acts_on_the_row_or_its_selection(cx: &mut TestAppContext) {
    // 「右键选区外的行」.
    let repository = repository_with_changes(&["a.txt", "c.txt", "d.txt"]);
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness
        .wait_for(&[(Changes, "a.txt"), (Changes, "c.txt"), (Changes, "d.txt")], cx)
        .await;
    harness.click(file_row_id(Changes, "a.txt"), cx);
    harness.update(cx, |window, cx| {
        window.render_frame(cx);
        window.click_with_modifiers(file_row_id(Changes, "c.txt"), Modifiers::command(), cx);
    });
    cx.run_until_parked();

    harness.right_click(file_row_id(Changes, "d.txt"), cx);
    harness.choose_from_menu("暂存更改", cx);
    harness.wait_until_idle(cx).await;
    harness
        .wait_for(&[(Staged, "d.txt"), (Changes, "a.txt"), (Changes, "c.txt")], cx)
        .await;

    // Within the selection, the whole of it.
    harness.click(file_row_id(Changes, "a.txt"), cx);
    harness.update(cx, |window, cx| {
        window.render_frame(cx);
        window.click_with_modifiers(file_row_id(Changes, "c.txt"), Modifiers::command(), cx);
    });
    cx.run_until_parked();
    harness.right_click(file_row_id(Changes, "c.txt"), cx);
    harness.choose_from_menu("暂存更改", cx);
    harness.wait_until_idle(cx).await;
    harness
        .wait_for(&[(Staged, "a.txt"), (Staged, "c.txt"), (Staged, "d.txt")], cx)
        .await;
}

#[gpui_kit::test]
async fn the_head_version_opens_or_is_not_there(cx: &mut TestAppContext) {
    let repository = repository_with_changes(&["a.txt"]);
    write(repository.path(), "new.txt", "n\n");
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.wait_for(&[(Changes, "a.txt"), (Changes, "new.txt")], cx).await;

    // 「打开 HEAD 版本」: 更改's left side, the index, titled (HEAD).
    harness.right_click(file_row_id(Changes, "a.txt"), cx);
    harness.choose_from_menu("打开文件 (HEAD)", cx);
    let key = TabKey::Revision {
        path: "a.txt".into(),
        rev: Rev::Index,
    };
    assert_eq!(harness.active_tab(cx), Some(key.clone()));
    assert_eq!(harness.label(tab_id(&key), cx).as_deref(), Some("a.txt (HEAD)"));
    let text = harness.view.read_with(cx, |view, cx| {
        view.editors.revisions[&key]
            .read(cx)
            .editor()
            .map(|editor| editor.read(cx).value().to_string())
    });
    assert_eq!(text.as_deref(), Some("before\n"));

    // 「未跟踪文件的 HEAD 版本」.
    harness.right_click(file_row_id(Changes, "new.txt"), cx);
    harness.choose_from_menu("打开文件 (HEAD)", cx);
    assert_eq!(harness.notification_count(cx), 1);
    assert_eq!(harness.tabs(cx), [key]);
}

#[gpui_kit::test]
async fn adding_to_gitignore_hides_the_file(cx: &mut TestAppContext) {
    // 「添加到 .gitignore」.
    let repository = repository_with_changes(&["a.txt"]);
    let path = repository.path();
    write(path, "debug.log", "d\n");
    let harness = open_window(Some(path.to_path_buf()), cx);
    harness.wait_for(&[(Changes, "a.txt"), (Changes, "debug.log")], cx).await;

    harness.right_click(file_row_id(Changes, "debug.log"), cx);
    harness.choose_from_menu("添加到 .gitignore", cx);
    harness.wait_until_idle(cx).await;
    harness.wait_for(&[(Changes, ".gitignore"), (Changes, "a.txt")], cx).await;
    assert_eq!(std::fs::read_to_string(path.join(".gitignore")).unwrap(), "debug.log\n");
    // VS Code shows the file it wrote.
    assert_eq!(harness.active_tab(cx), Some(harness.file_tab(".gitignore")));
}

#[gpui_kit::test]
async fn the_file_shows_in_the_explorer(cx: &mut TestAppContext) {
    let repository = repository_with_changes(&["src/a.txt"]);
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.wait_for(&[(Changes, "src/a.txt")], cx).await;

    harness.right_click(file_row_id(Changes, "src/a.txt"), cx);
    harness.choose_from_menu("在资源管理器视图中显示", cx);
    cx.run_until_parked();
    harness.view.read_with(cx, |view, _| {
        let repository = view.repository.as_ref().unwrap();
        assert_eq!(repository.side_view, SideView::Explorer);
        assert_eq!(repository.explorer.selected(), Some("src/a.txt"));
    });
}
