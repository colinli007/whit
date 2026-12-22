//! 「新建文件...」 and 「新建文件夹...」 of the explorer (`explorer`「新建文件
//! 和文件夹」 to 「新建失败」): the name checked as VS Code's `validateFileName`
//! checks it, and the file or folder made on disk as its `fileService` makes
//! them, the folders on the way included.
use std::{
    fs, io,
    path::{Path, PathBuf},
};

use gpui_kit::component::{
    Icon, WindowExt as _, h_flex,
    input::{Escape, Input, InputEvent, InputState},
    notification::Notification,
};
use gpui_kit::{TestSupportExt as _, prelude::FluentBuilder as _, *};

use super::{
    OpenAs, Workbench,
    explorer::{self, NewEntry, Row},
    notices::{NoticeButton, with_buttons},
};
use crate::{codicons::Codicon, file_icons, theme::colors};

/// The element id of the box naming a new entry.
pub(super) const NEW_ENTRY_INPUT: &str = "explorer-new-entry";
/// The element id of the problem under it.
pub(super) const NEW_ENTRY_PROBLEM: &str = "explorer-new-entry-problem";

/// The longest name VS Code takes for a file or folder, in UTF-16 units.
const MOST_NAME_UNITS: usize = 255;

/// How much a problem with a name stops it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Severity {
    /// Shown, and the name is not taken.
    Error,
    /// Shown; the name is taken all the same.
    Warning,
}

/// What is wrong with a name, as the message under the box says it. A name
/// in it stands between `**`, drawn bold as VS Code's `formatContent`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Problem {
    pub severity: Severity,
    pub message: String,
}

impl Problem {
    fn error(message: String) -> Self {
        Self { severity: Severity::Error, message }
    }
}

/// The name as VS Code checks it, its `getWellFormedFileName`: tabs trimmed
/// from both ends, slashes from the end.
fn trimmed(name: &str) -> &str {
    name.trim_matches('\t').trim_end_matches(['/', '\\'])
}

/// The first problem of `name`, VS Code's `validateFileName` on macOS:
/// empty, from a slash, taken (`exists` asked with the trimmed name, when it
/// is a single segment), a segment no file may have, then blanks around a
/// segment, which only warn.
pub(super) fn validate(name: &str, exists: impl FnOnce(&str) -> bool) -> Option<Problem> {
    let name = trimmed(name);
    if name.trim().is_empty() {
        return Some(Problem::error("必须提供文件或文件夹名。".to_owned()));
    }
    if name.starts_with(['/', '\\']) {
        return Some(Problem::error("文件或文件夹名称不能以斜杠开头。".to_owned()));
    }
    // VS Code looks the whole name up among the folder's entries, where one
    // with a slash is never found.
    if !name.contains('/') && exists(name) {
        return Some(Problem::error(format!("此位置已存在文件或文件夹 **{name}**。请选择其他名称。")));
    }
    let segments = || name.split(['/', '\\']);
    if !segments().all(is_valid_segment) {
        let shown = shorten(name);
        return Some(Problem::error(format!("名称 **{shown}** 作为文件或文件夹名无效。请选择其他名称。")));
    }
    segments()
        .any(|segment| segment.starts_with(char::is_whitespace) || segment.ends_with(char::is_whitespace))
        .then(|| Problem {
            severity: Severity::Warning,
            message: "在文件或文件夹名称中检测到的前导或尾随空格。".to_owned(),
        })
}

/// VS Code's `isValidBasename` off Windows.
fn is_valid_segment(segment: &str) -> bool {
    !segment.trim().is_empty()
        && segment != "."
        && segment != ".."
        && segment.encode_utf16().count() <= MOST_NAME_UNITS
}

/// A long name cut for the message, VS Code's `trimLongName`.
fn shorten(name: &str) -> String {
    let units: Vec<u16> = name.encode_utf16().collect();
    if units.len() <= MOST_NAME_UNITS {
        return name.to_owned();
    }
    format!("{}...", String::from_utf16_lossy(&units[..MOST_NAME_UNITS]))
}

