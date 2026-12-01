//! Each diff tab keeps its own view, as VS Code's diff editor keeps one per
//! input (`worktree-diff`「diff 的打开位置与视图状态」「内容变化时原地更新」).
use super::*;
use gpui_kit::component::diff::{DiffLinePosition, DiffRevealPosition, DiffState};

/// `count` lines, `line N`, with the lines in `changed` changed.
pub(super) fn lines(count: usize, changed: &[usize]) -> String {
    (1..=count)
        .map(|line| {
            if changed.contains(&line) {
                format!("changed {line}\n")
            } else {
                format!("line {line}\n")
            }
        })
        .collect()
}

/// A repository whose files, `count` lines each, change the given lines.
pub(super) fn repository(files: &[(&str, usize, &[usize])]) -> TempDir {
    let repository = new_repository();
    let path = repository.path();
    for (name, count, _) in files {
        write(path, name, lines(*count, &[]));
    }
    commit_all(path);
    for (name, count, changed) in files {
        write(path, name, lines(*count, changed));
    }
    repository
}

impl Harness {
    pub(super) fn diff(&self, cx: &mut TestAppContext) -> Entity<DiffState> {
        self.view
            .read_with(cx, |view, _| view.editors.diff.clone())
    }

    /// Where the diff's right side is, after a frame has measured it.
    pub(super) fn diff_reveal(&self, cx: &mut TestAppContext) -> DiffRevealPosition {
        self.update(cx, |window, cx| window.render_frame(cx));
        let diff = self.diff(cx);
        cx.read(|cx| diff.read(cx).reveal_position(cx).expect("a file shown"))
    }

    /// The right side's cursor line.
    pub(super) fn cursor_line(&self, cx: &mut TestAppContext) -> usize {
        self.diff_reveal(cx).selection.0.line
    }

    pub(super) fn first_visible_line(&self, cx: &mut TestAppContext) -> usize {
        self.diff_reveal(cx).first_visible_line
    }

    /// Scrolls the diff so the right side's `line` is at the top.
    pub(super) fn scroll_diff_to(&self, line: usize, path: &str, cx: &mut TestAppContext) {
        let diff = self.diff(cx);
        diff.update(cx, |diff, cx| {
            diff.scroll_to_line(DiffLinePosition::new(path, DiffSide::Modified, line), cx)
        });
        assert_eq!(self.first_visible_line(cx), line);
    }

    /// Opens a diff tab that stays, not a preview.
    pub(super) fn open_diff_tab(&self, path: &str, cx: &mut TestAppContext) {
        let view = self.view.clone();
        self.update(cx, |window, cx| {
            view.update(cx, |view, cx| {
                view.open_tab(diff_tab(Changes, path), OpenAs::Open, window, cx)
            })
        });
        cx.run_until_parked();
    }

    /// Writes `content` to `name` and waits for the diff to show it.
    pub(super) async fn change_file(&self, root: &Path, name: &str, content: &str, cx: &mut TestAppContext) {
        // The first line is new: the patch shows it once read.
        let added = format!("+{}", content.lines().next().unwrap_or_default());
        write(root, name, content);
        self.refresh(cx);
        let view = self.view.clone();
        let name = name.to_owned();
        cx.wait_for(self.handle, TIMEOUT, move |_, cx| {
            view.read(cx)
                .repository
                .as_ref()
                .and_then(|repository| repository.file(Changes, &name))
                .is_some_and(|changed| changed.patch.contains(&added))
        })
        .await;
        cx.run_until_parked();
    }
}

#[gpui_kit::test]
async fn a_diff_opens_on_its_first_change_in_the_middle(cx: &mut TestAppContext) {
    let repository = repository(&[("a.txt", 300, &[120, 121, 122])]);
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.wait_for(&[(Changes, "a.txt")], cx).await;
    harness.click(file_row_id(Changes, "a.txt"), cx);
    assert_eq!(harness.cursor_line(cx), 120);
    let top = harness.first_visible_line(cx);
    // Centered: lines above it, and it is not at the top.
    assert!(top > 100 && top < 120, "the top is line {top}");
}

#[gpui_kit::test]
async fn a_diff_without_changes_stays_at_the_top(cx: &mut TestAppContext) {
    let repository = new_repository();
    let path = repository.path();
    write(path, "run.sh", lines(80, &[]));
    commit_all(path);
    // Only the mode changes: no line differs.
    let file = path.join("run.sh");
    let mut permissions = std::fs::metadata(&file).unwrap().permissions();
    std::os::unix::fs::PermissionsExt::set_mode(&mut permissions, 0o755);
    std::fs::set_permissions(&file, permissions).unwrap();
    let harness = open_window(Some(path.to_path_buf()), cx);
    harness.wait_for(&[(Changes, "run.sh")], cx).await;
    harness.click(file_row_id(Changes, "run.sh"), cx);
    let diff = harness.diff(cx);
    cx.read(|cx| assert!(!diff.read(cx).has_changes()));
    assert_eq!(harness.first_visible_line(cx), 1);
}

