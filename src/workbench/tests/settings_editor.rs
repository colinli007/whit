//! The settings page (`settings-editor`).
use gpui_kit::test::TestQueryExt as _;

use super::*;

impl Harness {
    pub(super) fn open_settings(&self, cx: &mut TestAppContext) {
        self.press("cmd-,", cx);
        cx.run_until_parked();
    }

    pub(super) fn shows_element(&self, id: impl Into<ElementId>, cx: &mut TestAppContext) -> bool {
        let id = id.into();
        self.update(cx, |window, cx| {
            window.render_frame(cx);
            window.try_find(id).is_some()
        })
    }

    pub(super) fn is_selected(&self, id: impl Into<ElementId>, cx: &mut TestAppContext) -> bool {
        let id = id.into();
        self.update(cx, |window, cx| {
            window.render_frame(cx);
            window.find(id).selected() == Some(true)
        })
    }

    /// Clicks the open menu's item labeled `label`.
    pub(super) fn click_menu_item(&self, label: &str, cx: &mut TestAppContext) {
        // Past the menu's opening, which runs on the simulated clock.
        cx.executor().advance_clock(Duration::from_secs(1));
        self.update(cx, |window, cx| {
            window.render_frame(cx);
            let item = window.find_by_label(label);
            let id = item.path().last().cloned().expect("an id");
            window.click(id, cx);
        });
        cx.run_until_parked();
    }

    fn search_focused(&self, cx: &mut TestAppContext) -> bool {
        let view = self.view.clone();
        self.update(cx, |window, cx| {
            let editor = view.read(cx).editors.settings.as_ref().expect("open").editor.clone();
            let search = editor.read(cx).search.clone();
            search.read(cx).focus_handle(cx).contains_focused(window, cx)
        })
    }

    pub(super) fn count(&self, cx: &mut TestAppContext) -> Option<String> {
        self.update(cx, |window, cx| {
            window.render_frame(cx);
            window.try_find("settings-count")?.label().map(str::to_owned)
        })
    }

    /// Scrolls the settings list until `id` is on screen; the Git settings
    /// run past the bottom of the test window.
    fn reveal(&self, id: impl Into<ElementId>, cx: &mut TestAppContext) {
        let id = id.into();
        let scroll = |dy: f32, cx: &mut TestAppContext| {
            self.update(cx, |window, cx| {
                window.render_frame(cx);
                window.scroll("settings-list", ScrollDelta::Pixels(point(px(0.), px(dy))), cx);
            })
        };
        scroll(100_000., cx);
        for _ in 0..50 {
            let shown = self.update(cx, |window, cx| {
                window.render_frame(cx);
                window.try_find(id.clone()).is_some_and(|element| element.visible())
            });
            if shown {
                // Clear of the bottom edge, so a click at its center lands.
                scroll(-100., cx);
                return;
            }
            scroll(-150., cx);
        }
        panic!("{id:?} never came into view");
    }

}

fn setting(id: &str) -> String {
    format!("setting-{id}")
}

#[gpui_kit::test]
async fn the_page_opens_once_with_or_without_a_folder(cx: &mut TestAppContext) {
    let harness = open_window(None, cx);
    harness.open_settings(cx);
    assert_eq!(harness.tabs(cx), [TabKey::Settings]);
    assert!(harness.search_focused(cx), "the keyboard is in the search box");
    assert!(!harness.shows_element("breadcrumbs", cx), "no path to show");
    harness.open_settings(cx);
    assert_eq!(harness.tabs(cx), [TabKey::Settings]);
    harness.press("cmd-w", cx);
    cx.run_until_parked();
    assert!(harness.shows_element("open-folder", cx), "the welcome page again");

    let repository = repository_with_changes(&["a.txt"]);
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.wait_for(&[(Changes, "a.txt")], cx).await;
    harness.click(file_row_id(Changes, "a.txt"), cx);
    let view = harness.view.clone();
    let key = harness.file_tab("a.txt");
    harness.update(cx, |window, cx| {
        view.update(cx, |view, cx| view.open_tab(key, OpenAs::Open, window, cx))
    });
    cx.run_until_parked();
    // Picked by clicking: the diff tab takes no keyboard, the window does.
    let first = harness.tabs(cx)[0].clone();
    harness.click(tab_id(&first), cx);
    cx.run_until_parked();
    harness.open_settings(cx);
    assert_eq!(
        harness.tabs(cx),
        [diff_tab(Changes, "a.txt"), TabKey::Settings, harness.file_tab("a.txt")],
        "right of the active tab"
    );
    assert_eq!(harness.active_tab(cx), Some(TabKey::Settings));
}

