//! The activity bar and the explorer (`explorer`, and the layout rules of
//! `workbench-layout`).
use super::*;
use crate::watcher::{Batch, Change};
use explorer_panel::{explorer_guide_id, explorer_row_id, explorer_segment_id};

impl Harness {
    fn show_explorer(&self, cx: &mut TestAppContext) {
        self.click("activity-explorer", cx);
        cx.run_until_parked();
    }

    /// The rows on screen, indented two spaces a level.
    pub(super) fn explorer_rows(&self, cx: &mut TestAppContext) -> Vec<String> {
        self.view.read_with(cx, |view, _| {
            view.repository
                .as_ref()
                .unwrap()
                .explorer
                .rows()
                .iter()
                .map(|row| format!("{}{}", "  ".repeat(row.depth), row.name()))
                .collect()
        })
    }

    pub(super) fn explorer_selected(&self, cx: &mut TestAppContext) -> Option<String> {
        self.view.read_with(cx, |view, _| {
            view.repository.as_ref().unwrap().explorer.selected().map(str::to_owned)
        })
    }

    /// The path of the focused row, as the row shows it (a chain's last
    /// segment).
    fn explorer_focus_row(&self, cx: &mut TestAppContext) -> Option<String> {
        self.view.read_with(cx, |view, _| {
            let explorer = &view.repository.as_ref().unwrap().explorer;
            explorer.focused_ix().map(|ix| explorer.rows()[ix].path.clone())
        })
    }

    /// Feeds the window a batch of the watcher, as it would arrive.
    fn files_changed(&self, changes: &[&str], cx: &mut TestAppContext) {
        let batch = Batch {
            changes: changes.iter().map(|path| Change::Worktree((*path).into())).collect(),
            rescan: false,
        };
        let view = self.view.clone();
        self.update(cx, |window, cx| {
            view.update(cx, |view, cx| view.files_changed(&batch, window, cx))
        });
        cx.run_until_parked();
    }

    fn click_row(&self, path: &str, cx: &mut TestAppContext) {
        self.click(explorer_row_id(path), cx);
        cx.run_until_parked();
    }

    pub(super) fn explorer_focused(&self, cx: &mut TestAppContext) -> bool {
        let view = self.view.clone();
        self.update(cx, |window, cx| view.read(cx).explorer_focus.is_focused(window))
    }
}

/// A repository with a small tree, everything committed but `src/main.rs`.
fn project() -> TempDir {
    let repository = new_repository();
    let path = repository.path();
    write(path, "Cargo.toml", "[package]\n");
    write(path, "README.md", "readme\n");
    write(path, "src/main.rs", "fn main() {}\n");
    write(path, "src/git/read.rs", "// read\n");
    write(path, "src/git/mod.rs", "mod read;\n");
    commit_all(path);
    write(path, "src/main.rs", "fn main() { run() }\n");
    repository
}

/// `explorer`「单击文件」, `file-editor`「默认不预览」: with the setting as it
/// comes, clicks open tabs that stay, and the keyboard stays in the tree.
#[gpui_kit::test]
async fn clicks_open_tabs_that_stay_by_default(cx: &mut TestAppContext) {
    let repository = project();
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.wait_for(&[(Changes, "src/main.rs")], cx).await;
    harness.show_explorer(cx);
    harness.click_row("README.md", cx);
    harness.click_row("Cargo.toml", cx);
    assert_eq!(
        harness.tabs(cx),
        [harness.file_tab("README.md"), harness.file_tab("Cargo.toml")]
    );
    assert!(!harness.is_preview(&harness.file_tab("README.md"), cx));
    assert!(!harness.is_preview(&harness.file_tab("Cargo.toml"), cx));
    assert!(harness.explorer_focused(cx));
}

#[gpui_kit::test]
async fn the_activity_bar_switches_the_side_bar(cx: &mut TestAppContext) {
    let repository = repository_with_changes(&["a.txt", "b.txt", "c.txt"]);
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness
        .wait_for(&[(Changes, "a.txt"), (Changes, "b.txt"), (Changes, "c.txt")], cx)
        .await;
    // Source Control by default.
    harness.update(cx, |window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("activity-scm").selected(), Some(true));
        assert!(window.try_find("explorer-section").is_none());
    });

    harness.show_explorer(cx);
    harness.update(cx, |window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find("activity-explorer").selected(), Some(true));
        assert_eq!(window.find("activity-scm").selected(), Some(false));
        assert!(window.try_find("scm-group-changes").is_none());
    });
    // The number of changes stays on Source Control's icon.
    assert_eq!(harness.label("activity-scm-badge", cx).as_deref(), Some("3"));
}

