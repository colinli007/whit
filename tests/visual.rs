//! Screenshots of the real window, rendered by Metal off screen. The window
//! sits far outside every display and never takes focus, events go straight
//! into the app, and pixels are read back from the render target, so nothing
//! moves the user's pointer or keyboard focus.
//!
//! AppKit must run on the main thread, which libtest never gives a test, so
//! this target has its own `main` (`harness = false`):
//!
//! ```sh
//! cargo test --features visual-tests --test visual
//! ```
//!
//! Images land in `target/visual-shots/`.
use std::{
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
    time::{Duration, Instant},
};

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{TestSupportExt as _, prelude::FluentBuilder as _};
use gpui_kit::{VisualTestAppContext, platform::current_platform, *};
use tempfile::TempDir;
use whit::{AppAssets, RecentFolders, SettingsStore, Workbench};

fn main() {
    // A scenario's commit runs this executable as git's editor.
    whit::git_editor::exit_if_run_by_git();
    let scenarios: &[(&str, fn())] = &[
        ("checkout_picker", checkout_picker),
        ("checkout_over_local_changes", checkout_over_local_changes),
        ("editor_look", editor_look),
        ("in_step_with_upstream", in_step_with_upstream),
        ("narrow_side_bar", narrow_side_bar),
        ("popups", popups),
        ("stage_all_by_pointer", stage_all_by_pointer),
        ("tabs_and_file_editor", tabs_and_file_editor),
        ("changes_on_disk_show_up", changes_on_disk_show_up),
        ("explorer_tree", explorer_tree),
        ("edit_save_and_follow_the_disk", edit_save_and_follow_the_disk),
        ("welcome_page", welcome_page),
        ("settings_follow_the_file", settings_follow_the_file),
        ("activity_bar_locations", activity_bar_locations),
        ("settings_page", settings_page),
        ("blame_line_end", blame_line_end),
        ("blame_hover_and_commit_tab", blame_hover_and_commit_tab),
        ("blame_in_whit_itself", blame_in_whit_itself),
        ("image_previews", image_previews),
        ("deleted_file_and_progress", deleted_file_and_progress),
        ("commit_message_in_the_editor", commit_message_in_the_editor),
        ("diff_title_bar", diff_title_bar),
        ("diff_inline_when_narrow", diff_inline_when_narrow),
        ("editor_tabs", editor_tabs),
        ("side_bar_hidden", side_bar_hidden),
        ("welcome_recent_hover", welcome_recent_hover),
        ("explorer_compact_folders", explorer_compact_folders),
        ("explorer_indent_guides", explorer_indent_guides),
        ("explorer_menu_and_compare", explorer_menu_and_compare),
        ("explorer_create_entries", explorer_create_entries),
        ("status_bar", status_bar),
        ("quick_pick_hover", quick_pick_hover),
        ("search_view", search_view),
        ("markdown_preview", markdown_preview),
    ];
    for (name, scenario) in scenarios {
        println!("visual: {name}");
        scenario();
    }
    println!("visual: {} scenarios passed", scenarios.len());
}

/// The window open on a repository, off screen.
struct Visual {
    cx: VisualTestAppContext,
    handle: AnyWindowHandle,
    _recent: TempDir,
}

impl Visual {
    fn open(folder: &Path) -> Self {
        Self::start(Some(folder.to_path_buf()))
    }

    /// The window with no folder open: the welcome page.
    fn welcome() -> Self {
        Self::start(None)
    }

    fn start(folder: Option<PathBuf>) -> Self {
        Self::start_sized(folder, size(px(1280.), px(800.)))
    }

    fn start_sized(folder: Option<PathBuf>, window_size: Size<Pixels>) -> Self {
        let mut cx =
            VisualTestAppContext::with_asset_source(current_platform(false), Arc::new(AppAssets));
        cx.update(|cx| {
            whit::init(cx);
            // A native alert would open on the off-screen window, where
            // nothing can see or answer it; draw it inside the window instead.
            cx.set_prompt_builder(|_, message, detail, actions, handle, window, cx| {
                let prompt = cx.new(|cx| InWindowPrompt {
                    message: message.into(),
                    detail: detail.map(SharedString::from),
                    actions: actions
                        .iter()
                        .map(|action| action.label().clone())
                        .collect(),
                    focus: cx.focus_handle(),
                });
                handle.with_view(prompt, window, cx)
            });
        });
        // The recent-folder list and settings of a test are not the user's.
        let recent = tempfile::tempdir().expect("temporary directory");
        let recent_file = recent.path().join("recent.json");
        let settings_file = recent.path().join("settings.json");
        let scm_file = recent.path().join("scm.json");
        let (handle, _) = cx
            .update(|cx| {
                cx.set_global(SettingsStore::load_from(Some(settings_file)));
                SettingsStore::watch(cx);
                cx.set_global(RecentFolders::load_from(Some(recent_file)));
                cx.set_global(whit::ScmState::load_from(Some(scm_file)));
                cx.set_global(whit::SessionStore::load_from(Some(recent.path().to_path_buf())));
                gpui_kit::open_window(
                    WindowOptions {
                        window_bounds: Some(WindowBounds::Windowed(Bounds {
                            origin: point(px(-10000.), px(-10000.)),
                            size: window_size,
                        })),
                        focus: false,
                        show: true,
                        ..Default::default()
                    },
                    cx,
                    |window, cx| {
                        cx.new(|cx| Workbench::new(folder, window, cx))
                    },
                )
            })
            .expect("open the off-screen window");
        let mut visual = Self {
            cx,
            handle,
            _recent: recent,
        };
        visual.settle();
        visual
    }

    /// Runs every queued task, git included, then draws a fresh frame.
    fn settle(&mut self) {
        for _ in 0..5 {
            self.cx.run_until_parked();
        }
        self.window(|window, cx| window.render_frame(cx));
    }

    /// Lets `duration` pass on both the executor's simulated clock, which
    /// timers such as a tooltip's delay follow, and the real one, which
    /// animations read, drawing a frame every 16 milliseconds.
    fn wait(&mut self, duration: Duration) {
        let frame = Duration::from_millis(16);
        let mut waited = Duration::ZERO;
        while waited < duration {
            std::thread::sleep(frame);
            self.cx.advance_clock(frame);
            self.cx.run_until_parked();
            self.window(|window, cx| {
                window.simulate_next_frame(cx);
                window.render_frame(cx)
            });
            waited += frame;
        }
    }

    /// Settles until `done`, for work answered from threads of other
    /// processes, which no settling waits for.
    fn wait_until(&mut self, what: &str, done: impl Fn(&mut Self) -> bool) {
        let start = Instant::now();
        while !done(self) {
            assert!(start.elapsed() < Duration::from_secs(10), "timed out waiting for {what}");
            std::thread::sleep(Duration::from_millis(20));
            self.settle();
        }
    }

    fn window<R>(&mut self, f: impl FnOnce(&mut Window, &mut App) -> R) -> R {
        self.cx
            .update_window(self.handle, |_, window, cx| f(window, cx))
            .expect("the window is open")
    }

    fn click(&mut self, id: &'static str) {
        self.window(|window, cx| {
            window.render_frame(cx);
            window.click(id, cx);
        });
        self.settle();
    }

    /// Presses and releases the primary button at a window position.
    fn click_at(&mut self, position: Point<Pixels>) {
        self.window(|window, cx| window.render_frame(cx));
        self.cx
            .simulate_click(self.handle, position, Modifiers::default());
        self.settle();
    }

    /// Drags with the primary button between window positions.
    fn drag(&mut self, from: Point<Pixels>, to: Point<Pixels>) {
        self.window(|window, cx| {
            window.render_frame(cx);
            window.drag(from, to, cx);
        });
        self.settle();
    }

    /// Moves the pointer to a window position.
    fn move_to(&mut self, position: Point<Pixels>) {
        self.window(|window, cx| window.render_frame(cx));
        self.cx
            .simulate_mouse_move(self.handle, position, None, Modifiers::default());
        self.settle();
    }

    fn hover(&mut self, id: &'static str) {
        self.window(|window, cx| {
            window.render_frame(cx);
            window.hover(id, cx);
        });
        self.settle();
    }

    fn type_text(&mut self, text: &str) {
        self.window(|window, cx| {
            window.render_frame(cx);
            window.input(text, cx);
        });
        self.settle();
    }

    fn press(&mut self, key: &str) {
        self.window(|window, cx| {
            window.render_frame(cx);
            window.press(key, cx);
        });
        self.settle();
    }

    fn label(&mut self, id: &'static str) -> Option<String> {
        self.window(|window, cx| {
            window.render_frame(cx);
            window.try_find(id)?.label().map(str::to_owned)
        })
    }

    fn has(&mut self, id: impl Into<SharedString>) -> bool {
        let id = id.into();
        self.window(|window, cx| {
            window.render_frame(cx);
            window.try_find(id).is_some()
        })
    }