#[gpui_kit::test]
async fn the_gear_opens_the_settings(cx: &mut TestAppContext) {
    let repository = repository_with_changes(&["a.txt"]);
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.wait_for(&[(Changes, "a.txt")], cx).await;
    harness.click("activity-manage", cx);
    cx.run_until_parked();
    harness.click_menu_item("设置", cx);
    assert_eq!(harness.active_tab(cx), Some(TabKey::Settings));
}

#[gpui_kit::test]
async fn the_table_of_contents_follows_the_pick_and_the_width(cx: &mut TestAppContext) {
    let harness = open_window(None, cx);
    harness.open_settings(cx);
    assert!(harness.is_selected("settings-toc-差异编辑器", cx));
    harness.click("settings-toc-Git", cx);
    assert!(harness.is_selected("settings-toc-Git", cx));
    assert!(!harness.is_selected("settings-toc-差异编辑器", cx));

    let window = VisualTestContext::from_window(harness.handle, cx);
    window.simulate_resize(size(px(650.), px(800.)));
    window.run_until_parked();
    assert!(!harness.shows_element("settings-toc", cx), "too narrow for it");
    assert!(harness.shows_element(setting("git.confirmSync"), cx));
}

#[gpui_kit::test]
async fn a_change_writes_the_file_and_marks_the_setting(cx: &mut TestAppContext) {
    let harness = open_window(None, cx);
    harness.open_settings(cx);
    let smart = setting("git.enableSmartCommit");
    assert!(!harness.shows_element(format!("{smart}-modified"), cx));

    harness.reveal(format!("{smart}-control"), cx);
    harness.click(format!("{smart}-control"), cx);
    cx.run_until_parked();
    assert_eq!(
        harness.settings_text(),
        "{\n    \"git.enableSmartCommit\": true\n}\n"
    );
    assert!(harness.shows_element(format!("{smart}-modified"), cx));
    assert!(harness.is_selected(format!("{smart}-control"), cx), "checked");

    let location = setting("workbench.activityBar.location");
    harness.reveal(format!("{location}-control"), cx);
    harness.click(format!("{location}-control"), cx);
    cx.run_until_parked();
    harness.click_menu_item("top", cx);
    cx.read(|cx| {
        assert_eq!(
            SettingsStore::global(cx).values().activity_bar_location,
            crate::settings::ActivityBarLocation::Top
        )
    });
    assert!(harness.shows_element(format!("{location}-modified"), cx));

    harness.reveal(format!("{location}-control"), cx);
    harness.click(format!("{location}-control"), cx);
    cx.run_until_parked();
    harness.click_menu_item("default", cx);
    assert!(!harness.settings_text().contains("workbench.activityBar.location"));
    assert!(!harness.shows_element(format!("{location}-modified"), cx));
}