#[gpui_kit::test]
async fn switching_views_keeps_the_side_bar_width(cx: &mut TestAppContext) {
    let repository = project();
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.wait_for(&[(Changes, "src/main.rs")], cx).await;
    let width = |id: &'static str, cx: &mut TestAppContext| {
        harness.update(cx, |window, cx| {
            window.render_frame(cx);
            window.find(id).bounds().size.width
        })
    };
    let before = width("scm-group-changes", cx);
    // Dragging the edge between the side bar and the editor widens it.
    let edge = harness.update(cx, |window, cx| {
        window.render_frame(cx);
        let bounds = window.find("scm-group-changes").bounds();
        point(bounds.right() + px(1.), bounds.top())
    });
    harness.update(cx, |window, cx| {
        window.drag(edge, edge + point(px(100.), px(0.)), cx)
    });
    cx.run_until_parked();
    let widened = width("scm-group-changes", cx);
    assert!(widened > before + px(50.), "{before:?} -> {widened:?}");

    harness.show_explorer(cx);
    assert_eq!(width("explorer-section", cx), widened);
}

/// The side bar narrows no further than VS Code's `minimumWidth`, 170px.
#[gpui_kit::test]
async fn the_side_bar_stops_at_its_minimum_width(cx: &mut TestAppContext) {
    let repository = project();
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.wait_for(&[(Changes, "src/main.rs")], cx).await;
    let bounds = |cx: &mut TestAppContext| {
        harness.update(cx, |window, cx| {
            window.render_frame(cx);
            window.find("scm-group-changes").bounds()
        })
    };
    let before = bounds(cx);
    let edge = point(before.right() + px(1.), before.top());
    harness.update(cx, |window, cx| {
        window.drag(edge, edge - point(px(250.), px(0.)), cx)
    });
    cx.run_until_parked();
    // The side bar starts at 300px.
    assert_eq!(bounds(cx).size.width, before.size.width - px(300. - 170.));
}

/// Like VS Code, resizing the window (maximizing it, say) goes entirely
/// to the editor; the side bar keeps the width it has.
#[gpui_kit::test]
async fn resizing_the_window_keeps_the_side_bar_width(cx: &mut TestAppContext) {
    let repository = project();
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.wait_for(&[(Changes, "src/main.rs")], cx).await;
    let width = |cx: &mut TestAppContext| {
        harness.update(cx, |window, cx| {
            window.render_frame(cx);
            window.find("scm-group-changes").bounds().size.width
        })
    };
    let before = width(cx);

    let window = VisualTestContext::from_window(harness.handle, cx);
    for size in [size(px(2000.), px(1200.)), size(px(900.), px(700.))] {
        window.simulate_resize(size);
        window.run_until_parked();
        assert_eq!(width(cx), before, "{size:?}");
    }
}

#[gpui_kit::test]
async fn the_welcome_page_has_no_activity_bar(cx: &mut TestAppContext) {
    let harness = open_window(None, cx);
    harness.update(cx, |window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("activity-explorer").is_none());
    });
}

#[gpui_kit::test]
async fn the_tree_lists_folders_first_without_git(cx: &mut TestAppContext) {
    let repository = project();
    let path = repository.path();
    for name in ["b.rs", "A.rs", "file10.txt", "file2.txt"] {
        write(path, name, "");
    }
    let harness = open_window(Some(path.to_path_buf()), cx);
    harness.wait_for(&[(Changes, "A.rs"), (Changes, "b.rs"), (Changes, "file10.txt"), (Changes, "file2.txt"), (Changes, "src/main.rs")], cx).await;
    harness.show_explorer(cx);

    assert_eq!(
        harness.explorer_rows(cx),
        ["src", "A.rs", "b.rs", "Cargo.toml", "file2.txt", "file10.txt", "README.md"]
    );
    let folder = path.file_name().unwrap().to_string_lossy().to_uppercase();
    assert_eq!(harness.label("explorer-section", cx), Some(folder));
}

