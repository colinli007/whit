//! A file open for editing: its text in a code editor, whether it has unsaved
//! edits, and how it stays in step with the file on disk.
//!
//! Unsaved edits follow VS Code: the editor's undo stack versions the text
//! (see the gpui-base patch), and the file is dirty while that version differs
//! from the one it had when last read or saved. The file on disk is known by
//! its modification time and size, as Zed's buffers keep `saved_mtime`
//! (`crates/language/src/buffer.rs`); this is a rewrite, not a copy.
use std::{
    fs, io,
    ops::Range,
    os::unix::fs::PermissionsExt as _,
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
    time::{Duration, SystemTime},
};

use gpui_kit::component::{
    diff::{DiffRevealPosition, DiffTextPosition, detected_language},
    input::{
        EditorState, InputEvent, OverviewRulerDecoration, OverviewRulerDecorationCollection,
        RangeDecoration, RangeDecorationCollection, RangeDecorationStyle,
    },
};
use gpui_kit::*;

use super::{
    image_preview::{PreviewImage, image_format},
    markdown_links::{LinkBase, LinkTarget, is_markdown},
    markdown_preview::{MarkdownPreview, MarkdownPreviewEvent, Place},
};
use crate::{
    search::{self, Position},
    theme::colors,
};

/// What the editor tab shows.
pub(crate) enum Content {
    Loading,
    /// The text, in the editor.
    Text(TextFormat),
    /// A file VS Code opens in its image preview, or why it cannot show.
    Image(Result<PreviewImage, SharedString>),
    /// Binary or not UTF-8; VS Code shows a notice instead of the text.
    Unsupported,
    /// The file could not be read, with the system's reason.
    Failed(SharedString),
}

/// How the file's text is written: the editor holds it with `\n` line breaks
/// and no byte order mark, as Zed's buffers do, so that new lines match the
/// rest; saving writes it back in the file's own form.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct TextFormat {
    pub crlf: bool,
    pub bom: bool,
}

/// A file's modification time and size, which change with every write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Stamp {
    modified: SystemTime,
    len: u64,
}

/// How a save writes, as VS Code's text file save options.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct SaveOptions {
    /// Over a file changed on disk since it was read (`ignoreModifiedSince`).
    pub overwrite: bool,
    /// Making a read-only file writable first (`writeUnlock`).
    pub unlock: bool,
    /// With an administrator's rights, which macOS asks for
    /// (`writeElevated`).
    pub elevated: bool,
}

/// Why a save failed, as VS Code's `textFileSaveErrorHandler` tells the
/// cases apart.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum SaveError {
    /// The file changed on disk after it was last read or saved.
    Conflict,
    /// The file has no write permission for its owner
    /// (`FILE_WRITE_LOCKED`); `unlocked` once making it writable was tried.
    WriteLocked { unlocked: bool },
    /// The system refused the write (`FILE_PERMISSION_DENIED`).
    PermissionDenied,
    /// Anything else, with the system's reason.
    Other(String),
}

pub(crate) enum FileBufferEvent {
    /// The text went from saved to having unsaved edits; VS Code pins a
    /// preview tab at that moment.
    Dirtied,
    /// The text changed, by typing or by a reload.
    Edited,
    /// The text was written to the file or reverted to it, VS Code's
    /// `onDidSave` and `onDidRevert`: a notice about a failed save is done.
    Synced,
    /// A link of the Markdown preview was clicked that leads out of it.
    OpenLink(LinkTarget),
}

/// Where opening a file takes its editor.
#[derive(Clone, Debug)]
pub(crate) enum Reveal {
    /// From a diff: its selection, and its first visible line on top, as VS
    /// Code's `git.openFile`. Past the end is the last line.
    Diff(DiffRevealPosition),
    /// From a search result: the match selected, in the middle unless it is in
    /// view already (VS Code's `revealInCenterIfOutsideViewport`), its line
    /// lit until the cursor moves.
    Match(Range<Position>),
    /// From a link or a Markdown preview: the cursor at the start of this
    /// 0-based line, in the middle unless it is in view already.
    Line(usize),
}

/// The matches of the search view in this file: all of them lit, the one the
/// results list is at brighter.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct SearchHighlights {
    pub matches: Vec<Range<Position>>,
    pub current: Option<Range<Position>>,
}

/// The editor's decorations for [`SearchHighlights`], made with the first.
struct SearchDecorations {
    text: RangeDecorationCollection,
    ruler: OverviewRulerDecorationCollection,
}

pub(crate) struct FileBuffer {
    /// The file, in the repository or not.
    abs_path: Arc<Path>,
    /// Made with the buffer, so the tab can take focus before the file is
    /// read; it shows only while the content is text.
    editor: Entity<EditorState>,
    content: Content,
    /// The format to show the file in as an image, while it opens in the
    /// image preview; an SVG reopened as text has none.
    image: Option<ImageFormat>,
    /// The editor's version when the text last matched the file.
    saved_version: u64,
    /// The file's stamp when the text last matched it; a different stamp on
    /// disk means someone else wrote it since.
    synced: Option<Stamp>,
    /// Whether the file is gone from disk now; the tab strikes its name.
    deleted: bool,
    /// Replacing it drops a read still in flight: only the latest applies.
    load_task: Task<()>,
    /// Where to go once the text is read.
    pending_reveal: Option<Reveal>,
    search: SearchHighlights,
    search_decorations: Option<SearchDecorations>,
    /// The line a search result was opened at, lit while the selection is
    /// still the one it was opened with.
    opened_at: Option<(usize, Range<usize>)>,
    /// The Markdown file rendered, while the tab shows that in place of the
    /// editor, which still holds the text.
    preview: Option<OpenPreview>,
    /// The preview to show once the text is read.
    pending_preview: Option<PreviewRequest>,
    _editor_subscriptions: [Subscription; 2],
}