#[gpui_kit::test]
async fn the_gear_menu_resets_and_copies(cx: &mut TestAppContext) {
    let harness = open_window(None, cx);
    harness.write_settings("{ \"git.confirmSync\": false }", cx);
    harness.open_settings(cx);
    let sync = setting("git.confirmSync");

    harness.reveal(format!("{sync}-more"), cx);
    harness.click(format!("{sync}-more"), cx);
    cx.run_until_parked();
    harness.click_menu_item("复制设置 id", cx);
    assert_eq!(
        cx.read_from_clipboard().and_then(|item| item.text()).as_deref(),
        Some("git.confirmSync")
    );

    harness.reveal(format!("{sync}-more"), cx);
    harness.click(format!("{sync}-more"), cx);
    cx.run_until_parked();
    harness.click_menu_item("将设置复制为 JSON 文本", cx);
    assert_eq!(
        cx.read_from_clipboard().and_then(|item| item.text()).as_deref(),
        Some("\"git.confirmSync\": false")
    );

    harness.reveal(format!("{sync}-more"), cx);
    harness.click(format!("{sync}-more"), cx);
    cx.run_until_parked();
    harness.click_menu_item("重置此设置", cx);
    assert!(!harness.settings_text().contains("git.confirmSync"));
    cx.read(|cx| assert!(SettingsStore::global(cx).values().confirm_sync));
}

#[gpui_kit::test]
async fn searching_narrows_the_list(cx: &mut TestAppContext) {
    let harness = open_window(None, cx);
    harness.write_settings("{ \"git.confirmSync\": false }", cx);
    harness.open_settings(cx);
    assert_eq!(harness.count(cx), None, "no count without a search");

    harness.type_text("smart", cx);
    assert_eq!(harness.count(cx).as_deref(), Some("找到 2 个设置"));
    assert!(harness.shows_element(setting("git.enableSmartCommit"), cx));
    assert!(harness.shows_element(setting("git.suggestSmartCommit"), cx));
    assert!(!harness.shows_element(setting("git.confirmSync"), cx));
    assert!(!harness.shows_element("settings-heading-外观", cx));

    harness.press("escape", cx);
    cx.run_until_parked();
    assert_eq!(harness.count(cx), None);
    assert!(harness.shows_element(setting("git.confirmSync"), cx));

    // The filter menu's 「已更改」 is `@modified`.
    harness.click("settings-filter", cx);
    cx.run_until_parked();
    harness.click_menu_item("已更改", cx);
    assert_eq!(harness.count(cx).as_deref(), Some("找到 1 个设置"));
    assert!(harness.shows_element(setting("git.confirmSync"), cx));

    harness.press("escape", cx);
    cx.run_until_parked();
    harness.type_text("同步", cx);
    assert_eq!(harness.count(cx).as_deref(), Some("找到 1 个设置"), "Chinese words too");

    harness.press("escape", cx);
    harness.type_text("font", cx);
    assert_eq!(harness.count(cx).as_deref(), Some("未找到设置"));
    assert!(!harness.shows_element("settings-toc", cx));
    assert!(!harness.shows_element("settings-list", cx));
}

#[gpui_kit::test]
async fn cmd_f_goes_back_to_the_search(cx: &mut TestAppContext) {
    let harness = open_window(None, cx);
    harness.open_settings(cx);
    let view = harness.view.clone();
    harness.update(cx, |window, cx| {
        let editor = view.read(cx).editors.settings.as_ref().unwrap().editor.clone();
        window.focus(&editor.read(cx).focus_handle(cx), cx);
    });
    assert!(!harness.search_focused(cx));
    harness.press("cmd-f", cx);
    cx.run_until_parked();
    assert!(harness.search_focused(cx));
}

#[gpui_kit::test]
async fn the_json_button_opens_and_if_need_be_makes_the_file(cx: &mut TestAppContext) {
    let harness = open_window(None, cx);
    harness.open_settings(cx);
    assert!(!harness.settings_file().exists());
    harness.click("settings-open-json", cx);
    cx.run_until_parked();
    assert_eq!(harness.settings_text(), "{\n}");
    cx.read(|cx| assert_eq!(*SettingsStore::global(cx).values(), Default::default()));
    let key = TabKey::File(crate::json_file::real_path(&harness.settings_file()).into());
    assert_eq!(harness.active_tab(cx), Some(key.clone()));
    assert_eq!(harness.tabs(cx), [TabKey::Settings, key]);
}