#[gpui_kit::test]
async fn clicks_expand_folders_and_open_files(cx: &mut TestAppContext) {
    let repository = project();
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    // `explorer`「开启预览时单击文件」.
    harness.enable_previews(cx);
    harness.wait_for(&[(Changes, "src/main.rs")], cx).await;
    // Opening the change shows its file in the explorer.
    harness.click(file_row_id(Changes, "src/main.rs"), cx);
    harness.show_explorer(cx);
    // The change opened above, and its folder with it.
    assert_eq!(
        harness.explorer_rows(cx),
        ["src", "  git", "  main.rs", "Cargo.toml", "README.md"]
    );
    assert_eq!(harness.explorer_selected(cx).as_deref(), Some("src/main.rs"));

    // A click on an open folder closes it, and opens it again.
    harness.click_row("src", cx);
    assert_eq!(harness.explorer_rows(cx), ["src", "Cargo.toml", "README.md"]);
    harness.click_row("src", cx);
    assert_eq!(harness.explorer_rows(cx).len(), 5);

    // A click opens a preview and leaves the keyboard in the tree.
    harness.click_row("README.md", cx);
    assert_eq!(harness.active_tab(cx), Some(harness.file_tab("README.md")));
    assert!(harness.tabs(cx).contains(&harness.file_tab("README.md")));
    assert!(harness.explorer_focused(cx));
    harness.view.read_with(cx, |view, _| {
        assert!(view.editors.group.is_preview(&harness.file_tab("README.md")))
    });

    // A double click opens it for good and moves the keyboard to the editor.
    harness.update(cx, |window, cx| {
        window.render_frame(cx);
        window.double_click(explorer_row_id("Cargo.toml"), cx);
    });
    cx.run_until_parked();
    harness.view.read_with(cx, |view, _| {
        assert!(!view.editors.group.is_preview(&harness.file_tab("Cargo.toml")))
    });
    assert!(!harness.explorer_focused(cx));
    // The preview it replaced is gone.
    assert!(!harness.tabs(cx).contains(&harness.file_tab("README.md")));
}

/// `explorer`「键盘折叠」, and the arrows of 「资源管理器的键盘操作」: they move
/// the focus; the selection stays on the row clicked.
#[gpui_kit::test]
async fn the_keyboard_moves_and_folds(cx: &mut TestAppContext) {
    let repository = project();
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.wait_for(&[(Changes, "src/main.rs")], cx).await;
    // Opening the change shows its file in the explorer.
    harness.click(file_row_id(Changes, "src/main.rs"), cx);
    harness.show_explorer(cx);
    harness.click_row("src/main.rs", cx);

    harness.key("left", cx);
    assert_eq!(harness.explorer_focus_row(cx).as_deref(), Some("src"));
    harness.key("left", cx);
    assert_eq!(harness.explorer_rows(cx), ["src", "Cargo.toml", "README.md"]);
    harness.key("right", cx);
    assert_eq!(harness.explorer_rows(cx).len(), 5);
    harness.key("right", cx);
    assert_eq!(harness.explorer_focus_row(cx).as_deref(), Some("src/git"));
    harness.key("down", cx);
    harness.key("down", cx);
    assert_eq!(harness.explorer_focus_row(cx).as_deref(), Some("Cargo.toml"));
    harness.key("ctrl-p", cx);
    assert_eq!(harness.explorer_focus_row(cx).as_deref(), Some("src/main.rs"));
    harness.key("ctrl-n", cx);
    harness.key("cmd-up", cx);
    assert_eq!(harness.explorer_focus_row(cx).as_deref(), Some("Cargo.toml"), "a root entry has no folder to go up to");
    // None of it moved the selection.
    assert_eq!(harness.explorer_selected(cx).as_deref(), Some("src/main.rs"));

    harness.key("up", cx);
    harness.key("cmd-down", cx);
    harness.view.read_with(cx, |view, _| {
        assert!(!view.editors.group.is_preview(&harness.file_tab("src/main.rs")))
    });
    assert!(!harness.explorer_focused(cx), "⌘↓ hands the keyboard to the editor");
}

/// `explorer`「方向键不改变选中」.
#[gpui_kit::test]
async fn arrows_leave_the_selection(cx: &mut TestAppContext) {
    let repository = project();
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.wait_for(&[(Changes, "src/main.rs")], cx).await;
    harness.show_explorer(cx);
    harness.click_row("Cargo.toml", cx);
    let tabs = harness.tabs(cx);
    harness.key("down", cx);
    harness.key("down", cx);
    assert_eq!(harness.explorer_focus_row(cx).as_deref(), Some("README.md"), "the last row stops it");
    assert_eq!(harness.explorer_selected(cx).as_deref(), Some("Cargo.toml"));
    assert_eq!(harness.tabs(cx), tabs);
    // The selection and the focus draw apart: the outline on the focused
    // row, the background on the selected one.
    harness.update(cx, |window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find(explorer_row_id("Cargo.toml")).selected(), Some(true));
        assert_eq!(window.find(explorer_row_id("README.md")).selected(), Some(false));
    });
}

