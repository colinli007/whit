//! Blame in the editor (`git-blame`): which tabs take it, what each line
//! shows as it is edited and committed, and that the cursor runs no git.
use gpui_kit::component::input::{EditorState, Position, RopeExt as _};

use super::*;
use crate::workbench::git_blame::{GitBlame, LineBlame};

fn head(path: &Path) -> String {
    git_output(path, &["rev-parse", "HEAD"]).trim().to_owned()
}

fn commit(path: &Path, message: &str) -> String {
    git(path, &["add", "--all"]);
    git(path, &["commit", "--quiet", "--message", message]);
    head(path)
}

/// `a.txt` committed in "first", then its second and fourth lines changed
/// in "second".
struct Blamed {
    repository: TempDir,
    harness: Harness,
    first: String,
    second: String,
}

async fn blamed(cx: &mut TestAppContext) -> Blamed {
    let repository = new_repository();
    let path = repository.path();
    write(path, "a.txt", "one\ntwo\nthree\nfour\nfive\n");
    let first = commit(path, "first");
    write(path, "a.txt", "one\nTWO\nthree\nFOUR\nfive\n");
    let second = commit(path, "second");
    let harness = open_window(Some(path.to_path_buf()), cx);
    harness.wait_for(&[], cx).await;
    Blamed {
        repository,
        harness,
        first,
        second,
    }
}

impl Harness {
    fn blame(&self, cx: &mut TestAppContext) -> Option<Entity<GitBlame>> {
        self.view.read_with(cx, |view, _| {
            Some(view.repository.as_ref()?.blame.as_ref()?.blame.clone())
        })
    }

    fn editor(&self, cx: &mut TestAppContext) -> Entity<EditorState> {
        self.blame(cx).expect("blame").read_with(cx, |blame, _| blame.editor().clone())
    }

    /// Moves the only cursor to the start of `row`.
    fn move_to(&self, row: u32, cx: &mut TestAppContext) {
        let editor = self.editor(cx);
        self.update(cx, |window, cx| {
            editor.update(cx, |editor, cx| {
                editor.set_cursor_position(Position::new(row, 0), window, cx)
            })
        });
        cx.run_until_parked();
    }

    fn primary(&self, cx: &mut TestAppContext) -> Option<LineBlame> {
        let blame = self.blame(cx)?;
        cx.read(|cx| blame.read(cx).primary(cx))
    }

    /// The line-end text drawn after `row`, if any.
    fn line_end(&self, row: usize, cx: &mut TestAppContext) -> Option<String> {
        self.update(cx, |window, cx| {
            window.render_frame(cx);
            window
                .try_find(("blame-line-end", row))
                .and_then(|element| element.label().map(str::to_owned))
        })
    }

    /// Types where the cursor is, then lets the lines be mapped again.
    fn type_in_editor(&self, text: &str, cx: &mut TestAppContext) {
        self.update(cx, |window, cx| {
            window.render_frame(cx);
            window.input(text, cx);
        });
        settle(cx);
    }

    fn blame_reads(&self, cx: &mut TestAppContext) -> usize {
        self.view.read_with(cx, |view, cx| {
            view.repository.as_ref().expect("repository").blame_store.read(cx).blame_reads
        })
    }
}

/// Past the pause after typing that maps the lines again.
fn settle(cx: &mut TestAppContext) {
    cx.executor().advance_clock(Duration::from_millis(200));
    cx.run_until_parked();
}

fn hash(line: Option<LineBlame>) -> Option<String> {
    match line? {
        LineBlame::Commit(commit) => Some(commit.hash.clone()),
        _ => None,
    }
}

