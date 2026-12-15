//! A Markdown file's tab showing it rendered (`markdown-preview`): VS Code's
//! Markdown preview, in place of the editor instead of beside it. The text
//! stays the editor's; this follows its version. Parsing off the main thread,
//! laying out the blocks in view alone and matching places by source offset
//! follow Zed's `crates/markdown_preview/src/markdown_preview_view.rs`; this
//! is a rewrite on the component library, not a copy.
use std::{
    collections::HashMap,
    ops::Range,
    path::Path,
    sync::{Arc, LazyLock, Mutex},
};

use gpui_kit::{
    TestSupportExt as _,
    base::text::{MarkdownExtensions, MarkdownNode, TextView, TextViewState, data_url_image, markdown_ast::Node},
    component::input::EditorState,
    *,
};

use super::{
    markdown_links::{LinkBase, LinkTarget, find_heading},
    markdown_style::{FONT_FAMILY, FONT_SIZE, LINE_HEIGHT, code_highlighter, prepare_highlighters, style},
};
use crate::theme::colors;

actions!(
    markdown_preview,
    [LineUp, LineDown, PageUp, PageDown, ScrollToStart, ScrollToEnd]
);

const CONTEXT: &str = "MarkdownPreview";

/// The keys that scroll a page in Chromium, which VS Code's preview is.
pub fn markdown_preview_key_bindings() -> Vec<KeyBinding> {
    vec![
        KeyBinding::new("up", LineUp, Some(CONTEXT)),
        KeyBinding::new("down", LineDown, Some(CONTEXT)),
        KeyBinding::new("pageup", PageUp, Some(CONTEXT)),
        KeyBinding::new("pagedown", PageDown, Some(CONTEXT)),
        KeyBinding::new("shift-space", PageUp, Some(CONTEXT)),
        KeyBinding::new("space", PageDown, Some(CONTEXT)),
        KeyBinding::new("home", ScrollToStart, Some(CONTEXT)),
        KeyBinding::new("cmd-up", ScrollToStart, Some(CONTEXT)),
        KeyBinding::new("end", ScrollToEnd, Some(CONTEXT)),
        KeyBinding::new("cmd-down", ScrollToEnd, Some(CONTEXT)),
    ]
}

/// Chromium's `kPixelsPerLineStep` and `kMinFractionToStepWhenPaging`.
const LINE_STEP: Pixels = px(40.);
const PAGE_FRACTION: f32 = 0.875;

/// Past this a document is laid out only where it is looked at. Below it
/// every block is measured when the preview opens or its width changes, which
/// makes the scrollbar exact.
const MEASURED_BYTES: usize = 16 * 1024;

/// Where a preview starts.
#[derive(Clone, Debug)]
pub(crate) enum Place {
    /// The line at this offset on top.
    Offset(usize),
    /// The heading with this anchor on top, or the start without one.
    Heading(String),
}

pub(crate) enum MarkdownPreviewEvent {
    /// A double click, on the source line starting at this offset.
    ShowSource(usize),
    /// A click on a link that leads out of the document.
    Open(LinkTarget),
}

pub(crate) struct MarkdownPreview {
    editor: Entity<EditorState>,
    view: Entity<TextViewState>,
    base: LinkBase,
    /// The text shown, and the editor's version it is.
    text: SharedString,
    version: u64,
    /// A heading to go to once the text is parsed.
    pending_heading: Option<String>,
    /// A link within the document was followed, which scrolls it.
    navigated: bool,
    /// A click since the last first press of the pointer went to a link, which
    /// may have scrolled other text under the pointer for the next click.
    link_clicked: bool,
    images: Images,
    _subscriptions: [Subscription; 2],
}

impl EventEmitter<MarkdownPreviewEvent> for MarkdownPreview {}