/// `explorer`「空格展开文件夹」「空格打开文件」「Enter 不打开文件」.
#[gpui_kit::test]
async fn space_toggles_folders_and_opens_files(cx: &mut TestAppContext) {
    let repository = project();
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.wait_for(&[(Changes, "src/main.rs")], cx).await;
    harness.show_explorer(cx);
    harness.click_row("README.md", cx);
    harness.key("home", cx);
    assert_eq!(harness.explorer_focus_row(cx).as_deref(), Some("src"));
    harness.key("space", cx);
    assert_eq!(harness.explorer_rows(cx).len(), 5);
    assert_eq!(harness.explorer_selected(cx).as_deref(), Some("README.md"));
    harness.key("space", cx);
    assert_eq!(harness.explorer_rows(cx), ["src", "Cargo.toml", "README.md"]);

    harness.key("down", cx);
    let tabs = harness.tabs(cx);
    harness.key("enter", cx);
    assert_eq!(harness.tabs(cx), tabs, "Enter opens nothing");
    assert_eq!(harness.explorer_selected(cx).as_deref(), Some("README.md"));

    harness.key("space", cx);
    assert_eq!(harness.explorer_selected(cx).as_deref(), Some("Cargo.toml"));
    assert_eq!(harness.active_tab(cx), Some(harness.file_tab("Cargo.toml")));
    assert!(!harness.is_preview(&harness.file_tab("Cargo.toml"), cx), "previews are off by default");
    assert!(harness.explorer_focused(cx));
}

/// `explorer`「Esc 清除选择」「Home 与 End」「全部折叠的快捷键」.
#[gpui_kit::test]
async fn escape_home_end_and_collapse_all(cx: &mut TestAppContext) {
    let repository = project();
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.wait_for(&[(Changes, "src/main.rs")], cx).await;
    harness.show_explorer(cx);
    harness.click_row("README.md", cx);
    harness.key("escape", cx);
    assert_eq!(harness.explorer_focus_row(cx), None);
    assert_eq!(harness.explorer_selected(cx), None);
    harness.update(cx, |window, cx| {
        window.render_frame(cx);
        assert_eq!(window.find(explorer_row_id("README.md")).selected(), Some(false));
    });
    harness.key("down", cx);
    assert_eq!(harness.explorer_focus_row(cx).as_deref(), Some("src"));

    harness.key("end", cx);
    assert_eq!(harness.explorer_focus_row(cx).as_deref(), Some("README.md"));
    harness.key("home", cx);
    assert_eq!(harness.explorer_focus_row(cx).as_deref(), Some("src"));

    harness.key("right", cx);
    harness.key("right", cx);
    harness.key("right", cx);
    assert_eq!(harness.explorer_rows(cx).len(), 7);
    harness.key("cmd-left", cx);
    assert_eq!(harness.explorer_rows(cx), ["src", "Cargo.toml", "README.md"]);
}

#[gpui_kit::test]
async fn collapse_all_folds_every_folder(cx: &mut TestAppContext) {
    let repository = project();
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.wait_for(&[(Changes, "src/main.rs")], cx).await;
    // Opening the change shows its file in the explorer.
    harness.click(file_row_id(Changes, "src/main.rs"), cx);
    harness.show_explorer(cx);
    harness.click_row("src/git", cx);
    assert_eq!(harness.explorer_rows(cx).len(), 7);

    harness.click_row_action("explorer-section".into(), "explorer-collapse-all", cx);
    cx.run_until_parked();
    assert_eq!(harness.explorer_rows(cx), ["src", "Cargo.toml", "README.md"]);
}