#[gpui_kit::test]
async fn each_line_shows_the_commit_that_last_changed_it(cx: &mut TestAppContext) {
    let Blamed { repository: _repository, harness, first, second } = blamed(cx).await;
    harness.open_file("a.txt", cx);

    // A file opens with its cursor at the start: nothing until it moves.
    assert_eq!(harness.primary(cx), None);
    assert_eq!(harness.line_end(0, cx), None);

    harness.move_to(1, cx);
    assert_eq!(hash(harness.primary(cx)), Some(second.clone()));
    assert_eq!(harness.line_end(1, cx).as_deref(), Some("second, Test (现在)"));
    harness.move_to(2, cx);
    assert_eq!(hash(harness.primary(cx)), Some(first));
    assert_eq!(harness.line_end(1, cx), None, "only the cursor's line");
    // Back at the start after moving, the first line shows too.
    harness.move_to(0, cx);
    assert!(harness.line_end(0, cx).is_some());
}

#[gpui_kit::test]
async fn edits_above_keep_the_lines_matched(cx: &mut TestAppContext) {
    let Blamed { repository: _repository, harness, second, .. } = blamed(cx).await;
    harness.open_file("a.txt", cx);
    harness.type_in_editor("x\ny\n", cx);
    harness.move_to(3, cx);
    assert_eq!(
        hash(harness.primary(cx)),
        Some(second),
        "the old second line, two lines down"
    );
}

#[gpui_kit::test]
async fn an_edited_line_waits_for_the_cursor_to_move(cx: &mut TestAppContext) {
    let Blamed { repository: _repository, harness, .. } = blamed(cx).await;
    harness.open_file("a.txt", cx);
    harness.move_to(2, cx);
    harness.type_in_editor("changed ", cx);
    assert_eq!(harness.primary(cx), None, "not while typing on it");
    assert_eq!(harness.line_end(2, cx), None);

    harness.move_to(3, cx);
    harness.move_to(2, cx);
    assert_eq!(harness.primary(cx), Some(LineBlame::Uncommitted));
    assert_eq!(harness.line_end(2, cx).as_deref(), Some("尚未提交"));
}

#[gpui_kit::test]
async fn a_staged_line_says_so(cx: &mut TestAppContext) {
    let Blamed { repository, harness, .. } = blamed(cx).await;
    let path = repository.path();
    write(path, "a.txt", "one\nTWO\nstaged\nFOUR\nfive\n");
    git(path, &["add", "a.txt"]);
    harness.press("cmd-r", cx);
    harness.wait_for(&[(Staged, "a.txt")], cx).await;
    harness.open_file("a.txt", cx);
    harness.move_to(2, cx);
    assert_eq!(harness.primary(cx), Some(LineBlame::Staged));
    assert_eq!(harness.line_end(2, cx).as_deref(), Some("尚未提交(暂存)"));
}

#[gpui_kit::test]
async fn committing_the_line_updates_it(cx: &mut TestAppContext) {
    let Blamed { repository, harness, .. } = blamed(cx).await;
    let path = repository.path();
    write(path, "a.txt", "one\nTWO\nthree\nFOUR\nnew five\n");
    harness.press("cmd-r", cx);
    harness.wait_for(&[(Changes, "a.txt")], cx).await;
    harness.open_file("a.txt", cx);
    harness.move_to(4, cx);
    assert_eq!(harness.primary(cx), Some(LineBlame::Uncommitted));

    let third = commit(path, "third");
    harness.press("cmd-r", cx);
    harness.wait_for(&[], cx).await;
    cx.run_until_parked();
    assert_eq!(hash(harness.primary(cx)), Some(third));
}

