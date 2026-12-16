//! A Markdown file's tab showing it rendered (`markdown-preview`), and what
//! `file-editor`, `workbench-layout`, `git-blame` and `explorer` say of it.
use std::fs;

use gpui_kit::{base::text::TextViewState, test::ClickOptions};

use super::sticky::opened_files;
use super::*;
use crate::watcher::{Batch, Change};
use crate::workbench::{
    explorer_panel::explorer_row_id, file_buffer::FileBuffer, markdown_links::find_heading,
    markdown_preview::MarkdownPreview,
};

impl Harness {
    fn buffer(&self, path: &str, cx: &mut TestAppContext) -> Entity<FileBuffer> {
        self.view.read_with(cx, |view, _| view.editors.buffers[&*self.file_path(path)].buffer.clone())
    }

    fn preview_of(&self, path: &str, cx: &mut TestAppContext) -> Option<Entity<MarkdownPreview>> {
        self.buffer(path, cx).read_with(cx, |buffer, _| buffer.preview().cloned())
    }

    fn rendered(&self, path: &str, cx: &mut TestAppContext) -> Entity<TextViewState> {
        self.preview_of(path, cx).expect("a preview").read_with(cx, |preview, _| preview.view().clone())
    }

    /// The text the preview shows.
    fn rendered_text(&self, path: &str, cx: &mut TestAppContext) -> String {
        self.rendered(path, cx).read_with(cx, |view, _| view.rendered_text().as_str().to_owned())
    }

    fn preview_focused(&self, path: &str, cx: &mut TestAppContext) -> bool {
        let view = self.rendered(path, cx);
        self.update(cx, |window, cx| view.read(cx).focus_handle().is_focused(window))
    }

    /// Draws until what was asked for settles.
    fn settle_frames(&self, cx: &mut TestAppContext) {
        for _ in 0..5 {
            cx.run_until_parked();
            self.update(cx, |window, cx| {
                window.simulate_next_frame(cx);
                window.render_frame(cx);
            });
        }
    }

    fn open_preview(&self, path: &str, cx: &mut TestAppContext) {
        self.open_file(path, cx);
        self.settle_frames(cx);
        self.click("open-preview", cx);
        self.settle_frames(cx);
    }

    /// The source line on top of the preview, one-based.
    fn preview_first_line(&self, path: &str, cx: &mut TestAppContext) -> usize {
        self.settle_frames(cx);
        let offset = self.rendered(path, cx).read_with(cx, |view, _| view.source_offset_at_top().expect("text"));
        let text = self.file_editor(path, cx).read_with(cx, |editor, _| editor.value());
        text[..offset].matches('\n').count() + 1
    }

    fn scroll_preview(&self, path: &str, distance: Pixels, cx: &mut TestAppContext) {
        self.rendered(path, cx).update(cx, |view, cx| {
            view.list_state().scroll_by(distance);
            cx.notify();
        });
        self.settle_frames(cx);
    }

    fn scroll_top(&self, path: &str, cx: &mut TestAppContext) -> Pixels {
        self.rendered(path, cx).read_with(cx, |view, _| -view.list_state().scroll_px_offset_for_scrollbar().y)
    }

    fn scroll_editor_to(&self, path: &str, line: usize, cx: &mut TestAppContext) {
        self.file_editor(path, cx).update(cx, |editor, cx| editor.set_first_visible_line(line - 1, cx));
        self.settle_frames(cx);
    }

    /// Clicks `count` times on the first line of the block at `ix`, near its
    /// left edge.
    fn click_block(&self, path: &str, ix: usize, count: usize, cx: &mut TestAppContext) {
        let view = self.rendered(path, cx);
        self.update(cx, |window, cx| {
            window.render_frame(cx);
            let row = view.read(cx).list_state().bounds_for_item(ix).expect("in view");
            let above = match ix {
                0 => px(32.),
                _ => px(16.),
            };
            let preview = window.find("markdown-preview").bounds();
            let at = point(row.left() + px(6.), row.top() + above + px(10.));
            let options = ClickOptions::new().with_offset(at - preview.origin).with_count(count);
            window.click_with_options("markdown-preview", options, cx);
        });
        self.settle_frames(cx);
    }

    fn follow_link(&self, path: &str, link: &str, cx: &mut TestAppContext) {
        self.preview_of(path, cx).expect("a preview").update(cx, |preview, cx| preview.click_link(link, cx));
        self.settle_frames(cx);
    }

    /// The editor's scroll offset.
    fn editor_scroll(&self, path: &str, cx: &mut TestAppContext) -> Pixels {
        self.file_editor(path, cx).read_with(cx, |editor, _| editor.scroll_offset().y)
    }

    fn file_changed(&self, path: &str, cx: &mut TestAppContext) {
        let view = self.view.clone();
        let batch = Batch { changes: [Change::Worktree(path.into())].into(), rescan: false };
        self.update(cx, |window, cx| view.update(cx, |view, cx| view.files_changed(&batch, window, cx)));
        self.settle_frames(cx);
    }
}

/// `count` sections, each a heading on its line and a paragraph two further.
fn sections(count: usize) -> String {
    (1..=count).map(|ix| format!("## Section {ix}\n\nText of section {ix}.\n\n")).collect()
}

