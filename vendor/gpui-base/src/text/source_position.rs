//! Where a scrollable text view is in its source: which source text is at the
//! top or under the pointer, and scrolling to a place given in the source.
//!
//! A position is a byte offset into the source. Inside a block it is found by
//! its line, as if the block's lines were equally high, so it is exact at the
//! start of a block and an estimate within a long one.

use std::ops::Range;

use gpui::{Context, ListOffset, Pixels, Point, Window, px};

use super::{
    TextViewState,
    document::ParsedDocument,
    node::{BlockNode, Span},
};

/// A place to scroll to, in the text of `revision` or later.
struct Request {
    revision: usize,
    target: Target,
}

#[derive(Clone, Copy)]
enum Target {
    /// The very start, with the room above the first block.
    Start,
    /// The line of this source offset.
    Line(usize),
    /// This far below the top of the block at this source offset.
    Within(usize, Pixels),
}

/// Maps an offset in the source before an update to the source after it.
type MapOffset = Box<dyn Fn(usize) -> usize>;

/// The scrolling by source position of a [`TextViewState`].
#[derive(Default)]
pub(super) struct SourceScroll {
    request: Option<Request>,
    /// The offset maps of the updates that are not committed yet, with the
    /// revision of each.
    maps: Vec<(usize, MapOffset)>,
    /// A request was carried out and the list is laid out with it next.
    landing: bool,
    /// Where the last request left the list, until something else scrolls it.
    landed: Option<(usize, Pixels)>,
}

impl TextViewState {
    /// Replaces the text like [`Self::set_text`], keeping what is at the top
    /// of a scrollable view where it is: the block there is found again by
    /// its place in the source, which `map` carries over to the new text.
    pub fn update_text(
        &mut self,
        text: &str,
        map: impl Fn(usize) -> usize + 'static,
        cx: &mut Context<Self>,
    ) {
        let revision = self.revision;
        // Before the update: a short text is committed within `set_text`.
        self.source_scroll.maps.push((revision + 1, Box::new(map)));
        self.set_text(text, cx);
        if self.revision == revision {
            self.source_scroll.maps.pop();
        }
    }

    /// Scrolls the line of the source offset `offset` to the top of a
    /// scrollable view. While a text set before is still being parsed, this
    /// waits for it.
    pub fn scroll_to_source(&mut self, offset: usize, cx: &mut Context<Self>) {
        self.source_scroll.request = Some(Request {
            revision: self.revision,
            target: Target::Line(offset),
        });
        cx.notify();
    }

    /// Whether the text last set is still being parsed, so that the view shows
    /// the one before it.
    pub fn is_parsing(&self) -> bool {
        self.committed_revision < self.revision
    }

    /// Whether the view has been scrolled away from where the last
    /// [`Self::scroll_to_source`] left it.
    pub fn scrolled_from_source(&self) -> bool {
        let top = self.list_state.logical_scroll_top();
        self.source_scroll.request.is_none()
            && !self.source_scroll.landing
            && self.source_scroll.landed != Some((top.item_ix, top.offset_in_item))
    }

    /// The source offset of the line at the top of a scrollable view, `None`
    /// when there is nothing in it.
    pub fn source_offset_at_top(&self) -> Option<usize> {
        let top = self.list_state.logical_scroll_top();
        self.source_offset_within(top.item_ix, top.offset_in_item)
    }

    /// The source offset of the line at `position`, in window coordinates.
    pub fn source_offset_at(&self, position: Point<Pixels>) -> Option<usize> {
        let count = self.parsed_content.document.blocks.len();
        let mut ix = self.list_state.logical_scroll_top().item_ix;
        while ix < count {
            let Some(bounds) = self.list_state.bounds_for_item(ix) else {
                break;
            };
            if position.y < bounds.bottom() || ix + 1 == count {
                return self.source_offset_within(ix, position.y - bounds.top());
            }
            ix += 1;
        }
        None
    }

    /// The headings in the order they are in the document, each with its
    /// rendered text, images by their alternative text, and its range in the
    /// source.
    pub fn headings(&self) -> Vec<(String, Range<usize>)> {
        fn collect(blocks: &[BlockNode], headings: &mut Vec<(String, Range<usize>)>) {
            for block in blocks {
                match block {
                    BlockNode::Heading {
                        children,
                        span: Some(span),
                        ..
                    } => headings.push((
                        children
                            .children()
                            .iter()
                            .map(|inline| match inline.image.as_ref() {
                                Some(image) => image.alt.as_deref().unwrap_or_default(),
                                None => inline.text(),
                            })
                            .collect(),
                        span.start..span.end,
                    )),
                    BlockNode::Root { children, .. }
                    | BlockNode::Blockquote { children, .. }
                    | BlockNode::Surface { children, .. }
                    | BlockNode::List { children, .. }
                    | BlockNode::ListItem { children, .. } => collect(children, headings),
                    _ => {}
                }
            }
        }
        let mut headings = Vec::new();
        collect(&self.parsed_content.document.blocks, &mut headings);
        headings
    }