impl EventEmitter<FileBufferEvent> for FileBuffer {}

struct OpenPreview {
    view: Entity<MarkdownPreview>,
    _subscription: Subscription,
}

/// What a Markdown preview is opened with.
#[derive(Clone, Debug, Default)]
pub(crate) struct PreviewRequest {
    /// The open folder, where links starting with `/` start.
    pub root: Option<PathBuf>,
    /// The anchor of the heading to go to, instead of the editor's place.
    pub heading: Option<String>,
}

const BOM: &str = "\u{feff}";
/// How much of a file is searched for a NUL byte, as VS Code does.
const BINARY_SNIFF_LEN: usize = 8 * 1024;
/// Past this a reload replaces larger blocks than strictly needed.
const RELOAD_DIFF_TIMEOUT: Duration = Duration::from_millis(500);

impl FileBuffer {
    pub(crate) fn open(abs_path: Arc<Path>, window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx: &mut Context<Self>| {
            let language = detected_language(&abs_path.to_string_lossy());
            let editor = cx.new(|cx| {
                EditorState::new(window, cx)
                    .language(language)
                    .folding(true)
                    // VS Code's `editor.wordWrap` is off by default; the
                    // component's is on, which lays out every line on open.
                    .soft_wrap(false)
            });
            let subscriptions = [
                // The tab's dot and the status bar's cursor position.
                cx.observe(&editor, |this: &mut Self, editor, cx| {
                    let selected = editor.read(cx).selected_range();
                    if this.opened_at.take_if(|(_, opened)| *opened != selected).is_some() {
                        this.draw_search_highlights(cx);
                    }
                    cx.notify()
                }),
                cx.subscribe(&editor, |this, _, event, cx| {
                    if matches!(event, InputEvent::Change) {
                        this.edited(cx);
                    }
                }),
            ];
            // The texture goes with the buffer, as Zed's image viewer frees
            // its image on release.
            cx.on_release(|this, cx| this.release_image(cx)).detach();
            let image = image_format(&abs_path.to_string_lossy());
            let mut buffer = Self {
                abs_path,
                editor,
                content: Content::Loading,
                image,
                saved_version: 0,
                synced: None,
                deleted: false,
                load_task: Task::ready(()),
                pending_reveal: None,
                search: SearchHighlights::default(),
                search_decorations: None,
                opened_at: None,
                preview: None,
                pending_preview: None,
                _editor_subscriptions: subscriptions,
            };
            buffer.load(window, cx);
            buffer
        })
    }

    pub(crate) fn content(&self) -> &Content {
        &self.content
    }

    /// The editor, while the content is text. A Markdown preview may be
    /// showing in its place, see [`Self::visible_editor`].
    pub(crate) fn editor(&self) -> Option<&Entity<EditorState>> {
        matches!(self.content, Content::Text(_)).then_some(&self.editor)
    }

    /// The editor, while it is what the tab shows.
    pub(crate) fn visible_editor(&self) -> Option<&Entity<EditorState>> {
        self.editor().filter(|_| self.preview.is_none())
    }

    /// Puts the keyboard focus in what the tab shows, now or once the file is
    /// read.
    pub(crate) fn focus(&self, window: &mut Window, cx: &mut App) {
        match &self.preview {
            Some(preview) => preview.view.update(cx, |preview, cx| preview.focus(window, cx)),
            None => self.editor.update(cx, |editor, cx| editor.focus(window, cx)),
        }
    }

    /// The Markdown preview, while the tab shows it.
    pub(crate) fn preview(&self) -> Option<&Entity<MarkdownPreview>> {
        self.preview.as_ref().map(|preview| &preview.view)
    }

    /// Whether the tab shows the Markdown preview, or will once the file is
    /// read.
    pub(crate) fn previews(&self) -> bool {
        self.preview.is_some() || self.pending_preview.is_some()
    }

    /// Whether the tab shows the source of a Markdown file, which can show
    /// rendered instead.
    pub(crate) fn can_preview(&self) -> bool {
        self.visible_editor().is_some() && is_markdown(&self.abs_path)
    }

    /// Shows a Markdown file rendered in place of its source, now or once it
    /// is read (`markdown-preview`「打开预览」). One that shows already goes to
    /// the heading asked for.
    pub(crate) fn show_preview(&mut self, request: PreviewRequest, window: &mut Window, cx: &mut Context<Self>) {
        if !is_markdown(&self.abs_path) {
            return;
        }
        match (&self.content, &self.preview) {
            (Content::Loading, _) => self.pending_preview = Some(request),
            (Content::Text(_), Some(preview)) => {
                if let Some(heading) = request.heading {
                    preview.view.update(cx, |preview, cx| preview.go_to_heading(heading, cx));
                }
            }
            (Content::Text(_), None) => self.open_preview(request, window, cx),
            _ => {}
        }
    }

    fn open_preview(&mut self, request: PreviewRequest, window: &mut Window, cx: &mut Context<Self>) {
        let place = match request.heading {
            Some(heading) => Place::Heading(heading),
            None => Place::Offset(self.first_visible_offset(cx)),
        };
        let base = LinkBase {
            directory: self.abs_path.parent().unwrap_or(Path::new("/")).to_owned(),
            root: request.root,
        };
        let editor = self.editor.clone();
        let view = cx.new(|cx| MarkdownPreview::new(editor, base, place, cx));
        let subscription = cx.subscribe_in(&view, window, |this, _, event, window, cx| match event {
            MarkdownPreviewEvent::ShowSource(offset) => this.show_source_at(*offset, window, cx),
            MarkdownPreviewEvent::Open(target) => cx.emit(FileBufferEvent::OpenLink(target.clone())),
        });
        // The editor takes the keyboard while the file is read.
        if self.editor.focus_handle(cx).is_focused(window) {
            view.update(cx, |preview, cx| preview.focus(window, cx));
        }
        self.preview = Some(OpenPreview { view, _subscription: subscription });
        cx.notify();
    }

    /// Back to the source, the line on top being that on top of the preview;
    /// when it was not scrolled, the editor stays as it was left.
    pub(crate) fn show_source(&mut self, cx: &mut Context<Self>) {
        self.pending_preview = None;
        let Some(preview) = self.preview.take() else {
            return;
        };
        if let Some(offset) = preview.view.read(cx).scrolled_to(cx) {
            let line = self.line_of(offset, cx);
            self.editor.update(cx, |editor, cx| editor.set_first_visible_line(line, cx));
        }
        cx.notify();
    }

    /// Back to the source with the cursor at `offset`, the start of a line,
    /// which goes to the middle when it is out of view.
    fn show_source_at(&mut self, offset: usize, window: &mut Window, cx: &mut Context<Self>) {
        let line = self.line_of(offset, cx);
        self.reveal(Reveal::Line(line), window, cx);
        self.focus(window, cx);
    }

    /// The offset of the line on top of the editor.
    fn first_visible_offset(&self, cx: &App) -> usize {
        let editor = self.editor.read(cx);
        match editor.visible_row_range() {
            Some(rows) if rows.start > 0 => LineStarts::of(&editor.value()).line(rows.start).start,
            _ => 0,
        }
    }

    fn line_of(&self, offset: usize, cx: &App) -> usize {
        let text = self.editor.read(cx).value();
        let before = &text.as_bytes()[..offset.min(text.len())];
        before.iter().filter(|byte| **byte == b'\n').count()
    }

    /// Goes to `target`, now or once the file is read: in the source, which
    /// takes the place of a Markdown preview. The keyboard stays where it is.
    pub(crate) fn reveal(&mut self, target: Reveal, window: &mut Window, cx: &mut Context<Self>) {
        self.pending_preview = None;
        if self.preview.take().is_some() {
            cx.notify();
        }
        match self.content {
            Content::Text(_) => self.apply_reveal(target, window, cx),
            Content::Loading => self.pending_reveal = Some(target),
            _ => {}
        }
    }

    fn apply_reveal(&mut self, target: Reveal, window: &mut Window, cx: &mut Context<Self>) {
        match target {
            Reveal::Diff(position) => self.editor.update(cx, |editor, cx| {
                let text = editor.value();
                let (start, end) = position.selection;
                let range = text_offset(&text, start)..text_offset(&text, end);
                editor.set_selected_range(range, cx);
                editor.set_first_visible_line(position.first_visible_line.saturating_sub(1), cx);
            }),
            Reveal::Line(line) => {
                self.center_unless_shown(line, 2, window, cx);
                self.editor.update(cx, |editor, cx| {
                    let start = LineStarts::of(&editor.value()).line(line).start;
                    editor.set_selected_range(start..start, cx);
                });
            }
            Reveal::Match(at) => {
                let line = at.start.line;
                // How many lines fit is known once the editor was laid out, by
                // the second frame from now for a file just opened.
                self.center_unless_shown(line, 2, window, cx);
                let selected = self.editor.update(cx, |editor, cx| {
                    let range = LineStarts::of(&editor.value()).range(&at);
                    editor.set_selected_range(range, cx);
                    editor.selected_range()
                });
                self.opened_at = Some((line, selected));
                self.draw_search_highlights(cx);
            }
        }
    }

    fn center_unless_shown(&self, line: usize, frames: u8, window: &mut Window, cx: &mut Context<Self>) {
        match self.editor.read(cx).visible_row_range() {
            Some(laid_out) => {
                // One row is cut off at the bottom and one is past it.
                let shown = laid_out.start..laid_out.end.saturating_sub(2);
                if !shown.contains(&line) {
                    let first = line.saturating_sub(shown.len() / 2);
                    self.editor.update(cx, |editor, cx| editor.set_first_visible_line(first, cx));
                }
            }
            None if frames > 0 => {
                // The selection alone would scroll only just far enough to show.
                self.editor.update(cx, |editor, cx| editor.set_first_visible_line(0, cx));
                cx.on_next_frame(window, move |this, window, cx| {
                    this.center_unless_shown(line, frames - 1, window, cx)
                })
            }
            // Its tab was left before it ever showed.
            None => {}
        }
    }

    /// Lights the search's matches in this file, or with none puts them out.
    pub(crate) fn set_search_highlights(&mut self, search: SearchHighlights, cx: &mut Context<Self>) {
        if self.search == search {
            return;
        }
        if search.matches.is_empty() {
            self.opened_at = None;
        }
        self.search = search;
        self.draw_search_highlights(cx);
    }

    fn draw_search_highlights(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.content, Content::Text(_)) {
            return;
        }
        if self.search.matches.is_empty() && self.search_decorations.is_none() && self.opened_at.is_none() {
            return;
        }
        let text = self.editor.read(cx).value();
        let starts = LineStarts::of(&text);
        let fill = |range: Range<usize>, color| {
            RangeDecoration::new(range).with_style(RangeDecorationStyle::Fill).with_color(color)
        };
        // Painted in this order: the line, its matches over it.
        let line = self.opened_at.as_ref().map(|(line, _)| starts.line(*line));
        let mut marks: Vec<RangeDecoration> =
            line.into_iter().map(|line| fill(line, colors::range_highlight())).collect();
        let mut ruler = Vec::new();
        for found in &self.search.matches {
            let color = match self.search.current.as_ref() == Some(found) {
                true => colors::find_match(),
                false => colors::find_match_highlight(),
            };
            let range = starts.range(found);
            ruler.push(
                OverviewRulerDecoration::new(range.clone()).with_color(colors::overview_find_match()),
            );
            marks.push(fill(range, color));
        }
        let decorations = self.search_decorations.get_or_insert_with(|| {
            self.editor.update(cx, |editor, cx| SearchDecorations {
                text: editor.create_range_decorations_collection(Vec::new(), cx),
                ruler: editor.create_overview_ruler_decorations_collection(Vec::new(), cx),
            })
        });
        decorations.text.set(marks, cx);
        decorations.ruler.set(ruler, cx);
    }

    /// The ranges lit in the editor, and the marks on its scrollbar.
    #[cfg(test)]
    pub(crate) fn search_marks(&self, cx: &App) -> (Vec<Range<usize>>, Vec<Range<usize>>) {
        let ranges = |marks: &SearchDecorations| (marks.text.get_ranges(cx), marks.ruler.get_ranges(cx));
        self.search_decorations.as_ref().map(ranges).unwrap_or_default()
    }

    pub(crate) fn is_deleted(&self) -> bool {
        self.deleted
    }

    /// Whether the file can switch between the image preview and its source
    /// text: an SVG, as VS Code's `imagePreview.reopenAsText` and
    /// `reopenAsPreview` offer. Unsaved text stays in the editor.
    pub(crate) fn can_reopen(&self, cx: &App) -> Option<Reopen> {
        let svg = image_format(&self.abs_path.to_string_lossy()) == Some(ImageFormat::Svg);
        if !svg || self.is_dirty(cx) {
            return None;
        }
        Some(match self.image {
            Some(_) => Reopen::AsText,
            None => Reopen::AsPreview,
        })
    }

    /// Shows the file the other way, read again from disk.
    pub(crate) fn reopen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(reopen) = self.can_reopen(cx) else {
            return;
        };
        self.image = match reopen {
            Reopen::AsText => None,
            Reopen::AsPreview => Some(ImageFormat::Svg),
        };
        self.load(window, cx);
    }

    fn release_image(&mut self, cx: &mut App) {
        if let Content::Image(Ok(image)) = std::mem::replace(&mut self.content, Content::Loading) {
            image.release(cx);
        }
    }

    pub(crate) fn is_dirty(&self, cx: &App) -> bool {
        self.editor()
            .is_some_and(|editor| editor.read(cx).version() != self.saved_version)
    }

    /// Reads the whole file into the editor.
    fn load(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.read(false, window, cx);
    }

    /// Drops the unsaved edits and reads the file again, VS Code's 「还原」.
    pub(crate) fn revert(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.read(true, window, cx);
    }

    /// Reads the whole file into the editor; `reverted` tells it was asked
    /// to drop the edits.
    fn read(&mut self, reverted: bool, window: &mut Window, cx: &mut Context<Self>) {
        let abs_path = self.abs_path.clone();
        let image = self.image.map(|format| (format, cx.svg_renderer()));
        let read = cx.background_spawn(async move { read_file(&abs_path, image) });
        self.load_task = cx.spawn_in(window, async move |this, cx| {
            let read = read.await;
            let applied = this.update_in(cx, |this, window, cx| {
                let read_in = read.is_ok();
                this.show(read, window, cx);
                if reverted && read_in {
                    cx.emit(FileBufferEvent::Synced);
                }
            });
            if let Err(error) = applied {
                log::warn!("buffer released before its file was read: {error:#}");
            }
        });
    }

    /// Shows the file as read, replacing whatever the editor held.
    fn show(&mut self, read: io::Result<(Read, Stamp)>, window: &mut Window, cx: &mut Context<Self>) {
        self.release_image(cx);
        match read {
            Ok((Read::Text(Decoded::Text { text, format }), stamp)) => {
                self.saved_version = self.editor.update(cx, |editor, cx| {
                    editor.set_value(text, window, cx);
                    editor.version()
                });
                self.content = Content::Text(format);
                self.synced = Some(stamp);
                self.deleted = false;
                self.draw_search_highlights(cx);
                if let Some(target) = self.pending_reveal.take() {
                    self.apply_reveal(target, window, cx);
                }
                if let Some(request) = self.pending_preview.take() {
                    self.open_preview(request, window, cx);
                }
            }
            Ok((Read::Text(Decoded::Unsupported), stamp)) => {
                self.content = Content::Unsupported;
                self.synced = Some(stamp);
                self.deleted = false;
            }
            Ok((Read::Image(image), stamp)) => {
                self.content = Content::Image(image);
                self.synced = Some(stamp);
                self.deleted = false;
            }
            Err(error) => {
                self.deleted = error.kind() == io::ErrorKind::NotFound;
                self.content = Content::Failed(error.to_string().into());
            }
        }
        if !matches!(self.content, Content::Text(_)) {
            self.preview = None;
            self.pending_preview = None;
        }
        cx.notify();
    }

    /// Writes over `places` in the editor, one step to undo.
    pub(crate) fn replace_places(
        &mut self,
        places: &[(Range<Position>, String)],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.editor.update(cx, |editor, cx| {
            let text = editor.value();
            let starts = LineStarts::of(&text);
            let mut edits: Vec<(Range<usize>, String)> =
                places.iter().map(|(range, text)| (starts.range(range), text.clone())).collect();
            // In text changed since the search, two places may have become one.
            edits.sort_by_key(|(range, _)| (range.start, range.end));
            edits.dedup_by(|next, before| next.0.start < before.0.end);
            editor.break_undo_coalescing();
            editor.apply_edits(&edits, window, cx);
        });
    }

    /// Emits `Dirtied` for the edit that made the text differ from the file.
    fn edited(&mut self, cx: &mut Context<Self>) {
        cx.emit(FileBufferEvent::Edited);
        if self.is_dirty(cx) {
            cx.emit(FileBufferEvent::Dirtied);
        }
    }

    /// The text as the file's bytes, while it is text.
    fn bytes(&self, cx: &App) -> Option<(u64, Vec<u8>)> {
        let Content::Text(format) = self.content else {
            return None;
        };
        let editor = self.editor.read(cx);
        Some((editor.version(), encode(&editor.value(), format)))
    }

    /// Writes the text back over the file. Without `overwrite`, a file changed
    /// on disk since it was last read or saved is left alone and reported as
    /// a conflict, as VS Code does; without `unlock`, so is a read-only one.
    pub(crate) fn save(&mut self, options: SaveOptions, cx: &mut Context<Self>) -> Task<Result<(), SaveError>> {
        let Some((version, bytes)) = self.bytes(cx) else {
            return Task::ready(Ok(()));
        };
        let abs_path = self.abs_path.clone();
        let synced = self.synced;
        let write = cx.background_spawn(async move { save_bytes(&abs_path, &bytes, synced, options) });
        cx.spawn(async move |this, cx| {
            let stamp = write.await?;
            this.update(cx, |this, cx| {
                this.saved_version = version;
                this.synced = Some(stamp);
                this.deleted = false;
                if let Some(editor) = this.editor() {
                    // Typing after the save is a step of its own, so undoing it
                    // returns to the saved text.
                    editor.update(cx, |editor, _| editor.break_undo_coalescing());
                }
                cx.emit(FileBufferEvent::Synced);
                cx.notify();
            })
            .map_err(|error| SaveError::Other(error.to_string()))
        })
    }

    /// 「另存为...」: the text written to `path`, which this buffer does not
    /// follow; the window opens it in the file's place.
    pub(crate) fn save_as(&self, path: PathBuf, cx: &mut Context<Self>) -> Task<io::Result<()>> {
        let Some((_, bytes)) = self.bytes(cx) else {
            return Task::ready(Ok(()));
        };
        cx.background_spawn(async move { write_file(&path, &bytes).map(|_| ()) })
    }

    /// Follows the file after something changed it on disk: a deleted file is
    /// marked so; a changed one is reloaded unless the text has unsaved
    /// edits, which a later save reports as a conflict instead.
    pub(crate) fn disk_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let abs_path = self.abs_path.clone();
        let synced = self.synced;
        let dirty = self.is_dirty(cx);
        let version = self.editor().map(|editor| editor.read(cx).version());
        let old_text = self.editor().map(|editor| editor.read(cx).value());
        let image = self.image.map(|format| (format, cx.svg_renderer()));
        let check = cx.background_spawn(async move {
            let Some(on_disk) = stamp(&abs_path)? else {
                return Ok(DiskChange::Deleted);
            };
            // Our own write, or kept as it is because of unsaved edits.
            if Some(on_disk) == synced || dirty {
                return Ok(DiskChange::Kept);
            }
            let (read, on_disk) = read_file(&abs_path, image)?;
            let edits = match (&read, old_text) {
                (Read::Text(Decoded::Text { text, .. }), Some(old_text)) => {
                    Some(line_edits(&old_text, text))
                }
                _ => None,
            };
            Ok(DiskChange::Changed {
                read,
                on_disk,
                edits,
            })
        });
        self.load_task = cx.spawn_in(window, async move |this, cx| {
            let change: io::Result<DiskChange> = check.await;
            let applied = this.update_in(cx, |this, window, cx| {
                match change {
                    Ok(DiskChange::Deleted) => this.deleted = true,
                    Ok(DiskChange::Kept) => this.deleted = false,
                    Ok(DiskChange::Changed {
                        read,
                        on_disk,
                        edits,
                    }) => this.reload(read, on_disk, edits, version, window, cx),
                    Err(error) => log::warn!("could not re-read {}: {error:#}", this.abs_path.display()),
                }
                cx.notify();
            });
            if let Err(error) = applied {
                log::warn!("buffer released before its file was re-read: {error:#}");
            }
        });
    }

    /// Takes in the file as re-read from disk. Text that was edited while the
    /// file was read is left alone: it is dirty now, and saving will report
    /// the conflict.
    fn reload(
        &mut self,
        read: Read,
        on_disk: Stamp,
        edits: Option<Vec<(Range<usize>, String)>>,
        version: Option<u64>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.deleted = false;
        let editor = self.editor().cloned();
        if editor.as_ref().map(|editor| editor.read(cx).version()) != version {
            return;
        }
        match (editor, read, edits) {
            (Some(editor), Read::Text(Decoded::Text { format, .. }), Some(edits)) => {
                // One undo step that leaves the cursors on their text.
                self.saved_version = editor.update(cx, |editor, cx| {
                    editor.apply_edits(&edits, window, cx);
                    editor.version()
                });
                if let Some(preview) = &self.preview {
                    preview.view.update(cx, |preview, cx| preview.follow(Some(&edits), cx));
                }
                self.content = Content::Text(format);
                self.synced = Some(on_disk);
            }
            (_, read, _) => self.show(Ok((read, on_disk)), window, cx),
        }
    }
}

