//! 「新建文件...」 and 「新建文件夹...」 of the explorer (`explorer`「新建文件
//! 和文件夹」 to 「文件树的空白处」).
use super::*;
use crate::workbench::explorer_create::{NEW_ENTRY_INPUT, NEW_ENTRY_PROBLEM};
use explorer_panel::{explorer_row_id, explorer_segment_id};

/// `src` with `git/read.rs`, `git/mod.rs` and `main.rs`, then `Cargo.toml`
/// and `README.md`, all committed.
fn project() -> TempDir {
    let repository = new_repository();
    let path = repository.path();
    write(path, "Cargo.toml", "[package]\n");
    write(path, "README.md", "readme\n");
    write(path, "src/main.rs", "fn main() {}\n");
    write(path, "src/git/read.rs", "// read\n");
    write(path, "src/git/mod.rs", "mod read;\n");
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

impl Harness {
    /// The rows on screen, two spaces a level, the box's as `<new>`.
    fn tree(&self, cx: &mut TestAppContext) -> Vec<String> {
        self.view.read_with(cx, |view, _| {
            let rows = view.repository.as_ref().unwrap().explorer.rows();
            rows.iter()
                .map(|row| {
                    let name = if row.is_new { "<new>".to_owned() } else { row.name() };
                    format!("{}{name}", "  ".repeat(row.depth))
                })
                .collect()
        })
    }

    fn click_tree_row(&self, path: &str, cx: &mut TestAppContext) {
        self.click(explorer_row_id(path), cx);
        cx.run_until_parked();
    }

    /// Hovers the tree so the section's buttons show, then clicks one.
    fn new_entry(&self, button: &'static str, cx: &mut TestAppContext) {
        self.update(cx, |window, cx| {
            window.render_frame(cx);
            window.hover("explorer-tree", cx);
            window.render_frame(cx);
            window.click(button, cx);
        });
        cx.run_until_parked();
    }

    fn type_name(&self, text: &str, cx: &mut TestAppContext) {
        self.update(cx, |window, cx| {
            window.render_frame(cx);
            window.input(text, cx);
        });
        cx.run_until_parked();
    }

    fn naming(&self, cx: &mut TestAppContext) -> bool {
        self.update(cx, |window, cx| {
            window.render_frame(cx);
            window.try_find(NEW_ENTRY_INPUT).is_some()
        })
    }

    fn problem(&self, cx: &mut TestAppContext) -> Option<String> {
        self.update(cx, |window, cx| {
            window.render_frame(cx);
            window.try_find(NEW_ENTRY_PROBLEM)?.label().map(str::to_owned)
        })
    }

    fn top_of(&self, id: impl Into<ElementId>, cx: &mut TestAppContext) -> Pixels {
        let id = id.into();
        self.update(cx, |window, cx| {
            window.render_frame(cx);
            window.find(id).bounds().origin.y
        })
    }

    fn on_disk(&self, path: &str) -> bool {
        self.folder.as_ref().unwrap().join(path).exists()
    }
}

/// `explorer`「在焦点文件夹中新建」「Enter 创建」「新文件打开编辑」.
#[gpui_kit::test]
async fn a_file_made_in_the_focused_folder_opens(cx: &mut TestAppContext) {
    let repository = project();
    let harness = explorer_on(&repository, cx).await;
    // Open, then folded again: `src` is focused and folded.
    harness.click_tree_row("src", cx);
    harness.click_tree_row("src", cx);
    assert_eq!(harness.tree(cx), ["src", "Cargo.toml", "README.md"]);

    harness.new_entry("explorer-new-file", cx);
    assert_eq!(
        harness.tree(cx),
        ["src", "  git", "  <new>", "  main.rs", "Cargo.toml", "README.md"]
    );
    harness.type_name("util.rs", cx);
    harness.press("enter", cx);
    cx.run_until_parked();

    assert_eq!(std::fs::read(repository.path().join("src/util.rs")).unwrap(), b"");
    assert_eq!(
        harness.tree(cx),
        ["src", "  git", "  main.rs", "  util.rs", "Cargo.toml", "README.md"]
    );
    assert_eq!(harness.explorer_selected(cx).as_deref(), Some("src/util.rs"));
    assert_eq!(harness.active_tab(cx), Some(harness.file_tab("src/util.rs")));
    assert!(!harness.explorer_focused(cx), "the editor has the keyboard");
    assert_eq!(harness.notification_count(cx), 0, "the blur after Enter made nothing again");
}

/// `explorer`「在焦点文件旁边新建」「新文件夹的位置」, and a new folder
/// selected, unopened, the tree keeping the keyboard.
#[gpui_kit::test]
async fn a_folder_made_beside_the_focused_file(cx: &mut TestAppContext) {
    let repository = project();
    let harness = explorer_on(&repository, cx).await;
    harness.click_tree_row("src", cx);
    harness.click_tree_row("src/git", cx);
    harness.click_tree_row("src/git/read.rs", cx);

    harness.new_entry("explorer-new-folder", cx);
    assert_eq!(
        harness.tree(cx)[..5],
        ["src", "  git", "    <new>", "    mod.rs", "    read.rs"]
    );
    harness.type_name("util", cx);
    harness.press("enter", cx);
    cx.run_until_parked();

    assert!(repository.path().join("src/git/util").is_dir());
    assert_eq!(harness.explorer_selected(cx).as_deref(), Some("src/git/util"));
    assert!(harness.tree(cx).contains(&"    util".to_owned()));
    assert!(!harness.view.read_with(cx, |view, _| view.repository.as_ref().unwrap().explorer.is_expanded("src/git/util")));
    assert!(harness.explorer_focused(cx));
    assert_eq!(harness.active_tab(cx), Some(harness.file_tab("src/git/read.rs")));
}

/// `explorer`「没有焦点行时在根目录新建」「新文件的位置」.
#[gpui_kit::test]
async fn without_a_focused_row_the_root_takes_it(cx: &mut TestAppContext) {
    let repository = project();
    let harness = explorer_on(&repository, cx).await;
    harness.click_tree_row("README.md", cx);
    harness.press("escape", cx);
    harness.new_entry("explorer-new-file", cx);
    assert_eq!(harness.tree(cx), ["src", "<new>", "Cargo.toml", "README.md"]);
    harness.press("escape", cx);
    harness.new_entry("explorer-new-folder", cx);
    assert_eq!(harness.tree(cx), ["<new>", "src", "Cargo.toml", "README.md"]);
}

/// `explorer`「输入时不跳转」「Esc 取消」.
#[gpui_kit::test]
async fn keys_go_to_the_box_and_escape_cancels(cx: &mut TestAppContext) {
    let repository = project();
    let harness = explorer_on(&repository, cx).await;
    harness.click_tree_row("src", cx);
    harness.new_entry("explorer-new-file", cx);
    harness.type_name("src", cx);
    harness.press("left", cx);
    harness.press("space", cx);
    assert!(harness.naming(cx));
    assert_eq!(harness.explorer_selected(cx).as_deref(), Some("src"));
    assert!(harness.tree(cx).contains(&"  main.rs".to_owned()), "src stays open");
    let typed = harness.view.read_with(cx, |view, cx| {
        view.repository.as_ref().unwrap().creating.as_ref().unwrap().name(cx)
    });
    assert_eq!(typed, "sr c");

    harness.press("escape", cx);
    cx.run_until_parked();
    assert!(!harness.naming(cx));
    assert!(!harness.on_disk("src/sr c"));
    assert!(harness.explorer_focused(cx));
    assert_eq!(harness.notification_count(cx), 0);
}

/// `explorer`「点击别处时创建」「名称为空时点击别处」.
#[gpui_kit::test]
async fn clicking_elsewhere_makes_a_named_entry(cx: &mut TestAppContext) {
    let repository = project();
    let harness = explorer_on(&repository, cx).await;
    harness.new_entry("explorer-new-file", cx);
    harness.click_tree_row("README.md", cx);
    assert!(!harness.naming(cx));
    assert_eq!(harness.tree(cx), ["src", "Cargo.toml", "README.md"]);
    assert_eq!(harness.notification_count(cx), 0);

    harness.new_entry("explorer-new-file", cx);
    harness.type_name("notes.txt", cx);
    // Somewhere that takes no keyboard: the section's title.
    harness.click("explorer-section", cx);
    cx.run_until_parked();
    assert!(harness.on_disk("notes.txt"));
    assert!(!harness.naming(cx));
}

/// Losing the window is losing the keyboard, as in VS Code: a named box
/// makes its entry.
#[gpui_kit::test]
async fn leaving_the_window_makes_a_named_entry(cx: &mut TestAppContext) {
    let repository = project();
    let harness = explorer_on(&repository, cx).await;
    harness.update(cx, |window, _| window.activate_window());
    cx.run_until_parked();
    harness.new_entry("explorer-new-file", cx);
    harness.type_name("away.txt", cx);
    VisualTestContext::from_window(harness.handle, cx).deactivate_window();
    cx.run_until_parked();
    assert!(harness.on_disk("away.txt"));
}

/// `explorer`「滚出可见范围」.
#[gpui_kit::test]
async fn scrolling_the_box_out_of_view_cancels(cx: &mut TestAppContext) {
    let repository = project();
    for file in 0..200 {
        write(repository.path(), &format!("file{file}.txt"), "");
    }
    commit_all(repository.path());
    let harness = explorer_on(&repository, cx).await;
    harness.new_entry("explorer-new-file", cx);
    harness.type_name("x.rs", cx);
    harness.update(cx, |window, cx| {
        window.scroll("explorer-tree", ScrollDelta::Pixels(point(px(0.), px(-22.))), cx);
    });
    cx.run_until_parked();
    assert!(harness.naming(cx), "a row down, the box is still in view");
    harness.update(cx, |window, cx| {
        window.scroll("explorer-tree", ScrollDelta::Pixels(point(px(0.), px(-2000.))), cx);
    });
    cx.run_until_parked();
    assert!(!harness.naming(cx));
    assert!(!harness.on_disk("x.rs"));
}

/// `explorer`「已存在的名称」「不显示在树中的条目也算已存在」「空名称」「以斜杠
/// 开头」「不合法的一段」「末尾有空格」; the problem over the rows, which keep
/// their places.
#[gpui_kit::test]
async fn problems_show_under_the_box(cx: &mut TestAppContext) {
    let repository = project();
    let harness = explorer_on(&repository, cx).await;
    harness.click_tree_row("src", cx);
    harness.new_entry("explorer-new-file", cx);
    assert_eq!(harness.problem(cx), None, "nothing at first");
    let main_top = harness.top_of(explorer_row_id("src/main.rs"), cx);

    harness.type_name("main.rs", cx);
    assert_eq!(harness.problem(cx).as_deref(), Some("此位置已存在文件或文件夹 main.rs。请选择其他名称。"));
    assert_eq!(harness.top_of(explorer_row_id("src/main.rs"), cx), main_top);
    harness.press("enter", cx);
    cx.run_until_parked();
    assert!(harness.naming(cx), "Enter on an error keeps the box");
    harness.press("escape", cx);

    // The root, where `.git` hides.
    harness.press("escape", cx);
    harness.new_entry("explorer-new-folder", cx);
    harness.press("enter", cx);
    cx.run_until_parked();
    assert_eq!(harness.problem(cx).as_deref(), Some("必须提供文件或文件夹名。"));
    for (name, problem) in [
        (".git", "此位置已存在文件或文件夹 .git。请选择其他名称。"),
        ("/a", "文件或文件夹名称不能以斜杠开头。"),
        ("a/../b", "名称 a/../b 作为文件或文件夹名无效。请选择其他名称。"),
        ("notes ", "在文件或文件夹名称中检测到的前导或尾随空格。"),
    ] {
        harness.press("cmd-a", cx);
        harness.type_name(name, cx);
        assert_eq!(harness.problem(cx).as_deref(), Some(problem), "{name:?}");
    }
    // A warning lets it through.
    harness.press("enter", cx);
    cx.run_until_parked();
    assert!(repository.path().join("notes ").is_dir());
}

/// `explorer`「一次创建多层」「以斜杠结尾创建文件夹」「新建文件夹后继续新建」.
#[gpui_kit::test]
async fn slashes_make_folders(cx: &mut TestAppContext) {
    let repository = project();
    let harness = explorer_on(&repository, cx).await;
    harness.new_entry("explorer-new-file", cx);
    harness.type_name("a/b/c.rs", cx);
    harness.press("enter", cx);
    cx.run_until_parked();
    assert!(harness.on_disk("a/b/c.rs"));
    assert_eq!(harness.explorer_selected(cx).as_deref(), Some("a/b/c.rs"));
    assert!(harness.tree(cx).contains(&"  c.rs".to_owned()), "{:?}", harness.tree(cx));
    assert_eq!(harness.active_tab(cx), Some(harness.file_tab("a/b/c.rs")));

    harness.click_tree_row("README.md", cx);
    harness.new_entry("explorer-new-file", cx);
    harness.type_name("assets/", cx);
    harness.press("enter", cx);
    cx.run_until_parked();
    assert!(repository.path().join("assets").is_dir());
    assert_eq!(harness.explorer_selected(cx).as_deref(), Some("assets"));
    assert_eq!(harness.active_tab(cx), Some(harness.file_tab("README.md")), "no tab for a folder");

    harness.new_entry("explorer-new-file", cx);
    assert_eq!(
        harness.view.read_with(cx, |view, _| view.repository.as_ref().unwrap().explorer.new_entry().cloned()),
        Some(crate::workbench::explorer::NewEntry { folder: "assets".into(), is_dir: false })
    );
}

/// `explorer`「下级文件夹中已有同名文件」: a notice, the file left alone.
#[gpui_kit::test]
async fn a_file_there_is_left_alone(cx: &mut TestAppContext) {
    let repository = project();
    let harness = explorer_on(&repository, cx).await;
    harness.new_entry("explorer-new-file", cx);
    harness.type_name("src/main.rs", cx);
    harness.press("enter", cx);
    cx.run_until_parked();
    assert_eq!(harness.notification_count(cx), 1);
    assert_eq!(
        std::fs::read_to_string(repository.path().join("src/main.rs")).unwrap(),
        "fn main() {}\n"
    );
}

/// `explorer`「没有写权限」: 「重试」 tries again, with the same name.
#[gpui_kit::test]
async fn retrying_makes_it_once_it_can(cx: &mut TestAppContext) {
    use std::os::unix::fs::PermissionsExt as _;
    let repository = project();
    let harness = explorer_on(&repository, cx).await;
    let locked = repository.path().join("locked");
    std::fs::create_dir(&locked).unwrap();
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o555)).unwrap();
    harness.new_entry("explorer-new-file", cx);
    harness.type_name("locked/a.txt", cx);
    harness.press("enter", cx);
    cx.run_until_parked();
    assert!(!harness.on_disk("locked/a.txt"));
    std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
    harness.notices_shown(cx);
    harness.click("explorer-create-retry", cx);
    cx.run_until_parked();
    assert!(harness.on_disk("locked/a.txt"));
    assert_eq!(harness.active_tab(cx), Some(harness.file_tab("locked/a.txt")));
}

