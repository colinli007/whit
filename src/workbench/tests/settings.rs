//! Writing the user settings from the window (`settings`「拒绝写入」,
//! 「设置文件有语法错误」). The watcher is off in unit tests: they hand the
//! file's new text to the store as the watcher would.
use std::fs;

use super::*;

impl Harness {
    pub(super) fn settings_file(&self) -> PathBuf {
        let directory = self._recent.as_ref().expect("the first window holds the files");
        directory.path().join(crate::settings::FILE_NAME)
    }

    /// Writes the settings file and lets the store take it in, as the
    /// watcher does after a change made elsewhere.
    pub(super) fn write_settings(&self, text: &str, cx: &mut TestAppContext) {
        fs::write(self.settings_file(), text).expect("write settings");
        let text = text.to_owned();
        cx.update(|cx| {
            cx.update_global(|store: &mut SettingsStore, _| store.reload(Some(text)));
        });
        cx.run_until_parked();
    }

    /// Turns preview tabs on, as VS Code has them by default: the scenarios
    /// of italic preview tabs hold with `workbench.editor.enablePreview`
    /// set to `true` (`file-editor`「预览标签」).
    pub(super) fn enable_previews(&self, cx: &mut TestAppContext) {
        self.write_settings("{ \"workbench.editor.enablePreview\": true }", cx);
    }

    pub(super) fn settings_text(&self) -> String {
        fs::read_to_string(self.settings_file()).expect("read settings")
    }

    pub(super) fn write_setting(&self, id: &'static str, value: bool, cx: &mut TestAppContext) -> bool {
        let view = self.view.clone();
        let written = self.update(cx, |window, cx| {
            view.update(cx, |view, cx| view.write_setting(id, value.into(), window, cx))
        });
        cx.run_until_parked();
        written
    }
}

#[gpui_kit::test]
async fn unsaved_edits_to_the_file_refuse_a_write(cx: &mut TestAppContext) {
    let harness = open_window(None, cx);
    harness.write_settings("{}\n", cx);
    harness.update(cx, |window, cx| {
        window.dispatch_action(Box::new(crate::OpenUserSettingsJson), cx)
    });
    cx.run_until_parked();
    // Opened for good, the file has the keyboard.
    harness.update(cx, |window, cx| {
        window.render_frame(cx);
        window.input(" ", cx);
    });
    cx.run_until_parked();

    assert!(!harness.write_setting("git.confirmSync", false, cx));
    assert_eq!(harness.settings_text(), "{}\n");
    cx.read(|cx| assert!(SettingsStore::global(cx).values().confirm_sync));
    assert_eq!(harness.notification_count(cx), 1);

    // Past the notification's slide-in, which runs on the simulated clock.
    cx.executor().advance_clock(Duration::from_secs(1));
    harness.click("settings-save-and-retry", cx);
    cx.run_until_parked();
    assert_eq!(harness.settings_text(), " {\n    \"git.confirmSync\": false\n}\n");
    cx.read(|cx| assert!(!SettingsStore::global(cx).values().confirm_sync));
}

#[gpui_kit::test]
async fn a_broken_file_is_told_about_and_not_written(cx: &mut TestAppContext) {
    let harness = open_window(None, cx);
    harness.write_settings("{ \"workbench.activityBar.location\": \"top\" }", cx);
    harness.write_settings("{ \"workbench.activityBar.location\": ", cx);
    assert_eq!(harness.notification_count(cx), 1, "the file does not parse");
    cx.read(|cx| {
        let store = SettingsStore::global(cx);
        assert_eq!(
            store.values().activity_bar_location,
            crate::settings::ActivityBarLocation::Top,
            "the last settings stay"
        );
    });

    assert!(!harness.write_setting("git.confirmSync", false, cx));
    assert_eq!(harness.settings_text(), "{ \"workbench.activityBar.location\": ");
    assert_eq!(harness.notification_count(cx), 2);

    // Fixed, the file's notice goes away and its settings apply.
    harness.write_settings("{ \"workbench.activityBar.location\": \"bottom\" }", cx);
    // Past the closing notice's slide-out.
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    assert_eq!(harness.notification_count(cx), 1, "only the refused write's notice is left");
    cx.read(|cx| {
        assert_eq!(
            SettingsStore::global(cx).values().activity_bar_location,
            crate::settings::ActivityBarLocation::Bottom
        );
    });
}

