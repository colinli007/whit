//! Lays a text view's blocks out the way a browser lays out an HTML page:
//! adjacent vertical margins collapse, list markers hang in the indent, and a
//! table is as wide as its content.
//!
//! The default layout spaces blocks by a gap that depends on what they are
//! next to, with sizes proportional to the body text. A view that has to look
//! like a page drawn from a style sheet sets [`DocumentLayout`] instead, with
//! the lengths of that style sheet.

use gpui::{
    AnyElement, App, Div, FontWeight, InteractiveElement as _, IntoElement as _, ParentElement as _,
    Pixels, StatefulInteractiveElement as _, Styled as _, Window, div,
    prelude::FluentBuilder as _, px, relative,
};

use super::{
    TaskToggleEvent,
    document::NodeRenderOptions,
    node::{BlockNode, NodeContext, task_checkbox},
    stream_fade::TextLeafKey,
    utils::ordered_list_ordinal,
};
use crate::StyledExt as _;

/// The lengths of a page's style sheet, set with
/// [`TextViewStyle::with_document_layout`](super::TextViewStyle::with_document_layout).
///
/// Margins are vertical and collapse as in CSS: between two blocks there is
/// the larger of the lower margin of the first and the upper margin of the
/// second, and a container without padding of its own hands its first and
/// last child's margin on to the blocks around it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DocumentLayout {
    /// Room above the first block.
    pub padding_top: Pixels,
    /// Room on either side of the blocks. It scrolls with them and takes the
    /// wheel, unlike a padding of the view.
    pub padding_x: Pixels,
    /// Lets a scrollable view scroll on until only this much of the
    /// document's end is left in it.
    pub scroll_beyond_end: Option<Pixels>,
    /// The margins above and below headings of level 1 to 6.
    pub heading_margins: [(Pixels, Pixels); 6],
    /// The margin below a paragraph.
    pub paragraph_margin: Pixels,
    /// The margin below a list. In a list's items, paragraphs and further lists
    /// have none.
    pub list_margin: Pixels,
    /// How far a list's text is set in. The markers hang in this room.
    pub list_indent: Pixels,
    /// The margin below a block quote.
    pub blockquote_margin: Pixels,
    /// The margins above and below a table.
    pub table_margins: (Pixels, Pixels),
    /// Draws lines between a table's columns, not only between its rows.
    pub table_column_lines: bool,
    /// The margin below a code block.
    pub code_block_margin: Pixels,
    /// The margin above and below a horizontal rule.
    pub rule_margin: Pixels,
    /// How thick a horizontal rule is.
    pub rule_height: Pixels,
}

/// A block's margins, its children's collapsed into them.
#[derive(Clone, Copy, Default)]
struct Margins {
    top: Pixels,
    bottom: Pixels,
}

impl DocumentLayout {
    /// The room between the top-level block at `ix` and the one before it.
    pub(super) fn gap_above(&self, blocks: &[BlockNode], ix: usize) -> Pixels {
        self.gap(blocks, ix, false)
    }

    /// The room above `siblings[ix]`, which are in a list's item or not.
    fn gap(&self, siblings: &[BlockNode], ix: usize, in_list: bool) -> Pixels {
        if siblings[ix].draws_nothing() {
            return px(0.);
        }
        let top = self.margins(&siblings[ix], in_list).top;
        (0..ix)
            .rev()
            .find(|ix| !siblings[*ix].draws_nothing())
            .map_or(top, |prev| {
                top.max(self.margins(&siblings[prev], in_list).bottom)
            })
    }