/// What a re-check of the file on disk found.
enum DiskChange {
    Deleted,
    /// The text is left as it is: the file is as last synced, or the text
    /// has unsaved edits.
    Kept,
    Changed {
        read: Read,
        on_disk: Stamp,
        /// From the text to the new content, when both are text.
        edits: Option<Vec<(Range<usize>, String)>>,
    },
}

/// A file's bytes as the editor takes them.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Decoded {
    Text { text: String, format: TextFormat },
    Unsupported,
}

/// Which of VS Code's editors a file switches to: the text editor or the
/// image preview.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Reopen {
    AsText,
    AsPreview,
}

/// A file as its tab shows it.
enum Read {
    Text(Decoded),
    Image(Result<PreviewImage, SharedString>),
}

/// Reads the file as text, or as an image in `image`'s format.
fn read_file(path: &Path, image: Option<(ImageFormat, SvgRenderer)>) -> io::Result<(Read, Stamp)> {
    let bytes = fs::read(path)?;
    let stamp = stamp(path)?.ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
    let read = match image {
        Some((format, svg_renderer)) => {
            Read::Image(PreviewImage::decode(bytes, format, &svg_renderer))
        }
        None => Read::Text(decode(bytes)),
    };
    Ok((read, stamp))
}

/// The file's stamp, or `None` when it does not exist. Symbolic links are
/// followed: the file that matters is the one written to.
fn stamp(path: &Path) -> io::Result<Option<Stamp>> {
    match fs::metadata(path) {
        Ok(metadata) => Ok(Some(Stamp {
            modified: metadata.modified()?,
            len: metadata.len(),
        })),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// Writes `bytes` over the file as `options` allow; the stamp it has after.
fn save_bytes(path: &Path, bytes: &[u8], synced: Option<Stamp>, options: SaveOptions) -> Result<Stamp, SaveError> {
    let other = |error: io::Error| SaveError::Other(error.to_string());
    let on_disk = stamp(path).map_err(other)?;
    // A deleted file is recreated, as VS Code does.
    if on_disk.is_some() && on_disk != synced && !options.overwrite {
        return Err(SaveError::Conflict);
    }
    if options.elevated {
        return write_elevated(path, bytes, options.unlock);
    }
    // VS Code's file service refuses a file without the owner's write bit
    // (`stat.locked`) unless asked to unlock it, which adds that bit.
    if let Ok(metadata) = fs::metadata(path)
        && metadata.permissions().mode() & 0o200 == 0
    {
        if !options.unlock {
            return Err(SaveError::WriteLocked { unlocked: false });
        }
        let mut permissions = metadata.permissions();
        permissions.set_mode(permissions.mode() | 0o200);
        fs::set_permissions(path, permissions).map_err(|_| SaveError::WriteLocked { unlocked: true })?;
    }
    write_file(path, bytes).map_err(|error| match error.kind() {
        io::ErrorKind::PermissionDenied if options.unlock => SaveError::WriteLocked { unlocked: true },
        io::ErrorKind::PermissionDenied => SaveError::PermissionDenied,
        _ => other(error),
    })
}

/// Changes a file no tab has open: `change` gets its text as it is written and
/// gives what to write. Returns that. What opening and saving it would refuse
/// is refused here.
pub(crate) fn rewrite(path: &Path, change: impl FnOnce(&str) -> String) -> Result<String, SaveError> {
    let bytes = fs::read(path).map_err(|error| SaveError::Other(error.to_string()))?;
    let Ok(text) = String::from_utf8(bytes) else {
        return Err(SaveError::Other("文件不是 UTF-8 编码".into()));
    };
    let text = change(&text);
    let options = SaveOptions { overwrite: true, ..SaveOptions::default() };
    save_bytes(path, text.as_bytes(), None, options)?;
    Ok(text)
}

/// Writes `bytes` over the file with an administrator's rights: they go to a
/// file of our own, which a shell run with macOS's administrator prompt
/// copies over the file, as VS Code's `sudo-prompt` does.
fn write_elevated(path: &Path, bytes: &[u8], unlock: bool) -> Result<Stamp, SaveError> {
    let other = |error: io::Error| SaveError::Other(error.to_string());
    let mut source = tempfile::NamedTempFile::new().map_err(other)?;
    io::Write::write_all(&mut source, bytes).map_err(other)?;
    let output = Command::new("osascript")
        .arg("-e")
        .arg(elevated_script(source.path(), path, unlock))
        .output()
        .map_err(other)?;
    if !output.status.success() {
        let reason = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        return Err(SaveError::Other(reason));
    }
    stamp(path).map_err(other)?.ok_or_else(|| SaveError::Other(io::Error::from(io::ErrorKind::NotFound).to_string()))
}

/// The AppleScript that copies `source` over `target` as an administrator,
/// making it writable first when `unlock`. `cat` into the file keeps its
/// inode, owner and links, as a normal save does.
pub(crate) fn elevated_script(source: &Path, target: &Path, unlock: bool) -> String {
    let quote = |path: &Path| format!("'{}'", path.to_string_lossy().replace('\'', "'\\''"));
    let (source, target) = (quote(source), quote(target));
    let unlock = if unlock { format!("chmod u+w {target} && ") } else { String::new() };
    let shell = format!("{unlock}cat {source} > {target}");
    let shell = shell.replace('\\', "\\\\").replace('"', "\\\"");
    format!("do shell script \"{shell}\" with administrator privileges")
}

/// Writes over the file in place, as Zed's `RealFs::save` and VS Code do:
/// truncating keeps its inode and permissions, and writing through a symbolic
/// link keeps the link. A missing file is created along with its folders.
fn write_file(path: &Path, bytes: &[u8]) -> io::Result<Stamp> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, bytes)?;
    stamp(path)?.ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))
}

