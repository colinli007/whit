//! The window's title and the dot of unsaved edits (`workbench-layout`「窗口
//! 标题」).
use super::*;

impl Harness {
    /// The title the window was given, as the test platform keeps it.
    fn title(&self, cx: &mut TestAppContext) -> String {
        self.update(cx, |window, cx| window.render_frame(cx));
        VisualTestContext::from_window(self.handle, cx)
            .window_title()
            .unwrap_or_default()
    }

    fn edited(&self, cx: &mut TestAppContext) -> bool {
        self.update(cx, |window, cx| window.render_frame(cx));
        self.view.read_with(cx, |view, _| view.chrome.as_ref().is_some_and(|chrome| chrome.edited))
    }

    fn folder(&self) -> String {
        let folder = self.folder.as_ref().expect("a folder");
        folder.file_name().unwrap().to_string_lossy().into_owned()
    }
}

/// 「没有标签」 and 「打开文件后的标题」.
#[gpui_kit::test]
async fn the_title_names_the_tab_and_the_folder(cx: &mut TestAppContext) {
    let repository = repository_with_changes(&["a.txt", "src/main.rs"]);
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.wait_for(&[(Changes, "a.txt"), (Changes, "src/main.rs")], cx).await;
    let folder = harness.folder();
    assert_eq!(harness.title(cx), folder);

    harness.open_file("src/main.rs", cx);
    assert_eq!(harness.title(cx), format!("main.rs — {folder}"));
    harness.click(file_row_id(Changes, "a.txt"), cx);
    assert_eq!(harness.title(cx), format!("a.txt (工作树) — {folder}"));
}

/// 「欢迎页上打开设置」.
#[gpui_kit::test]
async fn the_welcome_page_s_title(cx: &mut TestAppContext) {
    let harness = open_window(None, cx);
    assert_eq!(harness.title(cx), "Whit");
    harness.open_settings(cx);
    assert_eq!(harness.title(cx), "设置");
    harness.press("cmd-w", cx);
    cx.run_until_parked();
    assert_eq!(harness.title(cx), "Whit");
}

/// 「未保存时的关闭按钮」.
#[gpui_kit::test]
async fn unsaved_edits_mark_the_window(cx: &mut TestAppContext) {
    let repository = repository_with_changes(&["a.txt"]);
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.wait_for(&[(Changes, "a.txt")], cx).await;
    harness.open_file("a.txt", cx);
    assert!(!harness.edited(cx));
    harness.update(cx, |window, cx| {
        window.render_frame(cx);
        window.input("x", cx);
    });
    cx.run_until_parked();
    assert!(harness.edited(cx));
    harness.press("cmd-s", cx);
    cx.run_until_parked();
    assert!(!harness.edited(cx));
}

/// VS Code's About dialog: the version as its detail's first line, and 「复制」
/// to copy it.
#[gpui_kit::test]
async fn about_copies_the_version(cx: &mut TestAppContext) {
    let harness = open_window(None, cx);
    harness.update(cx, |window, cx| window.dispatch_action(Box::new(crate::About), cx));
    cx.run_until_parked();
    let detail = concat!("版本: ", env!("CARGO_PKG_VERSION"));
    assert_eq!(cx.pending_prompt(), Some(("Whit".to_owned(), detail.to_owned())));
    cx.simulate_prompt_answer("复制");
    cx.run_until_parked();
    assert_eq!(cx.read_from_clipboard().and_then(|item| item.text()).as_deref(), Some(detail));
}