#[gpui_kit::test]
async fn the_active_file_is_revealed(cx: &mut TestAppContext) {
    let repository = project();
    write(repository.path(), "src/git/read.rs", "// changed\n");
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness
        .wait_for(&[(Changes, "src/git/read.rs"), (Changes, "src/main.rs")], cx)
        .await;

    harness.click(file_row_id(Changes, "src/git/read.rs"), cx);
    cx.run_until_parked();
    harness.show_explorer(cx);
    assert_eq!(
        harness.explorer_rows(cx),
        ["src", "  git", "    mod.rs", "    read.rs", "  main.rs", "Cargo.toml", "README.md"]
    );
    assert_eq!(harness.explorer_selected(cx).as_deref(), Some("src/git/read.rs"));
}

/// `explorer`「被忽略的文件照常定位」 (it used to stop at ignored folders) and
/// 「node_modules 不定位」.
#[gpui_kit::test]
async fn ignored_files_are_revealed_but_not_node_modules(cx: &mut TestAppContext) {
    let repository = project();
    let path = repository.path();
    write(path, ".gitignore", "target/\nnode_modules/\n");
    git(path, &["add", ".gitignore"]);
    git(path, &["commit", "--quiet", "--message", "ignore"]);
    write(path, "target/debug/build.log", "built\n");
    write(path, "node_modules/lodash/index.js", "module\n");
    let harness = open_window(Some(path.to_path_buf()), cx);
    harness.wait_for(&[(Changes, "src/main.rs")], cx).await;
    harness.show_explorer(cx);
    harness.click_row("README.md", cx);

    let view = harness.view.clone();
    let open = |file: &str, cx: &mut TestAppContext| {
        harness.update(cx, |window, cx| {
            view.update(cx, |view, cx| view.open_tab(harness.file_tab(file), OpenAs::Peek, window, cx))
        });
        cx.run_until_parked();
    };
    open("target/debug/build.log", cx);
    // `target/debug` holds one folder: a chain row (「紧凑文件夹」).
    assert!(harness.explorer_rows(cx).contains(&"target/debug".to_owned()));
    assert!(harness.explorer_rows(cx).contains(&"  build.log".to_owned()));
    assert_eq!(harness.explorer_selected(cx).as_deref(), Some("target/debug/build.log"));

    open("node_modules/lodash/index.js", cx);
    assert!(harness.explorer_rows(cx).contains(&"node_modules".to_owned()));
    assert!(!harness.explorer_rows(cx).iter().any(|row| row.contains("lodash")));
    assert_eq!(harness.explorer_selected(cx).as_deref(), Some("target/debug/build.log"));
}

/// `explorer`「滚动到中间」: a row out of view comes to the middle.
#[gpui_kit::test]
async fn a_revealed_row_out_of_view_scrolls_to_the_middle(cx: &mut TestAppContext) {
    let repository = project();
    let path = repository.path();
    for file in 0..200 {
        write(path, &format!("many/{file:03}.txt"), "");
    }
    commit_all(path);
    let harness = open_window(Some(path.to_path_buf()), cx);
    harness.wait_for(&[], cx).await;
    harness.show_explorer(cx);
    harness.click_row("many", cx);
    assert!(harness.explorer_rows(cx).len() > 200);

    let view = harness.view.clone();
    harness.update(cx, |window, cx| {
        view.update(cx, |view, cx| view.open_tab(harness.file_tab("many/150.txt"), OpenAs::Peek, window, cx))
    });
    cx.run_until_parked();
    let (tree, row) = harness.update(cx, |window, cx| {
        window.render_frame(cx);
        let tree = window.find("explorer-tree").bounds();
        (tree, window.find(explorer_row_id("many/150.txt")).bounds())
    });
    let middle = tree.center().y;
    assert!(
        (row.center().y - middle).abs() < px(22.),
        "the row at {:?}, the tree's middle at {middle:?}",
        row.center().y
    );
}

#[gpui_kit::test]
async fn a_new_file_shows_in_its_open_folder(cx: &mut TestAppContext) {
    let repository = project();
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.wait_for(&[(Changes, "src/main.rs")], cx).await;
    // Opening the change shows its file in the explorer.
    harness.click(file_row_id(Changes, "src/main.rs"), cx);
    harness.show_explorer(cx);

    write(repository.path(), "src/util.rs", "pub fn run() {}\n");
    harness.files_changed(&["src/util.rs"], cx);
    assert_eq!(
        harness.explorer_rows(cx),
        ["src", "  git", "  main.rs", "  util.rs", "Cargo.toml", "README.md"]
    );
    harness.wait_for(&[(Changes, "src/main.rs"), (Changes, "src/util.rs")], cx).await;
    harness.view.read_with(cx, |view, _| {
        let repository = view.repository.as_ref().unwrap();
        assert_eq!(
            repository.decorations.get("src/util.rs"),
            Some(crate::git::StatusLetter::Untracked)
        );
    });
}