/// A repository with `files`, all committed, open in a window whose Markdown
/// files open as source: what is under test is going from there.
async fn documents(files: &[(&str, &str)], cx: &mut TestAppContext) -> (TempDir, Harness) {
    let (repository, harness) = documents_by_default(files, cx).await;
    harness.write_settings(SOURCE_FIRST, cx);
    (repository, harness)
}

const SOURCE_FIRST: &str = r#"{ "markdown.defaultView": "source" }"#;

/// The same, with the settings as they come.
async fn documents_by_default(files: &[(&str, &str)], cx: &mut TestAppContext) -> (TempDir, Harness) {
    let repository = new_repository();
    for (name, text) in files {
        write(repository.path(), name, text);
    }
    commit_all(repository.path());
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.wait_for(&[], cx).await;
    (repository, harness)
}

/// 「默认显示预览」「已经打开的标签」「默认显示源码」「重新打开关闭的标签」.
#[gpui_kit::test]
async fn a_markdown_file_opens_as_the_setting_says(cx: &mut TestAppContext) {
    let files = [("a.md", "# A\n"), ("b.md", "# B\n"), ("c.rs", "")];
    let (_repository, harness) = documents_by_default(&files, cx).await;
    harness.click("activity-explorer", cx);
    cx.run_until_parked();
    harness.click(explorer_row_id("a.md"), cx);
    harness.settle_frames(cx);
    assert!(harness.shows("markdown-preview", cx) && harness.shows("show-source", cx));
    assert!(!harness.preview_focused("a.md", cx), "a click leaves the keyboard in the explorer");
    harness.open_file("c.rs", cx);
    assert!(!harness.shows("markdown-preview", cx));

    // Opened for good, the preview takes the keyboard.
    harness.open_file("b.md", cx);
    harness.settle_frames(cx);
    assert!(harness.preview_focused("b.md", cx));

    // A tab keeps what was picked for it, whatever opens it again.
    harness.click("show-source", cx);
    harness.click(explorer_row_id("a.md"), cx);
    harness.click(explorer_row_id("b.md"), cx);
    harness.settle_frames(cx);
    assert!(harness.preview_of("b.md", cx).is_none());

    // The setting is for the files opened from then on.
    harness.write_settings(SOURCE_FIRST, cx);
    harness.settle_frames(cx);
    assert!(harness.preview_of("a.md", cx).is_some());
    let key = harness.file_tab("a.md");
    harness.update(cx, |window, cx| harness.view.update(cx, |view, cx| view.close_tab(&key, window, cx)));
    harness.click(explorer_row_id("a.md"), cx);
    harness.settle_frames(cx);
    assert!(harness.preview_of("a.md", cx).is_none());
    assert!(harness.shows("open-preview", cx));

    harness.write_settings("{}", cx);
    harness.update(cx, |window, cx| harness.view.update(cx, |view, cx| view.close_tab(&key, window, cx)));
    harness.press("shift-cmd-t", cx);
    harness.settle_frames(cx);
    assert!(harness.preview_of("a.md", cx).is_some());
}

/// 「打开时指定了位置」: a place in a file that was not open is gone to in its
/// source.
#[gpui_kit::test]
async fn a_place_opens_the_source(cx: &mut TestAppContext) {
    let text = sections(60);
    let (repository, harness) = documents_by_default(&[("a.md", &text)], cx).await;
    write(repository.path(), "a.md", text.replace("Text of section 10.", "Changed."));
    harness.refresh(cx);
    harness.wait_for(&[(Changes, "a.md")], cx).await;
    harness.click(file_row_id(Changes, "a.md"), cx);
    harness.click("open-file", cx);
    harness.settle_frames(cx);
    assert_eq!(harness.active_tab(cx), Some(harness.file_tab("a.md")));
    assert!(!harness.shows("markdown-preview", cx));
    assert_eq!(harness.file_cursor("a.md", cx).0, (39, 0));
}

/// 「有冲突的文件」: opened from source control, it shows its source, also when
/// its tab showed the preview.
#[gpui_kit::test]
async fn a_conflicted_file_opens_as_source(cx: &mut TestAppContext) {
    let repository = new_repository();
    let path = repository.path();
    write(path, "a.md", "1\n");
    commit_all(path);
    git(path, &["checkout", "--quiet", "-b", "dev"]);
    write(path, "a.md", "dev\n");
    commit_all(path);
    git(path, &["checkout", "--quiet", "main"]);
    write(path, "a.md", "main\n");
    commit_all(path);
    let merge = std::process::Command::new("git")
        .current_dir(path)
        .args(["merge", "--quiet", "dev"])
        .output()
        .expect("git runs");
    assert!(!merge.status.success(), "the merge stops on the conflict");
    let harness = open_window(Some(path.to_path_buf()), cx);
    harness.wait_for(&[(ChangeGroup::Merge, "a.md")], cx).await;

    harness.click(file_row_id(ChangeGroup::Merge, "a.md"), cx);
    harness.settle_frames(cx);
    assert!(!harness.shows("markdown-preview", cx));
    assert!(harness.file_text("a.md", cx).starts_with("<<<<<<< HEAD\n"));

    harness.click("open-preview", cx);
    harness.settle_frames(cx);
    assert!(harness.shows("markdown-preview", cx));
    harness.click(file_row_id(ChangeGroup::Merge, "a.md"), cx);
    harness.settle_frames(cx);
    assert!(!harness.shows("markdown-preview", cx));
}