    fn margins(&self, block: &BlockNode, in_list: bool) -> Margins {
        let below = |bottom| Margins {
            top: px(0.),
            bottom,
        };
        match block {
            BlockNode::Heading { level, .. } => {
                let (top, bottom) = self.heading_margins[(*level as usize).clamp(1, 6) - 1];
                Margins { top, bottom }
            }
            BlockNode::Paragraph(_) if in_list => Margins::default(),
            BlockNode::Paragraph(_) => below(self.paragraph_margin),
            BlockNode::List { children, .. } => {
                let inner = self.collapsed(children, false);
                Margins {
                    top: inner.top,
                    bottom: if in_list {
                        inner.bottom
                    } else {
                        inner.bottom.max(self.list_margin)
                    },
                }
            }
            BlockNode::ListItem { children, .. } => self.collapsed(children, true),
            BlockNode::Root { children, .. } | BlockNode::Surface { children, .. } => {
                self.collapsed(children, false)
            }
            BlockNode::Blockquote { .. } => below(self.blockquote_margin),
            BlockNode::CodeBlock(_) => below(self.code_block_margin),
            BlockNode::Table(_) => Margins {
                top: self.table_margins.0,
                bottom: self.table_margins.1,
            },
            BlockNode::HorizontalRule { .. } => Margins {
                top: self.rule_margin,
                bottom: self.rule_margin,
            },
            BlockNode::Custom { .. }
            | BlockNode::Break { .. }
            | BlockNode::Definition { .. }
            | BlockNode::Unknown => Margins::default(),
        }
    }

    /// The margins a container takes over from its first and last child.
    fn collapsed(&self, children: &[BlockNode], in_list: bool) -> Margins {
        let visible = |ix: &usize| !children[*ix].draws_nothing();
        Margins {
            top: (0..children.len())
                .find(visible)
                .map_or(px(0.), |ix| self.margins(&children[ix], in_list).top),
            bottom: (0..children.len())
                .rev()
                .find(visible)
                .map_or(px(0.), |ix| self.margins(&children[ix], in_list).bottom),
        }
    }

    /// Renders the top-level block at `ix`, its row reaching up to the block
    /// before it. `viewport_height` is the height it scrolls in.
    pub(super) fn render_row(
        &self,
        blocks: &[BlockNode],
        ix: usize,
        viewport_height: Pixels,
        node_cx: &NodeContext,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        div()
            .w_full()
            .min_w_0()
            .pt(self.room_above(blocks, ix))
            .pb(self.room_below(blocks, ix, viewport_height))
            .child(self.render_block(&blocks[ix], ix, 0, node_cx, window, cx))
            .into_any_element()
    }

    /// The part of the row of `blocks[ix]` above the block itself.
    pub(super) fn room_above(&self, blocks: &[BlockNode], ix: usize) -> Pixels {
        let padding = if ix == 0 { self.padding_top } else { px(0.) };
        padding + self.gap_above(blocks, ix)
    }

    /// The part of the row of `blocks[ix]` below the block itself.
    pub(super) fn room_below(
        &self,
        blocks: &[BlockNode],
        ix: usize,
        viewport_height: Pixels,
    ) -> Pixels {
        if ix + 1 < blocks.len() {
            return px(0.);
        }
        self.scroll_beyond_end
            .map_or(px(0.), |rest| viewport_height - rest)
            .max(self.margins(&blocks[ix], false).bottom)
    }

    /// Renders blocks below each other, their margins collapsed.
    fn render_flow(
        &self,
        blocks: &[BlockNode],
        in_list: bool,
        depth: usize,
        node_cx: &NodeContext,
        window: &mut Window,
        cx: &mut App,
    ) -> Vec<Div> {
        let first = blocks.iter().position(|block| !block.draws_nothing());
        (first.unwrap_or(blocks.len())..blocks.len())
            .filter(|ix| !blocks[*ix].draws_nothing())
            .map(|ix| {
                let gap = if Some(ix) == first {
                    // Handed on to the container.
                    px(0.)
                } else {
                    self.gap(blocks, ix, in_list)
                };
                div()
                    .w_full()
                    .min_w_0()
                    .pt(gap)
                    .child(self.render_block(&blocks[ix], ix, depth, node_cx, window, cx))
            })
            .collect()
    }