/// `explorer`「在合并行的中间一段新建」: the chain splits at the segment
/// for the box, and merges again once it goes.
#[gpui_kit::test]
async fn naming_in_a_chain_splits_it(cx: &mut TestAppContext) {
    let repository = new_repository();
    write(repository.path(), "lib/main/java/App.java", "class App {}\n");
    write(repository.path(), "Cargo.toml", "");
    commit_all(repository.path());
    let harness = explorer_on(&repository, cx).await;
    harness.click_tree_row("lib", cx);
    assert_eq!(harness.tree(cx), ["lib/main/java", "  App.java", "Cargo.toml"]);
    harness.update(cx, |window, cx| {
        window.render_frame(cx);
        window.right_click(explorer_segment_id("lib/main"), cx);
    });
    harness.update(cx, |window, cx| {
        window.render_frame(cx);
        let item = window.within("popup-menu").find_by_label("新建文件...");
        let id = item.path().last().cloned().expect("the item's id");
        window.click(id, cx);
    });
    cx.run_until_parked();
    assert_eq!(
        harness.tree(cx),
        ["lib/main", "  java", "    App.java", "  <new>", "Cargo.toml"]
    );
    harness.press("escape", cx);
    cx.run_until_parked();
    assert_eq!(harness.tree(cx), ["lib/main/java", "  App.java", "Cargo.toml"]);
}