/// 「另存为」: the new file shows as the old one did.
#[gpui_kit::test]
async fn saving_elsewhere_keeps_the_side(cx: &mut TestAppContext) {
    let (repository, harness) = documents_by_default(&[("a.md", "# A\n")], cx).await;
    harness.open_file("a.md", cx);
    harness.settle_frames(cx);
    harness.click("show-source", cx);
    for (from, to, previewed) in [("a.md", "b.md", false), ("b.md", "c.md", true)] {
        if previewed {
            harness.click("open-preview", cx);
            harness.settle_frames(cx);
        }
        let target = canonical(repository.path()).join(to);
        let path = harness.file_path(from);
        harness.update(cx, |window, cx| {
            harness.view.update(cx, |view, cx| view.save_file_as(path, window, cx))
        });
        cx.run_until_parked();
        cx.simulate_new_path_selection(move |_| Some(target));
        harness.settle_frames(cx);
        assert_eq!(harness.tabs(cx), [harness.file_tab(to)]);
        assert_eq!(harness.preview_of(to, cx).is_some(), previewed, "{to}");
    }
}

/// 「点击按钮」「回到源码」: the same tab, both ways, the edits kept.
#[gpui_kit::test]
async fn the_button_switches_the_tab(cx: &mut TestAppContext) {
    let (_repository, harness) = documents(&[("a.md", "# Title\n\ntext\n"), ("b.rs", "")], cx).await;
    harness.open_file("b.rs", cx);
    assert!(!harness.shows("open-preview", cx), "not Markdown");
    harness.open_file("a.md", cx);
    let tabs = harness.tabs(cx);
    harness.update(cx, |window, cx| {
        window.render_frame(cx);
        window.input("New ", cx);
    });

    harness.click("open-preview", cx);
    harness.settle_frames(cx);
    assert_eq!(harness.tabs(cx), tabs);
    assert!(harness.shows("markdown-preview", cx));
    assert!(!harness.shows("open-preview", cx));
    assert!(harness.preview_focused("a.md", cx));
    // What is in the editor, saved or not.
    assert!(harness.rendered_text("a.md", cx).starts_with("New"), "{}", harness.rendered_text("a.md", cx));
    let dirty = format!("{}-dirty", tab_id(&harness.file_tab("a.md")));
    assert!(harness.update(cx, |window, _| window.try_find(SharedString::from(dirty)).is_some()));

    harness.click("show-source", cx);
    harness.settle_frames(cx);
    assert!(!harness.shows("markdown-preview", cx));
    assert!(harness.file_focused("a.md", cx));
    let editor = harness.file_editor("a.md", cx);
    assert!(editor.read_with(cx, |editor, _| editor.value().starts_with("New # Title\n")));
    harness.press("cmd-z", cx);
    cx.run_until_parked();
    assert_eq!(editor.read_with(cx, |editor, _| editor.value().to_string()), "# Title\n\ntext\n");
}

/// 「快捷键」「预览中再按快捷键」「不是 Markdown 文件」.
#[gpui_kit::test]
async fn the_key_only_opens_the_preview(cx: &mut TestAppContext) {
    let (_repository, harness) = documents(&[("README.md", "# Title\n\ntext\n"), ("main.ts", "x\n")], cx).await;
    harness.open_file("main.ts", cx);
    harness.press("shift-cmd-v", cx);
    harness.settle_frames(cx);
    assert!(!harness.shows("markdown-preview", cx));

    harness.open_file("README.md", cx);
    harness.press("shift-cmd-v", cx);
    harness.settle_frames(cx);
    assert!(harness.shows("markdown-preview", cx));
    harness.press("shift-cmd-v", cx);
    harness.settle_frames(cx);
    assert!(harness.shows("markdown-preview", cx));

    harness.press("cmd-a", cx);
    harness.settle_frames(cx);
    harness.press("cmd-c", cx);
    let copied = harness.clipboard(cx).expect("copied");
    assert!(copied.contains("Title") && copied.contains("text") && !copied.contains('#'), "{copied:?}");
}

/// 「diff 标签」「无法显示的文件」.
#[gpui_kit::test]
async fn only_a_readable_file_tab_has_the_button(cx: &mut TestAppContext) {
    let repository = repository_with_changes(&["README.md"]);
    fs::write(repository.path().join("data.md"), b"\0\x01\x02").unwrap();
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.wait_for(&[(Changes, "README.md"), (Changes, "data.md")], cx).await;
    harness.click(file_row_id(Changes, "README.md"), cx);
    assert!(matches!(harness.active_tab(cx), Some(TabKey::Diff { .. })));
    assert!(!harness.shows("open-preview", cx));

    harness.open_file("data.md", cx);
    assert!(harness.shows("file-message", cx));
    assert!(!harness.shows("open-preview", cx));
    harness.press("shift-cmd-v", cx);
    harness.settle_frames(cx);
    assert!(!harness.shows("markdown-preview", cx));
}

