//! How a Markdown preview looks: the light page of the VS Code extension
//! Markdown Preview Enhanced 0.8.14 as it comes, from its
//! `preview_theme/github-light.css` and, for code blocks,
//! `prism_theme/github.css`.
use std::{
    collections::{HashMap, HashSet},
    ops::Range,
    sync::{Arc, LazyLock, Mutex},
};

use gpui_kit::{
    base::{
        TextViewStyle,
        text::{CodeBlock, DocumentLayout, LinkUnderline},
    },
    component::{
        ActiveTheme as _, Rope,
        highlighter::{HighlightTheme, SyntaxHighlighter},
    },
    *,
};
use serde_json::json;

use crate::theme::colors;

pub(super) const FONT_SIZE: Pixels = px(16.);
/// `line-height: 1.6` of the page.
pub(super) const LINE_HEIGHT: Pixels = px(25.6);
/// The fonts of the page, and of code in it.
pub(super) const FONT_FAMILY: &str = "Helvetica Neue";
const CODE_FONT_FAMILY: &str = "Menlo";
/// `font-size: .85em` of code.
const CODE_FONT_SIZE: Pixels = px(13.6);
/// `1em` below most blocks.
const MARGIN: Pixels = px(16.);
/// `2em`, around the page and before a list's text.
const PADDING: Pixels = px(32.);

/// `h1` to `h6`: the font size, `padding-bottom` and `margin-top`.
const HEADINGS: [(f32, f32, f32); 6] = [
    (36., 10.8, 36.),
    (28., 8.4, 28.),
    (24., 0., 24.),
    (20., 0., 20.),
    (16., 0., 16.),
    (16., 0., 16.),
];

pub(super) fn style(cx: &App) -> TextViewStyle {
    let mut table = StyleRefinement::default().bg(transparent_black()).border_1();
    table.overflow.x = Some(Overflow::Scroll);
    let mut code_block = StyleRefinement::default()
        .border_0()
        .rounded(px(3.))
        .p(px(12.8))
        .font_family(CODE_FONT_FAMILY)
        .text_size(CODE_FONT_SIZE)
        // 1.4 of the block's own 16px.
        .line_height(px(22.4))
        .text_color(colors::markdown_strong());
    code_block.overflow.x = Some(Overflow::Scroll);

    TextViewStyle::default()
        .with_dark(false)
        .with_foreground(colors::markdown_foreground())
        .with_muted_foreground(colors::markdown_muted_foreground())
        .with_strong(colors::markdown_strong())
        .with_link(colors::markdown_link())
        .with_link_underline(LinkUnderline::Never)
        .with_selection(colors::markdown_selection())
        .with_border(colors::markdown_border())
        .with_code_background(colors::markdown_code_block_background())
        .with_paragraph_gap(rems(MARGIN / cx.theme().font_size))
        .with_heading(|level| {
            let (size, padding, _) = HEADINGS[(level as usize).clamp(1, 6) - 1];
            StyleRefinement::default()
                .text_size(px(size))
                .line_height(relative(1.2))
                .pb(px(padding))
                .text_color(match level {
                    6 => colors::markdown_muted_foreground(),
                    _ => colors::markdown_strong(),
                })
        })
        .with_inline_code(HighlightStyle {
            color: Some(colors::markdown_strong()),
            background_color: Some(colors::markdown_code_background()),
            ..Default::default()
        })
        .with_inline_code_style(
            StyleRefinement::default()
                .font_family(CODE_FONT_FAMILY)
                .text_size(CODE_FONT_SIZE)
                // A no-break space pulled in by 0.2em on either side.
                .px(px(5.47))
                .py(px(2.72))
                .rounded(px(3.)),
        )
        .with_keyboard_style(
            StyleRefinement::default()
                .font_family(CODE_FONT_FAMILY)
                .text_size(FONT_SIZE)
                .text_color(colors::markdown_strong())
                .bg(colors::markdown_code_background())
                .border_1()
                .border_b(px(2.))
                .border_color(colors::markdown_border())
                .rounded(px(3.))
                .px(px(4.))
                .py(px(2.)),
        )
        .with_code_block(code_block)
        .with_blockquote_style(
            StyleRefinement::default()
                .bg(colors::markdown_code_background())
                .border_color(colors::markdown_border())
                .border_l(px(4.))
                .px(px(15.))
                .text_color(colors::markdown_muted_foreground()),
        )
        .with_table(table)
        .with_table_head(
            StyleRefinement::default()
                .bg(transparent_black())
                .font_weight(FontWeight::BOLD)
                .text_color(colors::markdown_strong()),
        )
        .with_table_cell(StyleRefinement::default().px(px(13.)).py(px(6.)))
        .with_document_layout(DocumentLayout {
            padding_top: PADDING,
            padding_x: PADDING,
            // Any line can be read at the top, as in the editor, so that going
            // between the two keeps the place. The extension's page ends
            // below its last line.
            scroll_beyond_end: Some(px(22.)),
            heading_margins: HEADINGS.map(|(_, _, top)| (px(top), MARGIN)),
            paragraph_margin: MARGIN,
            list_margin: MARGIN,
            list_indent: PADDING,
            blockquote_margin: MARGIN,
            table_margins: (px(10.), px(15.)),
            table_column_lines: true,
            code_block_margin: MARGIN,
            rule_margin: px(32.),
            rule_height: px(4.),
        })
}