/// The byte offset of `position` in `text`: the line clamped to the last,
/// the offset to the line's end.
fn text_offset(text: &str, position: DiffTextPosition) -> usize {
    let mut start = 0;
    for _ in 1..position.line {
        match text[start..].find('\n') {
            Some(end) => start += end + 1,
            None => break,
        }
    }
    let line_end = text[start..].find('\n').map_or(text.len(), |end| start + end);
    let line_end = if text[..line_end].ends_with('\r') { line_end - 1 } else { line_end };
    (start + position.offset).min(line_end)
}

/// Where each line of a text starts, to turn a search's places into offsets.
struct LineStarts<'a> {
    text: &'a str,
    starts: Vec<usize>,
}

impl<'a> LineStarts<'a> {
    fn of(text: &'a str) -> Self {
        let breaks = text.match_indices('\n').map(|(ix, _)| ix + 1);
        Self { text, starts: std::iter::once(0).chain(breaks).collect() }
    }

    /// The line without its line break; past the end, nothing at the end.
    fn line(&self, line: usize) -> Range<usize> {
        let Some(&start) = self.starts.get(line) else {
            return self.text.len()..self.text.len();
        };
        let end = self.starts.get(line + 1).map_or(self.text.len(), |next| next - 1);
        start..end
    }

