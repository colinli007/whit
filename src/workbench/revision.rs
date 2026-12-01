//! A revision tab: a file as HEAD or the index holds it, read-only, as VS
//! Code opens a `git:` URI in its editor (a deleted file's HEAD version, a
//! new file's staged one, 「打开文件 (HEAD)」). Text shows in the code editor
//! with its highlighting and can be selected and copied; an image shows in
//! the image preview.
use std::path::PathBuf;

use gpui_kit::component::{
    diff::{DiffRevealPosition, DiffTextPosition, detected_language},
    input::EditorState,
};
use gpui_kit::*;

use super::{
    editor_group::Rev,
    file_buffer::{Content, Decoded, decode},
    image_preview::{PreviewImage, image_format},
};
use crate::git::{self, log::GitLog};

pub(crate) struct RevisionView {
    root: PathBuf,
    log: GitLog,
    path: SharedString,
    rev: Rev,
    editor: Entity<EditorState>,
    content: Content,
    /// The bytes shown, so reading the same again leaves the scroll position
    /// and the selection alone.
    shown: Option<Vec<u8>>,
    /// Replacing it drops a read still in flight: only the latest applies.
    _load: Task<()>,
}

impl RevisionView {
    pub(crate) fn open(
        root: PathBuf,
        log: GitLog,
        path: SharedString,
        rev: Rev,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<Self> {
        cx.new(|cx: &mut Context<Self>| {
            let language = detected_language(&path);
            let editor = cx.new(|cx| {
                EditorState::new(window, cx)
                    .language(language)
                    .folding(true)
                    .soft_wrap(false)
            });
            cx.on_release(|this, cx| this.release_image(cx)).detach();
            let mut view = Self {
                root,
                log,
                path,
                rev,
                editor,
                content: Content::Loading,
                shown: None,
                _load: Task::ready(()),
            };
            view.load(window, cx);
            view
        })
    }

    pub(crate) fn content(&self) -> &Content {
        &self.content
    }

    /// The editor, while the content is text.
    pub(crate) fn editor(&self) -> Option<&Entity<EditorState>> {
        matches!(self.content, Content::Text(_)).then_some(&self.editor)
    }

    /// Its selection and first visible line, for opening the file there.
    pub(crate) fn reveal_position(&self, cx: &App) -> Option<DiffRevealPosition> {
        let editor = self.editor()?.read(cx);
        let text = editor.value();
        let at = |offset: usize| {
            let before = &text[..offset.min(text.len())];
            let line_start = before.rfind('\n').map_or(0, |end| end + 1);
            DiffTextPosition {
                line: before.matches('\n').count() + 1,
                offset: before.len() - line_start,
            }
        };
        let range = editor.selected_range();
        let first_visible_line = match editor.line_height() {
            Some(height) if height > px(0.) => {
                (-editor.scroll_offset().y / height).floor() as usize + 1
            }
            _ => 1,
        };
        Some(DiffRevealPosition {
            selection: (at(range.start), at(range.end)),
            first_visible_line,
        })
    }

    pub(crate) fn focus(&self, window: &mut Window, cx: &mut App) {
        self.editor.update(cx, |editor, cx| editor.focus(window, cx));
    }

    /// Reads the version again, after the repository changed: staging
    /// changes the index, committing HEAD.
    pub(crate) fn load(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let root = self.root.clone();
        let object = self.rev.object(&self.path);
        let read = super::spawn_git(cx.background_executor(), &self.log, move || {
            // A version that is not there reads as empty, as VS Code's git
            // file system answers for an object it cannot find.
            git::objects(&root, &[object])
                .map(|mut objects| objects.pop().flatten().unwrap_or_default())
        });
        let format = image_format(&self.path);
        let svg_renderer = cx.svg_renderer();
        self._load = cx.spawn_in(window, async move |this, cx| {
            let bytes = match read.await {
                Ok(bytes) => bytes,
                Err(error) => {
                    this.update(cx, |this, cx| this.failed(error.to_string().into(), cx))
                        .ok();
                    return;
                }
            };
            let unchanged = this
                .read_with(cx, |this, _| this.shown.as_ref() == Some(&bytes))
                .unwrap_or(true);
            if unchanged {
                return;
            }
            let shown = bytes.clone();
            let content = cx
                .background_spawn(async move {
                    match format {
                        Some(format) => {
                            Read::Image(PreviewImage::decode(bytes, format, &svg_renderer))
                        }
                        None => Read::Text(decode(bytes)),
                    }
                })
                .await;
            let applied = this.update_in(cx, |this, window, cx| {
                this.show(shown, content, window, cx)
            });
            if let Err(error) = applied {
                log::warn!("revision closed before it was read: {error:#}");
            }
        });
    }

    fn show(&mut self, bytes: Vec<u8>, read: Read, window: &mut Window, cx: &mut Context<Self>) {
        self.release_image(cx);
        self.content = match read {
            Read::Text(Decoded::Text { text, format }) => {
                self.editor
                    .update(cx, |editor, cx| editor.set_value(text, window, cx));
                Content::Text(format)
            }
            Read::Text(Decoded::Unsupported) => Content::Unsupported,
            Read::Image(image) => Content::Image(image),
        };
        self.shown = Some(bytes);
        cx.notify();
    }

    fn failed(&mut self, reason: SharedString, cx: &mut Context<Self>) {
        self.release_image(cx);
        self.content = Content::Failed(reason);
        self.shown = None;
        cx.notify();
    }

    fn release_image(&mut self, cx: &mut App) {
        if let Content::Image(Ok(image)) = std::mem::replace(&mut self.content, Content::Loading) {
            image.release(cx);
        }
    }
}

/// A version as its tab shows it.
enum Read {
    Text(Decoded),
    Image(Result<PreviewImage, SharedString>),
}
