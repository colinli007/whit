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
    input::{EditorState, InputEvent},
};
use gpui_kit::*;

use super::image_preview::{PreviewImage, image_format};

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
    /// The text was written to the file or reverted to it, VS Code's
    /// `onDidSave` and `onDidRevert`: a notice about a failed save is done.
    Synced,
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
    /// Where to put the selection and the top line once the text is read.
    pending_reveal: Option<DiffRevealPosition>,
    _editor_subscriptions: [Subscription; 2],
}

impl EventEmitter<FileBufferEvent> for FileBuffer {}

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
                cx.observe(&editor, |_, _, cx| cx.notify()),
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
                _editor_subscriptions: subscriptions,
            };
            buffer.load(window, cx);
            buffer
        })
    }

    pub(crate) fn content(&self) -> &Content {
        &self.content
    }

    /// The editor, while the content is text.
    pub(crate) fn editor(&self) -> Option<&Entity<EditorState>> {
        matches!(self.content, Content::Text(_)).then_some(&self.editor)
    }

    /// Puts the keyboard focus in the editor, now or once the file is read.
    pub(crate) fn focus(&self, window: &mut Window, cx: &mut App) {
        self.editor.update(cx, |editor, cx| editor.focus(window, cx));
    }

    /// Selects `position`'s selection and scrolls its first visible line to
    /// the top, now or once the file is read, as VS Code's `git.openFile`
    /// sets the selection and reveals the range the diff showed. The line
    /// numbers carry over as they are; past the end is the last line. The
    /// keyboard stays where it is.
    pub(crate) fn reveal(&mut self, position: DiffRevealPosition, cx: &mut Context<Self>) {
        match self.content {
            Content::Text(_) => self.apply_reveal(position, cx),
            Content::Loading => self.pending_reveal = Some(position),
            _ => {}
        }
    }

    fn apply_reveal(&self, position: DiffRevealPosition, cx: &mut App) {
        self.editor.update(cx, |editor, cx| {
            let text = editor.value();
            let (start, end) = position.selection;
            let range = text_offset(&text, start)..text_offset(&text, end);
            editor.set_selected_range(range, cx);
            editor.set_first_visible_line(position.first_visible_line.saturating_sub(1), cx);
        });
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
                if let Some(position) = self.pending_reveal.take() {
                    self.apply_reveal(position, cx);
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
        cx.notify();
    }

    /// Emits `Dirtied` for the edit that made the text differ from the file.
    fn edited(&mut self, cx: &mut Context<Self>) {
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