/// What to make, as the box was confirmed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Creation {
    /// The folder it goes in, relative to the root (`""` is the root).
    pub folder: String,
    /// The name as typed; `/` in it makes folders on the way.
    pub name: String,
    pub is_dir: bool,
}

impl Creation {
    /// A file named with a slash at the end is a folder, as in VS Code.
    pub(super) fn makes_dir(&self) -> bool {
        self.is_dir || self.name.ends_with('/')
    }

    /// The new entry, relative to the root, `/` between its parts.
    pub(super) fn path(&self) -> String {
        std::iter::once(self.folder.as_str())
            .chain(self.name.split('/'))
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join("/")
    }

    /// Makes it under `root`: an empty file that was not there, never
    /// overwriting one that was, or a folder, which may be there already.
    /// The error is the notice's message.
    pub(super) fn run(&self, root: &Path) -> Result<(), String> {
        let target = root.join(self.path());
        if self.makes_dir() {
            return make_folders(&target);
        }
        let written = |reason: String| format!("无法写入文件\"{}\"({reason})", target.display());
        if let Some(parent) = target.parent() {
            make_folders(parent).map_err(written)?;
        }
        match fs::OpenOptions::new().write(true).create_new(true).open(&target) {
            Ok(_) => Ok(()),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Err(format!(
                "如果未设置覆盖标记，则无法创建文件“{}”，因为它已存在",
                target.display()
            )),
            Err(error) => Err(written(error.to_string())),
        }
    }
}

/// `folder` and the folders above it that are missing, VS Code's `mkdirp`:
/// something there that is no folder stops it.
fn make_folders(folder: &Path) -> Result<(), String> {
    let mut missing: Vec<PathBuf> = Vec::new();
    let mut at = folder.to_path_buf();
    loop {
        match fs::metadata(&at) {
            Ok(metadata) if metadata.is_dir() => break,
            Ok(_) => return Err(format!("无法创建已存在但不是目录的文件夹\"{}\"", at.display())),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.to_string()),
        }
        missing.push(at.clone());
        if !at.pop() {
            break;
        }
    }
    for folder in missing.iter().rev() {
        match fs::create_dir(folder) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error.to_string()),
        }
    }
    Ok(())
}


/// The box naming a new entry, while it shows. Its place in the tree is the
/// explorer's `NewEntry`; the two are set and dropped together, by
/// `start_creating` and `finish_creating`.
pub(super) struct Creating {
    input: Entity<InputState>,
    /// The problem under the box, from the last check; none until the name
    /// first changes, as VS Code checks on a change.
    problem: Option<Problem>,
    _subscription: Subscription,
}

impl Creating {
    /// The name typed so far.
    #[cfg(test)]
    pub(super) fn name(&self, cx: &App) -> String {
        self.input.read(cx).value().to_string()
    }
}

/// How the box goes away.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ending {
    /// Enter: made unless the name has an error, which then shows.
    Enter,
    /// The keyboard went elsewhere: made unless the name has an error.
    Blur,
    /// Esc, or the box scrolled out of view.
    Cancel,
}

impl Workbench {
    /// 「新建文件...」 or 「新建文件夹...」, VS Code's `openExplorerAndCreate`:
    /// a box in the folder of the focused row (a chain's active segment, a
    /// file's folder), or the root's when nothing is focused, that folder
    /// opened first.
    pub(super) fn start_creating(&mut self, is_dir: bool, window: &mut Window, cx: &mut Context<Self>) {
        // A box already open goes as if the keyboard left it.
        self.finish_creating(Ending::Blur, window, cx);
        let Some(repository) = self.repository.as_mut() else {
            return;
        };
        let explorer = &repository.explorer;
        let folder = match (explorer.target(), explorer.focused_ix()) {
            (Some(target), Some(ix)) if explorer.rows()[ix].is_dir => target.to_owned(),
            (Some(target), Some(_)) => target.rsplit_once('/').map_or("", |(folder, _)| folder).to_owned(),
            _ => String::new(),
        };
        let input = cx.new(|cx| InputState::new(window, cx));
        input.update(cx, |input, cx| input.focus(window, cx));
        let subscription = cx.subscribe_in(&input, window, |this, _, event, window, cx| match event {
            InputEvent::Change => this.check_new_name(cx),
            InputEvent::PressEnter { .. } => this.finish_creating(Ending::Enter, window, cx),
            InputEvent::Blur => this.finish_creating(Ending::Blur, window, cx),
            InputEvent::Focus => {}
        });
        repository.creating = Some(Creating { input, problem: None, _subscription: subscription });
        repository.explorer.set_new_entry(Some(NewEntry { folder: folder.clone(), is_dir }));
        if !folder.is_empty() {
            repository.explorer.expand(&folder);
            if !repository.explorer.is_read(&folder) {
                self.read_folders(vec![folder.clone()], super::explorer_panel::AfterRead::Create(folder.clone()), cx);
            }
        }
        if let Some(repository) = self.repository.as_mut() {
            repository.scroll_to_new_row();
        }
        cx.notify();
    }