    /// How many pixels of the code area, right of the side bar and below the
    /// tabs, differ from its top-left one: none means it is blank.
    fn drawn_code_pixels(&mut self) -> usize {
        let image = self
            .cx
            .capture_screenshot(self.handle)
            .expect("render to an image");
        let scale = image.width() as f32 / 1280.;
        let left = (420. * scale) as u32;
        let top = (90. * scale) as u32;
        let background = *image.get_pixel(left, top);
        image
            .enumerate_pixels()
            .filter(|(x, y, pixel)| *x >= left && *y >= top && **pixel != background)
            .count()
    }

    fn shot(&mut self, name: &str) {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/visual-shots");
        std::fs::create_dir_all(&dir).expect("create the screenshot folder");
        let path = dir.join(format!("{name}.png"));
        self.cx
            .capture_screenshot(self.handle)
            .expect("render to an image")
            .save(&path)
            .expect("save the screenshot");
        println!("  {}", path.display());
    }
}

/// An alert drawn in the window: the message, its detail, and one button per
/// answer, each findable as `prompt-<label>`.
struct InWindowPrompt {
    message: SharedString,
    detail: Option<SharedString>,
    actions: Vec<SharedString>,
    focus: FocusHandle,
}

impl EventEmitter<PromptResponse> for InWindowPrompt {}

impl Focusable for InWindowPrompt {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for InWindowPrompt {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let card = div()
            .track_focus(&self.focus)
            .w(px(260.))
            .p(px(16.))
            .flex()
            .flex_col()
            .gap(px(8.))
            .bg(rgb(0xE8E8E8))
            .text_color(rgb(0x1F1F1F))
            .rounded(px(10.))
            .child(
                div()
                    .font_weight(FontWeight::BOLD)
                    .child(self.message.clone()),
            )
            .children(
                self.detail
                    .clone()
                    .map(|detail| div().text_size(px(12.)).child(detail)),
            )
            .children(self.actions.iter().enumerate().map(|(ix, label)| {
                div()
                    .id(SharedString::from(format!("prompt-{label}")))
                    .test_support()
                    .py(px(4.))
                    .flex()
                    .justify_center()
                    .rounded(px(6.))
                    .when(ix == 0, |this| {
                        this.bg(cx.theme().primary).text_color(rgb(0xFFFFFF))
                    })
                    .child(label.clone())
                    .on_click(cx.listener(move |_, _, _, cx| cx.emit(PromptResponse(ix))))
            }));
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0x00000066))
            .child(card)
    }
}

/// The element id of the file tab of `name` in `root`: tabs are keyed by
/// the file's real path.
fn file_tab(root: &Path, name: &str) -> String {
    let root = root.canonicalize().expect("real path");
    format!("tab-file-{}", root.join(name).display())
}

fn git(directory: &Path, arguments: &[&str]) {
    let status = Command::new("git")
        .current_dir(directory)
        .args(arguments)
        .status()
        .expect("git should run");
    assert!(status.success(), "git {arguments:?} failed");
}

/// A repository on `main` with a second branch `dev` and a local change.
fn repository() -> TempDir {
    let repository = tempfile::tempdir().expect("temporary directory");
    let path = repository.path();
    git(path, &["init", "--quiet", "--initial-branch=main"]);
    git(path, &["config", "user.name", "Test"]);
    git(path, &["config", "user.email", "test@example.com"]);
    git(path, &["config", "commit.gpgsign", "false"]);
    std::fs::write(path.join("a.txt"), "1\n2\n3\n").unwrap();
    git(path, &["add", "--all"]);
    git(path, &["commit", "--quiet", "--message", "first"]);
    // `dev` changed the first line, so a local edit of the last one blocks
    // checking it out, yet merges cleanly when migrated.
    git(path, &["checkout", "--quiet", "-b", "dev"]);
    std::fs::write(path.join("a.txt"), "one\n2\n3\n").unwrap();
    git(path, &["commit", "--quiet", "--all", "--message", "dev"]);
    git(path, &["checkout", "--quiet", "main"]);
    std::fs::write(path.join("a.txt"), "1\n2\nthree\n").unwrap();
    repository
}

fn checkout_picker() {
    let repository = repository();
    let mut visual = Visual::open(repository.path());
    assert!(
        visual.has("status-branch"),
        "the repository loads off screen"
    );
    visual.shot("01-repository");

    visual.click("status-branch");
    assert!(visual.has("command"), "the checkout picker opens");
    visual.shot("02-checkout");
}

fn checkout_over_local_changes() {
    let repository = repository();
    let path = repository.path();
    let mut visual = Visual::open(path);
    visual.click("status-branch");
    visual.type_text("dev");
    visual.press("enter");
    assert!(visual.has("prompt-迁移更改"), "签出会覆盖本地更改。");
    visual.shot("03-checkout-prompt");

    visual.click("prompt-迁移更改");
    assert_eq!(visual.label("status-branch-label").as_deref(), Some("dev*"));
    assert_eq!(
        std::fs::read_to_string(path.join("a.txt")).unwrap(),
        "one\n2\nthree\n"
    );
    visual.shot("04-migrated");
}

const GALLERY_TSX: &str = r#"import { Avatar } from "./avatar";

export const Gallery = ({ photos, size, selectable }: GalleryProps) => {
  const [selected, setSelected] = useState<number[]>([]);
  return (
    <div
      className={`grid gap-2 ${selectable ? "cursor-pointer" : ""}`}
      onPointerLeave={() => {
        setSelected([]);
      }}
    >
      <ul className="flex flex-wrap">
        {photos.map((photo, index) => (
          <li
            key={index}
            title={formatTitle(photo, size.width, size.height, true)}
            role="option"
          />
        ))}
      </ul>
      <Avatar name={DEFAULT_NAME} size={16} />
    </div>
  );
};
"#;

/// The editor area as VS Code draws a TSX diff with Monokai Dimmed.
fn editor_look() {
    let repository = tempfile::tempdir().expect("temporary directory");
    let path = repository.path();
    git(path, &["init", "--quiet", "--initial-branch=main"]);
    git(path, &["config", "user.name", "Test"]);
    git(path, &["config", "user.email", "test@example.com"]);
    git(path, &["config", "commit.gpgsign", "false"]);
    std::fs::write(path.join("Gallery.tsx"), GALLERY_TSX).unwrap();
    git(path, &["add", "--all"]);
    git(path, &["commit", "--quiet", "--message", "first"]);
    std::fs::write(
        path.join("Gallery.tsx"),
        GALLERY_TSX.replace("size.height, true)", "size.height)"),
    )
    .unwrap();

    let mut visual = Visual::open(path);
    visual.click("scm-file-changes-Gallery.tsx");
    visual.shot("05-editor");

    // Past the end of `key={index}` in the right column: inside the `(` that
    // `=> (` opens, so that pair's guide turns opaque and gains its corners.
    visual.click_at(point(px(1100.), px(row_y(15))));
    visual.shot("06-active-guides");

    // A file taller than the window, changed near the top and the bottom: the
    // ruler marks both, and pressing low on it scrolls there.
    let long: String = (1..=200)
        .map(|n| format!("export const value{n} = {n};\n"))
        .collect();
    std::fs::write(path.join("long.ts"), &long).unwrap();
    git(path, &["add", "long.ts"]);
    git(path, &["commit", "--quiet", "--message", "long"]);
    std::fs::write(
        path.join("long.ts"),
        long.replace("value5 = 5;", "value5 = 50;")
            .replace("export const value190 = 190;\n", ""),
    )
    .unwrap();
    visual.click("scm-refresh");
    visual.click("scm-file-changes-long.ts");
    visual.shot("07-ruler");
    visual.click_at(point(px(1265.), px(700.)));
    visual.shot("08-ruler-scrolled");
}

/// The middle of the editor row showing line `line`, in window coordinates:
/// below the 35-pixel tab bar and 22-pixel breadcrumbs, rows of 21 pixels.
fn row_y(line: usize) -> f32 {
    35. + 22. + 21. * (line as f32 - 0.5)
}

/// Committed and pushed: VS Code shows a disabled commit button and the sync
/// icon without counts.
fn in_step_with_upstream() {
    let repository = repository();
    let path = repository.path();
    git(path, &["checkout", "--", "a.txt"]);
    let remote = tempfile::tempdir().expect("temporary directory");
    git(remote.path(), &["init", "--quiet", "--bare"]);
    git(
        path,
        &["remote", "add", "origin", remote.path().to_str().unwrap()],
    );
    git(
        path,
        &["push", "--quiet", "--set-upstream", "origin", "main"],
    );
    let mut visual = Visual::open(path);
    // The icon alone: no counts beside it.
    assert!(visual.has("status-sync") && !visual.has("status-sync-label"));
    visual.shot("09-in-step");
}

