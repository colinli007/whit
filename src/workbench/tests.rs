use super::*;

mod activity_bar;
mod blame;
mod branches;
mod commit;
mod commit_field;
mod commit_tab;
mod context_menu;
mod diff_view;
mod diff_title;
mod discard;
mod dragging;
mod editor_area;
mod explorer;
mod explorer_create;
mod explorer_menu;
mod file_buffer;
mod git_log;
mod images;
mod markdown_preview;
mod menus;
mod opening;
mod open_file;
mod open_url;
mod outside_files;
mod preview;
mod replacing;
mod save_conflict;
mod save_failure;
mod quick_input;
mod search;
mod search_rows;
mod selection;
mod settings;
mod session;
mod settings_editor;
mod side_bar;
mod sticky;
mod switching;
mod tab_menu;
mod tabs;
mod unsaved;
mod watching;
mod window_title;
mod windows;

// `super::*` carries GPUI's `test` macro in through the `gpui_kit::*` glob;
// `#[gpui_kit::test]` expands to `#[test]`, which must stay the built-in.
use crate::git::fixtures::{add_remote, commit_all, git, git_output, new_repository, write};
use core::prelude::v1::test;
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::diff::{DiffLineRange, DiffSide};
use gpui_kit::test::{TestAppContextExt as _, TestQueryExt as _, TestWindowExt as _};
use editor::tab_id;
use editor_group::TabKey;
use scm_panel::file_row_id;
use std::time::Duration;
use tempfile::TempDir;

const TIMEOUT: Duration = Duration::from_secs(10);

fn diff_tab(group: ChangeGroup, path: &str) -> TabKey {
    TabKey::Diff {
        group,
        path: path.to_owned().into(),
    }
}

struct Harness {
    handle: AnyWindowHandle,
    view: Entity<Workbench>,
    /// The folder opened at the start, as the repository names its files.
    folder: Option<PathBuf>,
    /// Holds the recent-folder list, kept out of the user's own. A window
    /// opened later shares the first one's.
    _recent: Option<TempDir>,
}

fn open_window(folder: Option<PathBuf>, cx: &mut TestAppContext) -> Harness {
    let recent = tempfile::tempdir().expect("temporary directory");
    open_window_with_recent(folder, recent, cx)
}

/// The app as `main` sets it up, its files in `directory`: the recent
/// folders, settings and session of a test are not the user's.
fn set_up_app(directory: &Path, cx: &mut App) {
    crate::init(cx);
    cx.set_global(SettingsStore::load_from(Some(directory.join("settings.json"))));
    cx.set_global(RecentFolders::load_from(Some(directory.join("recent.json"))));
    cx.set_global(crate::ScmState::load_from(Some(directory.join("scm.json"))));
    cx.set_global(crate::SessionStore::load_from(Some(directory.to_path_buf())));
}

fn open_window_with_recent(
    folder: Option<PathBuf>,
    recent: TempDir,
    cx: &mut TestAppContext,
) -> Harness {
    let opened = folder.as_deref().map(canonical);
    let (handle, view) = cx.update(|cx| {
        set_up_app(recent.path(), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: Point::default(),
                size: size(px(1200.), px(800.)),
            })),
            ..Default::default()
        };
        gpui_kit::open_window(options, cx, |window, cx| {
            cx.new(|cx| Workbench::new(folder, window, cx))
        })
        .expect("open window")
    });
    Harness {
        handle,
        view,
        folder: opened,
        _recent: Some(recent),
    }
}

/// See [`Harness::status_text`].
fn status_text(window: &Window, id: &str) -> Option<String> {
    window.try_find(SharedString::from(id.to_owned()))?;
    Some(
        window
            .try_find(SharedString::from(format!("{id}-label")))
            .and_then(|label| label.label().map(str::to_owned))
            .unwrap_or_default(),
    )
}

impl Harness {
    /// The file tab of `path`, relative to the folder opened at the start.
    fn file_tab(&self, path: &str) -> TabKey {
        TabKey::File(self.file_path(path))
    }

    fn file_path(&self, path: &str) -> Arc<Path> {
        let folder = self.folder.as_ref().expect("a folder was opened");
        folder.join(path).into()
    }

    fn update<R>(&self, cx: &mut TestAppContext, f: impl FnOnce(&mut Window, &mut App) -> R) -> R {
        cx.update_window(self.handle, |_, window, cx| f(window, cx))
            .expect("window")
    }

    fn click(&self, id: impl Into<ElementId>, cx: &mut TestAppContext) {
        let id = id.into();
        self.update(cx, |window, cx| {
            window.render_frame(cx);
            window.click(id, cx);
        });
    }

    /// Hovers a row so its action buttons show, then clicks one.
    fn click_row_action(
        &self,
        row: SharedString,
        action: impl Into<ElementId>,
        cx: &mut TestAppContext,
    ) {
        let action = action.into();
        self.update(cx, |window, cx| {
            window.render_frame(cx);
            window.hover(row, cx);
            window.render_frame(cx);
            window.click(action, cx);
        });
    }

    fn press(&self, key: &str, cx: &mut TestAppContext) {
        self.update(cx, |window, cx| window.press(key, cx));
    }

    /// Reads the changes again, as the source control title bar's button
    /// does; VS Code has no key for it.
    fn refresh(&self, cx: &mut TestAppContext) {
        self.update(cx, |window, cx| window.dispatch_action(Box::new(Refresh), cx));
    }

    /// Presses ⌘⇧N here and takes hold of the window it opens.
    fn open_new_window(&self, cx: &mut TestAppContext) -> Harness {
        let before = cx.update(|cx| cx.windows());
        self.press("cmd-shift-n", cx);
        cx.run_until_parked();
        let handle = cx
            .update(|cx| cx.windows())
            .into_iter()
            .find(|handle| !before.contains(handle))
            .expect("a new window");
        Harness::of(handle, cx)
    }