/// `explorer`「资源管理器的结构」: four buttons, in VS Code's order (their
/// tooltips are checked against VS Code by `scripts/vscode_strings.py`).
#[gpui_kit::test]
async fn the_section_has_four_buttons(cx: &mut TestAppContext) {
    let repository = project();
    let harness = explorer_on(&repository, cx).await;
    let buttons = harness.update(cx, |window, cx| {
        window.render_frame(cx);
        window.hover("explorer-tree", cx);
        window.render_frame(cx);
        ["explorer-new-file", "explorer-new-folder", "explorer-refresh", "explorer-collapse-all"]
            .map(|id| window.find(id).bounds().origin.x)
    });
    assert!(buttons.is_sorted(), "{buttons:?}");
}

impl Harness {
    /// Clicks or right-clicks the blank below the rows: 5 pixels above the
    /// tree's bottom.
    fn click_blank(&self, options: gpui_kit::test::ClickOptions, cx: &mut TestAppContext) {
        self.update(cx, |window, cx| {
            window.render_frame(cx);
            let bounds = window.find("explorer-tree").bounds();
            let at = point(px(20.), bounds.size.height - px(5.));
            window.click_with_options("explorer-tree", options.with_offset(at), cx);
        });
        cx.run_until_parked();
    }
}

/// `explorer`「单击空白处后在根目录新建」.
#[gpui_kit::test]
async fn a_click_on_the_blank_clears_the_focus(cx: &mut TestAppContext) {
    let repository = project();
    let harness = explorer_on(&repository, cx).await;
    harness.click_tree_row("src", cx);
    harness.click_tree_row("src/git", cx);
    harness.click_tree_row("src/git/read.rs", cx);
    harness.click_blank(gpui_kit::test::ClickOptions::new(), cx);
    assert_eq!(harness.explorer_selected(cx), None);
    assert!(harness.explorer_focused(cx));
    harness.new_entry("explorer-new-folder", cx);
    assert_eq!(harness.tree(cx)[0], "<new>");
}