/// The side bar dragged to the 190 pixels of the user's VS Code: the folder
/// gives way before the name, and a row's actions take room only while
/// hovered or selected.
fn narrow_side_bar() {
    let repository = tempfile::tempdir().expect("temporary directory");
    let path = repository.path();
    git(path, &["init", "--quiet", "--initial-branch=main"]);
    git(path, &["config", "user.name", "Test"]);
    git(path, &["config", "user.email", "test@example.com"]);
    git(path, &["config", "commit.gpgsign", "false"]);
    let folder = path.join("src/parser");
    std::fs::create_dir_all(&folder).unwrap();
    for name in ["lexer.ts", "token.ts"] {
        std::fs::write(folder.join(name), "export {};\n").unwrap();
    }
    git(path, &["add", "--all"]);
    git(path, &["commit", "--quiet", "--message", "first"]);
    for name in ["lexer.ts", "token.ts"] {
        std::fs::write(folder.join(name), "export const a = 1;\n").unwrap();
    }

    let mut visual = Visual::open(path);
    visual.shot("10-side-bar-wide");
    // The side bar's edge is right of the 48-pixel activity bar.
    visual.drag(point(px(48. + 300.), px(400.)), point(px(48. + 190.), px(400.)));
    let width = visual.window(|window, cx| {
        window.render_frame(cx);
        // A row spans the side bar but its 1-pixel right border.
        window.find("scm-file-changes-src/parser/lexer.ts").bounds().size.width + px(1.)
    });
    assert!((width - px(190.)).abs() <= px(1.), "dragged to 190 pixels, not {width:?}");
    visual.click("scm-file-changes-src/parser/lexer.ts");
    visual.shot("11-side-bar-narrow");
    visual.hover("scm-file-changes-src/parser/token.ts");
    assert!(
        visual.has("discard-changes-src/parser/token.ts"),
        "the hovered row shows its actions"
    );
    visual.shot("12-side-bar-narrow-hover");
}

/// The 「…」 menu with a submenu open, a button's tooltip and a toast, sized
/// as VS Code draws them.
fn popups() {
    let repository = repository();
    let mut visual = Visual::open(repository.path());
    // Nothing opens with the repository; the diff's buttons need its tab.
    visual.click("scm-file-changes-a.txt");
    visual.click("scm-more");
    for _ in 0..5 {
        visual.press("down");
    }
    visual.shot("13-menu");
    visual.press("escape");
    visual.press("escape");

    visual.hover("scm-refresh");
    // The tooltip waits for the pointer to rest.
    visual.wait(Duration::from_millis(1500));
    visual.shot("14-tooltip");

    // At the window's right edge the tooltip is pushed in, and its arrow
    // stays on the button.
    visual.hover("editor-more");
    visual.wait(Duration::from_millis(1500));
    visual.shot("14b-tooltip-at-edge");

    // Committing with no message warns.
    visual.click("commit");
    visual.wait(Duration::from_millis(800));
    visual.shot("15-toast");
}

/// The pointer goes over the Changes header, rests on 「放弃所有更改」 until
/// its tooltip shows, then moves on to 「+」 and clicks it: the file moves to
/// 「暂存的更改」 and 「更改」 stays, empty, as VS Code shows it.
fn stage_all_by_pointer() {
    let repository = repository();
    let path = repository.path();
    let mut visual = Visual::open(path);
    let center = |visual: &mut Visual, id: &'static str| {
        visual.window(|window, cx| {
            window.render_frame(cx);
            window.find(id).bounds().center()
        })
    };
    let header = center(&mut visual, "scm-group-changes");
    visual.move_to(header);
    let discard = center(&mut visual, "discard-all-changes");
    visual.move_to(discard);
    visual.wait(Duration::from_millis(1500));
    visual.shot("16-discard-all-tooltip");
    let stage = center(&mut visual, "stage-all-changes");
    println!("  header {header:?} discard {discard:?} stage {stage:?}");
    visual.move_to(stage);
    visual.wait(Duration::from_millis(300));
    visual.shot("17-over-stage-all");
    visual.click_at(stage);
    visual.wait(Duration::from_millis(300));
    visual.shot("18-after-stage-all");
    let status = Command::new("git")
        .current_dir(path)
        .args(["status", "--porcelain"])
        .output()
        .expect("git should run");
    let status = String::from_utf8_lossy(&status.stdout).into_owned();
    println!("  status {status:?}");
    assert_eq!(status, "M  a.txt\n", "「+」 stages the changes");
    assert!(
        visual.has("scm-group-changes"),
        "the emptied 「更改」 group stays as in VS Code"
    );
}

/// A diff tab and a file tab side by side; going back to the diff from the
/// file finds it drawn, not blank.
fn tabs_and_file_editor() {
    let repository = tempfile::tempdir().expect("temporary directory");
    let path = repository.path();
    git(path, &["init", "--quiet", "--initial-branch=main"]);
    git(path, &["config", "user.name", "Test"]);
    git(path, &["config", "user.email", "test@example.com"]);
    git(path, &["config", "commit.gpgsign", "false"]);
    std::fs::write(path.join("Gallery.tsx"), GALLERY_TSX).unwrap();
    git(path, &["add", "--all"]);
    git(path, &["commit", "--quiet", "--message", "first"]);
    std::fs::write(
        path.join("Gallery.tsx"),
        GALLERY_TSX.replace("size.height, true)", "size.height)"),
    )
    .unwrap();

    let mut visual = Visual::open(path);
    visual.click("scm-file-changes-Gallery.tsx");
    // From the title bar; the row's button would leave the keyboard in the
    // list, as VS Code preserves the focus there.
    visual.click("open-file");
    let gallery_tab = file_tab(path, "Gallery.tsx");
    assert!(visual.has(gallery_tab.clone()), "the file tab opens");
    // Opened for good, the file has the keyboard.
    visual.type_text("// edited\n");
    assert!(visual.has(format!("{gallery_tab}-dirty")), "unsaved edits show a dot");
    visual.shot("19-file-tab");

    visual.click("tab-changes-Gallery.tsx");
    let drawn = visual.drawn_code_pixels();
    println!("  diff pixels after switching back: {drawn}");
    assert!(drawn > 10_000, "the diff is drawn after switching back");
    visual.shot("20-back-to-diff");
}

/// A file written by someone else shows up in the changes within a second,
/// with nothing done in the window: the real file watcher at work.
fn changes_on_disk_show_up() {
    let repository = repository();
    let mut visual = Visual::open(repository.path());
    assert!(visual.has("scm-file-changes-a.txt"));
    // FSEvents starts reporting a moment after the stream opens.
    visual.wait(Duration::from_millis(300));

    std::fs::write(repository.path().join("b.txt"), "from the terminal\n").unwrap();
    let started = std::time::Instant::now();
    while !visual.has("scm-file-changes-b.txt") {
        assert!(
            started.elapsed() < Duration::from_secs(1),
            "the new file shows within a second"
        );
        visual.wait(Duration::from_millis(50));
    }
    println!("  shown after {:?}", started.elapsed());
    visual.shot("21-changed-on-disk");
}

/// The explorer with git colors, an ignored folder and indent guides.
fn explorer_tree() {
    let repository = tempfile::tempdir().expect("temporary directory");
    let path = repository.path();
    git(path, &["init", "--quiet", "--initial-branch=main"]);
    git(path, &["config", "user.name", "Test"]);
    git(path, &["config", "user.email", "test@example.com"]);
    git(path, &["config", "commit.gpgsign", "false"]);
    let write = |name: &str, text: &str| {
        let file = path.join(name);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    };
    write(".gitignore", "target/\n");
    write("Cargo.toml", "[package]\n");
    write("README.md", "readme\n");
    write("src/main.rs", "fn main() {}\n");
    write("src/git/mod.rs", "mod read;\n");
    write("src/git/read.rs", "// read\n");
    git(path, &["add", "--all"]);
    git(path, &["commit", "--quiet", "--message", "first"]);
    write("src/git/read.rs", "// changed\n");
    write("src/git/new.rs", "// new\n");
    write("target/debug/out.o", "");

    let mut visual = Visual::open(path);
    // Opening the change shows its file in the explorer.
    visual.click("scm-file-changes-src/git/read.rs");
    visual.click("activity-explorer");
    // Each folder above it is read in turn, on the real file system.
    visual.wait_until("the opened change is revealed", |visual| {
        visual.has("explorer-src/git/read.rs")
    });
    visual.hover("explorer-src/git/new.rs");
    visual.shot("22-explorer");
}