    /// A window the app opened by itself.
    fn of(handle: AnyWindowHandle, cx: &mut TestAppContext) -> Harness {
        let view = cx
            .update(|cx| {
                let root = handle.downcast::<gpui_kit::base::Root>()?;
                root.read(cx).ok()?.view().clone().downcast().ok()
            })
            .expect("the window shows a workbench");
        Harness {
            handle,
            view,
            folder: None,
            _recent: None,
        }
    }

    /// Group and path of every changed file once a load has finished.
    fn loaded(&self, cx: &App) -> Option<Vec<(ChangeGroup, String)>> {
        let repository = self.view.read(cx).repository.as_ref()?;
        matches!(repository.load_state, LoadState::Loaded).then(|| {
            repository
                .files()
                .iter()
                .map(|changed| (changed.group, changed.file.path().to_string()))
                .collect()
        })
    }

    async fn wait_for(&self, expected: &[(ChangeGroup, &str)], cx: &mut TestAppContext) {
        let expected: Vec<(ChangeGroup, String)> = expected
            .iter()
            .map(|(group, path)| (*group, path.to_string()))
            .collect();
        let view = self.view.clone();
        let probe = Harness::probe(view);
        cx.wait_for(self.handle, TIMEOUT, move |_, cx| {
            probe(cx).is_some_and(|loaded| loaded == expected)
        })
        .await;
    }

    fn probe(view: Entity<Workbench>) -> impl Fn(&App) -> Option<Vec<(ChangeGroup, String)>> {
        move |cx| {
            let repository = view.read(cx).repository.as_ref()?;
            matches!(repository.load_state, LoadState::Loaded).then(|| {
                repository
                    .files()
                    .iter()
                    .map(|changed| (changed.group, changed.file.path().to_string()))
                    .collect()
            })
        }
    }

    /// Group and path of the active diff tab, and what the diff holds.
    fn open(&self, cx: &mut TestAppContext) -> (Option<(ChangeGroup, String)>, Vec<String>) {
        self.view.read_with(cx, |view, cx| {
            let open = view
                .active_diff()
                .map(|changed| (changed.group, changed.file.path().to_string()));
            let diff = view
                .editors
                .diff
                .read(cx)
                .files()
                .iter()
                .map(|file| file.path().to_string())
                .collect();
            (open, diff)
        })
    }

    /// The tabs in display order, by their element ids.
    fn tabs(&self, cx: &mut TestAppContext) -> Vec<TabKey> {
        self.view
            .read_with(cx, |view, _| view.editors.group.tabs().to_vec())
    }

    fn active_tab(&self, cx: &mut TestAppContext) -> Option<TabKey> {
        self.view
            .read_with(cx, |view, _| view.editors.group.active().cloned())
    }

    fn label(&self, id: impl Into<ElementId>, cx: &mut TestAppContext) -> Option<String> {
        let id = id.into();
        self.update(cx, |window, cx| {
            window.render_frame(cx);
            window.find(id).label().map(str::to_owned)
        })
    }

    /// Starts `operation` as the change in progress, running until the
    /// returned sender is used or dropped: a change that stays in progress
    /// for as long as a test needs, where parking would finish a real one.
    fn hold_operation(
        &self,
        operation: Operation,
        cx: &mut TestAppContext,
    ) -> futures_channel::oneshot::Sender<()> {
        let (release, held) = futures_channel::oneshot::channel::<()>();
        let view = self.view.clone();
        self.update(cx, move |window, cx| {
            view.update(cx, |view, cx| {
                let work = move |_| async move {
                    let _ = held.await;
                    Ok(())
                };
                // Nothing awaits its result.
                drop(
                    view.start_awaited_operation(operation, work, window, cx)
                        .expect("no other change in progress"),
                );
            })
        });
        release
    }

    /// The commands in the window's git log, oldest first.
    fn logged(&self, cx: &mut TestAppContext) -> Vec<String> {
        self.view.read_with(cx, |view, _| {
            view.git_log.since(0).entries.into_iter().map(|entry| entry.command).collect()
        })
    }

    /// The text a status bar item shows beside its icon: empty for the icon
    /// alone, `None` when the item is not there.
    fn status_text(&self, id: &str, cx: &mut TestAppContext) -> Option<String> {
        let id = id.to_owned();
        self.update(cx, |window, cx| {
            window.render_frame(cx);
            status_text(window, &id)
        })
    }

    async fn wait_for_status(&self, id: &str, text: &str, cx: &mut TestAppContext) {
        let (id, text) = (id.to_owned(), text.to_owned());
        cx.wait_for(self.handle, TIMEOUT, move |window, _| {
            status_text(window, &id).as_deref() == Some(text.as_str())
        })
        .await;
    }

    fn is_disabled(&self, id: impl Into<ElementId>, cx: &mut TestAppContext) -> bool {
        let id = id.into();
        self.update(cx, |window, cx| {
            window.render_frame(cx);
            window.find(id).disabled() == Some(true)
        })
    }

    fn root(&self, cx: &mut TestAppContext) -> Option<PathBuf> {
        self.view.read_with(cx, |view, _| {
            view.repository
                .as_ref()
                .map(|repository| canonical(&repository.root))
        })
    }

    fn recent(&self, cx: &mut TestAppContext) -> Vec<PathBuf> {
        cx.read(|cx| cx.global::<RecentFolders>().folders().to_vec())
    }

    fn type_message(&self, text: &str, cx: &mut TestAppContext) {
        let view = self.view.clone();
        self.update(cx, |window, cx| {
            let message = view
                .read(cx)
                .repository
                .as_ref()
                .expect("repository")
                .message
                .clone();
            message.update(cx, |state, cx| state.focus(window, cx));
            window.render_frame(cx);
            window.input(text, cx);
        });
    }

    fn notification_count(&self, cx: &mut TestAppContext) -> usize {
        self.update(cx, |window, cx| window.notifications(cx).len())
    }

    fn message(&self, cx: &mut TestAppContext) -> String {
        self.view.read_with(cx, |view, cx| {
            view.repository
                .as_ref()
                .expect("repository")
                .message
                .read(cx)
                .value()
                .to_string()
        })
    }