/// 「在预览中保存」, and `workbench-layout`「显示 Markdown 预览」.
#[gpui_kit::test]
async fn saving_keeps_the_preview(cx: &mut TestAppContext) {
    let (repository, harness) = documents(&[("a.md", "# Title\n")], cx).await;
    harness.open_file("a.md", cx);
    harness.update(cx, |window, cx| {
        window.render_frame(cx);
        window.input("x", cx);
    });
    assert!(harness.shows("status-cursor", cx));
    harness.click("open-preview", cx);
    harness.settle_frames(cx);
    assert!(!harness.shows("status-cursor", cx));

    harness.press("cmd-s", cx);
    harness.settle_frames(cx);
    assert_eq!(fs::read_to_string(repository.path().join("a.md")).unwrap(), "x# Title\n");
    assert!(harness.shows("markdown-preview", cx));
    let buffer = harness.buffer("a.md", cx);
    assert!(!cx.read(|cx| buffer.read(cx).is_dirty(cx)));
    harness.click("show-source", cx);
    assert!(harness.shows("status-cursor", cx));
}

/// `git-blame`「Markdown 预览」.
#[gpui_kit::test]
async fn a_preview_takes_no_blame(cx: &mut TestAppContext) {
    let (_repository, harness) = documents(&[("a.md", "# Title\n")], cx).await;
    let blamed = |harness: &Harness, cx: &mut TestAppContext| {
        harness.view.read_with(cx, |view, _| view.repository.as_ref().unwrap().blame.is_some())
    };
    harness.open_file("a.md", cx);
    assert!(blamed(&harness, cx));
    harness.click("open-preview", cx);
    cx.run_until_parked();
    assert!(!blamed(&harness, cx));
    harness.click("show-source", cx);
    cx.run_until_parked();
    assert!(blamed(&harness, cx));
}

/// 「CLI 改写了文件」: what is on top stays, whatever changes around it.
#[gpui_kit::test]
async fn the_preview_follows_the_file_on_disk(cx: &mut TestAppContext) {
    let text = sections(60);
    let (repository, harness) = documents(&[("a.md", &text)], cx).await;
    harness.open_preview("a.md", cx);
    harness.scroll_preview("a.md", px(900.), cx);
    let line = harness.preview_first_line("a.md", cx);
    let top = harness.scroll_top("a.md", cx);
    assert!(line > 10, "{line}");

    let appended = format!("{text}## Appended\n\nnew\n");
    write(repository.path(), "a.md", &appended);
    harness.file_changed("a.md", cx);
    assert!(harness.rendered_text("a.md", cx).contains("Appended"));
    assert_eq!(harness.scroll_top("a.md", cx), top);

    // Above the viewport and below it at once.
    let inserted = format!("## Inserted\n\nnew\n\n{appended}## Last\n");
    write(repository.path(), "a.md", &inserted);
    harness.file_changed("a.md", cx);
    assert!(harness.rendered_text("a.md", cx).contains("Inserted"));
    assert_eq!(harness.preview_first_line("a.md", cx), line + 4);
}

/// The cursor and the scrolling of the editor are no new text.
#[gpui_kit::test]
async fn only_a_new_version_is_parsed(cx: &mut TestAppContext) {
    let (_repository, harness) = documents(&[("a.md", "# Title\n\ntext\n")], cx).await;
    harness.open_preview("a.md", cx);
    let view = harness.rendered("a.md", cx);
    let parsed = std::rc::Rc::new(std::cell::Cell::new(0));
    let count = parsed.clone();
    let _watched = cx.update(|cx| cx.observe(&view, move |_, _| count.set(count.get() + 1)));
    let editor = harness.file_editor("a.md", cx);
    editor.update(cx, |editor, cx| editor.set_selected_range(3..3, cx));
    cx.run_until_parked();
    assert_eq!(parsed.get(), 0);
    harness.update(cx, |window, cx| {
        editor.update(cx, |editor, cx| editor.apply_edits(&[(0..0, "new ".into())], window, cx));
    });
    cx.run_until_parked();
    assert!(parsed.get() > 0);
    assert!(harness.rendered_text("a.md", cx).starts_with("new"));
}

/// `workbench-layout`「恢复 Markdown 预览」, whichever the setting opens.
#[gpui_kit::test]
async fn a_restart_brings_the_preview_back(cx: &mut TestAppContext) {
    let (_repository, harness) = documents(&[("a.md", "# A\n"), ("b.md", "# B\n")], cx).await;
    harness.open_preview("a.md", cx);
    harness.open_file("b.md", cx);
    let saved = harness.update(cx, |_, cx| harness.view.read(cx).workspace_snapshot(cx)).expect("a repository").1;
    let marks: Vec<bool> = saved.tabs.iter().map(|tab| tab.markdown_preview).collect();
    assert_eq!(marks, [true, false]);

    for settings in [SOURCE_FIRST, "{}"] {
        harness.write_settings(settings, cx);
        for path in ["a.md", "b.md"] {
            let key = harness.file_tab(path);
            harness.update(cx, |window, cx| harness.view.update(cx, |view, cx| view.close_tab(&key, window, cx)));
        }
        harness.update(cx, |window, cx| {
            harness.view.update(cx, |view, cx| view.restore_tabs(&saved.tabs, Some(0), window, cx))
        });
        harness.settle_frames(cx);
        assert!(harness.preview_of("a.md", cx).is_some());
        assert!(harness.preview_of("b.md", cx).is_none());
        assert!(harness.preview_focused("a.md", cx));
        assert_eq!(harness.scroll_top("a.md", cx), px(0.));
    }
}