/// The whole flow of the change, off screen with the real file watcher: a
/// preview from the explorer, kept by editing, saved into the changes,
/// reloaded after a write elsewhere, a conflicting save overwritten, the
/// file deleted, and quitting asking about unsaved edits.
fn edit_save_and_follow_the_disk() {
    let repository = tempfile::tempdir().expect("temporary directory");
    let path = repository.path();
    git(path, &["init", "--quiet", "--initial-branch=main"]);
    git(path, &["config", "user.name", "Test"]);
    git(path, &["config", "user.email", "test@example.com"]);
    git(path, &["config", "commit.gpgsign", "false"]);
    let notes = path.join("notes.txt");
    std::fs::write(&notes, "one\ntwo\n").unwrap();
    std::fs::write(path.join("other.txt"), "other\n").unwrap();
    git(path, &["add", "--all"]);
    git(path, &["commit", "--quiet", "--message", "first"]);

    let mut visual = Visual::open(path);
    visual.wait(Duration::from_millis(300));
    visual.click("activity-explorer");
    visual.click("explorer-notes.txt");
    let notes_tab = file_tab(path, "notes.txt");
    let notes_dirty = format!("{notes_tab}-dirty");
    assert!(visual.has(notes_tab.clone()));
    visual.shot("23-preview");

    // Opened for good with the keyboard in the editor, then edited.
    visual.press("cmd-down");
    visual.type_text("hello ");
    assert!(visual.has(notes_dirty.clone()));
    visual.shot("24-edited");

    visual.press("cmd-s");
    visual.wait(Duration::from_millis(400));
    assert_eq!(std::fs::read_to_string(&notes).unwrap(), "hello one\ntwo\n");
    assert!(!visual.has(notes_dirty.clone()));
    assert_eq!(visual.label("activity-scm-badge").as_deref(), Some("1"), "saved into the changes");
    visual.shot("25-saved");

    // Written elsewhere while saved: reloaded without asking.
    std::fs::write(&notes, "hello one\ntwo\nthree from the terminal\n").unwrap();
    visual.wait(Duration::from_millis(400));
    assert!(!visual.has(notes_dirty.clone()));
    visual.shot("26-reloaded");

    // Edited here and there: the save asks to overwrite.
    visual.type_text("x");
    std::fs::write(&notes, "theirs\n").unwrap();
    visual.wait(Duration::from_millis(400));
    visual.press("cmd-s");
    visual.wait(Duration::from_millis(400));
    assert!(visual.has("save-overwrite"), "the conflict offers to overwrite");
    assert_eq!(std::fs::read_to_string(&notes).unwrap(), "theirs\n");
    visual.shot("27-conflict");
    visual.click("save-overwrite");
    visual.wait(Duration::from_millis(400));
    assert!(std::fs::read_to_string(&notes).unwrap().contains("three from the terminal"));
    visual.shot("28-overwritten");

    // Deleted elsewhere: the tab stays, struck through.
    std::fs::remove_file(&notes).unwrap();
    visual.wait(Duration::from_millis(400));
    assert!(visual.has(notes_tab.clone()));
    visual.shot("29-deleted");

    // Unsaved edits make quitting ask; canceling keeps everything.
    visual.type_text("y");
    visual.press("cmd-q");
    assert!(visual.has("prompt-保存"), "quitting asks about the unsaved file");
    visual.shot("30-quit-asks");
    visual.click("prompt-取消");
    assert!(visual.has(notes_dirty.clone()));
}

/// The welcome page, drawn as the empty editor area of a window with no
/// folder open.
fn welcome_page() {
    let mut visual = Visual::welcome();
    assert!(visual.has("open-folder"));
    assert!(!visual.has("activity-explorer"));
    visual.shot("31-welcome");
}

/// The settings file written in the terminal takes effect in a running
/// window within a second, through the real file watcher.
fn settings_follow_the_file() {
    let mut visual = Visual::welcome();
    let file = visual._recent.path().join("settings.json");
    let confirm_sync = |visual: &mut Visual| {
        visual
            .cx
            .update(|cx| SettingsStore::global(cx).values().confirm_sync)
    };
    assert!(confirm_sync(&mut visual));
    visual.wait(Duration::from_millis(300));

    let written = std::time::Instant::now();
    // Saved as an editor saves: another file renamed over it.
    std::fs::write(file.with_extension("tmp"), "{ \"git.confirmSync\": false }").unwrap();
    std::fs::rename(file.with_extension("tmp"), &file).unwrap();
    while confirm_sync(&mut visual) && written.elapsed() < Duration::from_secs(1) {
        visual.wait(Duration::from_millis(50));
    }
    println!("  applied after {:?}", written.elapsed());
    assert!(!confirm_sync(&mut visual), "applied within a second");
}

/// The activity bar in each of its places, set through the settings file.
fn activity_bar_locations() {
    let repository = repository();
    let mut visual = Visual::open(repository.path());
    visual.wait(Duration::from_millis(300));
    let file = visual._recent.path().join("settings.json");
    for (location, shot) in [
        ("default", "32-activity-bar-default"),
        ("top", "33-activity-bar-top"),
        ("bottom", "34-activity-bar-bottom"),
        ("hidden", "35-activity-bar-hidden"),
    ] {
        std::fs::write(
            &file,
            format!("{{ \"workbench.activityBar.location\": \"{location}\" }}"),
        )
        .unwrap();
        visual.wait(Duration::from_millis(400));
        assert_eq!(visual.has("activity-manage"), location == "default", "{location}");
        visual.shot(shot);
    }
}

/// The settings page as VS Code 1.117 draws it: full width, narrow with no
/// table of contents, filtered to the modified settings, and opened with
/// no folder.
fn settings_page() {
    let repository = repository();
    let mut visual = Visual::open(repository.path());
    std::fs::write(
        visual._recent.path().join("settings.json"),
        "{\n    \"workbench.activityBar.location\": \"top\"\n}\n",
    )
    .unwrap();
    visual.wait(Duration::from_millis(400));
    visual.press("cmd-,");
    assert!(visual.has("tab-settings"));
    assert!(visual.has("settings-toc"));
    // The first setting, the diff editor's under the text editor.
    visual.hover("setting-diffEditor.hideUnchangedRegions.enabled");
    visual.shot("36-settings");
    // The Git settings, 扩展 unfolded and picked: the template boxes are
    // 420px wide.
    visual.click("settings-toc-扩展");
    assert!(visual.has("settings-toc-Git"), "unfolded");
    let template = visual.window(|window, cx| {
        let id = "setting-git.blame.editorDecoration.template-control";
        for _ in 0..40 {
            window.render_frame(cx);
            if window.try_find(id).is_some_and(|control| control.visible()) {
                break;
            }
            window.scroll("settings-list", ScrollDelta::Pixels(point(px(0.), px(-40.))), cx);
        }
        window.find(id).bounds()
    });
    assert_eq!(template.size.width, px(420.), "VS Code's text setting width");
    visual.shot("36b-settings-templates");
    visual.window(|window, cx| {
        window.scroll(
            "settings-list",
            ScrollDelta::Pixels(point(px(0.), px(10_000.))),
            cx,
        )
    });

    // Whit's own setting, a drop-down.
    visual.click("settings-toc-Markdown");
    visual.click("setting-markdown.defaultView-control");
    visual.wait(Duration::from_millis(300));
    visual.shot("36c-settings-markdown");
    visual.press("escape");
    visual.wait(Duration::from_millis(300));

    // The gear's menu: reset, a line, the three copies. The activity bar's
    // location is in the file, so its title's tooltip says Modified.
    visual.click("settings-toc-工作台");
    visual.click("setting-workbench.activityBar.location-more");
    visual.wait(Duration::from_millis(300));
    visual.shot("37e-settings-gear-menu");
    visual.press("escape");
    visual.hover("setting-workbench.activityBar.location-title");
    visual.wait(Duration::from_millis(1500));
    visual.shot("37f-settings-title-tooltip");

    visual.press("cmd-f");
    visual.type_text("@modified");
    visual.wait(Duration::from_millis(100));
    assert_eq!(visual.label("settings-count").as_deref(), Some("找到 1 个设置"));
    visual.shot("37-settings-modified");

    // Searching, every entry unfolded with its count.
    visual.press("cmd-a");
    visual.type_text("git");
    visual.wait(Duration::from_millis(100));
    assert_eq!(visual.label("settings-toc-count-Git").as_deref(), Some("(9)"));
    visual.shot("37c-settings-search-counts");

    // Nothing found under `@modified`: 「清除筛选」.
    visual.press("cmd-a");
    visual.type_text("@modified zzz");
    visual.wait(Duration::from_millis(100));
    assert!(visual.has("settings-clear-filters"));
    visual.shot("37d-settings-no-results");

    // Narrower than VS Code's 700px, the table of contents goes.
    let mut narrow = Visual::start_sized(None, size(px(650.), px(800.)));
    narrow.press("cmd-,");
    assert!(narrow.has("tab-settings"));
    assert!(!narrow.has("settings-toc"));
    narrow.shot("37b-settings-narrow");

    let mut welcome = Visual::welcome();
    welcome.press("cmd-,");
    assert!(welcome.has("tab-settings"));
    welcome.shot("38-settings-without-a-folder");
}

