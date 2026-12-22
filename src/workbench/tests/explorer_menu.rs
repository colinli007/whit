//! The explorer's context menu, its path keys and comparing two files
//! (`explorer`「资源管理器的右键菜单」「比较文件」「复制路径与 在 Finder 中显示」,
//! `file-editor`「多标签」's comparison tab).
use super::*;
use crate::watcher::{Batch, Change};
use explorer_panel::{explorer_row_id, explorer_segment_id};
use tab_actions::RevealedInFinder;

const ITEMS: &[&str] = &[
    "新建文件...",
    "新建文件夹...",
    "在 Finder 中显示",
    "与已选项目进行比较",
    "选择以进行比较",
    "在文件夹中查找...",
    "复制路径",
    "复制相对路径",
];

fn compare_tab(left: &str, right: &str) -> TabKey {
    TabKey::Compare {
        left: left.to_owned().into(),
        right: right.to_owned().into(),
    }
}

impl Harness {
    /// The two sides the diff shows.
    fn diff_sides(&self, cx: &mut TestAppContext) -> (String, String) {
        let diff = self.view.read_with(cx, |view, _| view.editors.diff.clone());
        cx.read(|cx| {
            let file = &diff.read(cx).files()[0];
            (
                file.source(DiffSide::Original).to_owned(),
                file.source(DiffSide::Modified).to_owned(),
            )
        })
    }

    fn explorer_menu(&self, path: &str, cx: &mut TestAppContext) -> Vec<String> {
        self.right_click(explorer_row_id(path), cx);
        self.menu_items(ITEMS, cx)
    }
}

/// A repository with `a.rs` and `b.rs` side by side, and `src` holding
/// `main.rs` and `git/read.rs`.
fn files() -> TempDir {
    let repository = new_repository();
    let path = repository.path();
    write(path, "a.rs", "one\ntwo\n");
    write(path, "b.rs", "one\nthree\n");
    write(path, "README.md", "readme\n");
    write(path, "src/main.rs", "fn main() {}\n");
    write(path, "src/git/read.rs", "// read\n");
    commit_all(path);
    repository
}

async fn explorer_on(repository: &TempDir, cx: &mut TestAppContext) -> Harness {
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.wait_for(&[], cx).await;
    harness.click("activity-explorer", cx);
    cx.run_until_parked();
    harness
}

/// `explorer`「文件的右键菜单」「文件夹的右键菜单」.
#[gpui_kit::test]
async fn files_and_folders_have_their_menus(cx: &mut TestAppContext) {
    let repository = files();
    let harness = explorer_on(&repository, cx).await;
    harness.click(explorer_row_id("src"), cx);
    cx.run_until_parked();

    assert_eq!(
        harness.explorer_menu("src/main.rs", cx),
        ["在 Finder 中显示", "-", "选择以进行比较", "-", "复制路径", "复制相对路径"]
    );
    assert_eq!(harness.explorer_selected(cx).as_deref(), Some("src/main.rs"));
    harness.press("escape", cx);
    cx.run_until_parked();

    assert_eq!(
        harness.explorer_menu("src", cx),
        ["新建文件...", "新建文件夹...", "在 Finder 中显示", "-", "在文件夹中查找...", "-", "复制路径", "复制相对路径"]
    );
    assert_eq!(harness.explorer_selected(cx).as_deref(), Some("src"));
}

/// `explorer`「复制相对路径」, 「复制路径」 and 「在 Finder 中显示」 from the menu.
#[gpui_kit::test]
async fn the_menu_copies_and_reveals(cx: &mut TestAppContext) {
    let repository = files();
    let harness = explorer_on(&repository, cx).await;
    harness.click(explorer_row_id("src"), cx);
    cx.run_until_parked();
    harness.click(explorer_row_id("src/git"), cx);
    cx.run_until_parked();

    harness.explorer_menu("src/git/read.rs", cx);
    harness.choose_from_menu("复制相对路径", cx);
    assert_eq!(harness.clipboard(cx).as_deref(), Some("src/git/read.rs"));

    harness.explorer_menu("src/git/read.rs", cx);
    harness.choose_from_menu("复制路径", cx);
    let absolute = harness.file_path("src/git/read.rs");
    assert_eq!(harness.clipboard(cx).as_deref(), absolute.to_str());

    harness.explorer_menu("src/git", cx);
    harness.choose_from_menu("在 Finder 中显示", cx);
    let revealed = cx.update(|cx| cx.default_global::<RevealedInFinder>().0.clone());
    assert_eq!(revealed, [harness.file_path("src/git").to_path_buf()]);
}

/// `explorer`「点击中间一段」: the menu acts on the segment right-clicked; off
/// the segments, on the last one.
#[gpui_kit::test]
async fn a_chain_row_menu_acts_on_its_segment(cx: &mut TestAppContext) {
    let repository = new_repository();
    write(repository.path(), "src/main/java/App.java", "class App {}\n");
    commit_all(repository.path());
    let harness = explorer_on(&repository, cx).await;
    // The root's one folder came with its chain: already one row.
    assert_eq!(harness.explorer_rows(cx), ["src/main/java"]);

    harness.right_click(explorer_segment_id("src/main"), cx);
    harness.choose_from_menu("复制相对路径", cx);
    assert_eq!(harness.clipboard(cx).as_deref(), Some("src/main"));

    harness.right_click(explorer_row_id("src/main/java"), cx);
    harness.choose_from_menu("复制相对路径", cx);
    assert_eq!(harness.clipboard(cx).as_deref(), Some("src/main/java"));
}