#[gpui_kit::test]
async fn switching_tabs_brings_each_diff_back_where_it_was(cx: &mut TestAppContext) {
    let repository = repository(&[("a.txt", 400, &[10]), ("b.txt", 400, &[200])]);
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.wait_for(&[(Changes, "a.txt"), (Changes, "b.txt")], cx).await;
    harness.open_diff_tab("a.txt", cx);
    harness.scroll_diff_to(300, "a.txt", cx);

    harness.open_diff_tab("b.txt", cx);
    assert_eq!(harness.cursor_line(cx), 200, "b opens on its first change");
    harness.click(tab_id(&diff_tab(Changes, "a.txt")), cx);
    assert_eq!(harness.first_visible_line(cx), 300, "a is back where it was");
}

#[gpui_kit::test]
async fn a_replaced_preview_opens_again_on_its_first_change(cx: &mut TestAppContext) {
    let repository = repository(&[("a.txt", 400, &[150]), ("b.txt", 40, &[5])]);
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    // Only previews replace each other (`worktree-diff`「连续单击替换预览」).
    harness.enable_previews(cx);
    harness.wait_for(&[(Changes, "a.txt"), (Changes, "b.txt")], cx).await;
    harness.click(file_row_id(Changes, "a.txt"), cx);
    harness.scroll_diff_to(300, "a.txt", cx);
    harness.click(file_row_id(Changes, "b.txt"), cx);
    assert_eq!(harness.tabs(cx), [diff_tab(Changes, "b.txt")], "the preview was replaced");
    harness.click(file_row_id(Changes, "a.txt"), cx);
    assert_eq!(harness.cursor_line(cx), 150);
    assert!(harness.first_visible_line(cx) < 150);
}

#[gpui_kit::test]
async fn the_shown_diff_updates_in_place(cx: &mut TestAppContext) {
    let repository = repository(&[("a.txt", 300, &[210])]);
    let root = repository.path();
    let harness = open_window(Some(root.to_path_buf()), cx);
    harness.wait_for(&[(Changes, "a.txt")], cx).await;
    harness.click(file_row_id(Changes, "a.txt"), cx);
    assert_eq!(harness.cursor_line(cx), 210);
    harness.scroll_diff_to(200, "a.txt", cx);

    let content = format!("new 1\nnew 2\n{}", lines(300, &[210]));
    harness.change_file(root, "a.txt", &content, cx).await;
    assert_eq!(harness.first_visible_line(cx), 202, "the same line at the top");
    assert_eq!(harness.cursor_line(cx), 212);
}

#[gpui_kit::test]
async fn staging_leaves_the_viewport_where_it_was(cx: &mut TestAppContext) {
    let repository = repository(&[("a.txt", 400, &[350])]);
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.wait_for(&[(Changes, "a.txt")], cx).await;
    harness.click(file_row_id(Changes, "a.txt"), cx);
    harness.scroll_diff_to(300, "a.txt", cx);

    harness.click_row_action(file_row_id(Changes, "a.txt"), "stage-changes-a.txt", cx);
    harness.wait_until_idle(cx).await;
    harness.wait_for(&[(Staged, "a.txt")], cx).await;
    let diff = harness.diff(cx);
    cx.read(|cx| assert!(!diff.read(cx).has_changes(), "both sides the same now"));
    assert_eq!(harness.first_visible_line(cx), 300);
}

#[gpui_kit::test]
async fn a_diff_changed_while_away_comes_back_on_its_text(cx: &mut TestAppContext) {
    let repository = repository(&[("a.txt", 300, &[250]), ("b.txt", 40, &[5])]);
    let root = repository.path();
    let harness = open_window(Some(root.to_path_buf()), cx);
    harness.wait_for(&[(Changes, "a.txt"), (Changes, "b.txt")], cx).await;
    harness.open_diff_tab("a.txt", cx);
    harness.scroll_diff_to(200, "a.txt", cx);
    harness.open_diff_tab("b.txt", cx);

    let content = format!("new 1\nnew 2\n{}", lines(300, &[250]));
    harness.change_file(root, "a.txt", &content, cx).await;
    harness.click(tab_id(&diff_tab(Changes, "a.txt")), cx);
    assert_eq!(harness.first_visible_line(cx), 202);
}