/// `settings-editor`「目录顺序」: VS Code's `settingsLayout`, the diff editor
/// under the text editor first.
#[gpui_kit::test]
async fn the_table_of_contents_is_in_vs_code_s_order(cx: &mut TestAppContext) {
    let harness = open_window(None, cx);
    harness.open_settings(cx);
    let labels = ["文本编辑器", "差异编辑器", "工作台", "外观", "编辑管理", "扩展", "Git"];
    let tops: Vec<Pixels> = harness.update(cx, |window, cx| {
        window.render_frame(cx);
        labels
            .iter()
            .map(|label| window.find(format!("settings-toc-{label}")).bounds().origin.y)
            .collect()
    });
    assert!(tops.is_sorted() && tops.windows(2).all(|pair| pair[0] < pair[1]), "{tops:?}");
    let first = harness.update(cx, |window, cx| {
        window.render_frame(cx);
        let heading = window.find("settings-heading-差异编辑器").bounds().origin.y;
        let setting = window.find(setting("diffEditor.hideUnchangedRegions.enabled")).bounds().origin.y;
        let appearance = window.find("settings-heading-外观").bounds().origin.y;
        heading < setting && setting < appearance
    });
    assert!(first, "the diff editor's group comes first");
}

/// `settings-editor`「编辑管理目录项」: the group holds Enable Preview alone,
/// off and not marked modified.
#[gpui_kit::test]
async fn editor_management_holds_enable_preview(cx: &mut TestAppContext) {
    let harness = open_window(None, cx);
    harness.open_settings(cx);
    harness.click("settings-toc-编辑管理", cx);
    assert!(harness.is_selected("settings-toc-编辑管理", cx));
    let preview = setting("workbench.editor.enablePreview");
    let between = harness.update(cx, |window, cx| {
        window.render_frame(cx);
        let heading = window.find("settings-heading-编辑管理").bounds().origin.y;
        let item = window.find(preview.clone()).bounds().origin.y;
        let git = window.find("settings-heading-Git").bounds().origin.y;
        let next = window.find(setting("git.blame.editorDecoration.disableHover")).bounds().origin.y;
        heading < item && item < git && git < next
    });
    assert!(between, "the only setting between its heading and Git's");
    assert!(!harness.is_selected(format!("{preview}-control"), cx));
    assert!(!harness.shows_element(format!("{preview}-modified"), cx));

    // Checked, VS Code's default is written, as it is not Whit's.
    harness.reveal(format!("{preview}-control"), cx);
    harness.click(format!("{preview}-control"), cx);
    cx.run_until_parked();
    assert_eq!(
        harness.settings_text(),
        "{\n    \"workbench.editor.enablePreview\": true\n}\n"
    );
    assert!(harness.shows_element(format!("{preview}-modified"), cx));
    harness.reveal(format!("{preview}-control"), cx);
    harness.click(format!("{preview}-control"), cx);
    cx.run_until_parked();
    assert!(!harness.settings_text().contains("enablePreview"));
    assert!(!harness.shows_element(format!("{preview}-modified"), cx));
}