/// An error with buttons stays until answered, as VS Code's sticky ones.
#[gpui_kit::test]
async fn the_refusal_stays_until_answered(cx: &mut TestAppContext) {
    let harness = open_window(None, cx);
    harness.write_settings("{}\n", cx);
    harness.update(cx, |window, cx| {
        window.dispatch_action(Box::new(crate::OpenUserSettingsJson), cx)
    });
    cx.run_until_parked();
    harness.update(cx, |window, cx| {
        window.render_frame(cx);
        window.input(" ", cx);
    });
    cx.run_until_parked();
    // Away from the file, so opening it again shows.
    harness.update(cx, |window, cx| window.dispatch_action(Box::new(crate::OpenSettings), cx));
    cx.run_until_parked();
    assert!(!harness.write_setting("git.confirmSync", false, cx));
    assert_eq!(harness.notification_count(cx), 1);

    cx.executor().advance_clock(Duration::from_secs(30));
    cx.run_until_parked();
    assert_eq!(harness.notification_count(cx), 1, "still there");

    harness.click("settings-open", cx);
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    assert_eq!(harness.notification_count(cx), 0);
    let file = crate::json_file::real_path(&harness.settings_file());
    assert_eq!(harness.active_tab(cx), Some(TabKey::File(file.into())));
}

impl Harness {
    /// `settings.json` open in a tab, holding `text` not saved.
    fn unsaved_settings(&self, text: &str, cx: &mut TestAppContext) -> Arc<Path> {
        self.update(cx, |window, cx| {
            window.dispatch_action(Box::new(crate::OpenUserSettingsJson), cx)
        });
        cx.run_until_parked();
        self.update(cx, |window, cx| {
            window.render_frame(cx);
            window.press("cmd-a", cx);
            window.input(text, cx);
        });
        cx.run_until_parked();
        let key: Arc<Path> = crate::json_file::real_path(&self.settings_file()).into();
        assert!(self.buffer_text_dirty(&key, cx).1, "not saved");
        key
    }

    fn buffer_text_dirty(&self, key: &Arc<Path>, cx: &mut TestAppContext) -> (String, bool) {
        self.view.read_with(cx, |view, cx| {
            let buffer = view.editors.buffers[key].buffer.read(cx);
            let text = buffer.editor().expect("text").read(cx).value().to_string();
            (text, buffer.is_dirty(cx))
        })
    }

    /// Checks Git: Enable Smart Commit on the settings page.
    fn check_smart_commit_on_the_page(&self, cx: &mut TestAppContext) {
        self.update(cx, |window, cx| window.dispatch_action(Box::new(crate::OpenSettings), cx));
        cx.run_until_parked();
        self.click("settings-toc-扩展", cx);
        cx.run_until_parked();
        let control = "setting-git.enableSmartCommit-control";
        self.update(cx, |window, cx| {
            window.render_frame(cx);
            window.scroll("settings-list", ScrollDelta::Pixels(point(px(0.), px(-2000.))), cx);
            window.render_frame(cx);
            window.click(control, cx);
        });
        cx.run_until_parked();
    }
}

/// `settings`「编辑器里有未保存的修改」: the page saves the file first.
#[gpui_kit::test]
async fn the_page_saves_unsaved_edits_before_writing(cx: &mut TestAppContext) {
    let harness = open_window(None, cx);
    harness.write_settings("{}\n", cx);
    let key = harness.unsaved_settings("{ \"git.confirmSync\": false }", cx);
    harness.check_smart_commit_on_the_page(cx);
    let text = harness.settings_text();
    assert!(text.contains("\"git.confirmSync\": false"), "{text}");
    assert!(text.contains("\"git.enableSmartCommit\": true"), "{text}");
    assert_eq!(harness.notification_count(cx), 0);
    assert!(!harness.buffer_text_dirty(&key, cx).1, "saved");
    cx.read(|cx| assert!(SettingsStore::global(cx).values().enable_smart_commit));
}