const MENU_ITEMS: &[&str] = &[
    "打开预览",
    "在 Finder 中显示",
    "在资源管理器视图中显示",
    "选择以进行比较",
    "在文件夹中查找...",
    "复制路径",
    "复制相对路径",
    "固定",
];

impl Harness {
    #[track_caller]
    fn menu_of(&self, id: SharedString, cx: &mut TestAppContext) -> Vec<String> {
        // The menu before this one, gone with its animation.
        self.press("escape", cx);
        cx.run_until_parked();
        cx.executor().advance_clock(Duration::from_secs(1));
        self.settle_frames(cx);
        assert!(!self.shows(context_menu::MENU, cx), "the menu before closed");
        self.right_click(id, cx);
        cx.executor().advance_clock(Duration::from_secs(1));
        self.menu_items(MENU_ITEMS, cx)
    }
}

/// 「资源管理器中没有打开的文件」「已经打开源码」「文件夹和其他文件」, and
/// `explorer`「Markdown 文件的右键菜单」.
#[gpui_kit::test]
async fn the_explorer_opens_previews(cx: &mut TestAppContext) {
    let files = [("README.md", "# Readme\n"), ("b.rs", ""), ("docs/a.md", "# A\n")];
    let (_repository, harness) = documents(&files, cx).await;
    harness.click("activity-explorer", cx);
    cx.run_until_parked();
    assert_eq!(
        harness.menu_of(explorer_row_id("README.md"), cx),
        ["打开预览", "在 Finder 中显示", "-", "选择以进行比较", "-", "复制路径", "复制相对路径"]
    );
    harness.choose_from_menu("打开预览", cx);
    harness.settle_frames(cx);
    assert_eq!(harness.tabs(cx), [harness.file_tab("README.md")]);
    assert!(harness.preview_focused("README.md", cx));

    for other in ["b.rs", "docs"] {
        assert!(!harness.menu_of(explorer_row_id(other), cx).contains(&"打开预览".to_owned()), "{other}");
    }

    // Open with edits, behind another tab.
    harness.press("escape", cx);
    harness.click(explorer_row_id("docs"), cx);
    cx.run_until_parked();
    harness.open_file("docs/a.md", cx);
    harness.update(cx, |window, cx| {
        window.render_frame(cx);
        window.input("# Unsaved\n\n", cx);
    });
    harness.open_file("b.rs", cx);
    let tabs = harness.tabs(cx);
    harness.menu_of(explorer_row_id("docs/a.md"), cx);
    harness.choose_from_menu("打开预览", cx);
    harness.settle_frames(cx);
    assert_eq!(harness.tabs(cx), tabs);
    assert_eq!(harness.active_tab(cx), Some(harness.file_tab("docs/a.md")));
    assert!(harness.rendered_text("docs/a.md", cx).starts_with("Unsaved"));
}

/// 「工作树 diff 标签」「暂存的 diff 标签」「已经在预览」, and `file-editor`
/// 「Markdown 文件标签的菜单」.
#[gpui_kit::test]
async fn the_tabs_open_previews(cx: &mut TestAppContext) {
    let repository = repository_with_changes(&["README.md", "gone.md", "staged.md"]);
    git(repository.path(), &["add", "staged.md"]);
    fs::remove_file(repository.path().join("gone.md")).unwrap();
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness
        .wait_for(&[(Staged, "staged.md"), (Changes, "README.md"), (Changes, "gone.md")], cx)
        .await;
    harness.open_tab(diff_tab(Staged, "staged.md"), OpenAs::Open, cx);
    let offers = |key: &TabKey, cx: &mut TestAppContext| {
        let offers = harness.menu_of(tab_id(key), cx).contains(&"打开预览".to_owned());
        if !offers {
            // Opening a tab below would take the keyboard from the menu.
            harness.press("escape", cx);
        }
        offers
    };
    assert!(!offers(&diff_tab(Staged, "staged.md"), cx));

    let diff = diff_tab(Changes, "README.md");
    harness.open_tab(diff.clone(), OpenAs::Open, cx);
    assert!(offers(&diff, cx));
    harness.choose_from_menu("打开预览", cx);
    harness.settle_frames(cx);
    let file = harness.file_tab("README.md");
    assert!(harness.tabs(cx).contains(&diff));
    assert_eq!(harness.active_tab(cx), Some(file.clone()));
    assert!(harness.shows("markdown-preview", cx));
    assert!(!offers(&file, cx), "rendered already");

    harness.press("escape", cx);
    harness.click("show-source", cx);
    assert_eq!(
        harness.menu_of(tab_id(&file), cx),
        [
            "复制路径",
            "复制相对路径",
            "-",
            "打开预览",
            "-",
            "在 Finder 中显示",
            "在资源管理器视图中显示",
            "-",
            "固定"
        ]
    );
    harness.press("escape", cx);
    harness.open_tab(diff_tab(Changes, "gone.md"), OpenAs::Open, cx);
    assert!(!offers(&diff_tab(Changes, "gone.md"), cx), "deleted");
}