/// A repository whose `main.rs` was written in "first" and its second line
/// changed in "Answer the question".
fn blamed_repository() -> TempDir {
    let repository = tempfile::tempdir().expect("temporary directory");
    let path = repository.path();
    git(path, &["init", "--quiet", "--initial-branch=main"]);
    git(path, &["config", "user.name", "Li Fei"]);
    git(path, &["config", "user.email", "li@example.com"]);
    git(path, &["config", "commit.gpgsign", "false"]);
    std::fs::write(path.join("main.rs"), "fn main() {\n    let answer = 0;\n    println!(\"{answer}\");\n}\n").unwrap();
    git(path, &["add", "--all"]);
    git(path, &["commit", "--quiet", "--message", "first"]);
    std::fs::write(path.join("main.rs"), "fn main() {\n    let answer = 42;\n    println!(\"{answer}\");\n}\n").unwrap();
    git(path, &["commit", "--quiet", "--all", "--message", "Answer the question"]);
    repository
}

/// The blame of the cursor's line, 50px past its end in
/// `editorInlayHint.foreground`, as VS Code draws it with
/// `git.blame.editorDecoration.enabled`.
fn blame_line_end() {
    let repository = blamed_repository();
    let mut visual = Visual::open(repository.path());
    visual.click("activity-explorer");
    visual.click("explorer-main.rs");
    // Opened for good with the keyboard in the editor; then a line down.
    visual.press("cmd-down");
    visual.press("down");
    let (label, bounds) = visual.window(|window, cx| {
        window.render_frame(cx);
        let element = window.find(("blame-line-end", 1usize));
        (element.label().map(str::to_owned), element.bounds())
    });
    assert_eq!(label.as_deref(), Some("Answer the question, Li Fei (现在)"));
    visual.shot("39-blame-line-end");

    let image = visual.cx.capture_screenshot(visual.handle).expect("render to an image");
    let scale = image.width() as f32 / 1280.;
    let at = |x: f32, y: f32| *image.get_pixel((x * scale) as u32, (y * scale) as u32);
    let middle = bounds.center().y.into();
    let start: f32 = bounds.origin.x.into();
    let end: f32 = (bounds.origin.x + bounds.size.width).into();
    // The 50px before the text are the line's background, whatever is drawn
    // left of them.
    let background = at(start - 2., middle);
    for x in 0..46 {
        let x = start - 48. + x as f32;
        for y in [middle - 4., middle, middle + 4.] {
            assert_eq!(at(x, y), background, "nothing drawn in the margin at ({x}, {y})");
        }
    }
    // The brightest pixel of the text is the color itself, gray #969696.
    let brightest = (((start * scale) as u32)..((end * scale) as u32))
        .flat_map(|x| {
            let top = f32::from(bounds.origin.y * scale) as u32;
            let bottom = f32::from((bounds.origin.y + bounds.size.height) * scale) as u32;
            (top..bottom).map(move |y| (x, y))
        })
        .map(|(x, y)| *image.get_pixel(x, y))
        .max_by_key(|pixel| pixel.0[0] as u32 + pixel.0[1] as u32 + pixel.0[2] as u32)
        .expect("text pixels");
    let [r, g, b, _] = brightest.0;
    println!("  brightest text pixel: #{r:02X}{g:02X}{b:02X}");
    for channel in [r, g, b] {
        assert!((0x90..=0x9C).contains(&channel), "gray #969696, got #{r:02X}{g:02X}{b:02X}");
    }
}

/// The hover of a blamed line, then its commit in a tab of its own: three
/// files, one of them renamed, each under its header.
fn blame_hover_and_commit_tab() {
    let repository = blamed_repository();
    let path = repository.path();
    std::fs::write(path.join("util.rs"), "pub fn helper() {}\n").unwrap();
    std::fs::write(path.join("old.rs"), "pub const NAME: &str = \"whit\";\npub const KEEP: u8 = 1;\n").unwrap();
    git(path, &["add", "--all"]);
    git(path, &["commit", "--quiet", "--message", "helpers"]);
    std::fs::write(path.join("main.rs"), "fn main() {\n    let answer = 43;\n    println!(\"{answer}\");\n}\n").unwrap();
    std::fs::write(path.join("util.rs"), "pub fn helper() -> u8 {\n    1\n}\n").unwrap();
    git(path, &["mv", "old.rs", "new.rs"]);
    git(
        path,
        &[
            "commit", "--quiet", "--all", "--message",
            "数字人和声音\n\nTune the answer and tidy the helpers.\n\nCo-authored-by: Zhang San <zhang@example.com>",
        ],
    );

    let mut visual = Visual::open(path);
    visual.click("activity-explorer");
    visual.click("explorer-main.rs");
    visual.press("cmd-down");
    visual.press("down");
    visual.window(|window, cx| {
        window.render_frame(cx);
        window.hover(("blame-line-end", 1usize), cx);
    });
    visual.wait(Duration::from_millis(400));
    assert!(visual.has("blame-hover"), "the hover opens after VS Code's delay");
    assert_eq!(
        visual.label("blame-hover-stats").as_deref(),
        Some("已更改 3 个文件, 4 行插入(+), 2 行删除(-)")
    );
    visual.shot("40-blame-hover");

    let output = Command::new("git")
        .current_dir(path)
        .args(["rev-parse", "HEAD"])
        .output()
        .expect("git should run");
    let hash = String::from_utf8(output.stdout).expect("utf-8").trim().to_owned();
    visual.click("blame-hover-open-commit");
    visual.wait(Duration::from_millis(200));
    let tab = format!("tab-commit-{hash}");
    let title = visual.window(|window, cx| {
        window.render_frame(cx);
        window.find(SharedString::from(tab)).label().map(str::to_owned)
    });
    assert_eq!(title, Some(format!("{} - 数字人和声音", &hash[..7])));
    let drawn = visual.drawn_code_pixels();
    println!("  commit tab pixels: {drawn}");
    assert!(drawn > 10_000, "the commit's changes are drawn");
    visual.shot("41-commit-tab");
}

/// Blame on Whit's own repository: a file of real history, its hover, its
/// commit, and an edited line. Nothing is saved: the edit stays in the
/// editor and the repository is left as it was.
fn blame_in_whit_itself() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let mut visual = Visual::open(&root);
    visual.click("activity-explorer");
    visual.click("explorer-src");
    visual.click("explorer-src/git");
    visual.click("explorer-src/git/refs.rs");
    visual.press("cmd-down");
    for _ in 0..3 {
        visual.press("down");
    }
    let line_end = |visual: &mut Visual| {
        visual.window(|window, cx| {
            window.render_frame(cx);
            window
                .try_find(("blame-line-end", 3usize))
                .and_then(|element| element.label().map(str::to_owned))
        })
    };
    let blamed = line_end(&mut visual).expect("the cursor's line has blame");
    assert!(!blamed.starts_with("尚未提交"), "{blamed}");
    assert!(visual.label("status-blame").is_some());
    visual.shot("42-whit-blame");

    visual.window(|window, cx| {
        window.render_frame(cx);
        window.hover(("blame-line-end", 3usize), cx);
    });
    visual.wait(Duration::from_millis(400));
    assert!(visual.has("blame-hover"));
    visual.shot("43-whit-blame-hover");
    visual.click("blame-hover-open-commit");
    visual.wait(Duration::from_millis(300));
    assert!(visual.drawn_code_pixels() > 10_000, "the commit's changes are drawn");
    visual.shot("44-whit-commit");

    // Back on the file: an edit, then the cursor away and back.
    visual.click("explorer-src/git/refs.rs");
    visual.press("cmd-down");
    visual.type_text("x");
    visual.wait(Duration::from_millis(300));
    visual.press("down");
    visual.press("up");
    assert_eq!(line_end(&mut visual).as_deref(), Some("尚未提交"));
    visual.shot("45-whit-uncommitted");
}

/// An SVG `width` by `height` with a transparent margin, so the checkerboard
/// shows around a shape of `color`.
fn svg(width: u32, height: u32, color: &str) -> String {
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}"><circle cx="{}" cy="{}" r="{}" fill="{color}"/></svg>"#,
        width / 2,
        height / 2,
        width.min(height) * 2 / 5,
    )
}

/// Images as VS Code's image preview shows them: a changed one side by
/// side, a new one alone and scaled down to fit, and a file tab of one.
fn image_previews() {
    let repository = tempfile::tempdir().expect("temporary directory");
    let path = repository.path();
    git(path, &["init", "--quiet", "--initial-branch=main"]);
    git(path, &["config", "user.name", "Test"]);
    git(path, &["config", "user.email", "test@example.com"]);
    git(path, &["config", "commit.gpgsign", "false"]);
    std::fs::write(path.join("logo.svg"), svg(240, 160, "#e58520")).unwrap();
    git(path, &["add", "--all"]);
    git(path, &["commit", "--quiet", "--message", "first"]);
    std::fs::write(path.join("logo.svg"), svg(160, 160, "#3655b5")).unwrap();
    std::fs::write(path.join("banner.svg"), svg(3000, 1200, "#86b42b")).unwrap();

    let mut visual = Visual::open(path);
    visual.click("scm-file-changes-logo.svg");
    assert!(visual.has("image-original") && visual.has("image-modified"));
    visual.shot("46-image-diff");

    // Untracked, it opens by itself in its file tab, as VS Code opens a
    // change with one side.
    visual.click("scm-file-changes-banner.svg");
    assert!(visual.has("image-preview") && !visual.has("image-original"));
    visual.shot("47-image-untracked");

    visual.hover("scm-file-changes-logo.svg");
    visual.click("open-changes-logo.svg");
    assert!(visual.has("image-preview"));
    visual.shot("48-image-file-tab");
}