    /// The nearest range the text has, as the text may have changed since the
    /// search (VS Code's `validateRange`).
    fn range(&self, range: &Range<Position>) -> Range<usize> {
        let offset = |position: Position| {
            let line = self.line(position.line);
            line.start + search::clamp(&self.text[line], position.column)
        };
        offset(range.start)..offset(range.end)
    }
}

/// Text when the bytes are UTF-8 without a NUL near the start, as the editor
/// holds it: `\n` line breaks and no byte order mark.
pub(crate) fn decode(bytes: Vec<u8>) -> Decoded {
    if bytes[..bytes.len().min(BINARY_SNIFF_LEN)].contains(&0) {
        return Decoded::Unsupported;
    }
    let Ok(text) = String::from_utf8(bytes) else {
        return Decoded::Unsupported;
    };
    let (bom, text) = match text.strip_prefix(BOM) {
        Some(rest) => (true, rest),
        None => (false, text.as_str()),
    };
    // The first line break decides, as Zed's `LineEnding::detect` does.
    let crlf = text
        .find('\n')
        .is_some_and(|newline| text[..newline].ends_with('\r'));
    Decoded::Text {
        text: text.replace("\r\n", "\n"),
        format: TextFormat { crlf, bom },
    }
}

/// The bytes to write for the editor's text: every line break in the file's
/// own form, so pasted `\r\n` text does not mix in either.
pub(crate) fn encode(text: &str, format: TextFormat) -> Vec<u8> {
    let text = text.replace("\r\n", "\n");
    let text = if format.crlf {
        text.replace('\n', "\r\n")
    } else {
        text
    };
    let mut bytes = Vec::with_capacity(text.len() + BOM.len());
    if format.bom {
        bytes.extend_from_slice(BOM.as_bytes());
    }
    bytes.extend_from_slice(text.as_bytes());
    bytes
}