    async fn wait_until_idle(&self, cx: &mut TestAppContext) {
        let view = self.view.clone();
        cx.wait_for(self.handle, TIMEOUT, move |_, cx| {
            view.read(cx)
                .repository
                .as_ref()
                .is_some_and(|repository| !repository.is_busy())
        })
        .await;
        cx.run_until_parked();
    }
}

fn canonical(path: &Path) -> PathBuf {
    path.canonicalize().expect("canonical path")
}

/// A repository with each file committed as "before", then changed to "after".
fn repository_with_changes(names: &[&str]) -> TempDir {
    let repository = new_repository();
    let path = repository.path();
    for name in names {
        write(path, name, "before\n");
    }
    commit_all(path);
    for name in names {
        write(path, name, "after\n");
    }
    repository
}

use ChangeGroup::{Changes, Staged};

#[gpui_kit::test]
async fn opening_a_subfolder_through_the_dialog_shows_the_whole_repository(
    cx: &mut TestAppContext,
) {
    let repository = repository_with_changes(&["a.txt", "src/lib.rs"]);
    let harness = open_window(None, cx);

    harness.click("open-folder", cx);
    assert!(cx.did_prompt_for_paths());
    let subfolder = repository.path().join("src");
    cx.simulate_path_prompt_response(move |options| {
        assert!(options.directories && options.files && options.multiple);
        Some(vec![subfolder])
    });

    harness
        .wait_for(&[(Changes, "a.txt"), (Changes, "src/lib.rs")], cx)
        .await;
    assert_eq!(harness.root(cx), Some(canonical(repository.path())));
}

#[gpui_kit::test]
async fn cancelling_the_dialog_keeps_the_open_repository(cx: &mut TestAppContext) {
    let repository = repository_with_changes(&["a.txt"]);
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.wait_for(&[(Changes, "a.txt")], cx).await;

    harness.press("cmd-o", cx);
    assert!(cx.did_prompt_for_paths());
    cx.simulate_path_prompt_response(|_| None);
    cx.run_until_parked();

    assert_eq!(harness.root(cx), Some(canonical(repository.path())));
}

#[gpui_kit::test]
async fn opening_another_folder_replaces_the_repository(cx: &mut TestAppContext) {
    let first = repository_with_changes(&["first.txt"]);
    let second = repository_with_changes(&["second.txt"]);
    let harness = open_window(Some(first.path().to_path_buf()), cx);
    harness.wait_for(&[(Changes, "first.txt")], cx).await;

    harness.press("cmd-o", cx);
    let second_path = second.path().to_path_buf();
    cx.simulate_path_prompt_response(move |_| Some(vec![second_path]));

    harness.wait_for(&[(Changes, "second.txt")], cx).await;
    assert_eq!(harness.root(cx), Some(canonical(second.path())));
}

#[gpui_kit::test]
async fn folder_outside_a_repository_explains_why_on_the_welcome_page(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().expect("temporary directory");
    let harness = open_window(Some(folder.path().to_path_buf()), cx);

    cx.wait_for(harness.handle, TIMEOUT, |window, _| {
        window.try_find("open-error").is_some()
    })
    .await;
    assert_eq!(
        harness.label("open-error", cx).as_deref(),
        Some("该文件夹不是 git 仓库")
    );
    harness.update(cx, |window, _| {
        assert!(window.try_find("open-folder").is_some());
    });
}

#[gpui_kit::test]
async fn clean_repository_says_there_is_nothing_to_show(cx: &mut TestAppContext) {
    let repository = new_repository();
    write(repository.path(), "a.txt", "same\n");
    commit_all(repository.path());
    let harness = open_window(Some(repository.path().to_path_buf()), cx);

    harness.wait_for(&[], cx).await;
    assert_eq!(
        harness.label("diff-message", cx).as_deref(),
        Some("没有未提交的改动")
    );
    // As in VS Code, the working tree's group stays, empty, as 「更改 0」.
    harness.update(cx, |window, _| {
        assert!(window.try_find("scm-group-changes").is_some());
        assert!(window.try_find("scm-group-staged").is_none());
    });
}

#[gpui_kit::test]
async fn a_partly_staged_file_opens_from_either_group(cx: &mut TestAppContext) {
    let repository = new_repository();
    let path = repository.path();
    let lines: String = (1..=10).map(|line| format!("{line}\n")).collect();
    write(path, "a.txt", &lines);
    write(path, "b.txt", "b\n");
    commit_all(path);
    let staged = lines.replace("1\n", "one\n");
    write(path, "a.txt", &staged);
    git(path, &["add", "a.txt"]);
    write(path, "a.txt", staged.replace("10\n", "ten\n"));
    write(path, "b.txt", "b2\n");
    let harness = open_window(Some(path.to_path_buf()), cx);
    harness
        .wait_for(
            &[(Staged, "a.txt"), (Changes, "a.txt"), (Changes, "b.txt")],
            cx,
        )
        .await;

    // Nothing opens by itself (worktree-diff「打开仓库」); the user picks.
    assert_eq!(harness.open(cx), (None, vec![]));
    harness.click(file_row_id(Staged, "a.txt"), cx);
    assert_eq!(
        harness.open(cx),
        (Some((Staged, "a.txt".into())), vec!["a.txt".into()])
    );
    assert_eq!(
        harness.label(tab_id(&diff_tab(Staged, "a.txt")), cx).as_deref(),
        Some("a.txt (索引)")
    );

    harness.click(file_row_id(Changes, "a.txt"), cx);
    assert_eq!(harness.open(cx).0, Some((Changes, "a.txt".into())));
    assert_eq!(
        harness.label(tab_id(&diff_tab(Changes, "a.txt")), cx).as_deref(),
        Some("a.txt (工作树)")
    );
    let patch = harness.view.read_with(cx, |view, _| {
        view.active_diff().unwrap().patch.clone()
    });
    assert!(patch.contains("+ten") && !patch.contains("+one"));

    harness.click(file_row_id(Changes, "b.txt"), cx);
    assert_eq!(
        harness.open(cx),
        (Some((Changes, "b.txt".into())), vec!["b.txt".into()])
    );
}