/// `settings`「编辑器里的内容有语法错误」: refused, nothing saved.
#[gpui_kit::test]
async fn edits_that_do_not_parse_are_not_saved(cx: &mut TestAppContext) {
    let harness = open_window(None, cx);
    harness.write_settings("{}\n", cx);
    let key = harness.unsaved_settings("{ \"git.confirmSync\": false ", cx);
    harness.check_smart_commit_on_the_page(cx);
    assert_eq!(harness.notification_count(cx), 1, "「无法写入用户设置…」");
    assert_eq!(harness.settings_text(), "{}\n");
    assert!(harness.buffer_text_dirty(&key, cx).1, "still not saved");
    cx.read(|cx| assert!(!SettingsStore::global(cx).values().enable_smart_commit));
}

/// `settings`「保存时磁盘上的文件较新」: the edits go, the disk's text is
/// written over.
#[gpui_kit::test]
async fn a_newer_file_on_disk_wins_over_the_edits(cx: &mut TestAppContext) {
    let harness = open_window(None, cx);
    harness.write_settings("{}\n", cx);
    let key = harness.unsaved_settings("{ \"git.confirmSync\": false }", cx);
    // Changed elsewhere, after the editor read it.
    std::thread::sleep(Duration::from_millis(20));
    fs::write(harness.settings_file(), "{ \"workbench.activityBar.location\": \"top\" }\n").unwrap();
    harness.check_smart_commit_on_the_page(cx);
    cx.run_until_parked();
    let text = harness.settings_text();
    assert!(text.contains("\"workbench.activityBar.location\": \"top\""), "{text}");
    assert!(text.contains("\"git.enableSmartCommit\": true"), "{text}");
    assert!(!text.contains("confirmSync"), "{text}");
    assert_eq!(harness.notification_count(cx), 0, "no 「文件内容较新」");
    assert_eq!(harness.buffer_text_dirty(&key, cx), (text, false), "the editor shows the file");
}

/// `settings`「询问框写入时有未保存的修改」: the failure box, no sync.
#[gpui_kit::test]
async fn the_sync_dialog_cannot_remember_over_unsaved_edits(cx: &mut TestAppContext) {
    let repository = repository_with_changes(&["a.txt"]);
    let path = repository.path();
    let _remote = add_remote(path);
    commit_all(path);
    let harness = open_window(Some(path.to_path_buf()), cx);
    harness.wait_for(&[], cx).await;
    harness.write_settings("{}\n", cx);
    harness.unsaved_settings("{ }", cx);
    harness.wait_for_status("status-sync", "0↓ 1↑", cx).await;

    harness.click("status-sync", cx);
    cx.simulate_prompt_answer("确定，且不再显示");
    cx.run_until_parked();
    assert_eq!(
        cx.pending_prompt().map(|prompt| prompt.0).as_deref(),
        Some("Git: 由于该文件具有未保存的更改，因此无法写入到用户设置。请先保存该用户设置文件，然后重试。")
    );
    cx.simulate_prompt_answer("取消");
    harness.wait_until_idle(cx).await;
    assert_eq!(harness.status_text("status-sync", cx).as_deref(), Some("0↓ 1↑"), "not synced");
    cx.read(|cx| assert!(SettingsStore::global(cx).values().confirm_sync));
}

/// `settings`「智能提交询问框写入失败」: nothing told, the commit goes ahead.
#[gpui_kit::test]
async fn smart_commit_goes_ahead_without_remembering(cx: &mut TestAppContext) {
    let repository = repository_with_changes(&["a.txt"]);
    let path = repository.path();
    let harness = open_window(Some(path.to_path_buf()), cx);
    harness.wait_for(&[(Changes, "a.txt")], cx).await;
    harness.write_settings("{}\n", cx);
    harness.unsaved_settings("{ }", cx);

    harness.type_message("first", cx);
    harness.click("commit", cx);
    cx.run_until_parked();
    cx.simulate_prompt_answer("始终");
    cx.run_until_parked();
    harness.wait_until_idle(cx).await;
    harness.wait_for(&[], cx).await;
    assert!(!cx.has_pending_prompt());
    assert_eq!(harness.notification_count(cx), 0);
    assert_eq!(git_output(path, &["log", "-1", "--format=%s"]).trim(), "first");
    assert_eq!(harness.settings_text(), "{}\n", "not remembered");
}