impl MarkdownPreview {
    pub(crate) fn new(editor: Entity<EditorState>, base: LinkBase, place: Place, cx: &mut Context<Self>) -> Self {
        let (text, version) = editor.read_with(cx, |editor, _| (editor.value(), editor.version()));
        let code = text.clone();
        cx.background_spawn(async move { prepare_highlighters(&code) }).detach();
        let view = cx.new(|cx| {
            let mut view = TextViewState::markdown("", cx).scrollable(true);
            if text.len() > MEASURED_BYTES {
                view = view.lazily_measured();
            }
            view.set_markdown_extensions(Arc::new(EXTENSIONS.clone()), cx);
            view.set_text(&text, cx);
            view
        });
        let subscriptions = [
            cx.observe(&editor, |this: &mut Self, _, cx| this.follow(None, cx)),
            cx.observe(&view, |this, _, cx| this.go_to_pending_heading(cx)),
        ];
        cx.on_release(|this, cx| this.images.forget(cx)).detach();
        let mut this = Self {
            editor,
            view,
            base,
            text,
            version,
            pending_heading: None,
            navigated: false,
            link_clicked: false,
            images: Images::default(),
            _subscriptions: subscriptions,
        };
        match place {
            Place::Offset(offset) => this.scroll_to(offset, cx),
            Place::Heading(heading) => {
                this.scroll_to(0, cx);
                this.go_to_heading(heading, cx);
            }
        }
        this
    }

    pub(crate) fn focus(&self, window: &mut Window, cx: &mut App) {
        let focus = self.view.read(cx).focus_handle().clone();
        window.focus(&focus, cx);
    }

    /// Shows the editor's text when it is another version than the one shown.
    /// What is on top stays there; `edits` made that text of the one shown,
    /// where the caller knows them.
    pub(crate) fn follow(&mut self, edits: Option<&[(Range<usize>, String)]>, cx: &mut Context<Self>) {
        // The editor also notifies about its cursor and its scrolling.
        let version = self.editor.read(cx).version();
        if version == self.version {
            return;
        }
        let text = self.editor.read(cx).value();
        let moves: Vec<(Range<usize>, usize)> = match edits {
            Some(edits) => edits.iter().map(|(range, text)| (range.clone(), text.len())).collect(),
            None => vec![changed_part(&self.text, &text)],
        };
        self.view.update(cx, |view, cx| view.update_text(&text, move |offset| moved(&moves, offset), cx));
        self.text = text;
        self.version = version;
    }

    /// The offset of the source line on top, unless the preview is still where
    /// it started.
    pub(crate) fn scrolled_to(&self, cx: &App) -> Option<usize> {
        let view = self.view.read(cx);
        (self.navigated || view.scrolled_from_source()).then(|| view.source_offset_at_top())?
    }

    fn scroll_to(&self, offset: usize, cx: &mut Context<Self>) {
        self.view.update(cx, |view, cx| view.scroll_to_source(offset, cx));
    }

    pub(crate) fn go_to_heading(&mut self, anchor: String, cx: &mut Context<Self>) {
        self.pending_heading = Some(anchor);
        self.go_to_pending_heading(cx);
    }

    fn go_to_pending_heading(&mut self, cx: &mut Context<Self>) {
        if self.view.read(cx).is_parsing() {
            return;
        }
        let Some(anchor) = self.pending_heading.take() else {
            return;
        };
        let headings = self.view.read(cx).headings();
        if let Some(ix) = find_heading(headings.iter().map(|(text, _)| text.as_str()), &anchor) {
            self.navigated = true;
            self.scroll_to(headings[ix].1.start, cx);
        }
    }

    pub(super) fn click_link(&mut self, link: &str, cx: &mut Context<Self>) {
        self.link_clicked = true;
        match self.base.resolve(link) {
            Some(LinkTarget::Heading(anchor)) => self.go_to_heading(anchor, cx),
            Some(target) => cx.emit(MarkdownPreviewEvent::Open(target)),
            None => log::info!("not following the link {link}"),
        }
    }