/// `explorer`「双击空白处」.
#[gpui_kit::test]
async fn a_double_click_on_the_blank_starts_a_file(cx: &mut TestAppContext) {
    let repository = project();
    let harness = explorer_on(&repository, cx).await;
    harness.click_tree_row("src", cx);
    harness.click_blank(gpui_kit::test::ClickOptions::new().with_count(2), cx);
    assert!(harness.naming(cx));
    assert_eq!(
        harness.view.read_with(cx, |view, _| view.repository.as_ref().unwrap().explorer.new_entry().cloned()),
        Some(crate::workbench::explorer::NewEntry { folder: String::new(), is_dir: false })
    );
}

/// `explorer`「空白处的右键菜单」: the root's menu; the selection stays.
#[gpui_kit::test]
async fn the_blank_has_the_roots_menu(cx: &mut TestAppContext) {
    let repository = project();
    let harness = explorer_on(&repository, cx).await;
    harness.click_tree_row("src", cx);
    harness.click_tree_row("src/main.rs", cx);
    harness.click_blank(gpui_kit::test::ClickOptions::new().with_button(MouseButton::Right), cx);
    let items = harness.menu_items(
        &["新建文件...", "新建文件夹...", "在 Finder 中显示", "选择以进行比较", "在文件夹中查找...", "复制路径", "复制相对路径"],
        cx,
    );
    assert_eq!(
        items,
        ["新建文件...", "新建文件夹...", "在 Finder 中显示", "-", "在文件夹中查找...", "-", "复制路径", "复制相对路径"]
    );
    assert_eq!(harness.explorer_selected(cx).as_deref(), Some("src/main.rs"));
    harness.choose_from_menu("复制路径", cx);
    assert_eq!(harness.clipboard(cx).as_deref(), canonical(repository.path()).to_str());

    // A row's own menu still acts on the row.
    harness.right_click(explorer_row_id("src/main.rs"), cx);
    harness.choose_from_menu("复制相对路径", cx);
    assert_eq!(harness.clipboard(cx).as_deref(), Some("src/main.rs"));
}

/// `explorer`「列表很长时仍有空白」.
#[gpui_kit::test]
async fn a_long_tree_ends_with_a_blank_row(cx: &mut TestAppContext) {
    let repository = project();
    for file in 0..200 {
        write(repository.path(), &format!("file{file}.txt"), "");
    }
    commit_all(repository.path());
    let harness = explorer_on(&repository, cx).await;
    harness.update(cx, |window, cx| {
        window.render_frame(cx);
        window.scroll("explorer-tree", ScrollDelta::Pixels(point(px(0.), px(-100_000.))), cx);
        window.render_frame(cx);
    });
    let (last, tree) = harness.update(cx, |window, cx| {
        window.render_frame(cx);
        (window.find(explorer_row_id("README.md")).bounds(), window.find("explorer-tree").bounds())
    });
    assert_eq!(tree.bottom() - last.bottom(), px(22.));
    harness.click_blank(gpui_kit::test::ClickOptions::new().with_count(2), cx);
    assert!(harness.naming(cx));
}