/// The edits that turn `old` into `new`, whole lines at a time, as byte
/// ranges of `old`; unchanged lines are left alone so that cursors on them
/// stay put, as Zed's reload applies a diff.
pub(crate) fn line_edits(old: &str, new: &str) -> Vec<(Range<usize>, String)> {
    let diff = similar::TextDiff::configure()
        .timeout(RELOAD_DIFF_TIMEOUT)
        .diff_lines(old, new);
    let starts = |text: &str| -> Vec<usize> {
        std::iter::once(0)
            .chain(text.split_inclusive('\n').scan(0, |offset, line| {
                *offset += line.len();
                Some(*offset)
            }))
            .collect()
    };
    let (old_starts, new_starts) = (starts(old), starts(new));
    diff.ops()
        .iter()
        .filter(|op| op.tag() != similar::DiffTag::Equal)
        .map(|op| {
            let (old_lines, new_lines) = (op.old_range(), op.new_range());
            (
                old_starts[old_lines.start]..old_starts[old_lines.end],
                new[new_starts[new_lines.start]..new_starts[new_lines.end]].to_owned(),
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    // `gpui_kit::*` brings GPUI's `test` macro; these are plain tests.
    use core::prelude::v1::test;

    fn text(text: &str, crlf: bool, bom: bool) -> Decoded {
        Decoded::Text {
            text: text.to_owned(),
            format: TextFormat { crlf, bom },
        }
    }

    #[test]
    fn binary_and_non_utf8_files_are_not_text() {
        let png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        assert_eq!(decode(png), Decoded::Unsupported);
        // 「中文」 in GBK.
        assert_eq!(decode(vec![0xd6, 0xd0, 0xce, 0xc4]), Decoded::Unsupported);
        assert_eq!(decode(b"fn main() {}\n".to_vec()), text("fn main() {}\n", false, false));
    }

    #[test]
    fn line_breaks_and_the_byte_order_mark_round_trip() {
        let original = "\u{feff}one\r\ntwo\r\n";
        let decoded = decode(original.as_bytes().to_vec());
        assert_eq!(decoded, text("one\ntwo\n", true, true));
        let Decoded::Text { format, .. } = decoded else {
            unreachable!()
        };
        assert_eq!(encode("one\ntwo\n", format), original.as_bytes());
        // A line added in the editor ends like the others.
        assert_eq!(encode("one\nnew\ntwo\n", format), "\u{feff}one\r\nnew\r\ntwo\r\n".as_bytes());
        // Pasted CRLF text in an LF file follows the file.
        let lf = TextFormat { crlf: false, bom: false };
        assert_eq!(encode("a\r\nb\n", lf), b"a\nb\n");
    }

    #[test]
    fn the_language_follows_the_diff() {
        assert_eq!(detected_language("src/main.rs").as_ref(), "rust");
        assert_eq!(detected_language("web/app.tsx").as_ref(), "tsx");
        assert_eq!(detected_language("web/App.vue").as_ref(), "vue");
    }

    #[test]
    fn the_elevated_script_quotes_its_paths() {
        let script = elevated_script(Path::new("/tmp/x"), Path::new("/a b/it's \"q\".txt"), false);
        assert_eq!(
            script,
            r#"do shell script "cat '/tmp/x' > '/a b/it'\\''s \"q\".txt'" with administrator privileges"#
        );
        let script = elevated_script(Path::new("/tmp/x"), Path::new("/etc/hosts"), true);
        assert_eq!(
            script,
            r#"do shell script "chmod u+w '/etc/hosts' && cat '/tmp/x' > '/etc/hosts'" with administrator privileges"#
        );
    }

    #[test]
    fn line_edits_touch_only_the_changed_lines() {
        let old = "one\ntwo\nthree\n";
        let new = "one\nnew\ntwo\nthree\nfour\n";
        let edits = line_edits(old, new);
        assert_eq!(
            edits,
            [(4..4, "new\n".to_owned()), (14..14, "four\n".to_owned())]
        );
        // Applying them from the end gives the new text.
        let mut applied = old.to_owned();
        for (range, text) in edits.iter().rev() {
            applied.replace_range(range.clone(), text);
        }
        assert_eq!(applied, new);
        assert!(line_edits(old, old).is_empty());
        // A last line without a line break.
        assert_eq!(line_edits("a\nb", "a\nc"), [(2..3, "c".to_owned())]);
    }
}