    /// Checks the name as it changed, VS Code's `validate` on `onDidChange`.
    fn check_new_name(&mut self, cx: &mut Context<Self>) {
        if let Some(repository) = self.repository.as_mut() {
            repository.check_new_name(cx);
            cx.notify();
        }
    }

    /// Ends the naming, making the entry or not as `ending` says; the tree
    /// takes the keyboard back, as VS Code's `setEditable(…, null)` focuses
    /// it. The state goes first, so the blur that follows a confirmed box
    /// finds nothing to end.
    fn finish_creating(&mut self, ending: Ending, window: &mut Window, cx: &mut Context<Self>) {
        let Some(repository) = self.repository.as_mut() else {
            return;
        };
        let Some(creating) = repository.creating.as_ref() else {
            return;
        };
        let name = creating.input.read(cx).value().to_string();
        let make = match ending {
            Ending::Cancel => false,
            Ending::Enter | Ending::Blur => {
                repository.check_new_name(cx);
                let fails = repository
                    .creating
                    .as_ref()
                    .and_then(|creating| creating.problem.as_ref())
                    .is_some_and(|problem| problem.severity == Severity::Error);
                if fails && ending == Ending::Enter {
                    cx.notify();
                    return;
                }
                !fails
            }
        };
        let new_entry = repository.explorer.new_entry().cloned();
        repository.creating = None;
        repository.explorer.set_new_entry(None);
        window.focus(&self.explorer_focus, cx);
        cx.notify();
        if make && let Some(NewEntry { folder, is_dir }) = new_entry {
            self.create_entry(Creation { folder, name, is_dir }, window, cx);
        }
    }

    /// Makes the entry in the background; then shows it in the tree without
    /// waiting for the watcher, and opens a file in a tab for good. A failure
    /// is a notice offering to try again.
    fn create_entry(&mut self, creation: Creation, window: &mut Window, cx: &mut Context<Self>) {
        let Some(repository) = self.repository.as_ref() else {
            return;
        };
        let root = repository.root.clone();
        let made = cx.background_spawn({
            let (root, creation) = (root.clone(), creation.clone());
            async move { creation.run(&root) }
        });
        cx.spawn_in(window, async move |this, cx| {
            let made = made.await;
            let shown = this.update_in(cx, |this, window, cx| {
                if this.repository.as_ref().is_none_or(|repository| repository.root != root) {
                    return;
                }
                match made {
                    Ok(()) => this.show_created(&creation, window, cx),
                    Err(message) => this.report_create_failure(creation, message, window, cx),
                }
            });
            if let Err(error) = shown {
                log::warn!("view released before an entry was made: {error:#}");
            }
        })
        .detach();
    }