    /// The document of `revision` is about to replace the current one: notes
    /// where to scroll in it when updates are to keep the position.
    pub(super) fn carry_source_scroll(&mut self, revision: usize) {
        let taken = self
            .source_scroll
            .maps
            .iter()
            .take_while(|(at, _)| *at <= revision)
            .count();
        if taken == 0 {
            return;
        }
        let scrolled = self.scrolled_from_source();
        let (since, target) = match &self.source_scroll.request {
            Some(request) => (request.revision, request.target),
            None => (0, self.top_target()),
        };
        let target = self
            .source_scroll
            .maps
            .drain(..taken)
            // A request made after an update is already in its text.
            .filter(|(at, _)| *at > since)
            .fold(target, |target, (_, map)| match target {
                Target::Start => Target::Start,
                Target::Line(offset) => Target::Line(map(offset)),
                Target::Within(offset, distance) => Target::Within(map(offset), distance),
            });
        self.source_scroll.request = Some(Request {
            revision: revision.max(since),
            target,
        });
        if scrolled {
            self.source_scroll.landed = None;
        }
    }

    /// What is at the top now, to find again in another text.
    fn top_target(&self) -> Target {
        let top = self.list_state.logical_scroll_top();
        let document = &self.parsed_content.document;
        match document.blocks.get(top.item_ix).and_then(BlockNode::span) {
            Some(span) if (top.item_ix, top.offset_in_item) != (0, px(0.)) => {
                Target::Within(span.start, top.offset_in_item - self.room_above(top.item_ix))
            }
            _ => Target::Start,
        }
    }

    /// Carries out the request, once the text it is for is there. Called
    /// after the list was told about the current blocks.
    pub(super) fn apply_source_scroll(&mut self, window: &mut Window) {
        let Some(request) = &self.source_scroll.request else {
            return;
        };
        if request.revision > self.committed_revision {
            return;
        }
        let keep_landed = self.source_scroll.landed.is_some()
            || matches!(request.target, Target::Line(_));
        let document = &self.parsed_content.document;
        let scroll_to = |item_ix, offset_in_item| {
            self.list_state.scroll_to(ListOffset {
                item_ix,
                offset_in_item,
            });
        };
        // The room to scroll beyond the end follows from the height of the
        // viewport. Until the first layout there is none, and the list would
        // stop short of a place near the end.
        let unmeasured = self.laid_out_height <= px(0.);
        let (ix, offset) = match request.target {
            _ if document.blocks.is_empty() => (0, px(0.)),
            Target::Start => (0, px(0.)),
            Target::Within(offset, distance) => {
                let ix = block_at(document, offset);
                (ix, (self.room_above(ix) + distance).max(px(0.)))
            }
            Target::Line(offset) => {
                let ix = block_at(document, offset);
                let fraction = document.blocks[ix]
                    .span()
                    .map_or(0., |span| line_fraction(&document.source, span, offset));
                if fraction == 0. {
                    // The first line of the document brings the room above it.
                    let room = if ix == 0 { px(0.) } else { self.room_above(ix) };
                    (ix, room)
                } else {
                    let room = self.room_above(ix);
                    scroll_to(ix, room);
                    let Some(bounds) = self.list_state.bounds_for_item(ix) else {
                        // Its height is known once it is laid out.
                        window.request_animation_frame();
                        return;
                    };
                    let height = bounds.size.height - room - self.room_below(ix);
                    (ix, room + height * fraction)
                }
            }
        };
        scroll_to(ix, offset);
        if unmeasured {
            window.request_animation_frame();
            return;
        }
        self.source_scroll.request = None;
        self.source_scroll.landing = keep_landed;
    }

    /// The list was laid out.
    pub(super) fn land_source_scroll(&mut self) {
        if std::mem::take(&mut self.source_scroll.landing) {
            let top = self.list_state.logical_scroll_top();
            self.source_scroll.landed = Some((top.item_ix, top.offset_in_item));
        }
    }