/// A deleted file struck through in the list, and the progress bar under
/// the title while a change runs: a fetch started and drawn before anything
/// lets it run.
fn deleted_file_and_progress() {
    let repository = repository();
    let path = repository.path();
    std::fs::write(path.join("gone.txt"), "gone\n").unwrap();
    git(path, &["add", "gone.txt"]);
    git(path, &["commit", "--quiet", "--message", "gone"]);
    std::fs::remove_file(path.join("gone.txt")).unwrap();
    let mut visual = Visual::open(path);
    assert!(visual.has("scm-file-changes-gone.txt"));
    visual.window(|window, cx| window.dispatch_action(Box::new(whit::Fetch), cx));
    assert!(visual.has("scm-progress"), "the progress bar runs");
    visual.shot("49-deleted-and-progress");
}

/// 「在编辑器里写提交信息」 end to end, the part no unit test can run: with
/// the field empty, the commit runs git with this executable as its editor
/// (`main` hands that run to `whit::git_editor`), the helper asks the
/// window over the socket, and the window opens git's file in a tab.
/// Written, saved and closed, the tab answers git, which commits it.
fn commit_message_in_the_editor() {
    let repository = repository();
    // Git names the file under the path it runs in, which is canonical.
    let path = repository.path().canonicalize().expect("canonical path");
    git(&path, &["add", "a.txt"]);
    let mut visual = Visual::open(&path);
    // Git's process exit and the helper's request wake the window from
    // threads of their own.
    visual.cx.background_executor.allow_parking();

    visual.click("commit");
    let tab = format!("tab-file-{}", path.join(".git/COMMIT_EDITMSG").display());
    visual.wait_until("git to ask for the message", |visual| visual.has(tab.clone()));
    assert!(visual.has("scm-progress"), "the commit waits on the tab");
    visual.type_text("feat: written in whit");
    visual.shot("50-commit-message-editor");

    visual.press("cmd-s");
    visual.press("cmd-w");
    visual.wait_until("the commit", |visual| !visual.has("scm-progress"));
    assert!(!visual.has(tab), "the tab closed");
    let message = Command::new("git")
        .current_dir(&path)
        .args(["log", "-1", "--format=%B"])
        .output()
        .expect("git runs");
    assert_eq!(String::from_utf8_lossy(&message.stdout).trim(), "feat: written in whit");
}

/// `line N` for 300 lines, with the lines in `changed` changed.
fn numbered(changed: &[usize]) -> String {
    (1..=300)
        .map(|line| {
            if changed.contains(&line) {
                format!("changed {line}\n")
            } else {
                format!("line {line}\n")
            }
        })
        .collect()
}

/// A repository whose `a.txt` changes the lines in `changed`.
fn numbered_repository(changed: &[usize]) -> TempDir {
    let repository = tempfile::tempdir().expect("temporary directory");
    let path = repository.path();
    git(path, &["init", "--quiet", "--initial-branch=main"]);
    git(path, &["config", "user.name", "Test"]);
    git(path, &["config", "user.email", "test@example.com"]);
    git(path, &["config", "commit.gpgsign", "false"]);
    std::fs::write(path.join("a.txt"), numbered(&[])).unwrap();
    git(path, &["add", "--all"]);
    git(path, &["commit", "--quiet", "--message", "first"]);
    std::fs::write(path.join("a.txt"), numbered(changed)).unwrap();
    repository
}

impl Visual {
    /// The vertical center of the code line reading `text`, where it shows.
    fn line_center(&mut self, text: &str) -> Option<Pixels> {
        self.window(|window, cx| {
            window.render_frame(cx);
            window
                .find_all("source")
                .into_iter()
                .find(|line| line.label() == Some(text) && line.visible())
                .map(|line| line.bounds().center().y)
        })
    }

    /// Whether the diff shows two columns: some code starts right of the
    /// editor's middle.
    fn side_by_side(&mut self) -> bool {
        self.window(|window, cx| {
            window.render_frame(cx);
            let lines = window.find_all("source");
            let left = lines.iter().map(|line| line.bounds().left()).fold(Pixels::MAX, Pixels::min);
            let right = lines.iter().map(|line| line.bounds().left()).fold(Pixels::MIN, Pixels::max);
            right - left > px(200.)
        })
    }
}

/// The first diff after the start shows its first change in the middle;
/// the title bar has VS Code's buttons, the whitespace toggle highlighted
/// by default and the folding one once it is on.
fn diff_title_bar() {
    let repository = numbered_repository(&[150, 151]);
    let mut visual = Visual::open(repository.path());
    visual.click("scm-file-changes-a.txt");
    let center = visual.line_center("changed 150").expect("the change is in view");
    // The editor is below the 35-pixel tabs and 22-pixel breadcrumbs.
    let middle = px((35. + 22. + 800.) / 2.);
    assert!((center - middle).abs() < px(40.), "the change is at {center:?}, the middle {middle:?}");
    visual.shot("51-diff-first-change");
    visual.hover("next-change");
    visual.wait(Duration::from_millis(1500));
    visual.shot("52-diff-title-bar");
    visual.click("toggle-unchanged-regions");
    visual.move_to(point(px(700.), px(400.)));
    visual.shot("53-diff-folded");
    assert!(visual.line_center("line 100").is_none(), "folded away");
}

/// No wider than 900 pixels, a side-by-side diff shows inline, and side by
/// side again once wider; the setting stays as it is.
fn diff_inline_when_narrow() {
    let repository = numbered_repository(&[10]);
    let mut visual = Visual::start_sized(Some(repository.path().to_path_buf()), size(px(1400.), px(800.)));
    visual.click("scm-file-changes-a.txt");
    assert!(visual.side_by_side(), "1052 pixels: side by side");
    visual.shot("54-diff-wide");
    // The side bar's edge is right of the 48-pixel activity bar.
    visual.drag(point(px(48. + 300.), px(400.)), point(px(48. + 600.), px(400.)));
    assert!(!visual.side_by_side(), "752 pixels: inline");
    visual.shot("55-diff-narrow-inline");
    visual.drag(point(px(48. + 600.), px(400.)), point(px(48. + 300.), px(400.)));
    assert!(visual.side_by_side(), "wide again: side by side");
    visual.shot("56-diff-wide-again");
}