#[gpui_kit::test]
async fn closing_the_tab_leaves_the_editor_empty(cx: &mut TestAppContext) {
    let repository = repository_with_changes(&["a.txt"]);
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.wait_for(&[(Changes, "a.txt")], cx).await;
    harness.click(file_row_id(Changes, "a.txt"), cx);

    let close = format!("{}-close", tab_id(&diff_tab(Changes, "a.txt")));
    harness.click(SharedString::from(close), cx);
    assert_eq!(harness.open(cx), (None, vec![]));
    assert!(harness.tabs(cx).is_empty());
    assert_eq!(
        harness.label("diff-message", cx).as_deref(),
        Some("在左侧选择一个文件")
    );
    // Without a tab there are no breadcrumbs and no diff buttons.
    harness.update(cx, |window, _| {
        assert!(window.try_find("breadcrumbs").is_none());
        assert!(window.try_find("toggle-inline").is_none());
    });
}

#[gpui_kit::test]
async fn toggling_inline_keeps_the_file(cx: &mut TestAppContext) {
    let repository = repository_with_changes(&["a.txt"]);
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.wait_for(&[(Changes, "a.txt")], cx).await;
    harness.click(file_row_id(Changes, "a.txt"), cx);

    // 「内联视图」 is in the 「更多操作...」 menu and writes the setting
    // (worktree-diff「内联视图」).
    harness.click("editor-more", cx);
    harness.click_menu_item("内联视图", cx);
    assert_eq!(
        harness.settings_text(),
        "{\n    \"diffEditor.renderSideBySide\": false\n}\n"
    );
    let mode = harness.view.read_with(cx, |view, cx| {
        view.editors.diff.read(cx).effective_mode()
    });
    assert_eq!(mode, DiffMode::Unified);
    assert_eq!(harness.open(cx).1, ["a.txt"]);
}

#[gpui_kit::test]
async fn the_refresh_button_reloads_and_cmd_r_does_nothing(cx: &mut TestAppContext) {
    // `workbench-layout`「没有刷新快捷键」.
    let repository = repository_with_changes(&["a.txt"]);
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.wait_for(&[(Changes, "a.txt")], cx).await;

    write(repository.path(), "b.txt", "new\n");
    harness.press("cmd-r", cx);
    cx.run_until_parked();
    harness.wait_for(&[(Changes, "a.txt")], cx).await;

    harness.click("scm-refresh", cx);
    harness
        .wait_for(&[(Changes, "a.txt"), (Changes, "b.txt")], cx)
        .await;
}

#[gpui_kit::test]
async fn changes_to_other_files_leave_the_shown_diff_alone(cx: &mut TestAppContext) {
    let repository = repository_with_changes(&["a.txt"]);
    let harness = open_window(Some(repository.path().to_path_buf()), cx);
    harness.wait_for(&[(Changes, "a.txt")], cx).await;
    harness.click(file_row_id(Changes, "a.txt"), cx);
    // Replacing the shown file would clear this, like its scroll position.
    let range = DiffLineRange::new("a.txt", DiffSide::Modified, 1, 1);
    let diff = harness
        .view
        .read_with(cx, |view, _| view.editors.diff.clone());
    diff.update(cx, |diff, cx| {
        diff.set_selected_lines(Some(range.clone()), cx)
    });

    write(repository.path(), "b.txt", "new\n");
    harness.refresh(cx);
    harness
        .wait_for(&[(Changes, "a.txt"), (Changes, "b.txt")], cx)
        .await;
    diff.read_with(cx, |diff, _| {
        assert_eq!(diff.selected_lines(), Some(range.clone()))
    });

    // Its own content changed: the selected line moves with its code
    // (worktree-diff「内容变化时原地更新」).
    write(repository.path(), "a.txt", "new 1\nnew 2\nafter\n");
    harness.refresh(cx);
    cx.wait_for(harness.handle, TIMEOUT, |_, cx| {
        diff.read(cx).files().first().is_some_and(|file| file.additions() == 3)
    })
    .await;
    diff.read_with(cx, |diff, cx| {
        assert_eq!(
            diff.selected_lines(),
            Some(DiffLineRange::new("a.txt", DiffSide::Modified, 3, 3))
        );
        assert_eq!(diff.selected_text(cx), "after\n");
    });
}