    /// The new entry focused and selected in the tree, the folders above it
    /// read again and opened; a file opens in a tab and takes the keyboard.
    fn show_created(&mut self, creation: &Creation, window: &mut Window, cx: &mut Context<Self>) {
        let Some(repository) = self.repository.as_mut() else {
            return;
        };
        let path = creation.path();
        let folders: Vec<String> = std::iter::once(creation.folder.as_str())
            .chain(explorer::ancestors(&path).filter(|folder| folder.len() > creation.folder.len()))
            .map(str::to_owned)
            .collect();
        for folder in folders.iter().filter(|folder| !folder.is_empty()) {
            repository.explorer.expand(folder);
        }
        repository.explorer.focus_and_select(&path);
        self.read_folders(folders, super::explorer_panel::AfterRead::Reveal(path.clone()), cx);
        if !creation.makes_dir()
            && let Some(key) = self.file_key(&path)
        {
            self.open_tab(key, OpenAs::Open, window, cx);
        }
    }

    fn report_create_failure(&mut self, creation: Creation, message: String, window: &mut Window, cx: &mut Context<Self>) {
        let retry = NoticeButton::new("explorer-create-retry", "重试", move |this, window, cx| {
            this.create_entry(creation.clone(), window, cx)
        });
        let notification = with_buttons(Notification::error(message), cx.entity().downgrade(), vec![retry]);
        window.push_notification(notification, cx);
    }

    /// VS Code ends the naming once the box scrolls out of view
    /// (`onDidScroll` with `getRelativeTop(...) === null`).
    pub(super) fn cancel_creating_out_of_view(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let in_view = self.repository.as_ref().and_then(|repository| {
            let (ix, _) = repository.explorer.new_row()?;
            Some(repository.row_in_view(ix))
        });
        if in_view == Some(false) {
            self.finish_creating(Ending::Cancel, window, cx);
        }
    }

    /// The row of the box: the row's indent and guides, arrow and icon, the
    /// box in place of the name, and the problem under it.
    pub(super) fn render_new_row(
        &self,
        row: &Row,
        indent: f32,
        twistie: f32,
        guides: impl Iterator<Item = AnyElement>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(creating) = self.repository.as_ref().and_then(|repository| repository.creating.as_ref()) else {
            return div().into_any_element();
        };
        let name = creating.input.read(cx).value();
        let icon = match row.is_dir {
            true => file_icons::folder_icon(false),
            false => file_icons::icon_for(&name),
        };
        let border = match creating.problem.as_ref().map(|problem| problem.severity) {
            Some(Severity::Error) => colors::input_error_border(),
            Some(Severity::Warning) => colors::input_warning_border(),
            None => colors::focus_border(),
        };
        let problem = creating.problem.as_ref().map(|problem| {
            let (border, background) = match problem.severity {
                Severity::Error => (colors::input_error_border(), colors::input_error_background()),
                Severity::Warning => (colors::input_warning_border(), colors::input_warning_background()),
            };
            // Under the box, its width, over the rows below: VS Code's
            // `.monaco-inputbox-message` in a context view.
            div().absolute().top_full().left_0().right_0().child(deferred(
                div()
                    .id(NEW_ENTRY_PROBLEM)
                    .test_support()
                    .aria_label(SharedString::from(problem.message.replace("**", "")))
                    .w_full()
                    .mt(px(-1.))
                    .p(px(4.8))
                    .text_size(px(12.))
                    .line_height(px(17.))
                    .border_1()
                    .border_color(border)
                    .bg(background)
                    .child(bold_names(&problem.message)),
            ))
        });
        h_flex()
            .id("explorer-new-row")
            .relative()
            .h(px(22.))
            .w_full()
            .pl(px(indent))
            // The box reaches the tree's right edge.
            .pr(px(0.))
            .gap(px(6.))
            // Clicks in the box are no clicks on the blank below the rows.
            .on_click(|_, _, cx| cx.stop_propagation())
            .children(guides)
            .child(
                div().w(px(twistie)).flex_none().flex().justify_center().when(row.is_dir, |this| {
                    this.child(Icon::new(Codicon::ChevronRight).size(px(16.)))
                }),
            )
            .child(img(icon).size(px(16.)).flex_none())
            .child(
                div()
                    .id(NEW_ENTRY_INPUT)
                    .test_support()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .h(px(22.))
                    .flex()
                    .items_center()
                    // `.monaco-inputbox`'s; the problem under it is square.
                    .rounded(px(4.))
                    .border_1()
                    .border_color(border)
                    .bg(colors::input_background())
                    // Clicking elsewhere ends it, as a blur does in a page.
                    .on_mouse_down_out(cx.listener(|this, _: &MouseDownEvent, window, cx| {
                        this.finish_creating(Ending::Blur, window, cx)
                    }))
                    .capture_action(cx.listener(|this, _: &Escape, window, cx| {
                        cx.stop_propagation();
                        this.finish_creating(Ending::Cancel, window, cx)
                    }))
                    .child(
                        // `.explorer-item .monaco-inputbox > .ibwrapper > .input`:
                        // no padding, 20 pixels high.
                        Input::new(&creating.input)
                            .appearance(false)
                            .px_0()
                            .h(px(20.))
                            .text_size(px(13.))
                            .line_height(px(20.))
                            .aria_label("输入文件名。按 \"Enter\" 键确认或按 \"Esc\" 键取消。"),
                    )
                    .children(problem),
            )
            .into_any_element()
    }
}