#[gpui_kit::test]
async fn ignoring_whitespace_skips_an_indentation_commit(cx: &mut TestAppContext) {
    let repository = new_repository();
    let path = repository.path();
    write(path, "a.rs", "fn a() {\nx();\n}\n");
    let content = commit(path, "content");
    write(path, "a.rs", "fn a() {\n    x();\n}\n");
    let indent = commit(path, "indent");
    let harness = open_window(Some(path.to_path_buf()), cx);
    harness.wait_for(&[], cx).await;
    harness.open_file("a.rs", cx);
    harness.move_to(1, cx);
    assert_eq!(hash(harness.primary(cx)), Some(indent));

    harness.write_settings(r#"{ "git.blame.ignoreWhitespace": true }"#, cx);
    cx.run_until_parked();
    assert_eq!(hash(harness.primary(cx)), Some(content));
}

#[gpui_kit::test]
async fn every_cursor_line_shows_and_the_status_bar_takes_the_main_one(cx: &mut TestAppContext) {
    let Blamed { repository: _repository, harness, first, .. } = blamed(cx).await;
    harness.open_file("a.txt", cx);
    let editor = harness.editor(cx);
    let (one, three) = cx.read(|cx| {
        let text = editor.read(cx).text().clone();
        (
            text.position_to_offset(&Position::new(1, 0)),
            text.position_to_offset(&Position::new(3, 0)),
        )
    });
    harness.update(cx, |_, cx| {
        editor.update(cx, |editor, cx| {
            editor.set_selected_range(one..one, cx);
            editor.add_selection(three..three, cx);
        })
    });
    cx.run_until_parked();
    assert_eq!(harness.line_end(1, cx).as_deref(), Some("second, Test (现在)"));
    assert_eq!(harness.line_end(3, cx).as_deref(), Some("second, Test (现在)"));
    assert_eq!(harness.line_end(2, cx), None);
    let main_row = cx.read(|cx| {
        let editor = editor.read(cx);
        editor.text().offset_to_position(editor.cursor()).line
    });
    assert!([1, 3].contains(&main_row));
    assert_ne!(hash(harness.primary(cx)), Some(first));
}

#[gpui_kit::test]
async fn only_files_git_tracks_take_blame(cx: &mut TestAppContext) {
    let Blamed { repository, harness, .. } = blamed(cx).await;
    let path = repository.path();
    write(path, "new.txt", "new\n");
    write(path, "b.txt", "b\n");
    harness.press("cmd-r", cx);
    harness.wait_for(&[(Changes, "b.txt"), (Changes, "new.txt")], cx).await;

    harness.open_file("new.txt", cx);
    assert!(harness.blame(cx).is_none(), "untracked");

    let outside = tempfile::tempdir().expect("temporary directory");
    write(outside.path(), "out.txt", "out\n");
    let view = harness.view.clone();
    let key = TabKey::File(outside.path().join("out.txt").into());
    harness.update(cx, |window, cx| {
        view.update(cx, |view, cx| view.open_tab(key, false, window, cx))
    });
    cx.run_until_parked();
    assert!(harness.blame(cx).is_none(), "outside the repository");

    harness.open_file("a.txt", cx);
    assert!(harness.blame(cx).is_some());
    let view = harness.view.clone();
    harness.update(cx, |window, cx| {
        view.update(cx, |view, cx| view.open_tab(diff_tab(Changes, "b.txt"), false, window, cx))
    });
    cx.run_until_parked();
    assert!(harness.blame(cx).is_none(), "a diff tab");
    harness.open_file("a.txt", cx);
    assert!(harness.blame(cx).is_some(), "back on the file");
}

#[gpui_kit::test]
async fn moving_the_cursor_reads_no_blame(cx: &mut TestAppContext) {
    let Blamed { repository, harness, .. } = blamed(cx).await;
    harness.open_file("a.txt", cx);
    harness.move_to(1, cx);
    let reads = harness.blame_reads(cx);
    assert_eq!(reads, 1);
    for row in [2, 3, 4, 0] {
        harness.move_to(row, cx);
    }
    assert_eq!(harness.blame_reads(cx), reads);

    // Another tab and back: the blame read before serves again.
    write(repository.path(), "b.txt", "b\n");
    commit(repository.path(), "b");
    harness.press("cmd-r", cx);
    harness.wait_for(&[], cx).await;
    // HEAD moved: every blame goes, and the file is read once more.
    harness.move_to(1, cx);
    assert_eq!(harness.blame_reads(cx), reads + 1);
    harness.open_file("b.txt", cx);
    harness.open_file("a.txt", cx);
    assert_eq!(harness.blame_reads(cx), reads + 2, "only b.txt was new");
}

#[gpui_kit::test]
async fn the_line_end_follows_its_settings(cx: &mut TestAppContext) {
    let Blamed { repository: _repository, harness, .. } = blamed(cx).await;
    harness.open_file("a.txt", cx);
    harness.move_to(1, cx);
    harness.write_settings(
        r#"{ "git.blame.editorDecoration.template": "${authorName} [${authorDateAgo}] • ${subject}" }"#,
        cx,
    );
    assert_eq!(harness.line_end(1, cx).as_deref(), Some("Test [现在] • second"));

    harness.write_settings(r#"{ "git.blame.editorDecoration.enabled": false }"#, cx);
    assert_eq!(harness.line_end(1, cx), None);
    assert!(harness.primary(cx).is_some(), "the status bar keeps it");

    harness.write_settings(
        r#"{ "git.blame.editorDecoration.enabled": false, "git.blame.statusBarItem.enabled": false }"#,
        cx,
    );
    assert!(harness.blame(cx).is_none(), "both off: no blame at all");
}

impl Harness {
    /// Puts the pointer on `id` and lets `wait` pass, as a hover delay does.
    fn hover_for(&self, id: impl Into<ElementId>, wait: Duration, cx: &mut TestAppContext) {
        let id = id.into();
        self.update(cx, |window, cx| {
            window.render_frame(cx);
            window.hover(id, cx);
        });
        cx.executor().advance_clock(wait);
        cx.run_until_parked();
    }
}

/// `a.txt` whose second line comes from a commit with a body and a
/// co-author.
async fn co_authored(cx: &mut TestAppContext) -> (TempDir, Harness, String) {
    let repository = new_repository();
    let path = repository.path();
    write(path, "a.txt", "one\ntwo\n");
    write(path, "b.txt", "b\n");
    commit(path, "first");
    write(path, "a.txt", "one\nTWO\nthree\n");
    std::fs::remove_file(path.join("b.txt")).expect("delete");
    let hash = commit(
        path,
        "数字人和声音\n\nMore words.\n\nCo-authored-by: Li Fei <li@example.com>\n",
    );
    let harness = open_window(Some(path.to_path_buf()), cx);
    harness.wait_for(&[], cx).await;
    harness.open_file("a.txt", cx);
    harness.move_to(1, cx);
    (repository, harness, hash)
}

#[gpui_kit::test]
async fn the_status_bar_shows_the_main_cursor_s_blame(cx: &mut TestAppContext) {
    let (_repository, harness, hash) = co_authored(cx).await;
    assert_eq!(harness.label("status-blame", cx).as_deref(), Some("Test (现在)"));
    let (blame, cursor) = harness.update(cx, |window, cx| {
        window.render_frame(cx);
        (window.find("status-blame").bounds(), window.find("status-cursor").bounds())
    });
    assert!(blame.right() <= cursor.left(), "left of 行/列");

    // A click opens the commit, at this file.
    harness.click("status-blame", cx);
    cx.run_until_parked();
    assert_eq!(
        harness.active_tab(cx),
        Some(TabKey::Commit { hash: hash.clone().into() })
    );
    let title = format!("{} - 数字人和声音", &hash[..7]);
    assert_eq!(
        harness.label(tab_id(&TabKey::Commit { hash: hash.into() }), cx).as_deref(),
        Some(title.as_str())
    );
    assert!(!harness.shows("status-blame", cx), "no file tab, no blame");
}

#[gpui_kit::test]
async fn an_uncommitted_line_in_the_status_bar_opens_nothing(cx: &mut TestAppContext) {
    let (_repository, harness, _) = co_authored(cx).await;
    harness.type_in_editor("x", cx);
    harness.move_to(2, cx);
    harness.move_to(1, cx);
    assert_eq!(harness.label("status-blame", cx).as_deref(), Some("尚未提交"));
    let tabs = harness.tabs(cx);
    harness.click("status-blame", cx);
    cx.run_until_parked();
    assert_eq!(harness.tabs(cx), tabs);

    harness.write_settings(r#"{ "git.blame.statusBarItem.enabled": false }"#, cx);
    assert!(!harness.shows("status-blame", cx));
    assert!(harness.line_end(1, cx).is_some(), "the line end stays");
}

#[gpui_kit::test]
async fn the_hover_shows_the_commit_and_its_links(cx: &mut TestAppContext) {
    let (_repository, harness, hash) = co_authored(cx).await;
    harness.hover_for(("blame-line-end", 1usize), Duration::from_millis(299), cx);
    assert!(!harness.shows("blame-hover", cx), "not before the hover delay");
    harness.hover_for(("blame-line-end", 1usize), Duration::from_millis(300), cx);
    assert_eq!(harness.label("blame-hover", cx).as_deref(), Some("数字人和声音"));
    assert_eq!(
        harness.label("blame-hover-stats", cx).as_deref(),
        Some("已更改 2 个文件, 2 行插入(+), 2 行删除(-)")
    );
    let author = harness.label("blame-hover-author", cx).expect("author");
    assert!(author.starts_with("Test, 现在 ("), "{author}");
    assert_eq!(
        harness.label(("blame-hover-co-author", 0usize), cx).as_deref(),
        Some("Li Fei (共同创作者)")
    );
    let message = harness.label("blame-hover-message", cx).expect("message");
    assert!(message.contains("More words."), "{message}");

    harness.click("blame-hover-copy", cx);
    assert_eq!(
        cx.read_from_clipboard().and_then(|item| item.text()).as_deref(),
        Some(hash.as_str())
    );

    harness.click("blame-hover-open-commit", cx);
    cx.run_until_parked();
    assert_eq!(
        harness.active_tab(cx),
        Some(TabKey::Commit { hash: hash.into() })
    );
}

#[gpui_kit::test]
async fn the_hover_s_gear_opens_the_blame_settings(cx: &mut TestAppContext) {
    let (_repository, harness, _) = co_authored(cx).await;
    harness.hover_for(("blame-line-end", 1usize), Duration::from_millis(300), cx);
    harness.click("blame-hover-settings", cx);
    cx.run_until_parked();
    assert_eq!(harness.active_tab(cx), Some(TabKey::Settings));
    assert_eq!(harness.count(cx).as_deref(), Some("找到 6 个设置"));
}

#[gpui_kit::test]
async fn disabling_the_hover_leaves_the_status_bar_s(cx: &mut TestAppContext) {
    let (_repository, harness, _) = co_authored(cx).await;
    harness.write_settings(r#"{ "git.blame.editorDecoration.disableHover": true }"#, cx);
    harness.hover_for(("blame-line-end", 1usize), Duration::from_secs(1), cx);
    assert!(!harness.shows("blame-hover", cx));
    harness.hover_for("status-blame", Duration::from_secs(1), cx);
    assert!(harness.shows("blame-hover", cx), "the status bar keeps its hover");
}

#[gpui_kit::test]
async fn an_uncommitted_line_has_no_hover(cx: &mut TestAppContext) {
    let (_repository, harness, _) = co_authored(cx).await;
    harness.type_in_editor("x", cx);
    harness.move_to(2, cx);
    harness.move_to(1, cx);
    assert_eq!(harness.line_end(1, cx).as_deref(), Some("尚未提交"));
    harness.hover_for(("blame-line-end", 1usize), Duration::from_secs(1), cx);
    assert!(!harness.shows("blame-hover", cx));
}