    fn source_offset_within(&self, ix: usize, offset_in_item: Pixels) -> Option<usize> {
        let document = &self.parsed_content.document;
        let span = document.blocks.get(ix)?.span()?;
        let room = self.room_above(ix);
        let height = self
            .list_state
            .bounds_for_item(ix)
            .map_or(px(0.), |bounds| {
                bounds.size.height - room - self.room_below(ix)
            });
        // Half a pixel makes up for the rounding to device pixels.
        let distance = offset_in_item - room + px(0.5);
        let fraction = if height > px(0.) && distance > px(0.) {
            distance / height
        } else {
            0.
        };
        Some(offset_at_fraction(&document.source, span, fraction))
    }

    /// The part of a block's row above and below the block.
    fn room_above(&self, ix: usize) -> Pixels {
        self.text_view_style
            .document_layout()
            .map_or(px(0.), |layout| {
                layout.room_above(&self.parsed_content.document.blocks, ix)
            })
    }

    fn room_below(&self, ix: usize) -> Pixels {
        self.text_view_style
            .document_layout()
            .map_or(px(0.), |layout| {
                layout.room_below(
                    &self.parsed_content.document.blocks,
                    ix,
                    self.laid_out_height,
                )
            })
    }
}

/// The block `offset` is in. Between two blocks it is the next one.
fn block_at(document: &ParsedDocument, offset: usize) -> usize {
    let blocks = &document.blocks;
    let starts = blocks
        .iter()
        .enumerate()
        .filter_map(|(ix, block)| Some((ix, block.span()?)));
    let mut found = 0;
    for (ix, span) in starts {
        if span.start > offset {
            return if offset >= blocks[found].span().map_or(0, |span| span.end) {
                ix
            } else {
                found
            };
        }
        found = ix;
    }
    found
}

fn block_source(source: &str, span: Span) -> &str {
    source
        .get(span.start..span.end)
        .unwrap_or_default()
        .trim_end_matches('\n')
}

/// How far down the block the line of `offset` starts, from 0 to 1.
fn line_fraction(source: &str, span: Span, offset: usize) -> f32 {
    let block = block_source(source, span).as_bytes();
    let newlines = |bytes: &[u8]| bytes.iter().filter(|byte| **byte == b'\n').count();
    let before = offset.saturating_sub(span.start).min(block.len());
    newlines(&block[..before]) as f32 / (newlines(block) + 1) as f32
}