/// `explorer`「在文件树中复制相对路径」「在编辑器中复制路径」, and ⌥⌘R.
#[gpui_kit::test]
async fn the_path_keys_follow_the_keyboard(cx: &mut TestAppContext) {
    let repository = files();
    let harness = explorer_on(&repository, cx).await;
    harness.click(explorer_row_id("README.md"), cx);
    cx.run_until_parked();
    harness.key("alt-shift-cmd-c", cx);
    assert_eq!(harness.clipboard(cx).as_deref(), Some("README.md"));
    harness.key("alt-cmd-r", cx);
    let revealed = cx.update(|cx| cx.default_global::<RevealedInFinder>().0.clone());
    assert_eq!(revealed, [harness.file_path("README.md").to_path_buf()]);

    // In the editor, ⌥⌘C types; the ⌘K chord copies the tab's file.
    harness.update(cx, |window, cx| {
        window.render_frame(cx);
        window.double_click(explorer_row_id("a.rs"), cx);
    });
    cx.run_until_parked();
    assert!(!harness.explorer_focused(cx));
    harness.key("cmd-k", cx);
    harness.key("alt-cmd-c", cx);
    let absolute = harness.file_path("a.rs");
    assert_eq!(harness.clipboard(cx).as_deref(), absolute.to_str());
}

/// `explorer`「比较两个文件」「比较的文件被修改」, `file-editor`「比较标签不重复」.
#[gpui_kit::test]
async fn two_files_compare_in_a_tab(cx: &mut TestAppContext) {
    let repository = files();
    let harness = explorer_on(&repository, cx).await;

    harness.explorer_menu("a.rs", cx);
    harness.choose_from_menu("选择以进行比较", cx);
    assert_eq!(
        harness.explorer_menu("b.rs", cx),
        ["在 Finder 中显示", "-", "与已选项目进行比较", "选择以进行比较", "-", "复制路径", "复制相对路径"]
    );
    harness.choose_from_menu("与已选项目进行比较", cx);
    cx.run_until_parked();
    let compare = compare_tab("a.rs", "b.rs");
    assert_eq!(harness.active_tab(cx), Some(compare.clone()));
    assert!(!harness.is_preview(&compare, cx));
    assert_eq!(harness.diff_sides(cx), ("one\ntwo\n".into(), "one\nthree\n".into()));
    let (title, tooltip) = harness.view.read_with(cx, |view, cx| {
        (view.tab_label(&compare, cx).title, view.tab_path(&compare))
    });
    assert_eq!(title.as_ref(), "a.rs ↔ b.rs");
    assert_eq!(tooltip.as_ref(), "a.rs ↔ b.rs");
    // The comparison's right side is the file the explorer shows.
    assert_eq!(harness.explorer_selected(cx).as_deref(), Some("b.rs"));

    // Changed on disk, it is read again.
    write(repository.path(), "b.rs", "one\nfour\n");
    let batch = Batch {
        changes: [Change::Worktree("b.rs".into())].into(),
        rescan: false,
    };
    let view = harness.view.clone();
    harness.update(cx, |window, cx| view.update(cx, |view, cx| view.files_changed(&batch, window, cx)));
    cx.run_until_parked();
    assert_eq!(harness.diff_sides(cx).1, "one\nfour\n");

    // Again from elsewhere: the same tab.
    harness.click(explorer_row_id("README.md"), cx);
    cx.run_until_parked();
    let tabs = harness.tabs(cx).len();
    harness.explorer_menu("b.rs", cx);
    harness.choose_from_menu("与已选项目进行比较", cx);
    cx.run_until_parked();
    assert_eq!(harness.tabs(cx).len(), tabs);
    assert_eq!(harness.active_tab(cx), Some(compare));
}

/// Two files the same: every line unchanged on both sides.
#[gpui_kit::test]
async fn files_alike_compare_unchanged(cx: &mut TestAppContext) {
    let repository = files();
    write(repository.path(), "c.rs", "one\ntwo\n");
    commit_all(repository.path());
    let harness = explorer_on(&repository, cx).await;
    harness.explorer_menu("a.rs", cx);
    harness.choose_from_menu("选择以进行比较", cx);
    harness.explorer_menu("c.rs", cx);
    harness.choose_from_menu("与已选项目进行比较", cx);
    cx.run_until_parked();
    assert_eq!(harness.diff_sides(cx), ("one\ntwo\n".into(), "one\ntwo\n".into()));
}

/// `diffEditor.ignoreTrimWhitespace` holds for a comparison as for a diff:
/// lines apart only in leading or trailing whitespace are unchanged, each
/// side still showing its own text.
#[gpui_kit::test]
async fn a_comparison_ignores_trim_whitespace_when_set(cx: &mut TestAppContext) {
    let repository = files();
    write(repository.path(), "a.rs", "one\n  two\n");
    write(repository.path(), "b.rs", "one\ntwo  \n");
    commit_all(repository.path());
    let harness = explorer_on(&repository, cx).await;
    harness.write_settings(r#"{ "diffEditor.ignoreTrimWhitespace": true }"#, cx);
    harness.explorer_menu("a.rs", cx);
    harness.choose_from_menu("选择以进行比较", cx);
    harness.explorer_menu("b.rs", cx);
    harness.choose_from_menu("与已选项目进行比较", cx);
    cx.run_until_parked();
    let diff = harness.view.read_with(cx, |view, _| view.editors.diff.clone());
    assert!(cx.read(|cx| !diff.read(cx).has_changes()));
    assert_eq!(harness.diff_sides(cx), ("one\n  two\n".into(), "one\ntwo  \n".into()));

    harness.write_settings(r#"{ "diffEditor.ignoreTrimWhitespace": false }"#, cx);
    assert!(cx.read(|cx| diff.read(cx).has_changes()));
}