#[gpui_kit::test]
async fn staging_unstaging_and_discarding_from_the_rows(cx: &mut TestAppContext) {
    let repository = repository_with_changes(&["a.txt", "b.txt"]);
    let path = repository.path();
    let untracked = crate::git::fixtures::Trashed::new("rows");
    write(path, untracked.name(), "n\n");
    let harness = open_window(Some(path.to_path_buf()), cx);
    harness
        .wait_for(
            &[(Changes, "a.txt"), (Changes, "b.txt"), (Changes, untracked.name())],
            cx,
        )
        .await;

    harness.click(file_row_id(Changes, "a.txt"), cx);
    harness.click_row_action(file_row_id(Changes, "a.txt"), "stage-changes-a.txt", cx);
    // Only one change runs at a time.
    harness.view.read_with(cx, |view, _| {
        assert!(view.repository.as_ref().unwrap().is_busy())
    });
    harness.wait_until_idle(cx).await;
    harness
        .wait_for(
            &[(Staged, "a.txt"), (Changes, "b.txt"), (Changes, untracked.name())],
            cx,
        )
        .await;
    // The open file left its group and its tab stays, both sides the same
    // (worktree-diff「暂存后当前文件换组」).
    assert_eq!(harness.open(cx), (Some((Changes, "a.txt".into())), vec!["a.txt".into()]));
    harness.view.read_with(cx, |view, _| {
        assert!(!view.active_diff().unwrap().file.has_changes())
    });

    harness.click_row_action(file_row_id(Staged, "a.txt"), "unstage-staged-a.txt", cx);
    harness.wait_until_idle(cx).await;
    harness
        .wait_for(
            &[(Changes, "a.txt"), (Changes, "b.txt"), (Changes, untracked.name())],
            cx,
        )
        .await;

    // Cancelling the confirmation changes nothing. Escape picks the same
    // button: it is the dialog's cancel button (see `confirm::buttons`).
    harness.click_row_action(file_row_id(Changes, "b.txt"), "discard-changes-b.txt", cx);
    assert!(cx.has_pending_prompt());
    cx.simulate_prompt_answer("取消");
    cx.run_until_parked();
    assert_eq!(
        std::fs::read_to_string(path.join("b.txt")).unwrap(),
        "after\n"
    );

    harness.click_row_action(file_row_id(Changes, "b.txt"), "discard-changes-b.txt", cx);
    cx.simulate_prompt_answer("放弃文件");
    harness.wait_until_idle(cx).await;
    assert_eq!(
        std::fs::read_to_string(path.join("b.txt")).unwrap(),
        "before\n"
    );

    // Discarded, the untracked file goes to the Trash.
    harness.click_row_action(
        file_row_id(Changes, untracked.name()),
        format!("discard-changes-{}", untracked.name()),
        cx,
    );
    cx.simulate_prompt_answer("移动到回收站");
    harness.wait_until_idle(cx).await;
    assert!(!path.join(untracked.name()).exists());
    assert!(untracked.in_trash().exists());
    harness.wait_for(&[(Changes, "a.txt")], cx).await;
}

#[gpui_kit::test]
async fn committing_with_cmd_enter_commits_the_index(cx: &mut TestAppContext) {
    let repository = repository_with_changes(&["a.txt", "b.txt"]);
    let path = repository.path();
    git(path, &["add", "a.txt"]);
    let harness = open_window(Some(path.to_path_buf()), cx);
    harness
        .wait_for(&[(Staged, "a.txt"), (Changes, "b.txt")], cx)
        .await;

    harness.type_message("fix: a", cx);
    harness.press("cmd-enter", cx);
    harness.wait_until_idle(cx).await;
    harness.wait_for(&[(Changes, "b.txt")], cx).await;

    assert_eq!(
        git_output(path, &["log", "-1", "--format=%B"]).trim(),
        "fix: a"
    );
    assert_eq!(
        git_output(path, &["show", "--name-only", "--format=", "HEAD"]).trim(),
        "a.txt"
    );
    assert_eq!(harness.message(cx), "");
}

#[gpui_kit::test]
async fn committing_with_nothing_staged_asks_to_commit_everything(cx: &mut TestAppContext) {
    let repository = repository_with_changes(&["a.txt"]);
    let path = repository.path();
    write(path, "new.txt", "n\n");
    let harness = open_window(Some(path.to_path_buf()), cx);
    harness
        .wait_for(&[(Changes, "a.txt"), (Changes, "new.txt")], cx)
        .await;

    harness.type_message("everything", cx);
    harness.click("commit", cx);
    // The commit's checks run in turn, each awaiting its answer.
    cx.run_until_parked();
    assert!(cx.has_pending_prompt());
    cx.simulate_prompt_answer("是");
    cx.run_until_parked();
    harness.wait_until_idle(cx).await;
    harness.wait_for(&[], cx).await;
    assert_eq!(
        git_output(path, &["show", "--name-only", "--format=", "HEAD"]).trim(),
        "a.txt\nnew.txt"
    );
}

#[gpui_kit::test]
async fn a_rejected_commit_keeps_the_message(cx: &mut TestAppContext) {
    let repository = repository_with_changes(&["a.txt"]);
    let path = repository.path();
    git(path, &["config", "core.hooksPath", ".git/hooks"]);
    write(
        path,
        ".git/hooks/pre-commit",
        "#!/bin/sh\necho 'lint failed' >&2\necho details >&2\nexit 1\n",
    );
    std::process::Command::new("chmod")
        .args(["+x", ".git/hooks/pre-commit"])
        .current_dir(path)
        .status()
        .expect("chmod");
    git(path, &["add", "a.txt"]);
    let harness = open_window(Some(path.to_path_buf()), cx);
    harness.wait_for(&[(Staged, "a.txt")], cx).await;

    harness.type_message("blocked", cx);
    harness.press("cmd-enter", cx);
    harness.wait_until_idle(cx).await;

    // VS Code's modal error box, its message one line of git's output.
    assert_eq!(
        cx.pending_prompt().map(|prompt| prompt.0).as_deref(),
        Some("Git: lint failed")
    );
    assert_eq!(confirm::last_level(), Some(PromptLevel::Critical));
    assert_eq!(harness.message(cx), "blocked");
    assert_eq!(
        git_output(path, &["rev-list", "--count", "HEAD"]).trim(),
        "1"
    );

    // 「显示命令输出」: the command and all it said.
    cx.simulate_prompt_answer("显示命令输出");
    cx.run_until_parked();
    let Some(TabKey::Output(tab @ editor_group::OutputTab::CommandOutput(_))) = harness.active_tab(cx) else {
        panic!("a command output tab");
    };
    let output = harness.view.read_with(cx, |view, cx| view.editors.outputs[&tab].read(cx).value(cx));
    let (command, said) = output.split_once('\n').expect("two parts");
    assert!(command.starts_with("> git ") && command.contains(" commit"), "{output}");
    assert_eq!(said, "lint failed\ndetails\n");
}