/// The explorer's cost follows what is expanded, not the repository's size:
/// a build folder of 200 000 files does not slow opening, and a folder of
/// 5000 entries rebuilds and draws within a frame. Slow to set up, so run on
/// demand: `cargo test --lib explorer_scales -- --ignored --nocapture`.
#[gpui_kit::test]
#[ignore]
async fn explorer_scales_with_what_is_expanded(cx: &mut TestAppContext) {
    use std::time::Instant;
    let repository = project();
    let path = repository.path();
    write(path, ".gitignore", "target/\n");
    commit_all(path);
    for folder in 0..200 {
        let dir = path.join(format!("target/debug/{folder}"));
        std::fs::create_dir_all(&dir).unwrap();
        for file in 0..1000 {
            std::fs::write(dir.join(format!("{file}.o")), "").unwrap();
        }
    }
    let big = path.join("big");
    std::fs::create_dir_all(&big).unwrap();
    for file in 0..5000 {
        std::fs::write(big.join(format!("entry{file}.txt")), "").unwrap();
    }
    commit_all(path);

    let started = Instant::now();
    let harness = open_window(Some(path.to_path_buf()), cx);
    harness.wait_for(&[], cx).await;
    harness.show_explorer(cx);
    let opened = started.elapsed();
    assert!(harness.explorer_rows(cx).contains(&"target".to_owned()));
    println!("opened with 200 000 ignored files: {opened:?}");

    // Read the big folder, then time the rebuild and the frame on their own.
    harness.click_row("big", cx);
    harness.click_row("big", cx);
    let view = harness.view.clone();
    let rebuild = view.update(cx, |view, _| {
        let explorer = &mut view.repository.as_mut().unwrap().explorer;
        let started = Instant::now();
        explorer.expand("big");
        started.elapsed()
    });
    assert!(harness.explorer_rows(cx).len() > 5000);
    let frame = harness.update(cx, |window, cx| {
        let started = Instant::now();
        window.render_frame(cx);
        started.elapsed()
    });
    println!("5000 entries: rebuild {rebuild:?}, frame {frame:?}");
    assert!(opened.as_secs_f32() < 3., "opening is not slowed by the build folder");
    assert!(rebuild.as_millis() <= 16);
}

/// A repository whose `src` holds one folder, holding one folder, holding
/// a file: `src/main/java/App.java`, which is changed.
fn java_project() -> TempDir {
    let repository = new_repository();
    let path = repository.path();
    write(path, "Cargo.toml", "[package]\n");
    write(path, "src/main/java/App.java", "class App {}\n");
    commit_all(path);
    write(path, "src/main/java/App.java", "class App { }\n");
    repository
}

/// `explorer`「合并单子文件夹链」「再折叠」「合并行的 git 颜色」.
#[gpui_kit::test]
async fn single_folder_chains_show_as_one_row(cx: &mut TestAppContext) {
    let repository = java_project();
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.wait_for(&[(Changes, "src/main/java/App.java")], cx).await;
    harness.show_explorer(cx);
    assert_eq!(harness.explorer_rows(cx), ["src", "Cargo.toml"]);

    harness.click_row("src", cx);
    assert_eq!(harness.explorer_rows(cx), ["src/main/java", "  App.java", "Cargo.toml"]);
    assert_eq!(harness.label(explorer_row_id("src/main/java"), cx).as_deref(), Some("src/main/java"));
    harness.view.read_with(cx, |view, _| {
        let repository = view.repository.as_ref().unwrap();
        assert_eq!(
            repository.decorations.get("src/main/java"),
            Some(crate::git::StatusLetter::Modified),
            "the row takes its last folder's color and dot"
        );
    });

    harness.click_row("src/main/java", cx);
    assert_eq!(harness.explorer_rows(cx), ["src/main/java", "Cargo.toml"]);
    harness.click_row("src/main/java", cx);
    assert_eq!(harness.explorer_rows(cx), ["src/main/java", "  App.java", "Cargo.toml"]);
}