impl super::Repository {
    fn check_new_name(&mut self, cx: &App) {
        let Some(creating) = self.creating.as_mut() else {
            return;
        };
        let Some(new_entry) = self.explorer.new_entry() else {
            return;
        };
        let name = creating.input.read(cx).value();
        let folder = self.root.join(&new_entry.folder);
        // The disk decides, its own case rules and hidden entries included.
        creating.problem = validate(&name, |name| fs::symlink_metadata(folder.join(name)).is_ok());
    }

    /// Brings the box into view, once its folder shows it.
    pub(super) fn scroll_to_new_row(&mut self) {
        if let Some((ix, _)) = self.explorer.new_row() {
            self.explorer_scroll.scroll_to_item(ix, ScrollStrategy::Nearest);
        }
    }
}

/// `message` with each name between `**` in bold, as VS Code's
/// `formatContent` renders it.
fn bold_names(message: &str) -> StyledText {
    let mut text = String::new();
    let mut bold = Vec::new();
    for (ix, part) in message.split("**").enumerate() {
        if ix % 2 == 1 {
            bold.push(text.len()..text.len() + part.len());
        }
        text.push_str(part);
    }
    let highlights = bold.into_iter().map(|range| {
        (range, HighlightStyle { font_weight: Some(FontWeight::BOLD), ..Default::default() })
    });
    StyledText::new(text).with_highlights(highlights)
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;
    use std::os::unix::fs::PermissionsExt as _;

    use super::*;

    fn problem(name: &str) -> Option<Problem> {
        validate(name, |name| name == "main.rs" || name == ".git")
    }

    fn error(name: &str) -> String {
        let problem = problem(name).expect("a problem");
        assert_eq!(problem.severity, Severity::Error, "{name:?}");
        problem.message
    }

    /// `explorer`「新建名称的校验」: the errors, first one first.
    #[test]
    fn errors_come_in_vs_codes_order() {
        assert_eq!(error(""), "必须提供文件或文件夹名。");
        assert_eq!(error(" \t "), "必须提供文件或文件夹名。");
        assert_eq!(error("/"), "必须提供文件或文件夹名。", "the end's slashes go first");
        assert_eq!(error("/a"), "文件或文件夹名称不能以斜杠开头。");
        assert_eq!(error("\\a"), "文件或文件夹名称不能以斜杠开头。");
        assert_eq!(error("main.rs"), "此位置已存在文件或文件夹 **main.rs**。请选择其他名称。");
        assert_eq!(error("\tmain.rs/"), "此位置已存在文件或文件夹 **main.rs**。请选择其他名称。");
        assert_eq!(error(".git"), "此位置已存在文件或文件夹 **.git**。请选择其他名称。");
        assert_eq!(problem("src/main.rs"), None, "a name with a slash is not looked up");
        assert_eq!(error("a/../b"), "名称 **a/../b** 作为文件或文件夹名无效。请选择其他名称。");
        assert_eq!(error("a//b"), "名称 **a//b** 作为文件或文件夹名无效。请选择其他名称。");
        assert_eq!(error("a/ /b"), "名称 **a/ /b** 作为文件或文件夹名无效。请选择其他名称。");
        assert_eq!(error("."), "名称 **.** 作为文件或文件夹名无效。请选择其他名称。");
    }

    #[test]
    fn blanks_around_a_segment_only_warn() {
        let warning = Some(Problem {
            severity: Severity::Warning,
            message: "在文件或文件夹名称中检测到的前导或尾随空格。".to_owned(),
        });
        assert_eq!(problem("notes "), warning);
        assert_eq!(problem("a/ b"), warning);
        assert_eq!(problem("notes"), None);
        assert_eq!(problem("assets/"), None, "a slash at the end is no segment");
    }

    #[test]
    fn a_segment_is_at_most_255_units() {
        let longest = "a".repeat(255);
        assert_eq!(problem(&longest), None);
        let message = error(&format!("{longest}b"));
        assert_eq!(message, format!("名称 **{longest}...** 作为文件或文件夹名无效。请选择其他名称。"));
        // Characters beyond the basic plane count twice, as in JavaScript.
        assert_eq!(problem(&"😀".repeat(127)), None);
        assert!(problem(&"😀".repeat(128)).is_some());
    }

    fn creation(folder: &str, name: &str, is_dir: bool) -> Creation {
        Creation { folder: folder.into(), name: name.into(), is_dir }
    }

    /// `explorer`「一次创建多层」「以斜杠结尾创建文件夹」.
    #[test]
    fn folders_on_the_way_are_made() {
        let root = tempfile::tempdir().expect("temporary directory");
        let root = root.path();
        let file = creation("", "a/b/c.rs", false);
        assert_eq!(file.path(), "a/b/c.rs");
        file.run(root).unwrap();
        assert_eq!(fs::read(root.join("a/b/c.rs")).unwrap(), b"");

        let folder = creation("a", "assets/", false);
        assert!(folder.makes_dir());
        assert_eq!(folder.path(), "a/assets");
        folder.run(root).unwrap();
        assert!(root.join("a/assets").is_dir());

        let nested = creation("", "x/y", true);
        nested.run(root).unwrap();
        assert!(root.join("x/y").is_dir());
        nested.run(root).expect("a folder there already is no error");
    }

    /// `explorer`「下级文件夹中已有同名文件」.
    #[test]
    fn a_file_there_is_never_overwritten() {
        let root = tempfile::tempdir().expect("temporary directory");
        let root = root.path();
        fs::create_dir(root.join("src")).unwrap();
        fs::write(root.join("src/main.rs"), "fn main() {}\n").unwrap();
        let error = creation("", "src/main.rs", false).run(root).unwrap_err();
        assert_eq!(
            error,
            format!("如果未设置覆盖标记，则无法创建文件“{}”，因为它已存在", root.join("src/main.rs").display())
        );
        assert_eq!(fs::read_to_string(root.join("src/main.rs")).unwrap(), "fn main() {}\n");

        // A file where a folder on the way should be.
        let error = creation("", "src/main.rs/x.rs", false).run(root).unwrap_err();
        let file = root.join("src/main.rs");
        assert_eq!(
            error,
            format!(
                "无法写入文件\"{}\"(无法创建已存在但不是目录的文件夹\"{}\")",
                file.join("x.rs").display(),
                file.display()
            )
        );
        let error = creation("src", "main.rs", true).run(root).unwrap_err();
        assert_eq!(error, format!("无法创建已存在但不是目录的文件夹\"{}\"", file.display()));
    }

    /// `explorer`「没有写权限」.
    #[test]
    fn a_folder_without_write_permission_fails() {
        let root = tempfile::tempdir().expect("temporary directory");
        let locked = root.path().join("locked");
        fs::create_dir(&locked).unwrap();
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o555)).unwrap();
        let error = creation("locked", "a.txt", false).run(root.path()).unwrap_err();
        assert!(error.starts_with(&format!("无法写入文件\"{}\"(", locked.join("a.txt").display())), "{error}");
        fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
        creation("locked", "a.txt", false).run(root.path()).expect("the retry, once writable");
    }
}