#[gpui_kit::test]
async fn always_commits_everything_from_then_on(cx: &mut TestAppContext) {
    let repository = repository_with_changes(&["a.txt"]);
    let path = repository.path();
    let harness = open_window(Some(path.to_path_buf()), cx);
    harness.wait_for(&[(Changes, "a.txt")], cx).await;

    harness.type_message("first", cx);
    harness.click("commit", cx);
    cx.run_until_parked();
    cx.simulate_prompt_answer("始终");
    cx.run_until_parked();
    harness.wait_until_idle(cx).await;
    harness.wait_for(&[], cx).await;
    assert_eq!(
        git_output(path, &["log", "-1", "--format=%s"]).trim(),
        "first"
    );
    cx.read(|cx| assert!(SettingsStore::global(cx).values().enable_smart_commit));

    // Nothing staged again: committed without asking.
    write(path, "b.txt", "b\n");
    harness.refresh(cx);
    harness.wait_for(&[(Changes, "b.txt")], cx).await;
    harness.type_message("second", cx);
    harness.click("commit", cx);
    assert!(!cx.has_pending_prompt());
    harness.wait_until_idle(cx).await;
    harness.wait_for(&[], cx).await;
    assert_eq!(
        git_output(path, &["log", "-1", "--format=%s"]).trim(),
        "second"
    );
}

#[gpui_kit::test]
async fn never_commits_only_what_is_staged(cx: &mut TestAppContext) {
    let repository = repository_with_changes(&["a.txt"]);
    let path = repository.path();
    // In step with an upstream, so the action button stays a commit button.
    let _remote = add_remote(path);
    let harness = open_window(Some(path.to_path_buf()), cx);
    harness.wait_for(&[(Changes, "a.txt")], cx).await;

    harness.type_message("message", cx);
    harness.click("commit", cx);
    cx.run_until_parked();
    cx.simulate_prompt_answer("从不");
    cx.run_until_parked();
    assert_eq!(
        git_output(path, &["rev-list", "--count", "HEAD"]).trim(),
        "1"
    );
    cx.read(|cx| assert!(!SettingsStore::global(cx).values().suggest_smart_commit));
    // Unstaged changes no longer count as something to commit.
    assert!(harness.is_disabled("commit", cx));
    harness.press("cmd-enter", cx);
    assert!(!cx.has_pending_prompt());

    git(path, &["add", "a.txt"]);
    harness.refresh(cx);
    harness.wait_for(&[(Staged, "a.txt")], cx).await;
    assert!(!harness.is_disabled("commit", cx));
}

#[gpui_kit::test]
async fn dont_show_again_syncs_without_asking_from_then_on(cx: &mut TestAppContext) {
    let repository = repository_with_changes(&["a.txt"]);
    let path = repository.path();
    let _remote = add_remote(path);
    commit_all(path);
    let harness = open_window(Some(path.to_path_buf()), cx);
    let sync_shows = async |label: &str, harness: &Harness, cx: &mut TestAppContext| {
        harness.wait_for_status("status-sync", label, cx).await
    };
    sync_shows("0↓ 1↑", &harness, cx).await;

    harness.click("status-sync", cx);
    cx.simulate_prompt_answer("确定，且不再显示");
    cx.run_until_parked();
    harness.wait_until_idle(cx).await;
    sync_shows("", &harness, cx).await;
    cx.read(|cx| assert!(!SettingsStore::global(cx).values().confirm_sync));

    write(path, "b.txt", "b\n");
    commit_all(path);
    harness.refresh(cx);
    sync_shows("0↓ 1↑", &harness, cx).await;
    harness.click("status-sync", cx);
    assert!(!cx.has_pending_prompt());
    harness.wait_until_idle(cx).await;
    sync_shows("", &harness, cx).await;
}

#[gpui_kit::test]
async fn the_status_bar_shows_the_branch_and_sync_state(cx: &mut TestAppContext) {
    let repository = repository_with_changes(&["a.txt"]);
    let path = repository.path();
    let harness = open_window(Some(path.to_path_buf()), cx);
    harness.wait_for(&[(Changes, "a.txt")], cx).await;
    assert_eq!(harness.status_text("status-branch", cx).as_deref(), Some("main*"));
    let folder = path.file_name().unwrap().to_string_lossy().into_owned();
    assert_eq!(
        harness.label("status-branch", cx),
        Some(format!("{folder} (Git) - main*, 签出分支/标记..."))
    );
    // No remote, no sync item.
    assert_eq!(harness.status_text("status-sync", cx), None);

    let _remote = add_remote(path);
    write(path, "a.txt", "before\n");
    write(path, "c.txt", "c\n");
    commit_all(path);
    harness.refresh(cx);
    harness.wait_for(&[], cx).await;
    assert_eq!(harness.status_text("status-branch", cx).as_deref(), Some("main"));
    assert_eq!(harness.status_text("status-sync", cx).as_deref(), Some("0↓ 1↑"));
    assert_eq!(
        harness.label("status-sync", cx),
        Some(format!("{folder} (Git) - 将 1 个提交推送到 origin/main"))
    );

    // Syncing asks first, a warning in git's words; declining leaves the
    // branch ahead.
    harness.click("status-sync", cx);
    assert_eq!(
        cx.pending_prompt().map(|prompt| prompt.0).as_deref(),
        Some("此操作将从“origin/main”中拉取并向其推送提交。")
    );
    assert_eq!(confirm::last_level(), Some(PromptLevel::Warning));
    cx.simulate_prompt_answer("取消");
    cx.run_until_parked();
    assert_eq!(harness.status_text("status-sync", cx).as_deref(), Some("0↓ 1↑"));

    harness.click("status-sync", cx);
    cx.simulate_prompt_answer("确定");
    cx.run_until_parked();
    harness.wait_until_idle(cx).await;
    harness
        .wait_for_status("status-sync", "", cx)
        .await;
}

#[gpui_kit::test]
async fn before_the_first_commit_the_sync_item_does_nothing(cx: &mut TestAppContext) {
    let repository = new_repository();
    let path = repository.path();
    git(path, &["remote", "add", "origin", "https://example.invalid/a.git"]);
    write(path, "a.txt", "a\n");
    let harness = open_window(Some(path.to_path_buf()), cx);
    harness.wait_for(&[(Changes, "a.txt")], cx).await;
    let folder = path.file_name().unwrap().to_string_lossy().into_owned();

    assert_eq!(harness.status_text("status-sync", cx).as_deref(), Some(""));
    assert_eq!(harness.label("status-sync", cx), Some(format!("{folder} (Git)")));
    harness.click("status-sync", cx);
    cx.run_until_parked();
    assert!(!cx.has_pending_prompt());
    assert!(harness.view.read_with(cx, |view, _| !view.repository.as_ref().unwrap().is_busy()));
}