    /// Renders a block without its margins. `depth` is how many lists it is in.
    fn render_block(
        &self,
        block: &BlockNode,
        ix: usize,
        depth: usize,
        node_cx: &NodeContext,
        window: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let style = &node_cx.style;
        match block {
            BlockNode::Root { children, .. } | BlockNode::Surface { children, .. } => div()
                .w_full()
                .min_w_0()
                .children(self.render_flow(children, false, depth, node_cx, window, cx))
                .into_any_element(),
            BlockNode::Heading {
                level,
                children,
                span,
            } => div()
                .w_full()
                .min_w_0()
                .whitespace_normal()
                .font_weight(FontWeight::SEMIBOLD)
                .refine_style(&style.heading(*level))
                .child(children.render(
                    span.map(|span| TextLeafKey::block(span.start)),
                    node_cx,
                    window,
                    cx,
                ))
                .into_any_element(),
            BlockNode::Blockquote { children, .. } => {
                // A table measures its text while rendering, before the quote
                // applies its text style.
                let text = style.blockquote_style().text.clone();
                let children = window.with_text_style(Some(text), |window| {
                    self.render_flow(children, false, depth, node_cx, window, cx)
                });
                div()
                    .w_full()
                    .min_w_0()
                    .refine_style(style.blockquote_style())
                    .children(children)
                    .into_any_element()
            }
            BlockNode::List {
                children,
                ordered,
                start,
                ..
            } => {
                let mut items = Vec::with_capacity(children.len());
                let mut ordinal = 0;
                for (ix, item) in children.iter().enumerate() {
                    if !item.is_list_item() {
                        continue;
                    }
                    let marker = if *ordered {
                        Marker::Ordinal(ordered_list_ordinal(*start, ordinal))
                    } else {
                        Marker::Bullet(depth)
                    };
                    ordinal += 1;
                    let gap = if ordinal == 1 {
                        px(0.)
                    } else {
                        self.gap(children, ix, false)
                    };
                    items.push(div().w_full().min_w_0().pt(gap).child(
                        self.render_list_item(item, marker, depth + 1, node_cx, window, cx),
                    ));
                }
                div()
                    .w_full()
                    .min_w_0()
                    .pl(self.list_indent)
                    .children(items)
                    .into_any_element()
            }
            BlockNode::HorizontalRule { .. } => div()
                .w_full()
                .h(self.rule_height)
                .bg(style.border())
                .into_any_element(),
            block => block.render_block(
                NodeRenderOptions {
                    ix,
                    // Its margin is drawn by the flow.
                    is_last: true,
                    is_first: true,
                    ..Default::default()
                },
                node_cx,
                window,
                cx,
            ),
        }
    }

    fn render_list_item(
        &self,
        item: &BlockNode,
        marker: Marker,
        depth: usize,
        node_cx: &NodeContext,
        window: &mut Window,
        cx: &mut App,
    ) -> Div {
        let BlockNode::ListItem {
            children,
            checked,
            task_marker,
            span,
            ..
        } = item
        else {
            return div();
        };
        let marker = match checked {
            Some(checked) => {
                let checkbox = task_checkbox(*checked, &node_cx.style);
                let toggle = node_cx
                    .task_toggle_handler
                    .clone()
                    .zip(*span)
                    .zip(*task_marker);
                div()
                    .h(window.line_height())
                    .flex()
                    .items_center()
                    .pr(px(7.))
                    .child(match toggle {
                        Some(((handler, item), marker)) => {
                            let event = TaskToggleEvent::new(
                                !checked,
                                item.start..item.end,
                                marker.start..marker.end,
                            );
                            checkbox
                                .id(("task-toggle", item.start))
                                .on_click(move |_, window, cx| {
                                    crate::TextSelection::end(window, cx);
                                    cx.stop_propagation();
                                    handler(&event, window, cx);
                                })
                                .into_any_element()
                        }
                        None => checkbox.into_any_element(),
                    })
            }
            None => marker.render(window),
        };

        div()
            .relative()
            .w_full()
            .min_w_0()
            // An item without content is as high as its marker.
            .min_h(window.line_height())
            .child(
                div()
                    .absolute()
                    .top_0()
                    .right(relative(1.))
                    .refine_style(node_cx.style.list_style())
                    .child(marker),
            )
            .children(self.render_flow(
                children,
                true,
                depth,
                node_cx,
                window,
                cx,
            ))
    }
}

/// What hangs in the indent beside a list item.
enum Marker {
    Ordinal(u32),
    /// The bullet of a list in this many others.
    Bullet(usize),
}

