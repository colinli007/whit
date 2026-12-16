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

    /// Clicks the table of contents' entry `label`.
    fn toc(&self, label: &str, cx: &mut TestAppContext) {
        self.click(format!("settings-toc-{label}"), cx);
        cx.run_until_parked();
    }

    /// The table of contents' entries, top to bottom, each with its count
    /// while searching, and the bold one.
    fn toc_rows(&self, cx: &mut TestAppContext) -> (Vec<String>, Option<String>) {
        let labels = ["文本编辑器", "差异编辑器", "工作台", "外观", "编辑管理", "扩展", "Git", "Markdown"];
        self.update(cx, |window, cx| {
            window.render_frame(cx);
            let mut rows: Vec<(Pixels, String)> = Vec::new();
            let mut bold = None;
            for label in labels {
                let Some(row) = window.try_find(format!("settings-toc-{label}")) else {
                    continue;
                };
                if row.selected() == Some(true) {
                    bold = Some(label.to_owned());
                }
                let count = window
                    .try_find(format!("settings-toc-count-{label}"))
                    .and_then(|count| count.label().map(str::to_owned));
                let text = match count {
                    Some(count) => format!("{label} {count}"),
                    None => label.to_owned(),
                };
                rows.push((row.bounds().origin.y, text));
            }
            rows.sort_by(|a, b| a.0.partial_cmp(&b.0).expect("a position"));
            (rows.into_iter().map(|(_, text)| text).collect(), bold)
        })
    }

    /// The settings listed, by ID, and the list's headings, top to bottom.
    fn listed(&self, cx: &mut TestAppContext) -> (Vec<&'static str>, Vec<&'static str>) {
        self.update(cx, |window, cx| {
            window.render_frame(cx);
            let mut settings: Vec<(Pixels, &'static str)> = crate::settings::SETTINGS
                .iter()
                .filter_map(|item| Some((window.try_find(setting(item.id))?.bounds().origin.y, item.id)))
                .collect();
            settings.sort_by(|a, b| a.0.partial_cmp(&b.0).expect("a position"));
            let mut headings: Vec<(Pixels, &'static str)> = ["文本编辑器", "差异编辑器", "工作台", "外观", "编辑管理", "扩展", "Git", "Markdown"]
                .into_iter()
                .filter_map(|label| Some((window.try_find(format!("settings-heading-{label}"))?.bounds().origin.y, label)))
                .collect();
            headings.sort_by(|a, b| a.0.partial_cmp(&b.0).expect("a position"));
            (
                settings.into_iter().map(|(_, id)| id).collect(),
                headings.into_iter().map(|(_, label)| label).collect(),
            )
        })
    }

    fn search_text(&self, cx: &mut TestAppContext) -> String {
        self.view.read_with(cx, |view, cx| {
            let editor = view.editors.settings.as_ref().expect("open").editor.read(cx);
            editor.search.read(cx).value().to_string()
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

const GIT: [&str; 9] = [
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

/// The settings under 扩展.
fn extensions() -> Vec<&'static str> {
    [GIT.as_slice(), &["markdown.defaultView"]].concat()
}

const DIFF: [&str; 4] = [
    "diffEditor.hideUnchangedRegions.enabled",
    "diffEditor.ignoreTrimWhitespace",
    "diffEditor.renderSideBySide",
    "diffEditor.useInlineViewWhenSpaceIsLimited",
];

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

/// `settings-editor`「打开时的目录」: the first group picked, all folded.
#[gpui_kit::test]
async fn the_contents_open_folded_on_the_first_group(cx: &mut TestAppContext) {
    let harness = open_window(None, cx);
    harness.open_settings(cx);
    assert_eq!(
        harness.toc_rows(cx),
        (vec!["文本编辑器".into(), "工作台".into(), "扩展".into()], Some("文本编辑器".into()))
    );
    assert_eq!(harness.listed(cx), (DIFF.to_vec(), vec!["文本编辑器", "差异编辑器"]));
}

/// `settings-editor`「点击父分类」「目录跳转」: a click filters; a group also
/// folds or unfolds, the filter staying.
#[gpui_kit::test]
async fn a_click_in_the_contents_filters_the_list(cx: &mut TestAppContext) {
    let harness = open_window(None, cx);
    harness.open_settings(cx);
    harness.toc("扩展", cx);
    assert_eq!(
        harness.toc_rows(cx),
        (
            vec!["文本编辑器".into(), "工作台".into(), "扩展".into(), "Git".into(), "Markdown".into()],
            Some("扩展".into())
        )
    );
    assert_eq!(harness.listed(cx), (extensions(), vec!["扩展", "Git", "Markdown"]));

    harness.toc("扩展", cx);
    assert_eq!(
        harness.toc_rows(cx),
        (vec!["文本编辑器".into(), "工作台".into(), "扩展".into()], Some("扩展".into())),
        "folded, still the filter"
    );
    assert_eq!(harness.listed(cx).0, extensions());

    harness.toc("扩展", cx);
    harness.toc("Git", cx);
    assert_eq!(harness.toc_rows(cx).1.as_deref(), Some("Git"));
    assert_eq!(harness.listed(cx), (GIT.to_vec(), vec!["扩展", "Git"]));

    harness.toc("Markdown", cx);
    assert_eq!(harness.listed(cx), (vec!["markdown.defaultView"], vec!["扩展", "Markdown"]));
}

#[gpui_kit::test]
async fn a_change_writes_the_file_and_marks_the_setting(cx: &mut TestAppContext) {
    let harness = open_window(None, cx);
    harness.open_settings(cx);
    harness.toc("扩展", cx);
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

    harness.toc("工作台", cx);
    let location = setting("workbench.activityBar.location");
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
    harness.toc("扩展", cx);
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

    harness.reveal(format!("{sync}-more"), cx);
    harness.click(format!("{sync}-more"), cx);
    cx.run_until_parked();
    harness.click_menu_item("将设置复制为 URL", cx);
    assert_eq!(
        cx.read_from_clipboard().and_then(|item| item.text()).as_deref(),
        Some("whit://settings/git.confirmSync")
    );
}

impl Harness {
    fn settings_page(&self, cx: &mut TestAppContext) -> Entity<crate::workbench::settings_editor::SettingsEditor> {
        self.view.read_with(cx, |view, _| view.editors.settings.as_ref().expect("open").editor.clone())
    }

    fn gear_shown(&self, id: &str, cx: &mut TestAppContext) -> bool {
        self.settings_page(cx).read_with(cx, |page, _| page.gear_shown(id))
    }
}

/// `settings-editor`「未修改时的菜单」: the same items, 「重置此设置」 too,
/// which changes nothing.
#[gpui_kit::test]
async fn the_gear_menu_of_a_setting_not_in_the_file(cx: &mut TestAppContext) {
    let harness = open_window(None, cx);
    harness.open_settings(cx);
    harness.toc("扩展", cx);
    let sync = setting("git.confirmSync");
    harness.reveal(format!("{sync}-more"), cx);
    harness.click(format!("{sync}-more"), cx);
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_secs(1));
    assert!(harness.gear_shown("git.confirmSync", cx), "shown while its menu is open");
    let labels = ["重置此设置", "复制设置 id", "将设置复制为 JSON 文本", "将设置复制为 URL"];
    let tops: Vec<Pixels> = harness.update(cx, |window, cx| {
        window.render_frame(cx);
        labels.iter().map(|label| window.find_by_label(label).bounds().origin.y).collect()
    });
    assert!(tops.windows(2).all(|pair| pair[0] < pair[1]), "{tops:?}");
    // A separator between the reset and the copies.
    assert!(tops[1] - tops[0] > tops[2] - tops[1], "{tops:?}");

    harness.click_menu_item("重置此设置", cx);
    assert!(!harness.settings_file().exists());
    assert!(!harness.gear_shown("git.confirmSync", cx), "closed, gone");
}

/// `settings-editor`「齿轮只跟着标题出现」.
#[gpui_kit::test]
async fn the_gear_follows_the_title(cx: &mut TestAppContext) {
    let harness = open_window(None, cx);
    harness.open_settings(cx);
    harness.toc("扩展", cx);
    let sync = setting("git.confirmSync");
    harness.reveal(format!("{sync}-control"), cx);
    harness.update(cx, |window, cx| {
        window.render_frame(cx);
        window.hover(format!("{sync}-control"), cx);
    });
    assert!(!harness.gear_shown("git.confirmSync", cx), "on the description: no");
    harness.update(cx, |window, cx| {
        window.render_frame(cx);
        window.hover(format!("{sync}-title"), cx);
    });
    assert!(harness.gear_shown("git.confirmSync", cx), "on the title: yes");
}

/// `settings-editor`「按词搜索」「只看已修改」: the results flat, no headings.
#[gpui_kit::test]
async fn searching_narrows_the_list(cx: &mut TestAppContext) {
    let harness = open_window(None, cx);
    harness.write_settings("{ \"git.confirmSync\": false }", cx);
    harness.open_settings(cx);
    assert_eq!(harness.count(cx), None, "no count without a search");

    harness.type_text("smart", cx);
    assert_eq!(harness.count(cx).as_deref(), Some("找到 2 个设置"));
    assert_eq!(
        harness.listed(cx),
        (vec!["git.enableSmartCommit", "git.suggestSmartCommit"], vec![])
    );

    harness.press("escape", cx);
    cx.run_until_parked();
    assert_eq!(harness.count(cx), None);

    harness.type_text("sync", cx);
    harness.click("settings-filter", cx);
    cx.run_until_parked();
    harness.click_menu_item("已更改", cx);
    assert_eq!(harness.search_text(cx), "sync @modified", "added at the end");
    assert!(harness.search_focused(cx));
    assert_eq!(harness.count(cx).as_deref(), Some("找到 1 个设置"));
    assert_eq!(harness.listed(cx).0, ["git.confirmSync"]);

    harness.press("escape", cx);
    cx.run_until_parked();
    harness.type_text("同步", cx);
    assert_eq!(harness.count(cx).as_deref(), Some("找到 1 个设置"), "Chinese words too");
}

/// `settings-editor`「没有结果」「清除筛选」.
#[gpui_kit::test]
async fn nothing_found_and_clearing_the_filter(cx: &mut TestAppContext) {
    let harness = open_window(None, cx);
    harness.write_settings("{}", cx);
    harness.open_settings(cx);
    harness.type_text("zzz", cx);
    assert_eq!(harness.count(cx).as_deref(), Some("未找到设置"));
    assert!(!harness.shows_element("settings-toc", cx));
    assert!(!harness.shows_element("settings-list", cx));
    assert!(harness.shows_element("settings-no-results", cx));
    assert!(!harness.shows_element("settings-clear-filters", cx));

    harness.press("escape", cx);
    cx.run_until_parked();
    harness.type_text("@modified git", cx);
    assert!(harness.shows_element("settings-no-results", cx));
    harness.click("settings-clear-filters", cx);
    cx.run_until_parked();
    assert_eq!(harness.search_text(cx), "git");
    assert_eq!(harness.listed(cx).0, GIT.to_vec());
}

/// `settings-editor`「搜索时的计数」「在搜索结果中筛选」「清空搜索」「滚动不
/// 改变目录选中」.
#[gpui_kit::test]
async fn the_contents_while_searching(cx: &mut TestAppContext) {
    let harness = open_window(None, cx);
    harness.open_settings(cx);
    harness.type_text("git", cx);
    assert_eq!(harness.toc_rows(cx), (vec!["扩展 (9)".into(), "Git (9)".into()], None));

    harness.press("cmd-a", cx);
    harness.type_text("o", cx);
    let count = harness.count(cx);
    harness.toc("外观", cx);
    assert_eq!(harness.listed(cx), (vec!["workbench.activityBar.location"], vec![]));
    assert_eq!(harness.count(cx), count, "the count is the whole search's");

    // Esc in the search box clears it.
    harness.press("cmd-f", cx);
    harness.press("escape", cx);
    cx.run_until_parked();
    assert_eq!(harness.count(cx), None);
    assert_eq!(
        harness.toc_rows(cx),
        (vec!["文本编辑器".into(), "工作台".into(), "扩展".into()], None),
        "folded, nothing picked"
    );
    let (all, headings) = harness.listed(cx);
    assert_eq!(all.len(), crate::settings::SETTINGS.len());
    assert_eq!(headings, ["文本编辑器", "差异编辑器", "工作台", "外观", "编辑管理", "扩展", "Git", "Markdown"]);

    harness.reveal(setting("git.suggestSmartCommit"), cx);
    assert_eq!(harness.toc_rows(cx).1, None, "scrolling picks nothing");
}

/// `settings-editor`「已修改筛选下重置」: the results stay until the search
/// changes.
#[gpui_kit::test]
async fn a_reset_under_modified_stays_listed(cx: &mut TestAppContext) {
    let harness = open_window(None, cx);
    harness.write_settings("{ \"git.confirmSync\": false }", cx);
    harness.open_settings(cx);
    harness.type_text("@modified", cx);
    assert_eq!(harness.listed(cx).0, ["git.confirmSync"]);
    let sync = setting("git.confirmSync");
    harness.click(format!("{sync}-more"), cx);
    cx.run_until_parked();
    harness.click_menu_item("重置此设置", cx);
    cx.read(|cx| assert!(SettingsStore::global(cx).values().confirm_sync));
    assert_eq!(harness.listed(cx).0, ["git.confirmSync"], "still listed");
    assert!(harness.is_selected(format!("{sync}-control"), cx));
    assert!(!harness.shows_element(format!("{sync}-modified"), cx));
    assert_eq!(harness.count(cx).as_deref(), Some("找到 1 个设置"));

    harness.press("cmd-f", cx);
    harness.type_text("git @modified", cx);
    assert!(harness.listed(cx).0.is_empty(), "gone once the search changes");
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

/// `settings-editor`「编辑管理目录项」: the group holds Enable Preview alone,
/// off and not marked modified.
#[gpui_kit::test]
async fn editor_management_holds_enable_preview(cx: &mut TestAppContext) {
    let harness = open_window(None, cx);
    harness.open_settings(cx);
    harness.toc("工作台", cx);
    harness.toc("编辑管理", cx);
    assert!(harness.is_selected("settings-toc-编辑管理", cx));
    assert_eq!(
        harness.listed(cx),
        (vec!["workbench.editor.enablePreview"], vec!["工作台", "编辑管理"])
    );
    let preview = setting("workbench.editor.enablePreview");
    assert!(!harness.is_selected(format!("{preview}-control"), cx));
    assert!(!harness.shows_element(format!("{preview}-modified"), cx));

    // Checked, VS Code's default is written, as it is not Whit's.
    harness.click(format!("{preview}-control"), cx);
    cx.run_until_parked();
    assert_eq!(
        harness.settings_text(),
        "{\n    \"workbench.editor.enablePreview\": true\n}\n"
    );
    assert!(harness.shows_element(format!("{preview}-modified"), cx));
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
    // After a search, every setting is listed.
    harness.type_text("x", cx);
    harness.press("escape", cx);
    cx.run_until_parked();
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
    harness.toc("扩展", cx);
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
        view.update(cx, |view, cx| view.open_settings_with(Some("git.blame"), window, cx))
    });
    cx.run_until_parked();
    assert_eq!(harness.active_tab(cx), Some(TabKey::Settings));
    assert_eq!(harness.count(cx).as_deref(), Some("找到 6 个设置"));
}

impl Harness {
    fn keyboard(&self, cx: &mut TestAppContext) -> (&'static str, Option<&'static str>) {
        let page = self.settings_page(cx);
        self.update(cx, |window, cx| {
            window.render_frame(cx);
            page.read(cx).keyboard(window, cx)
        })
    }

    fn picked(&self, cx: &mut TestAppContext) -> (Option<&'static str>, Option<(&'static str, &'static str)>) {
        self.settings_page(cx).read_with(cx, |page, _| page.picked())
    }

    /// Presses `key` with the frame drawn and the work it starts done.
    fn key_in_page(&self, key: &str, cx: &mut TestAppContext) {
        self.update(cx, |window, cx| {
            window.render_frame(cx);
            window.press(key, cx);
        });
        cx.run_until_parked();
    }
}

/// `settings-editor`「从搜索框进入列表」.
#[gpui_kit::test]
async fn down_from_the_search_box_goes_to_the_list(cx: &mut TestAppContext) {
    let harness = open_window(None, cx);
    harness.open_settings(cx);
    assert_eq!(harness.keyboard(cx).0, "search");
    harness.key_in_page("down", cx);
    assert_eq!(harness.keyboard(cx), ("list", Some("diffEditor.hideUnchangedRegions.enabled")));
}

/// `settings-editor`「在列表中移动和编辑」「打开齿轮菜单」.
#[gpui_kit::test]
async fn moving_and_working_a_control(cx: &mut TestAppContext) {
    let harness = open_window(None, cx);
    harness.write_settings("{}", cx);
    harness.open_settings(cx);
    harness.toc("扩展", cx);
    let sync = setting("git.confirmSync");
    harness.reveal(format!("{sync}-title"), cx);
    harness.click(format!("{sync}-title"), cx);
    cx.run_until_parked();
    assert_eq!(harness.keyboard(cx), ("list", Some("git.confirmSync")));

    harness.key_in_page("down", cx);
    assert_eq!(harness.keyboard(cx), ("list", Some("git.enableSmartCommit")));
    harness.key_in_page("enter", cx);
    assert_eq!(harness.keyboard(cx).0, "control");
    harness.key_in_page("space", cx);
    assert_eq!(harness.settings_text(), "{\n    \"git.enableSmartCommit\": true\n}");

    harness.key_in_page("escape", cx);
    assert_eq!(harness.keyboard(cx), ("list", Some("git.enableSmartCommit")));
    harness.key_in_page("shift-f9", cx);
    assert_eq!(harness.picked(cx).1, Some(("git.enableSmartCommit", "gear")));
}

/// `settings-editor`「下拉框」.
#[gpui_kit::test]
async fn a_drop_down_from_the_keyboard(cx: &mut TestAppContext) {
    let harness = open_window(None, cx);
    harness.write_settings("{}", cx);
    harness.open_settings(cx);
    harness.toc("工作台", cx);
    let location = setting("workbench.activityBar.location");
    harness.click(format!("{location}-title"), cx);
    cx.run_until_parked();
    harness.key_in_page("enter", cx);
    harness.key_in_page("space", cx);
    assert_eq!(harness.picked(cx).1, Some(("workbench.activityBar.location", "select")));
    harness.key_in_page("down", cx);
    harness.key_in_page("down", cx);
    harness.key_in_page("enter", cx);
    cx.read(|cx| {
        assert_ne!(
            SettingsStore::global(cx).values().activity_bar_location,
            crate::settings::ActivityBarLocation::Default,
            "a value chosen with ↓ and Enter"
        )
    });
    assert_eq!(harness.picked(cx).1, None, "closed");
}

/// `settings-editor`「逐级退回」「去目录」.
#[gpui_kit::test]
async fn escape_goes_up_a_level_at_a_time(cx: &mut TestAppContext) {
    let harness = open_window(None, cx);
    harness.open_settings(cx);
    harness.toc("扩展", cx);
    let template = setting("git.blame.editorDecoration.template");
    harness.reveal(format!("{template}-title"), cx);
    harness.click(format!("{template}-title"), cx);
    cx.run_until_parked();
    harness.key_in_page("enter", cx);
    assert_eq!(harness.keyboard(cx), ("control", Some("git.blame.editorDecoration.template")));
    harness.key_in_page("escape", cx);
    assert_eq!(harness.keyboard(cx).0, "list");
    harness.key_in_page("escape", cx);
    assert_eq!(harness.keyboard(cx).0, "toc");
    harness.key_in_page("escape", cx);
    assert_eq!(harness.keyboard(cx).0, "search");

    harness.key_in_page("down", cx);
    harness.key_in_page("left", cx);
    assert_eq!(harness.keyboard(cx).0, "toc", "← goes to the contents");

    // Without the contents, from a row straight to the search box.
    harness.key_in_page("enter", cx);
    assert_eq!(harness.keyboard(cx).0, "list");
    let window = VisualTestContext::from_window(harness.handle, cx);
    window.simulate_resize(size(px(650.), px(800.)));
    window.run_until_parked();
    harness.key_in_page("escape", cx);
    assert_eq!(harness.keyboard(cx).0, "search");
}

/// `settings-editor`「在目录中移动」「目录的展开和折叠」.
#[gpui_kit::test]
async fn moving_in_the_contents(cx: &mut TestAppContext) {
    let harness = open_window(None, cx);
    harness.open_settings(cx);
    harness.toc("工作台", cx);
    harness.toc("工作台", cx);
    assert_eq!(harness.picked(cx).0, Some("工作台"));
    assert_eq!(harness.keyboard(cx).0, "toc");

    harness.key_in_page("down", cx);
    assert_eq!(harness.picked(cx).0, Some("扩展"), "the next entry, the list following");
    assert_eq!(harness.listed(cx).0, extensions());
    harness.key_in_page("right", cx);
    assert_eq!(harness.toc_rows(cx).0.last().map(String::as_str), Some("Markdown"), "unfolded");
    harness.key_in_page("down", cx);
    assert_eq!(harness.picked(cx).0, Some("Git"));
    harness.key_in_page("left", cx);
    assert_eq!(harness.picked(cx).0, Some("扩展"), "← from a category goes to its group");
    harness.key_in_page("left", cx);
    assert!(!harness.toc_rows(cx).0.contains(&"Git".to_owned()), "folded");

    harness.key_in_page("enter", cx);
    assert_eq!(harness.keyboard(cx), ("list", Some(GIT[0])));
}

/// `settings-editor`「用链接打开」「链接里的 ID 不存在」.
#[gpui_kit::test]
async fn a_link_opens_the_settings_page_on_the_setting(cx: &mut TestAppContext) {
    let harness = open_window(None, cx);
    harness.open_settings(cx);
    harness.type_text("smart", cx);
    cx.update(|cx| Workbench::open_url("whit://settings/git.confirmSync", cx));
    cx.run_until_parked();
    assert_eq!(harness.active_tab(cx), Some(TabKey::Settings));
    assert_eq!(harness.search_text(cx), "git.confirmSync");
    assert_eq!(harness.listed(cx).0, ["git.confirmSync"]);

    // Not one of Whit's: the page, the search as it was.
    cx.update(|cx| Workbench::open_url("whit://settings/editor.fontSize", cx));
    cx.run_until_parked();
    assert_eq!(harness.active_tab(cx), Some(TabKey::Settings));
    assert_eq!(harness.search_text(cx), "git.confirmSync");
}

/// With no window, a link opens one on the welcome page and its settings.
#[gpui_kit::test]
async fn a_link_with_no_window_opens_one(cx: &mut TestAppContext) {
    let harness = open_window(None, cx);
    harness.press("shift-cmd-w", cx);
    cx.run_until_parked();
    assert!(cx.update(|cx| cx.windows()).is_empty());
    cx.update(|cx| Workbench::open_url("whit://settings/git.confirmSync", cx));
    cx.run_until_parked();
    let window = cx.update(|cx| cx.windows()).first().copied().expect("a window");
    let harness = Harness::of(window, cx);
    assert_eq!(harness.active_tab(cx), Some(TabKey::Settings));
    assert_eq!(harness.search_text(cx), "git.confirmSync");
}