    /// `markdown.preview.doubleClickToSwitchToEditor`, on by default.
    fn clicked(&mut self, event: &ClickEvent, cx: &mut Context<Self>) {
        if event.click_count() == 2
            && !self.link_clicked
            && let Some(offset) = self.view.read(cx).source_offset_at(event.position())
        {
            cx.emit(MarkdownPreviewEvent::ShowSource(offset));
        }
    }

    fn scroll_by(&self, distance: Pixels, cx: &mut Context<Self>) {
        self.view.update(cx, |view, cx| {
            view.list_state().scroll_by(distance);
            cx.notify();
        });
    }

    fn page(&self, cx: &App) -> Pixels {
        self.view.read(cx).bounds().size.height * PAGE_FRACTION
    }

    #[cfg(test)]
    pub(crate) fn view(&self) -> &Entity<TextViewState> {
        &self.view
    }
}

impl Render for MarkdownPreview {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (clicked, images) = (cx.entity().downgrade(), self.images.clone());
        let base = self.base.clone();
        div()
            .id("markdown-preview")
            .test_support()
            .key_context(CONTEXT)
            .size_full()
            .bg(colors::markdown_background())
            .text_color(colors::markdown_foreground())
            .font_family(FONT_FAMILY)
            .text_size(FONT_SIZE)
            .line_height(LINE_HEIGHT)
            .on_action(cx.listener(|this, _: &LineUp, _, cx| this.scroll_by(-LINE_STEP, cx)))
            .on_action(cx.listener(|this, _: &LineDown, _, cx| this.scroll_by(LINE_STEP, cx)))
            .on_action(cx.listener(|this, _: &PageUp, _, cx| this.scroll_by(-this.page(cx), cx)))
            .on_action(cx.listener(|this, _: &PageDown, _, cx| this.scroll_by(this.page(cx), cx)))
            .on_action(cx.listener(|this, _: &ScrollToStart, _, cx| {
                this.view.update(cx, |view, cx| {
                    view.list_state().scroll_to(ListOffset::default());
                    cx.notify();
                })
            }))
            .on_action(cx.listener(|this, _: &ScrollToEnd, _, cx| {
                this.view.update(cx, |view, cx| {
                    view.list_state().scroll_to_end();
                    cx.notify();
                })
            }))
            .capture_any_mouse_down(cx.listener(|this, event: &MouseDownEvent, _, _| {
                if event.click_count == 1 {
                    this.link_clicked = false;
                }
            }))
            .on_click(cx.listener(|this, event, _, cx| this.clicked(event, cx)))
            .child(
                TextView::new(&self.view)
                    .scrollable(true)
                    .style(style(cx))
                    .markdown_extensions(EXTENSIONS.clone())
                    .shared_code_block_highlighter(code_highlighter())
                    .image_source(move |address| images.source(address, &base))
                    .on_link_click(move |link, event, _, cx| {
                        if !matches!(event, ClickEvent::Mouse(click) if click.up.button != MouseButton::Left) {
                            let clicked = clicked.update(cx, |this, cx| this.click_link(link, cx));
                            if let Err(error) = clicked {
                                log::warn!("a link was clicked in a closed preview: {error:#}");
                            }
                        }
                    }),
            )
    }
}

/// Front matter is read as such and not shown, and a line break in a paragraph
/// breaks the line, as Markdown Preview Enhanced has it
/// (`breakOnSingleNewLine`). One for all previews: equal ones made anew would parse a text again.
static EXTENSIONS: LazyLock<MarkdownExtensions> = LazyLock::new(|| {
    const FRONT_MATTER: &str = "front-matter";
    MarkdownExtensions::default()
        .frontmatter()
        .line_breaks()
        .block_parser(|node, _| matches!(node, Node::Yaml(_)).then(|| MarkdownNode::new(FRONT_MATTER, ())))
        .block_renderer(FRONT_MATTER, |_, _, _| div())
});