/// `prism_theme/github.css`, by the names tree-sitter gives what Prism calls
/// otherwise. What has none, such as plain names, is black.
static CODE_THEME: LazyLock<HighlightTheme> = LazyLock::new(|| {
    let color = |color: &str| json!({ "color": color });
    let keyword = color("#A71D5D");
    let string = color("#183691");
    let constant = color("#0086B3");
    let name = color("#795DA3");
    let tag = color("#63A35C");
    let comment = color("#969896");
    let punctuation = color("#333333");
    serde_json::from_value(json!({
        "name": "GitHub",
        "appearance": "light",
        "style": { "syntax": {
            "attribute": name,
            "boolean": constant,
            "comment": comment,
            "comment.doc": comment,
            "constant": constant,
            "constant.builtin": constant,
            "constructor": name,
            "emphasis": { "font_style": "italic" },
            "emphasis.strong": { "font_weight": 700 },
            "function": name,
            "function.macro": punctuation,
            "keyword": keyword,
            "number": constant,
            "operator": keyword,
            "preproc": tag,
            "punctuation": punctuation,
            "string": string,
            "tag": tag,
            "title": { "color": "#1D3E81", "font_weight": 700 },
            "type": name,
            "type.builtin": keyword,
        } }
    }))
    .expect("the colors are a highlight theme")
});

type CodeHighlighter = dyn Fn(&CodeBlock) -> Vec<(Range<usize>, HighlightStyle)> + Send + Sync;

/// Colors a code block by its language. One for all: a block keeps its colors
/// only while the highlighter is the same.
pub(super) fn code_highlighter() -> Arc<CodeHighlighter> {
    static HIGHLIGHTER: LazyLock<Arc<CodeHighlighter>> = LazyLock::new(|| Arc::new(highlight));
    HIGHLIGHTER.clone()
}

/// A highlighter for each language met, kept as making one compiles its
/// language's queries, which takes longer than a frame.
static HIGHLIGHTERS: LazyLock<Mutex<HashMap<SharedString, SyntaxHighlighter>>> = LazyLock::new(Mutex::default);

fn with_highlighter<R>(language: SharedString, f: impl FnOnce(&mut SyntaxHighlighter) -> R) -> Option<R> {
    let mut highlighters = HIGHLIGHTERS.lock().ok()?;
    let highlighter = highlighters
        .entry(language.clone())
        .or_insert_with(|| SyntaxHighlighter::new(&language));
    Some(f(highlighter))
}

/// Makes the highlighters of the languages `text` has code in, for the
/// background: by the time the text is parsed they are there.
pub(super) fn prepare_highlighters(text: &str) {
    let languages: HashSet<&str> = text
        .lines()
        .filter_map(|line| line.trim_start().strip_prefix("```"))
        .filter_map(|info| info.split_whitespace().next())
        .collect();
    for language in languages {
        with_highlighter(language.to_owned().into(), |_| ());
    }
}

fn highlight(block: &CodeBlock) -> Vec<(Range<usize>, HighlightStyle)> {
    let Some(language) = block.lang() else {
        return Vec::new();
    };
    let code = block.code();
    with_highlighter(language, |highlighter| {
        highlighter.update(None, &Rope::from(code.as_ref()), None);
        highlighter.styles(&(0..code.len()), &*CODE_THEME)
    })
    .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    #[test]
    fn every_view_shares_one_highlighter() {
        assert!(Arc::ptr_eq(&code_highlighter(), &code_highlighter()));
    }

    #[test]
    fn code_has_githubs_colors() {
        let code = "// comment\nfn main() {\n    let x: u32 = 42;\n    println!(\"hello\");\n}";
        let color_of = |token: &str| {
            let styles = highlight(&CodeBlock::from_code(code, Some("rust")));
            let at = code.find(token).expect("in the code");
            styles.iter().find(|(range, _)| range.contains(&at)).and_then(|(_, style)| style.color)
        };
        for (token, expected) in [
            ("// comment", 0x969896),
            ("fn", 0xA71D5D),
            ("main", 0x795DA3),
            ("u32", 0xA71D5D),
            ("42", 0x0086B3),
            ("\"hello\"", 0x183691),
        ] {
            assert_eq!(color_of(token), Some(rgb(expected).into()), "{token}");
        }
        assert!(highlight(&CodeBlock::from_code(code, None::<SharedString>)).is_empty());
        assert!(highlight(&CodeBlock::from_code("graph TD", Some("mermaid"))).iter().all(|(_, style)| style.color.is_none()));
    }
}