/// The tab bar's own interactions (`file-editor`「固定标签」「标签右键菜单」
/// 「拖动标签」「最近使用的标签列表」, `file-watching`「解决保存冲突标签」),
/// and the window's title on the real platform.
fn editor_tabs() {
    let repository = tempfile::tempdir().expect("temporary directory");
    let path = repository.path();
    git(path, &["init", "--quiet", "--initial-branch=main"]);
    git(path, &["config", "user.name", "Test"]);
    git(path, &["config", "user.email", "test@example.com"]);
    git(path, &["config", "commit.gpgsign", "false"]);
    for name in ["a.rs", "b.rs", "c.rs"] {
        std::fs::write(path.join(name), "fn main() {\n    let x = 1;\n}\n").unwrap();
    }
    git(path, &["add", "--all"]);
    git(path, &["commit", "--quiet", "--message", "first"]);

    let mut visual = Visual::open(path);
    visual.wait(Duration::from_millis(300));
    visual.click("activity-explorer");
    for name in ["a.rs", "b.rs", "c.rs"] {
        let row = format!("explorer-{name}");
        visual.window(|window, cx| {
            window.render_frame(cx);
            window.double_click(SharedString::from(row), cx);
        });
        visual.settle();
    }
    let folder = path.canonicalize().unwrap();
    let folder = folder.file_name().unwrap().to_string_lossy().into_owned();
    let title = visual.window(|window, _| window.window_title());
    assert_eq!(title, format!("c.rs — {folder}"), "the title names the tab and the folder");

    // c.rs pinned: first, its pin in place of the close button, and the
    // last pinned border before a.rs.
    visual.press("cmd-k");
    visual.press("shift-enter");
    let c_tab = file_tab(path, "c.rs");
    assert!(visual.has(format!("{c_tab}-unpin")));
    visual.shot("57-pinned-tab");

    // b.rs's menu, opened over it; the active tab stays c.rs.
    let b_tab = file_tab(path, "b.rs");
    visual.window(|window, cx| {
        window.render_frame(cx);
        window.right_click(SharedString::from(b_tab.clone()), cx);
    });
    visual.wait(Duration::from_millis(300));
    visual.shot("58-tab-menu");
    visual.press("escape");

    // a.rs dragged over b.rs's right half, not let go yet.
    let bounds = |visual: &mut Visual, id: &str| {
        let id = SharedString::from(id.to_owned());
        visual.window(|window, cx| {
            window.render_frame(cx);
            window.find(id).bounds()
        })
    };
    let a_tab = file_tab(path, "a.rs");
    let from = bounds(&mut visual, &a_tab).center();
    let over = bounds(&mut visual, &b_tab);
    let to = point(over.left() + over.size.width * 0.75, over.center().y);
    visual.window(|window, cx| window.render_frame(cx));
    visual.cx.simulate_mouse_move(visual.handle, from, None, Modifiers::default());
    visual.cx.simulate_mouse_down(visual.handle, from, MouseButton::Left, Modifiers::default());
    for step in 1..=8 {
        let fraction = step as f32 / 8.;
        let position = point(from.x + (to.x - from.x) * fraction, from.y);
        visual.cx.simulate_mouse_move(visual.handle, position, Some(MouseButton::Left), Modifiers::default());
        visual.window(|window, cx| window.render_frame(cx));
    }
    assert!(visual.has(format!("{b_tab}-drop-right")), "the line shows right of b.rs");
    visual.shot("59-drag-line");
    visual.cx.simulate_mouse_up(visual.handle, to, MouseButton::Left, Modifiers::default());
    visual.settle();

    // ⌃Tab: the tabs by recent use, the one before highlighted.
    visual.press("ctrl-tab");
    visual.wait(Duration::from_millis(100));
    visual.shot("60-recent-tabs");
    visual.press("escape");

    // Edited here and on disk: the save offers to compare, which opens the
    // comparison with its two buttons.
    let c_file = path.join("c.rs");
    visual.window(|window, cx| {
        window.render_frame(cx);
        window.click(SharedString::from(c_tab.clone()), cx);
    });
    visual.settle();
    visual.type_text("// mine\n");
    std::fs::write(&c_file, "fn main() {\n    let x = 2;\n}\n").unwrap();
    visual.wait(Duration::from_millis(400));
    visual.press("cmd-s");
    visual.wait(Duration::from_millis(400));
    assert!(visual.has("save-compare"), "the conflict offers to compare");
    // An error with buttons stays past the 5 seconds others go after, as
    // VS Code's sticky ones; the two buttons in a row below the message.
    visual.cx.advance_clock(Duration::from_secs(10));
    visual.settle();
    assert!(visual.has("save-overwrite"), "the notice stays until answered");
    visual.shot("61-save-conflict");
    visual.click("save-compare");
    visual.wait(Duration::from_millis(400));
    assert!(visual.has("accept-local-changes"));
    visual.shot("62-save-conflict-tab");
}

/// ⌘B: the side bar gone, the editor right against the activity bar, no
/// view marked in it (`workbench-layout`「隐藏侧栏」).
fn side_bar_hidden() {
    let repository = repository();
    let path = repository.path();
    let mut visual = Visual::open(path);
    visual.wait(Duration::from_millis(300));
    visual.click("activity-explorer");
    visual.window(|window, cx| {
        window.render_frame(cx);
        window.double_click("explorer-a.txt", cx);
    });
    visual.settle();
    let tab = file_tab(path, "a.txt");
    assert!(visual.has(tab.clone()));
    visual.press("cmd-b");
    visual.settle();
    assert!(!visual.has("side-bar"), "hidden");
    let left = visual.window(|window, cx| {
        window.render_frame(cx);
        window.find(SharedString::from(tab.clone())).bounds().origin.x
    });
    assert_eq!(left, px(48.), "the first tab starts at the activity bar's edge");
    visual.shot("63-side-bar-hidden");
    visual.press("cmd-b");
    visual.settle();
    assert!(visual.has("side-bar"), "shown again");
}

/// The welcome page's recent folders with the pointer on one: its remove
/// button at the row's end, then the whole path as the name's tooltip
/// (`open-repository`「从欢迎页移除」「完整路径提示」).
fn welcome_recent_hover() {
    let mut visual = Visual::welcome();
    let home = dirs::home_dir().expect("a home folder");
    visual.window(|_, cx| {
        cx.update_global::<RecentFolders, _>(|recent, _| {
            recent.record(&home.join("code/old-app"));
            recent.record(&home.join("Desktop/xwm/zed-lite"));
        })
    });
    visual.settle();
    visual.window(|window, cx| {
        window.render_frame(cx);
        window.hover(("recent-folder", 0usize), cx);
    });
    visual.settle();
    visual.shot("64-welcome-recent-hover");
    visual.wait(Duration::from_millis(1500));
    visual.shot("65-welcome-recent-tooltip");
}

/// A repository for the explorer's scenarios: `src/main/java` a chain of
/// single folders, `docs` with folders inside folders.
fn explorer_repository() -> TempDir {
    let repository = tempfile::tempdir().expect("temporary directory");
    let path = repository.path();
    git(path, &["init", "--quiet", "--initial-branch=main"]);
    git(path, &["config", "user.name", "Test"]);
    git(path, &["config", "user.email", "test@example.com"]);
    git(path, &["config", "commit.gpgsign", "false"]);
    let write = |name: &str, text: &str| {
        let file = path.join(name);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    };
    write("Cargo.toml", "[package]\n");
    write("README.md", "readme\n");
    write("src/main/java/App.java", "class App {}\n");
    write("src/main/java/Util.java", "class Util {}\n");
    write("docs/guide/intro.md", "intro\n");
    write("docs/guide/setup/install.md", "install\n");
    write("docs/guide/setup/update.md", "update\n");
    write("docs/api.md", "api\n");
    git(path, &["add", "--all"]);
    git(path, &["commit", "--quiet", "--message", "first"]);
    write("src/main/java/App.java", "class App { }\n");
    repository
}

/// `explorer`「紧凑文件夹」「紧凑行中的当前段」: `src/main/java` as one row,
/// its folder in the modified color with a dot, `main` underlined as the
/// segment pressed, the `/` between segments fainter.
fn explorer_compact_folders() {
    let repository = explorer_repository();
    let path = repository.path();
    let mut visual = Visual::open(path);
    visual.click("activity-explorer");
    visual.click("explorer-src");
    visual.wait_until("the chain is read", |visual| visual.has("explorer-src/main/java/App.java"));
    // A press on `main` makes it the active segment; clicking twice leaves
    // the row open.
    visual.click("explorer-segment-src/main");
    visual.click("explorer-segment-src/main");
    visual.settle();
    assert!(visual.has("explorer-src/main/java/App.java"));
    visual.shot("66-explorer-compact-folders");
}

/// `explorer`「缩进参考线」: `docs/guide/setup/install.md` selected and the
/// pointer away from the tree, only `setup`'s level shows its guide; over
/// the tree, the others show fainter.
fn explorer_indent_guides() {
    let repository = explorer_repository();
    let mut visual = Visual::open(repository.path());
    visual.click("activity-explorer");
    visual.click("explorer-docs");
    visual.wait_until("docs is read", |visual| visual.has("explorer-docs/guide"));
    visual.click("explorer-docs/guide");
    visual.wait_until("guide is read", |visual| visual.has("explorer-docs/guide/setup"));
    visual.click("explorer-docs/guide/setup");
    visual.wait_until("setup is read", |visual| visual.has("explorer-docs/guide/setup/install.md"));
    visual.click("explorer-docs/guide/setup/install.md");
    visual.hover("activity-scm");
    visual.shot("67-explorer-active-guides");
    visual.hover("explorer-README.md");
    visual.shot("68-explorer-hover-guides");
}

impl Visual {
    fn right_click(&mut self, id: &'static str) {
        self.window(|window, cx| {
            window.render_frame(cx);
            window.click_with_options(
                id,
                gpui_kit::test::ClickOptions::new().with_button(MouseButton::Right),
                cx,
            );
        });
        self.settle();
    }

    /// Clicks the open menu's item labelled `label`.
    fn choose_from_menu(&mut self, label: &str) {
        self.window(|window, cx| {
            window.render_frame(cx);
            let item = window.within("popup-menu").find_by_label(label);
            let id = item.path().last().cloned().expect("the item's id");
            window.click(id, cx);
        });
        self.settle();
    }
}

/// `explorer`「资源管理器的右键菜单」「比较文件」: a file's menu once a file is
/// picked for comparing, then the comparison tab it opens.
fn explorer_menu_and_compare() {
    let repository = explorer_repository();
    let mut visual = Visual::open(repository.path());
    visual.click("activity-explorer");
    visual.click("explorer-docs");
    visual.wait_until("docs is read", |visual| visual.has("explorer-docs/api.md"));
    visual.click("explorer-docs/guide");
    visual.wait_until("guide is read", |visual| visual.has("explorer-docs/guide/intro.md"));
    visual.right_click("explorer-docs/guide/intro.md");
    visual.choose_from_menu("选择以进行比较");
    visual.right_click("explorer-docs/api.md");
    visual.shot("69-explorer-menu");
    visual.choose_from_menu("与已选项目进行比较");
    visual.wait_until("the comparison is read", |visual| visual.drawn_code_pixels() > 0);
    visual.shot("70-compare-tab");
}