/// 「支持的写法」: what the preview reads out of a document.
#[gpui_kit::test]
async fn what_a_document_may_hold(cx: &mut TestAppContext) {
    let text = "---\ntitle: x\n---\n# 正文\n\n| 名 | 值 | 注 |\n| - | - | - |\n| a | `b` | c |\n\n\
                - [x] 完成\n\n<script>alert(1)</script>\n\n```mermaid\ngraph TD\n```\n\none\ntwo\n";
    let (_repository, harness) = documents(&[("a.md", text)], cx).await;
    harness.open_preview("a.md", cx);
    let rendered = harness.rendered_text("a.md", cx);
    assert!(rendered.trim_start().starts_with("正文"), "{rendered:?}");
    assert!(!rendered.contains("title"), "{rendered:?}");
    assert!(!rendered.contains("alert"), "{rendered:?}");
    assert!(rendered.contains("graph TD"), "{rendered:?}");
    assert!(rendered.contains("one\ntwo"), "{rendered:?}");
    // Nothing a click on the box could change.
    let dirty = harness.buffer("a.md", cx);
    for ix in 0..6 {
        harness.click_block("a.md", ix, 1, cx);
    }
    assert!(!cx.read(|cx| dirty.read(cx).is_dirty(cx)));
    assert!(harness.shows("markdown-preview", cx));
}

/// 「窄窗口」: a paragraph wraps, a line of code does not.
#[gpui_kit::test]
async fn long_code_stays_on_its_line(cx: &mut TestAppContext) {
    let long = "word ".repeat(200);
    let text = format!("{long}\n\n```\n{long}\n```\n\nend\n");
    let (_repository, harness) = documents(&[("a.md", &text)], cx).await;
    harness.open_preview("a.md", cx);
    let heights = harness.rendered("a.md", cx).read_with(cx, |view, _| {
        [0, 1].map(|ix| view.list_state().bounds_for_item(ix).expect("in view").size.height)
    });
    assert!(heights[0] > px(32. + 25.6 * 2.), "{heights:?}");
    // The margin above, a line and the room around it.
    assert!((heights[1] - px(16. + 22.4 + 25.6)).abs() < px(0.6), "{heights:?}");
}

/// 「进入预览」「滚动后回到源码」「没有滚动」.
#[gpui_kit::test]
async fn the_reading_position_is_kept(cx: &mut TestAppContext) {
    let (_repository, harness) = documents(&[("a.md", &sections(120))], cx).await;
    harness.open_file("a.md", cx);
    harness.settle_frames(cx);
    // Section 31's heading.
    harness.scroll_editor_to("a.md", 121, cx);
    let before = harness.editor_scroll("a.md", cx);
    harness.click("open-preview", cx);
    assert_eq!(harness.preview_first_line("a.md", cx), 121);

    harness.click("show-source", cx);
    harness.settle_frames(cx);
    assert_eq!(harness.editor_scroll("a.md", cx), before);

    harness.click("open-preview", cx);
    harness.settle_frames(cx);
    let view = harness.rendered("a.md", cx);
    let heading = sections(120).find("## Section 75\n").unwrap();
    view.update(cx, |view, cx| view.scroll_to_source(heading, cx));
    harness.settle_frames(cx);
    harness.scroll_preview("a.md", px(1.), cx);
    harness.click("show-source", cx);
    assert_eq!(harness.file_first_line("a.md", cx), 297);
}

/// Near the end too, which only scrolling beyond it can put on top.
#[gpui_kit::test]
async fn the_last_line_can_be_on_top(cx: &mut TestAppContext) {
    let (_repository, harness) = documents(&[("a.md", &sections(40))], cx).await;
    harness.open_preview("a.md", cx);
    harness.follow_link("a.md", "#section-40", cx);
    assert_eq!(harness.preview_first_line("a.md", cx), 157);
    harness.press("cmd-down", cx);
    assert_eq!(harness.preview_first_line("a.md", cx), 159);
}

/// 「双击段落」「双击链接」.
#[gpui_kit::test]
async fn a_double_click_goes_to_the_source(cx: &mut TestAppContext) {
    let text = format!("[link](#section-9)\n\n{}", sections(30));
    let (_repository, harness) = documents(&[("a.md", &text)], cx).await;
    harness.open_preview("a.md", cx);
    harness.click_block("a.md", 0, 2, cx);
    assert!(harness.shows("markdown-preview", cx), "a link is followed");
    assert_eq!(harness.preview_first_line("a.md", cx), 35);

    // Block 0 is the link: the text of section 12 is block 24, line 49.
    let offset = text.find("Text of section 12.").unwrap();
    harness.rendered("a.md", cx).update(cx, |view, cx| view.scroll_to_source(offset, cx));
    harness.settle_frames(cx);
    harness.click_block("a.md", 24, 2, cx);
    assert!(!harness.shows("markdown-preview", cx));
    assert!(harness.file_focused("a.md", cx));
    assert_eq!(harness.file_cursor("a.md", cx), ((49, 0), String::new()));
    let shown = harness.file_editor("a.md", cx).read_with(cx, |editor, _| editor.visible_row_range());
    assert!(shown.unwrap().contains(&48));
}