/// The images a preview has shown, for showing them again from the cache and
/// reading them anew the next time a preview opens.
#[derive(Clone, Default)]
struct Images(Arc<Mutex<ShownImages>>);

#[derive(Default)]
struct ShownImages {
    files: HashMap<SharedUri, Arc<Path>>,
    /// `data:` addresses, decoded; `None` for one that holds no image.
    embedded: HashMap<SharedUri, Option<Arc<Image>>>,
}

impl Images {
    /// Where the image at `address` is read from: the disk, or the address
    /// itself. Anything else fails at once, so that nothing is asked of the
    /// network, and the image's alternative text shows.
    fn source(&self, address: &SharedUri, base: &LinkBase) -> ImageSource {
        let Ok(mut shown) = self.0.lock() else {
            return unavailable();
        };
        if let Some(file) = shown.files.get(address) {
            return file.clone().into();
        }
        if address.starts_with("data:") {
            let image = shown.embedded.entry(address.clone()).or_insert_with(|| data_url_image(address));
            return image.clone().map_or_else(unavailable, ImageSource::Image);
        }
        match base.image(address) {
            Some(file) => {
                let file: Arc<Path> = file.into();
                shown.files.insert(address.clone(), file.clone());
                file.into()
            }
            None => unavailable(),
        }
    }

    fn forget(&self, cx: &mut App) {
        let Ok(shown) = self.0.lock() else {
            return;
        };
        for file in shown.files.values() {
            ImageSource::from(file.clone()).remove_asset(cx);
        }
    }
}

fn unavailable() -> ImageSource {
    ImageSource::Custom(Arc::new(|_, _| Some(Err(ImageCacheError::Asset("not shown in a preview".into())))))
}

/// The part of `old` that is different in `new`, and its length there.
fn changed_part(old: &str, new: &str) -> (Range<usize>, usize) {
    let (old, new) = (old.as_bytes(), new.as_bytes());
    let start = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let rest = old.len().min(new.len()) - start;
    let end = old.iter().rev().zip(new.iter().rev()).take(rest).take_while(|(a, b)| a == b).count();
    (start..old.len() - end, new.len() - end - start)
}

/// Where `offset` is after the parts at `moves`, in order, got their new
/// lengths. Text put in right before it moves it.
fn moved(moves: &[(Range<usize>, usize)], offset: usize) -> usize {
    let mut moved = offset;
    for (range, len) in moves {
        if offset >= range.end {
            moved = moved + len - range.len();
        } else {
            let into = offset.saturating_sub(range.start);
            return if into == 0 { moved } else { moved - into + into.min(*len) };
        }
    }
    moved
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    #[test]
    fn a_place_moves_with_the_text_before_it() {
        let moves = [(10..10, 5), (20..30, 2)];
        assert_eq!(moved(&moves, 9), 9);
        assert_eq!(moved(&moves, 10), 15);
        assert_eq!(moved(&moves, 19), 24);
        assert_eq!(moved(&moves, 20), 25);
        // Within replaced text, as far in as the new text reaches.
        assert_eq!(moved(&moves, 21), 26);
        assert_eq!(moved(&moves, 28), 27);
        assert_eq!(moved(&moves, 30), 27);
        assert_eq!(moved(&moves, 100), 97);
    }

    #[test]
    fn the_changed_part_is_what_is_not_shared() {
        assert_eq!(changed_part("abc", "abc"), (3..3, 0));
        assert_eq!(changed_part("abc", "abcd"), (3..3, 1));
        assert_eq!(changed_part("abc", "xabc"), (0..0, 1));
        assert_eq!(changed_part("abc", "ac"), (1..2, 0));
        assert_eq!(changed_part("aaa", "aaaa"), (3..3, 1));
        assert_eq!(changed_part("one two", "one 2 two"), (4..4, 2));
    }
}