impl Marker {
    /// Drawn as Chromium draws `list-style-position: outside`: the number
    /// ends with its own space before the text, the bullet is a shape whose
    /// size and distance follow the font's ascent.
    fn render(&self, window: &Window) -> Div {
        let line_height = window.line_height();
        let text_style = window.text_style();
        let font_size = text_style.font_size.to_pixels(window.rem_size());
        match self {
            Self::Ordinal(ordinal) => div()
                .whitespace_nowrap()
                .pr(font_size * 0.28)
                .child(format!("{ordinal}.")),
            Self::Bullet(depth) => {
                let font = window.text_system().resolve_font(&text_style.font());
                let ascent = window.text_system().ascent(font, font_size).round();
                let descent = window.text_system().descent(font, font_size).abs().round();
                // `ListMarker::RelativeSymbolMarkerRect`.
                let offset = (ascent * (2. / 3.)).floor();
                let size = ((offset + px(1.)) / 2.).floor();
                let top = ((ascent - offset) * 1.5).floor();
                let half_leading = (line_height - ascent - descent) / 2.;
                div()
                    .pt((half_leading + top).round())
                    .pr(px(8.))
                    .child(
                        div()
                            .flex_none()
                            .size(size)
                            .map(|bullet| match depth {
                                0 => bullet.rounded_full().bg(text_style.color),
                                1 => bullet
                                    .rounded_full()
                                    .border_1()
                                    .border_color(text_style.color),
                                _ => bullet.bg(text_style.color),
                            }),
                    )
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::format::markdown;

    fn layout() -> DocumentLayout {
        DocumentLayout {
            padding_top: px(14.),
            scroll_beyond_end: Some(px(22.)),
            heading_margins: [(px(24.), px(16.)); 6],
            paragraph_margin: px(16.),
            list_margin: px(10.),
            list_indent: px(40.),
            blockquote_margin: px(16.),
            table_margins: (px(10.), px(15.)),
            code_block_margin: px(14.),
            rule_margin: px(7.),
            ..Default::default()
        }
    }

    fn gaps(source: &str) -> Vec<f32> {
        let document = markdown::parse(source, &mut NodeContext::default()).unwrap();
        (0..document.blocks.len())
            .map(|ix| f32::from(layout().gap_above(&document.blocks, ix)))
            .collect()
    }

    #[test]
    fn the_larger_of_two_adjacent_margins_is_the_gap() {
        assert_eq!(
            gaps("text\n\n## A\n\n### B\n\ntext\n\n---\n\ntext"),
            [0., 24., 24., 16., 16., 7.]
        );
        assert_eq!(gaps("- a\n- b\n\ntext\n\n```\ncode\n```\n\n| a |\n| - |\n\nend")[1..], [
            10., 16., 14., 15.
        ]);
    }

    #[test]
    fn a_container_hands_on_its_childrens_margins() {
        assert_eq!(gaps("text\n\n- ## listed heading\n\ntext"), [0., 24., 16.]);
        // Except a quote, which has room of its own around it.
        assert_eq!(gaps("text\n\n> ## quoted heading\n\ntext"), [0., 16., 16.]);
    }

    #[test]
    fn blocks_that_draw_nothing_take_no_room() {
        assert_eq!(
            gaps("text\n\n[ref]: https://example.com\n\ntext"),
            [0., 0., 16.]
        );
    }

    #[test]
    fn the_items_of_a_list_follow_each_other() {
        for source in ["- a\n  - b\n- c", "- a\n\n- b", "- a\n\n  - b\n\n- c"] {
            let document = markdown::parse(source, &mut NodeContext::default()).unwrap();
            let BlockNode::List { children, .. } = &document.blocks[0] else {
                panic!("a list");
            };
            assert_eq!(layout().gap(children, 1, false), px(0.), "{source:?}");
        }
    }

    #[test]
    fn the_last_row_has_the_room_to_scroll_beyond_it() {
        let document = markdown::parse("one\n\ntwo", &mut NodeContext::default()).unwrap();
        let layout = layout();
        assert_eq!(layout.room_below(&document.blocks, 0, px(500.)), px(0.));
        assert_eq!(layout.room_below(&document.blocks, 1, px(500.)), px(478.));
        assert_eq!(layout.room_below(&document.blocks, 1, px(0.)), px(16.));
        assert_eq!(layout.room_above(&document.blocks, 0), px(14.));
    }
}