/// 「从 diff 带位置打开」「切换标签」.
#[gpui_kit::test]
async fn going_to_a_place_shows_the_source(cx: &mut TestAppContext) {
    let text = sections(60);
    let (repository, harness) = documents(&[("a.md", &text), ("b.rs", "")], cx).await;
    write(repository.path(), "a.md", &text.replace("Text of section 10.", "Changed."));
    harness.refresh(cx);
    harness.wait_for(&[(Changes, "a.md")], cx).await;
    harness.open_preview("a.md", cx);
    harness.scroll_preview("a.md", px(700.), cx);
    let top = harness.scroll_top("a.md", cx);
    harness.click(tab_id(&harness.file_tab("a.md")), cx);
    harness.open_file("b.rs", cx);
    harness.click(tab_id(&harness.file_tab("a.md")), cx);
    harness.settle_frames(cx);
    assert!(harness.shows("markdown-preview", cx));
    assert_eq!(harness.scroll_top("a.md", cx), top);

    harness.click(file_row_id(Changes, "a.md"), cx);
    harness.click("open-file", cx);
    harness.settle_frames(cx);
    assert_eq!(harness.active_tab(cx), Some(harness.file_tab("a.md")));
    assert!(!harness.shows("markdown-preview", cx));
    assert_eq!(harness.file_cursor("a.md", cx).0, (39, 0));
}

/// 「空格翻页」「到末尾」 and the other keys.
#[gpui_kit::test]
async fn the_keys_scroll_the_preview(cx: &mut TestAppContext) {
    let (_repository, harness) = documents(&[("a.md", &sections(100))], cx).await;
    harness.open_preview("a.md", cx);
    let height = harness.rendered("a.md", cx).read_with(cx, |view, _| view.bounds().size.height);
    let press = |key: &str, cx: &mut TestAppContext| {
        harness.press(key, cx);
        harness.settle_frames(cx);
        harness.scroll_top("a.md", cx)
    };
    let page = height * 0.875;
    let near = |a: Pixels, b: Pixels| (a - b).abs() < px(1.);
    assert!(near(press("down", cx), px(40.)));
    assert!(near(press("up", cx), px(0.)));
    assert!(near(press("space", cx), page));
    assert!(near(press("pagedown", cx), page * 2.));
    assert!(near(press("shift-space", cx), page));
    assert!(near(press("pageup", cx), px(0.)));
    let end = press("cmd-down", cx);
    assert!(end > page * 4.);
    assert_eq!(press("space", cx), end);
    assert_eq!(press("cmd-up", cx), px(0.));
    assert_eq!(press("end", cx), end);
    assert_eq!(press("home", cx), px(0.));
}

/// 「预览中的链接」「标题锚点」.
#[gpui_kit::test]
async fn links_lead_where_they_say(cx: &mut TestAppContext) {
    let backend = format!("# 后端\n\n{}## 参数\n\ntext\n", sections(20));
    let source: String = (1..=80).map(|line| format!("// {line}\n")).collect();
    let files = [
        ("docs/a.md", format!("[文档](https://example.com)\n\n{}## 2.1 唤起链接\n\n## 示例\n\n## 示例\n", sections(30))),
        ("docs/后端对接文档.md", backend.clone()),
        ("src/main.ts", source),
    ];
    let files: Vec<(&str, &str)> = files.iter().map(|(name, text)| (*name, text.as_str())).collect();
    let (_repository, harness) = documents(&files, cx).await;
    harness.open_preview("docs/a.md", cx);
    let tabs = harness.tabs(cx);

    // A web page, clicked for real.
    harness.click_block("docs/a.md", 0, 1, cx);
    assert_eq!(cx.opened_url().as_deref(), Some("https://example.com"));
    assert_eq!(harness.tabs(cx), tabs);

    for (link, line) in [("#21-唤起链接", 123), ("#示例-1", 127), ("#%E7%A4%BA%E4%BE%8B", 125)] {
        harness.follow_link("docs/a.md", link, cx);
        assert_eq!(harness.preview_first_line("docs/a.md", cx), line, "{link}");
    }
    let top = harness.scroll_top("docs/a.md", cx);
    for nothing in ["#不存在", "javascript:alert(1)", "file:///etc/hosts"] {
        harness.follow_link("docs/a.md", nothing, cx);
        assert_eq!(harness.scroll_top("docs/a.md", cx), top, "{nothing}");
        assert_eq!(harness.tabs(cx), tabs);
    }
    assert_eq!(cx.opened_url().as_deref(), Some("https://example.com"));

    harness.follow_link("docs/a.md", "./后端对接文档.md#参数", cx);
    assert_eq!(harness.active_tab(cx), Some(harness.file_tab("docs/后端对接文档.md")));
    let line = backend[..backend.find("## 参数").unwrap()].matches('\n').count() + 1;
    assert_eq!(harness.preview_first_line("docs/后端对接文档.md", cx), line);

    harness.follow_link("docs/a.md", "../src/main.ts#L10", cx);
    assert_eq!(harness.active_tab(cx), Some(harness.file_tab("src/main.ts")));
    assert_eq!(harness.file_cursor("src/main.ts", cx).0, (10, 0));

    harness.follow_link("docs/a.md", "missing.md", cx);
    assert_eq!(harness.active_tab(cx), Some(harness.file_tab("docs/missing.md")));
    assert!(harness.label("file-message", cx).is_some());

    harness.follow_link("docs/a.md", "../src", cx);
    assert_eq!(harness.explorer_selected(cx).as_deref(), Some("src"));
}