/// `settings-editor`「列表内容」: every setting in order, with its default.
#[gpui_kit::test]
async fn the_settings_are_listed_by_id(cx: &mut TestAppContext) {
    let harness = open_window(None, cx);
    harness.open_settings(cx);
    let ids = [
        "diffEditor.hideUnchangedRegions.enabled",
        "diffEditor.ignoreTrimWhitespace",
        "diffEditor.renderSideBySide",
        "diffEditor.useInlineViewWhenSpaceIsLimited",
        "workbench.activityBar.location",
        "workbench.editor.enablePreview",
        "git.blame.editorDecoration.disableHover",
        "git.blame.editorDecoration.enabled",
        "git.blame.editorDecoration.template",
        "git.blame.ignoreWhitespace",
        "git.blame.statusBarItem.enabled",
        "git.blame.statusBarItem.template",
        "git.confirmSync",
        "git.enableSmartCommit",
        "git.suggestSmartCommit",
    ];
    let tops: Vec<Pixels> = harness.update(cx, |window, cx| {
        window.render_frame(cx);
        ids.iter()
            .map(|id| window.find(setting(id)).bounds().origin.y)
            .collect()
    });
    assert!(tops.is_sorted(), "{tops:?}");
    // Checked: on by default, Whit's line-end blame included.
    for (id, checked) in [
        ("diffEditor.hideUnchangedRegions.enabled", false),
        ("diffEditor.ignoreTrimWhitespace", false),
        ("diffEditor.renderSideBySide", true),
        ("diffEditor.useInlineViewWhenSpaceIsLimited", true),
        // Whit's default, the user's own; VS Code's is on.
        ("workbench.editor.enablePreview", false),
        ("git.blame.editorDecoration.enabled", true),
        ("git.blame.statusBarItem.enabled", true),
        ("git.blame.editorDecoration.disableHover", false),
        ("git.blame.ignoreWhitespace", false),
        ("git.confirmSync", true),
        ("git.suggestSmartCommit", true),
        ("git.enableSmartCommit", false),
    ] {
        assert_eq!(
            harness.is_selected(format!("{}-control", setting(id)), cx),
            checked,
            "{id}"
        );
    }
}

/// A template is written once typing pauses for a second; typed back to the
/// default, the key goes (`settings-editor`「修改模板」「模板改回默认值」).
#[gpui_kit::test]
async fn a_template_is_written_once_typing_pauses(cx: &mut TestAppContext) {
    let harness = open_window(None, cx);
    harness.write_settings("{}", cx);
    harness.open_settings(cx);
    let template = setting("git.blame.statusBarItem.template");
    let replace = |text: &str, cx: &mut TestAppContext| {
        harness.reveal(format!("{template}-control"), cx);
        harness.click(format!("{template}-control"), cx);
        harness.update(cx, |window, cx| {
            window.press("cmd-a", cx);
            window.input(text, cx);
        });
    };

    replace("${authorName}", cx);
    cx.executor().advance_clock(Duration::from_millis(900));
    cx.run_until_parked();
    assert_eq!(harness.settings_text(), "{}", "not while typing");
    cx.executor().advance_clock(Duration::from_millis(100));
    cx.run_until_parked();
    assert_eq!(
        harness.settings_text(),
        "{\n    \"git.blame.statusBarItem.template\": \"${authorName}\"\n}"
    );
    assert!(harness.shows_element(format!("{template}-modified"), cx));
    cx.read(|cx| {
        assert_eq!(
            SettingsStore::global(cx).values().blame_status_bar_template.as_ref(),
            "${authorName}"
        )
    });

    replace("${authorName} (${authorDateAgo})", cx);
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    assert!(!harness.settings_text().contains("statusBarItem.template"));
    assert!(!harness.shows_element(format!("{template}-modified"), cx));
}

#[gpui_kit::test]
async fn a_setting_id_prefix_finds_every_setting_under_it(cx: &mut TestAppContext) {
    let harness = open_window(None, cx);
    harness.open_settings(cx);
    harness.type_text("git.blame", cx);
    assert_eq!(harness.count(cx).as_deref(), Some("找到 6 个设置"));
    assert!(!harness.shows_element(setting("git.confirmSync"), cx));

    // The blame hover's gear opens the page with the same search.
    harness.press("cmd-w", cx);
    cx.run_until_parked();
    let view = harness.view.clone();
    harness.update(cx, |window, cx| {
        view.update(cx, |view, cx| view.open_settings_with_query("git.blame", window, cx))
    });
    cx.run_until_parked();
    assert_eq!(harness.active_tab(cx), Some(TabKey::Settings));
    assert_eq!(harness.count(cx).as_deref(), Some("找到 6 个设置"));
}