/// `explorer`「新建文件和文件夹」 to 「新建名称的校验」: the section's four
/// buttons; the box naming a file in `src`, its icon following the name; a
/// name taken, then one with a blank at its end; the box of a new folder.
fn explorer_create_entries() {
    let repository = explorer_repository();
    let mut visual = Visual::open(repository.path());
    visual.click("activity-explorer");
    visual.click("explorer-src");
    visual.wait_until("the chain is read", |visual| visual.has("explorer-src/main/java/App.java"));
    visual.click("explorer-README.md");
    visual.hover("explorer-tree");
    visual.shot("77-explorer-new-buttons");
    visual.click("explorer-segment-src/main/java");
    visual.click("explorer-segment-src/main/java");
    visual.click("explorer-new-file");
    visual.type_text("Main.java");
    visual.shot("78-explorer-new-file");
    visual.press("cmd-a");
    visual.type_text("App.java");
    visual.shot("79-explorer-new-name-taken");
    visual.press("cmd-a");
    visual.type_text("notes ");
    visual.shot("80-explorer-new-name-warning");
    visual.press("escape");
    visual.click("explorer-new-folder");
    visual.shot("81-explorer-new-folder");
    visual.press("escape");
    assert!(!visual.has("explorer-new-entry"));
}

/// The status bar's branch and sync items through the states VS Code marks:
/// changes and staged changes, a merge in conflict, a detached HEAD on a tag,
/// a branch without an upstream, and the tooltip of the branch item.
fn status_bar() {
    let repository = repository();
    let path = repository.path();
    let remote = tempfile::tempdir().expect("temporary directory");
    git(remote.path(), &["init", "--quiet", "--bare"]);
    git(path, &["remote", "add", "origin", remote.path().to_str().unwrap()]);
    git(path, &["push", "--quiet", "--set-upstream", "origin", "main"]);
    std::fs::write(path.join("staged.txt"), "staged\n").unwrap();
    git(path, &["add", "staged.txt"]);
    let mut visual = Visual::open(path);
    let shown = |visual: &mut Visual, text: &str| {
        let text = text.to_owned();
        visual.wait_until(&text.clone(), move |visual| {
            visual.label("status-branch-label").as_deref() == Some(text.as_str())
        });
    };
    shown(&mut visual, "main*+");
    visual.shot("71-status-bar-changes");

    // Merging `dev`, which changed the same line.
    git(path, &["checkout", "--quiet", "--", "a.txt"]);
    git(path, &["commit", "--quiet", "-m", "staged"]);
    std::fs::write(path.join("a.txt"), "1\n2\nmain\n").unwrap();
    git(path, &["commit", "--quiet", "-am", "main"]);
    git(path, &["checkout", "--quiet", "dev"]);
    std::fs::write(path.join("a.txt"), "1\n2\ndev\n").unwrap();
    git(path, &["commit", "--quiet", "-am", "dev"]);
    git(path, &["checkout", "--quiet", "main"]);
    let merged = std::process::Command::new("git")
        .current_dir(path)
        .args(["merge", "dev"])
        .output()
        .expect("git should run");
    assert!(!merged.status.success(), "the merge stops in conflict");
    shown(&mut visual, "main!");
    visual.shot("72-status-bar-conflict");

    git(path, &["merge", "--abort"]);
    git(path, &["tag", "v1.0", "dev"]);
    git(path, &["checkout", "--quiet", "v1.0"]);
    shown(&mut visual, "v1.0");
    visual.shot("73-status-bar-tag");

    git(path, &["checkout", "--quiet", "-b", "feature"]);
    shown(&mut visual, "feature");
    assert!(visual.has("status-sync") && !visual.has("status-sync-label"));
    visual.shot("74-status-bar-publish");

    visual.hover("status-branch");
    visual.wait(Duration::from_millis(800));
    visual.shot("75-status-bar-tooltip");
}

/// The checkout picker with the highlight on its first row and the pointer
/// on the third: the first keeps `quickInputList.focusBackground`, the third
/// shows `list.hoverBackground`, as in VS Code.
fn quick_pick_hover() {
    use gpui_kit::component::IndexPath;

    let repository = repository();
    let mut visual = Visual::open(repository.path());
    visual.click("status-branch");
    assert!(visual.has("command"), "the checkout picker opens");
    let third = IndexPath::new(2);
    visual.window(|window, cx| {
        window.render_frame(cx);
        window.hover(third, cx);
    });
    visual.settle();
    let selected = |visual: &mut Visual, row: IndexPath| {
        visual.window(|window, cx| {
            window.render_frame(cx);
            window.find(row).selected()
        })
    };
    assert_eq!(selected(&mut visual, IndexPath::new(0)), Some(true));
    assert_ne!(selected(&mut visual, third), Some(true));
    visual.shot("76-quick-pick-hover");
}

/// The search view as VS Code draws it (`search`): empty, with its file
/// patterns, its results as a list and as a tree, a match opened, replacing
/// with its preview, and the activity bar on top.
fn search_view() {
    let repository = tempfile::tempdir().expect("temporary directory");
    let path = repository.path();
    git(path, &["init", "--quiet", "--initial-branch=main"]);
    git(path, &["config", "user.name", "Test"]);
    git(path, &["config", "user.email", "test@example.com"]);
    git(path, &["config", "commit.gpgsign", "false"]);
    let write = |name: &str, content: &str| {
        let file = path.join(name);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, content).unwrap();
    };
    let long = format!("{}foo at the end of a long line\n", "word ".repeat(40));
    write("README.md", "# foo\n\nfoo bar foo\n");
    write("a/b/c.rs", &format!("fn foo() {{}}\n{long}"));
    write("src/git/read.rs", &format!("{}    let foo = read();\n{}", "// read\n".repeat(80), "\n".repeat(80)));
    write("src/main.rs", "fn main() {\n    foo();\n}\n");
    git(path, &["add", "--all"]);
    git(path, &["commit", "--quiet", "--message", "first"]);
    write("src/main.rs", "fn main() {\n    foo(foo);\n}\n");

    let mut visual = Visual::open(path);
    visual.click("activity-search");
    visual.shot("50-search-empty");
    visual.type_text("foo");
    visual.press("enter");
    visual.wait_until("the results", |visual| visual.has("search-message"));
    visual.hover("search-file-README.md");
    visual.shot("51-search-results");

    visual.click("search-match-src/git/read.rs:81:9");
    visual.wait(Duration::from_millis(100));
    visual.shot("52-search-opened");
    visual.click("search-view-mode");
    visual.click("search-more");
    visual.shot("53-search-tree-details");
    visual.click("search-more");
    visual.click("search-view-mode");

    visual.press("cmd-down");
    visual.type_text("bar");
    visual.wait(Duration::from_millis(300));
    visual.hover("search-match-src/main.rs:2:5");
    visual.shot("54-search-replace");
    visual.click("search-match-src/main.rs:2:9");
    visual.wait(Duration::from_millis(100));
    visual.shot("55-search-preview");

    let settings = visual._recent.path().join("settings.json");
    std::fs::write(settings, "{ \"workbench.activityBar.location\": \"top\" }").unwrap();
    visual.wait_until("the activity bar on top", |visual| !visual.has("side-bar-title-搜索"));
    visual.shot("56-search-activity-top");
}

/// A Markdown file rendered in its tab: every way of writing the preview knows,
/// at the width Markdown Preview Enhanced was measured at, 792px.
fn markdown_preview() {
    let repository = tempfile::tempdir().expect("temporary directory");
    let path = repository.path();
    git(path, &["init", "--quiet", "--initial-branch=main"]);
    std::fs::create_dir(path.join("images")).unwrap();
    std::fs::write(path.join("images/flow.svg"), svg(240, 80, "#3655b5")).unwrap();
    std::fs::write(path.join("preview.md"), include_str!("fixtures/preview.md")).unwrap();

    let mut visual = Visual::start_sized(Some(path.to_path_buf()), size(px(1140.), px(888.)));
    visual.click("scm-file-changes-preview.md");
    visual.wait(Duration::from_millis(100));
    assert!(visual.has("markdown-preview"), "the default");
    visual.click("show-source");
    visual.hover("open-preview");
    visual.wait(Duration::from_millis(600));
    visual.shot("57-markdown-source");
    visual.click("open-preview");
    visual.wait(Duration::from_millis(100));
    assert!(visual.has("markdown-preview") && visual.has("show-source"));
    visual.shot("58-markdown-preview");
    visual.press("space");
    visual.wait(Duration::from_millis(100));
    visual.shot("59-markdown-preview-page-2");
    visual.press("cmd-down");
    visual.wait(Duration::from_millis(100));
    visual.press("pageup");
    visual.wait(Duration::from_millis(100));
    visual.shot("60-markdown-preview-images");
}