/// 「标题锚点」: the headings with the ids VS Code 1.117 gives them.
#[gpui_kit::test]
async fn headings_have_vs_codes_anchors(cx: &mut TestAppContext) {
    let headings = [
        (r##"# 接口 & 说明"##, "接口--说明"),
        (r##"## 2.1 唤起链接"##, "21-唤起链接"),
        (r##"## `code` 和 **More**: a_b-c"##, "code-和-more-a_b-c"),
        (r##"## 示例"##, "示例"),
        (r##"## 示例"##, "示例-1"),
        (r##"## 示例"##, "示例-2"),
        (r##"## 参数（可选）：类型、默认值"##, "参数可选类型默认值"),
        (r##"## What's New? (v1.2.3)"##, "whats-new-v123"),
        (r##"## C++ / C# → Rust"##, "c--c--rust"),
        (r##"##   前后 空格  两个  "##, "前后-空格--两个"),
        (r##"## 《书名》“引号”——破折号…"##, "书名引号破折号"),
        (r##"## a.b/c\d|e~f`g`"##, "abcdefg"),
        (r##"## [链接](https://a.b) 标题"##, "链接-标题"),
        (r##"## emoji 🎉 done"##, "emoji--done"),
        (r##"## ①②③ ½ x² Ⅷ"##, "--x-ⅷ"),
        (r##"## snake_case-kebab--double"##, "snake_case-kebab--double"),
        (r##"## ١٢٣ é É ß İ"##, "١٢٣-é-é-ß-i̇"),
        (r##"## ＡＢＣ１２３！"##, "ａｂｃ１２３"),
        (r##"## 100% & <b>bold</b> tag"##, "100--bold-tag"),
        (r##"## 示例-1"##, "示例-1"),
        (r##"## ![图](a.png) 图片标题"##, "图-图片标题"),
        (r##"## a$b+c=d^e"##, "abcde"),
    ];
    let text: String = headings.iter().map(|(heading, _)| format!("{heading}\n\n")).collect();
    let (_repository, harness) = documents(&[("a.md", &text)], cx).await;
    harness.open_preview("a.md", cx);
    let shown = harness.rendered("a.md", cx).read_with(cx, |view, _| view.headings());
    assert_eq!(shown.len(), headings.len());
    for (_, id) in headings {
        // The first of those with the same id, as a page goes to.
        let expected = headings.iter().position(|(_, other)| *other == id);
        let found = find_heading(shown.iter().map(|(text, _)| text.as_str()), id);
        assert_eq!(found, expected, "{id}");
    }
}

/// 「相对路径的图片」「网络图片」「图片不存在」: files are read from the disk and
/// nothing is asked of the network.
#[gpui_kit::test]
async fn images_come_from_the_disk(cx: &mut TestAppContext) {
    let requests = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let asked = requests.clone();
    cx.update(|cx| {
        cx.set_http_client(http_client::FakeHttpClient::create(move |_| {
            asked.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            async { Err(std::io::Error::other("offline").into()) }
        }))
    });
    let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="120" height="80"><rect width="120" height="80"/></svg>"#;
    let text = "![流程](images/flow.svg)\n\n![build](https://img.shields.io/x.svg)\n\n![架构图](missing.png)\n\ntext\n";
    let (repository, harness) = documents(&[("docs/a.md", text), ("docs/images/flow.svg", svg)], cx).await;
    cx.executor().allow_parking();
    harness.open_preview("docs/a.md", cx);
    let height = |ix: usize, cx: &mut TestAppContext| {
        harness
            .rendered("docs/a.md", cx)
            .read_with(cx, |view, _| view.list_state().bounds_for_item(ix).expect("in view").size.height)
    };
    // The room above the document, then the image.
    assert_eq!(height(0, cx), px(32. + 80.));
    // A line of text each, 16px below the block before.
    for ix in [1, 2] {
        assert!((height(ix, cx) - px(16. + 25.6)).abs() < px(0.6), "{ix}: {:?}", height(ix, cx));
    }
    assert_eq!(requests.load(std::sync::atomic::Ordering::SeqCst), 0);

    // Read again the next time.
    write(repository.path(), "docs/images/flow.svg", &svg.replace("80", "40"));
    harness.click("show-source", cx);
    harness.settle_frames(cx);
    harness.click("open-preview", cx);
    harness.settle_frames(cx);
    assert_eq!(height(0, cx), px(32. + 40.));
}

/// The tabs of other files keep their tools.
#[gpui_kit::test]
async fn other_tabs_have_no_preview(cx: &mut TestAppContext) {
    let (_repository, harness) = opened_files(&["a.txt", "b.txt"], cx).await;
    assert!(!harness.shows("open-preview", cx));
    assert!(!harness.shows("show-source", cx));
}