/// `explorer`「新增条目后拆开」.
#[gpui_kit::test]
async fn a_chain_splits_when_its_head_gains_an_entry(cx: &mut TestAppContext) {
    let repository = java_project();
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.wait_for(&[(Changes, "src/main/java/App.java")], cx).await;
    harness.show_explorer(cx);
    harness.click_row("src", cx);

    std::fs::create_dir(repository.path().join("src/test")).unwrap();
    harness.files_changed(&["src/test"], cx);
    assert_eq!(
        harness.explorer_rows(cx),
        ["src", "  main/java", "    App.java", "  test", "Cargo.toml"]
    );
}

/// `explorer`「点击中间一段」「键盘在段间移动」: the segment pressed, then the
/// arrows, move the underline; past the first segment ← folds the row.
#[gpui_kit::test]
async fn segments_take_the_mouse_and_the_arrows(cx: &mut TestAppContext) {
    let repository = java_project();
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.wait_for(&[(Changes, "src/main/java/App.java")], cx).await;
    harness.show_explorer(cx);
    harness.click_row("src", cx);
    let segment = |cx: &mut TestAppContext| {
        harness.view.read_with(cx, |view, _| view.repository.as_ref().unwrap().explorer.active_segment())
    };
    let underlined = |cx: &mut TestAppContext| {
        harness.update(cx, |window, cx| {
            window.render_frame(cx);
            ["src", "src/main", "src/main/java"]
                .into_iter()
                .filter(|path| window.find(explorer_segment_id(path)).selected() == Some(true))
                .collect::<Vec<_>>()
        })
    };

    // Pressing `main` makes it the active segment; the click still folds
    // the whole row.
    harness.click(explorer_segment_id("src/main"), cx);
    cx.run_until_parked();
    assert_eq!(segment(cx), Some(1));
    assert_eq!(harness.explorer_rows(cx), ["src/main/java", "Cargo.toml"]);
    assert_eq!(underlined(cx), ["src/main"]);

    harness.key("end", cx);
    assert_eq!(underlined(cx), ["src/main/java"]);
    harness.key("left", cx);
    assert_eq!(underlined(cx), ["src/main"]);
    harness.key("left", cx);
    harness.key("left", cx);
    assert_eq!(segment(cx), Some(0));
    harness.key("right", cx);
    harness.key("right", cx);
    assert_eq!(segment(cx), Some(2));
    // At the last segment → is the row's own: it opens.
    harness.key("right", cx);
    assert_eq!(harness.explorer_rows(cx).len(), 3);
    harness.key("home", cx);
    assert_eq!(segment(cx), Some(0));
    harness.key("home", cx);
    assert_eq!(harness.explorer_focus_row(cx).as_deref(), Some("src/main/java"), "already the first row");
    // Another row starts again at its last segment.
    harness.key("down", cx);
    harness.key("up", cx);
    assert_eq!(segment(cx), Some(2));
}

/// `explorer`「按前缀跳转」「停顿后重新开始」.
#[gpui_kit::test]
async fn typing_moves_the_focus_to_a_match(cx: &mut TestAppContext) {
    let repository = project();
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.wait_for(&[(Changes, "src/main.rs")], cx).await;
    harness.show_explorer(cx);
    harness.click_row("src", cx);
    harness.click_row("src", cx);
    assert_eq!(harness.explorer_rows(cx), ["src", "Cargo.toml", "README.md"]);

    harness.key("r", cx);
    harness.key("e", cx);
    assert_eq!(harness.explorer_focus_row(cx).as_deref(), Some("README.md"));
    assert_eq!(harness.explorer_selected(cx).as_deref(), Some("src"), "the selection stays");

    cx.executor().advance_clock(Duration::from_millis(800));
    cx.run_until_parked();
    harness.key("c", cx);
    assert_eq!(harness.explorer_focus_row(cx).as_deref(), Some("Cargo.toml"));
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    harness.key("s", cx);
    assert_eq!(harness.explorer_focus_row(cx).as_deref(), Some("src"), "round from the top");
    // Within the pause, the word grows and looks from the focused row on.
    harness.key("r", cx);
    assert_eq!(harness.explorer_focus_row(cx).as_deref(), Some("src"));
    harness.key("x", cx);
    assert_eq!(harness.explorer_focus_row(cx).as_deref(), Some("src"), "no match leaves it");
}

impl Harness {
    fn hover(&self, id: impl Into<ElementId>, cx: &mut TestAppContext) {
        let id = id.into();
        self.update(cx, |window, cx| {
            window.render_frame(cx);
            window.hover(id, cx);
            window.render_frame(cx);
        });
    }