#[gpui_kit::test]
async fn while_checking_out_the_status_bar_names_the_target(cx: &mut TestAppContext) {
    let repository = repository_with_changes(&["a.txt"]);
    let path = repository.path();
    let _remote = add_remote(path);
    let harness = open_window(Some(path.to_path_buf()), cx);
    harness.wait_for(&[(Changes, "a.txt")], cx).await;
    let folder = path.file_name().unwrap().to_string_lossy().into_owned();

    let checkout = harness.hold_operation(Operation::Checkout, cx);
    harness.view.update(cx, |view, _| {
        let running = view.repository.as_mut().unwrap().operation.as_mut().unwrap();
        running.target = Some("dev".into());
    });
    assert_eq!(harness.status_text("status-branch", cx).as_deref(), Some("dev"));
    assert_eq!(
        harness.label("status-branch", cx),
        Some(format!("{folder} (Git) - dev, 正在签出分支/标记..."))
    );
    assert_eq!(
        harness.label("status-sync", cx),
        Some(format!("{folder} (Git) - 正在签出更改..."))
    );
    harness.click("status-branch", cx);
    harness.click("status-sync", cx);
    assert!(!harness.has_quick_input(cx));
    assert!(!cx.has_pending_prompt());

    drop(checkout);
    harness.wait_until_idle(cx).await;
    harness.wait_for_status("status-branch", "main*", cx).await;
}

#[gpui_kit::test]
async fn a_clean_branch_off_its_upstream_offers_to_sync_changes(cx: &mut TestAppContext) {
    let repository = repository_with_changes(&["a.txt"]);
    let path = repository.path();
    let remote = add_remote(path);
    let harness = open_window(Some(path.to_path_buf()), cx);
    let has = |harness: &Harness, id: &'static str, cx: &mut TestAppContext| {
        harness.update(cx, |window, cx| {
            window.render_frame(cx);
            window.try_find(id).is_some()
        })
    };

    // Changes to commit come first, even with a commit to push.
    write(path, "b.txt", "b\n");
    commit_all(path);
    write(path, "a.txt", "again\n");
    harness.refresh(cx);
    harness.wait_for(&[(Changes, "a.txt")], cx).await;
    assert!(has(&harness, "commit", cx));
    assert!(!has(&harness, "sync-changes", cx));
    assert!(!harness.is_disabled("commit", cx));

    // Someone else pushes too; with the tree clean the button syncs.
    let other = crate::git::fixtures::clone_of(remote.path());
    write(other.path(), "c.txt", "c\n");
    commit_all(other.path());
    git(other.path(), &["push", "--quiet"]);
    git(path, &["checkout", "--", "a.txt"]);
    git(path, &["fetch", "--quiet"]);
    harness.refresh(cx);
    harness.wait_for(&[], cx).await;
    assert!(!has(&harness, "commit", cx));
    assert_eq!(
        harness.label("sync-changes", cx).as_deref(),
        Some("同步更改 1↓ 1↑")
    );

    // Diverged, so pulling follows the user's own reconcile setting.
    git(path, &["config", "pull.rebase", "false"]);
    harness.click("sync-changes", cx);
    cx.simulate_prompt_answer("确定");
    cx.run_until_parked();
    harness.wait_until_idle(cx).await;
    cx.wait_for(harness.handle, TIMEOUT, |window, _| {
        window.try_find("commit").is_some() && window.try_find("sync-changes").is_none()
    })
    .await;
    assert!(path.join("c.txt").exists());
    // In step with nothing to commit, the commit button stays but is disabled.
    assert!(harness.is_disabled("commit", cx));
}

#[gpui_kit::test]
async fn the_welcome_page_lists_recent_folders(cx: &mut TestAppContext) {
    let recent = tempfile::tempdir().expect("temporary directory");
    let repository = repository_with_changes(&["a.txt"]);
    {
        let mut folders = RecentFolders::load_from(Some(recent.path().join("recent.json")));
        for ix in 0..11 {
            folders.record(Path::new(&format!("/missing/folder{ix}")));
        }
        folders.record(&canonical(repository.path()));
    }
    let harness = open_window_with_recent(None, recent, cx);

    let name = repository
        .path()
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    assert_eq!(
        harness.label(("recent-folder", 0usize), cx).as_deref(),
        Some(name.as_str())
    );
    harness.update(cx, |window, cx| {
        window.render_frame(cx);
        assert!(window.try_find(("recent-folder", 9usize)).is_some());
        assert!(window.try_find(("recent-folder", 10usize)).is_none());
    });
    // `open-repository`「展开更多」: the page keeps ten, the picker lists all.
    harness.click("recent-more", cx);
    cx.run_until_parked();
    assert_eq!(harness.shown(cx).len(), 12);
    harness.update(cx, |window, cx| {
        window.render_frame(cx);
        assert!(window.try_find(("recent-folder", 10usize)).is_none());
    });
    harness.key("escape", cx);

    // `open-repository`「路径已不存在」: a folder that is gone leaves the list,
    // with VS Code's notice.
    harness.click(("recent-folder", 1usize), cx);
    cx.run_until_parked();
    assert_eq!(
        cx.pending_prompt(),
        Some(("路径不存在".to_owned(), "此计算机上不存在路径“/missing/folder10”。".to_owned()))
    );
    cx.simulate_prompt_answer("确定");
    cx.run_until_parked();
    assert_eq!(harness.recent(cx).len(), 11);
    assert!(
        !harness
            .recent(cx)
            .contains(&PathBuf::from("/missing/folder10"))
    );

    harness.click(("recent-folder", 0usize), cx);
    harness.wait_for(&[(Changes, "a.txt")], cx).await;
    assert_eq!(harness.root(cx), Some(canonical(repository.path())));
}