/// The start of the line `fraction` of the way down the block.
fn offset_at_fraction(source: &str, span: Span, fraction: f32) -> usize {
    let block = block_source(source, span);
    let lines = block.split('\n').count();
    let line = ((fraction * lines as f32) as usize).min(lines - 1);
    let before: usize = block
        .split('\n')
        .take(line)
        .map(|line| line.len() + 1)
        .sum();
    span.start + before
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use gpui::{
        AppContext as _, Entity, IntoElement, ParentElement as _, Render, Styled as _,
        TestAppContext, VisualTestContext, div, point,
    };

    use super::*;
    use crate::text::{DocumentLayout, TextView, TextViewStyle};

    struct Root {
        state: Entity<TextViewState>,
    }

    impl Render for Root {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().w(px(400.)).h(px(200.)).line_height(px(20.)).child(
                TextView::new(&self.state)
                    .scrollable(true)
                    .image_source(|_| {
                        gpui::ImageSource::Custom(Arc::new(|_, _| {
                            Some(Err(gpui::ImageCacheError::Asset("no image".into())))
                        }))
                    })
                    .style(TextViewStyle::default().with_document_layout(DocumentLayout {
                        padding_top: px(14.),
                        scroll_beyond_end: Some(px(20.)),
                        heading_margins: [(px(24.), px(16.)); 6],
                        paragraph_margin: px(16.),
                        code_block_margin: px(14.),
                        ..Default::default()
                    })),
            )
        }
    }

    fn window<'a>(
        markdown: &str,
        lazy: bool,
        cx: &'a mut TestAppContext,
    ) -> (Entity<TextViewState>, &'a mut VisualTestContext) {
        cx.update(crate::init);
        let (root, cx) = cx.add_window_view(|_, cx| Root {
            state: cx.new(|cx| {
                let state = TextViewState::markdown(markdown, cx);
                if lazy { state.lazily_measured() } else { state }
            }),
        });
        cx.run_until_parked();
        let state = root.read_with(cx, |root, _| root.state.clone());
        draw(cx);
        (state, cx)
    }

    fn draw(cx: &mut VisualTestContext) {
        for _ in 0..4 {
            cx.run_until_parked();
            cx.update(|window, cx| {
                window.simulate_next_frame(cx);
                window.draw(cx).clear(cx)
            });
        }
    }

    fn sections(count: usize) -> String {
        (0..count)
            .map(|ix| format!("## Section {ix}\n\nText of section {ix}.\n\n"))
            .collect()
    }

    fn scroll_to(state: &Entity<TextViewState>, offset: usize, cx: &mut VisualTestContext) {
        state.update(cx, |state, cx| state.scroll_to_source(offset, cx));
        draw(cx);
    }

    fn at_top(state: &Entity<TextViewState>, cx: &mut VisualTestContext) -> usize {
        state.read_with(cx, |state, _| state.source_offset_at_top().unwrap())
    }

    fn top(state: &Entity<TextViewState>, cx: &mut VisualTestContext) -> (usize, Pixels) {
        state.read_with(cx, |state, _| {
            let top = state.list_state.logical_scroll_top();
            (top.item_ix, top.offset_in_item)
        })
    }

    #[gpui::test]
    fn a_block_start_is_scrolled_to_the_top(cx: &mut TestAppContext) {
        for lazy in [false, true] {
            let text = sections(100);
            let (state, cx) = window(&text, lazy, cx);
            for needle in ["## Section 50", "Text of section 7.", "## Section 99"] {
                let offset = text.find(needle).unwrap();
                scroll_to(&state, offset, cx);
                assert_eq!(at_top(&state, cx), offset, "{needle}, lazy: {lazy}");
                state.read_with(cx, |state, _| {
                    assert!(!state.scrolled_from_source());
                    // Not the margin above it.
                    let ix = state.list_state.logical_scroll_top().item_ix;
                    let row = state.list_state.bounds_for_item(ix).unwrap();
                    assert_eq!(row.top() + state.room_above(ix), state.bounds().top());
                });
            }
            // A blank line belongs to the block after it.
            let blank = text.find("\n\nText of section 20.").unwrap() + 1;
            scroll_to(&state, blank, cx);
            assert_eq!(at_top(&state, cx), blank + 1);
        }
    }

    #[gpui::test]
    fn a_line_within_a_long_block_is_found_by_its_share(cx: &mut TestAppContext) {
        let code: String = (0..60).map(|ix| format!("line {ix}\n")).collect();
        let text = format!("intro\n\n```\n{code}```\n\nend\n");
        for lazy in [false, true] {
            let (state, cx) = window(&text, lazy, cx);
            for line in ["line 30\n", "line 59\n", "```\nline 0\n"] {
                let offset = text.find(line).unwrap();
                scroll_to(&state, offset, cx);
                assert_eq!(at_top(&state, cx), offset, "{line:?}, lazy: {lazy}");
            }
        }
    }

    #[gpui::test]
    fn offsets_outside_the_text_stay_in_it(cx: &mut TestAppContext) {
        let (state, view) = window("", false, cx);
        scroll_to(&state, 0, view);
        state.read_with(view, |state, _| {
            assert_eq!(state.source_offset_at_top(), None);
            assert_eq!(state.source_offset_at(point(px(5.), px(5.))), None);
        });

        let text = sections(30);
        let (state, view) = window(&text, false, cx);
        scroll_to(&state, text.len() + 100, view);
        assert_eq!(at_top(&state, view), text.find("Text of section 29.").unwrap());
        // The first line brings the room above the document.
        scroll_to(&state, 0, view);
        assert_eq!(top(&state, view), (0, px(0.)));
    }

    #[gpui::test]
    fn the_place_under_a_point_is_its_block(cx: &mut TestAppContext) {
        let text = "# Title\n\none\ntwo\n\n```\na\nb\n```\n";
        let (state, cx) = window(text, false, cx);
        let at = |ix: usize, share: f32, cx: &mut VisualTestContext| {
            state.read_with(cx, |state, _| {
                let row = state.list_state.bounds_for_item(ix).unwrap();
                let top = row.top() + state.room_above(ix);
                let height = row.bottom() - state.room_below(ix) - top;
                state.source_offset_at(point(px(20.), top + height * share))
            })
        };
        assert_eq!(at(0, 0.5, cx), Some(0));
        assert_eq!(at(1, 0.2, cx), text.find("one"));
        assert_eq!(at(1, 0.8, cx), text.find("two"));
        assert_eq!(at(2, 0.9, cx), text.rfind("```"));
        // In the empty room below the document.
        assert_eq!(at(2, 1.5, cx), text.rfind("```"));
    }

    #[gpui::test]
    fn a_request_waits_for_the_text_being_parsed(cx: &mut TestAppContext) {
        let (state, cx) = window("short", false, cx);
        let text = sections(1000);
        let offset = text.find("## Section 700").unwrap();
        state.update(cx, |state, cx| {
            state.set_text(&text, cx);
            assert!(state.committed_revision < state.revision);
            state.scroll_to_source(offset, cx);
        });
        draw(cx);
        assert_eq!(at_top(&state, cx), offset);
    }

    #[gpui::test]
    fn an_update_keeps_what_is_at_the_top(cx: &mut TestAppContext) {
        // Short texts are parsed at once, long ones in the background.
        for count in [40, 1000] {
            let text = sections(count);
            let (state, cx) = window(&text, false, cx);
            scroll_to(&state, text.find("## Section 20").unwrap(), cx);
            state.read_with(cx, |state, _| state.list_state.scroll_by(px(7.)));
            draw(cx);
            let (ix, offset) = top(&state, cx);

            // Appended: nothing above moves.
            let appended = format!("{text}## More\n\nmore\n");
            state.update(cx, |state, cx| state.update_text(&appended, |at| at, cx));
            draw(cx);
            assert_eq!(top(&state, cx), (ix, offset));

            // Inserted above: the same block, two further down.
            let added = "## New\n\nnew\n\n";
            let inserted = format!("{added}{appended}");
            state.update(cx, |state, cx| {
                state.update_text(&inserted, |at| at + added.len(), cx)
            });
            draw(cx);
            assert_eq!(top(&state, cx), (ix + 2, offset));
            state.read_with(cx, |state, _| assert!(state.scrolled_from_source()));
        }
    }

    #[gpui::test]
    fn an_update_keeps_a_view_that_was_not_scrolled_unscrolled(cx: &mut TestAppContext) {
        let text = sections(40);
        let (state, cx) = window(&text, false, cx);
        scroll_to(&state, 0, cx);
        state.update(cx, |state, cx| {
            state.update_text(&format!("new\n\n{text}"), |at| at + 5, cx)
        });
        draw(cx);
        // The start stays the start.
        assert_eq!(top(&state, cx), (0, px(0.)));
        state.read_with(cx, |state, _| assert!(!state.scrolled_from_source()));

        state.read_with(cx, |state, _| state.list_state.scroll_by(px(100.)));
        draw(cx);
        state.read_with(cx, |state, _| assert!(state.scrolled_from_source()));
    }

    #[gpui::test]
    fn a_lazily_measured_view_lays_out_only_what_is_near(cx: &mut TestAppContext) {
        let text = sections(2000);
        let (state, cx) = window(&text, true, cx);
        state.read_with(cx, |state, _| {
            assert!(state.list_state.bounds_for_item(1).is_some());
            assert!(state.list_state.bounds_for_item(1000).is_none());
            // The scrollbar still covers the whole document.
            assert!(state.list_state.max_offset_for_scrollbar().y > px(20_000.));
        });
    }

    #[gpui::test]
    fn headings_are_listed_with_their_text_and_place(cx: &mut TestAppContext) {
        let text = "# The `code` [link](x) ![image](y)\n\n> ## Quoted\n\n- # Listed\n\nplain\n";
        let (state, cx) = window(text, false, cx);
        let headings = state.read_with(cx, |state, _| state.headings());
        let names: Vec<_> = headings.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(names, ["The code link image", "Quoted", "Listed"]);
        assert_eq!(headings[1].1.start, text.find("## Quoted").unwrap());
    }

    /// An image that cannot be loaded takes the room of its alternative text.
    #[gpui::test]
    fn a_failed_image_is_its_alternative_text(cx: &mut TestAppContext) {
        let height = |markdown: &str, cx: &mut TestAppContext| {
            let (state, cx) = window(markdown, false, cx);
            state.read_with(cx, |state, _| {
                let row = state.list_state.bounds_for_item(0).unwrap();
                row.size.height - state.room_above(0) - state.room_below(0)
            })
        };
        assert_eq!(height("![alt text](a.png)", cx), px(20.));
        assert_eq!(height("![](a.png)", cx), px(0.));
        // Long enough to wrap, so it is measured as text.
        let long = "word ".repeat(60);
        assert!(height(&format!("![{long}](a.png)"), cx) > px(20.));
    }
}