    fn has(&self, id: &'static str, cx: &mut TestAppContext) -> bool {
        self.update(cx, |window, cx| {
            window.render_frame(cx);
            window.try_find(id).is_some()
        })
    }
}

/// `explorer`「鼠标在文件树上时显示按钮」「折叠的区域不显示按钮」.
#[gpui_kit::test]
async fn the_section_buttons_follow_the_pointer_and_the_keyboard(cx: &mut TestAppContext) {
    let repository = project();
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.wait_for(&[(Changes, "src/main.rs")], cx).await;
    harness.show_explorer(cx);
    // ⌘⇧E-like: the activity bar puts the keyboard in the tree.
    let view = harness.view.clone();
    harness.update(cx, |window, cx| window.focus(&view.read(cx).focus_handle.clone(), cx));
    harness.hover("activity-scm", cx);
    assert!(!harness.has("explorer-refresh", cx));

    harness.hover(explorer_row_id("README.md"), cx);
    assert!(harness.has("explorer-refresh", cx));
    assert!(harness.has("explorer-collapse-all", cx));
    harness.hover("activity-scm", cx);
    assert!(!harness.has("explorer-refresh", cx), "gone with the pointer");

    // The keyboard in the tree keeps them.
    harness.click_row("README.md", cx);
    harness.hover("activity-scm", cx);
    assert!(harness.has("explorer-refresh", cx));

    // A folded section shows none, hovered or focused.
    harness.click("explorer-section", cx);
    harness.hover("explorer-section", cx);
    assert!(!harness.has("explorer-refresh", cx));
    assert!(!harness.has("explorer-collapse-all", cx));
}

/// `explorer`「刷新资源管理器」: what the watcher missed shows; what is
/// expanded and selected stays.
#[gpui_kit::test]
async fn refreshing_reads_the_open_folders_again(cx: &mut TestAppContext) {
    let repository = project();
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.wait_for(&[(Changes, "src/main.rs")], cx).await;
    harness.show_explorer(cx);
    harness.click_row("src", cx);
    harness.click_row("src/main.rs", cx);
    write(repository.path(), "src/new.rs", "");
    assert!(!harness.explorer_rows(cx).contains(&"  new.rs".to_owned()));

    harness.click_row_action(explorer_row_id("src/main.rs"), "explorer-refresh", cx);
    cx.run_until_parked();
    assert_eq!(
        harness.explorer_rows(cx),
        ["src", "  git", "  main.rs", "  new.rs", "Cargo.toml", "README.md"]
    );
    assert_eq!(harness.explorer_selected(cx).as_deref(), Some("src/main.rs"));
}

/// `explorer`「当前层级常亮」「悬停时显示其余参考线」.
#[gpui_kit::test]
async fn the_active_level_guides_always_show(cx: &mut TestAppContext) {
    use crate::theme::colors;
    let repository = project();
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.wait_for(&[(Changes, "src/main.rs")], cx).await;
    harness.show_explorer(cx);
    harness.click_row("src", cx);
    harness.click_row("src/main.rs", cx);
    harness.hover("activity-scm", cx);
    let guides = |path: &str, cx: &mut TestAppContext| {
        harness.view.read_with(cx, |view, _| {
            let ix = view.repository.as_ref().unwrap().explorer.row(path).unwrap().0;
            view.explorer_guides(ix)
        })
    };
    let (lit, faint) = (colors::tree_indent_guide(), colors::tree_inactive_indent_guide());
    assert_eq!(guides("src/main.rs", cx), [Some(lit)]);
    assert_eq!(guides("src/git", cx), [Some(lit)]);
    harness.update(cx, |window, cx| {
        window.render_frame(cx);
        assert!(window.try_find(explorer_guide_id("src/main.rs", 0)).is_some());
    });

    harness.click_row("src/git", cx);
    harness.click_row("src/git/mod.rs", cx);
    harness.hover("activity-scm", cx);
    assert_eq!(guides("src/git/mod.rs", cx), [None, Some(lit)], "only the selected row's level");
    assert_eq!(guides("src/main.rs", cx), [None]);
    harness.update(cx, |window, cx| {
        window.render_frame(cx);
        assert!(window.try_find(explorer_guide_id("src/main.rs", 0)).is_none());
    });

    harness.hover(explorer_row_id("README.md"), cx);
    assert_eq!(guides("src/git/mod.rs", cx), [Some(faint), Some(lit)]);
    assert_eq!(guides("src/main.rs", cx), [Some(faint)]);
}