#[gpui_kit::test]
async fn opening_records_the_folder_and_closing_returns_to_welcome(cx: &mut TestAppContext) {
    let repository = repository_with_changes(&["a.txt"]);
    let harness = open_window(Some(repository.path().join("")), cx);
    harness.wait_for(&[(Changes, "a.txt")], cx).await;
    let recorded = harness.recent(cx);
    assert_eq!(recorded.len(), 1);
    assert_eq!(canonical(&recorded[0]), canonical(repository.path()));

    harness.update(cx, |window, cx| {
        window.dispatch_action(Box::new(CloseFolder), cx)
    });
    cx.run_until_parked();
    assert_eq!(harness.root(cx), None);
    harness.update(cx, |window, cx| {
        window.render_frame(cx);
        assert!(window.try_find(("recent-folder", 0usize)).is_some());
    });
}

/// Opens the commit button's menu and chooses `item`.
fn choose_commit_menu_item(harness: &Harness, item: &str, cx: &mut TestAppContext) {
    harness.update(cx, |window, cx| {
        window.render_frame(cx);
        for label in ["更多操作...", item] {
            let target = window.find_by_label(label);
            let id = target.path().last().cloned().expect("target id");
            let offset = target.bounds().center() - target.bounds().origin;
            window.click_at(id, offset, cx);
            window.render_frame(cx);
        }
    });
    cx.run_until_parked();
}

#[gpui_kit::test]
async fn amending_is_unavailable_before_the_first_commit(cx: &mut TestAppContext) {
    // Git, awaited, wakes the window from a thread of its own when it exits.
    cx.executor().allow_parking();
    let repository = new_repository();
    let path = repository.path();
    write(path, "a.txt", "a\n");
    let harness = open_window(Some(path.to_path_buf()), cx);
    harness.wait_for(&[(Changes, "a.txt")], cx).await;

    choose_commit_menu_item(&harness, "提交(修改)", cx);
    assert_eq!(harness.notification_count(cx), 0);
    harness.view.read_with(cx, |view, _| {
        assert!(!view.repository.as_ref().unwrap().is_busy())
    });

    // A disabled item leaves its menu open.
    harness.press("escape", cx);

    // Once there is a commit, the same item amends it.
    commit_all(path);
    write(path, "b.txt", "b\n");
    git(path, &["add", "b.txt"]);
    harness.refresh(cx);
    harness.wait_for(&[(Staged, "b.txt")], cx).await;
    choose_commit_menu_item(&harness, "提交(修改)", cx);
    harness.wait_until_idle(cx).await;
    assert_eq!(
        git_output(path, &["rev-list", "--count", "HEAD"]).trim(),
        "1"
    );
    assert_eq!(
        git_output(path, &["show", "--name-only", "--format=", "HEAD"]).trim(),
        "a.txt\nb.txt"
    );
}

#[gpui_kit::test]
async fn stage_commit_push_and_sync_back_end_to_end(cx: &mut TestAppContext) {
    let repository = repository_with_changes(&["a.txt", "b.txt"]);
    let path = repository.path();
    let remote = add_remote(path);
    let harness = open_window(Some(path.to_path_buf()), cx);
    harness
        .wait_for(&[(Changes, "a.txt"), (Changes, "b.txt")], cx)
        .await;

    // Stage one file and commit it.
    harness.click_row_action(file_row_id(Changes, "a.txt"), "stage-changes-a.txt", cx);
    harness.wait_until_idle(cx).await;
    harness
        .wait_for(&[(Staged, "a.txt"), (Changes, "b.txt")], cx)
        .await;
    harness.type_message("change a", cx);
    harness.press("cmd-enter", cx);
    harness.wait_until_idle(cx).await;
    harness.wait_for(&[(Changes, "b.txt")], cx).await;
    assert_eq!(harness.status_text("status-sync", cx).as_deref(), Some("0↓ 1↑"));

    // Push it.
    harness.update(cx, |window, cx| window.dispatch_action(Box::new(Push), cx));
    harness.wait_until_idle(cx).await;
    harness
        .wait_for_status("status-sync", "", cx)
        .await;
    let other = crate::git::fixtures::clone_of(remote.path());
    assert_eq!(
        git_output(other.path(), &["log", "-1", "--format=%s"]).trim(),
        "change a"
    );

    // Someone else pushes; fetch shows it, sync brings it back.
    write(other.path(), "c.txt", "from elsewhere\n");
    commit_all(other.path());
    git(other.path(), &["push", "--quiet"]);
    harness.update(cx, |window, cx| window.dispatch_action(Box::new(Fetch), cx));
    harness.wait_until_idle(cx).await;
    harness
        .wait_for_status("status-sync", "1↓ 0↑", cx)
        .await;

    harness.click("status-sync", cx);
    cx.simulate_prompt_answer("确定");
    cx.run_until_parked();
    harness.wait_until_idle(cx).await;
    harness
        .wait_for_status("status-sync", "", cx)
        .await;
    assert!(path.join("c.txt").exists());
    harness.wait_for(&[(Changes, "b.txt")], cx).await;
}

#[gpui_kit::test]
async fn staging_all_from_the_group_header(cx: &mut TestAppContext) {
    let repository = repository_with_changes(&["a.txt", "b.txt"]);
    let path = repository.path();
    let harness = open_window(Some(path.to_path_buf()), cx);
    harness
        .wait_for(&[(Changes, "a.txt"), (Changes, "b.txt")], cx)
        .await;

    harness.click_row_action("scm-group-changes".into(), "stage-all-changes", cx);
    harness.wait_until_idle(cx).await;
    harness
        .wait_for(&[(Staged, "a.txt"), (Staged, "b.txt")], cx)
        .await;
    // The emptied group stays, so the files are seen to move out of it.
    harness.update(cx, |window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("scm-group-changes").is_some());
    });
}
