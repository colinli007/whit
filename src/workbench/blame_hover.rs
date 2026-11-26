//! The hover of a blamed line, as VS Code's git extension builds it
//! (`getBlameInformationHover`): who and when, the co-authors, the whole
//! message, what the commit changed, and links to open the commit, copy its
//! hash and open the blame settings (specs `git-blame`「详情卡片」).
//!
//! It is a GPUI hoverable tooltip of the line-end text and of the status bar
//! item: shown after VS Code's hover delay, kept while the pointer is on it.
//! Sizes and colors are VS Code's `.monaco-hover` styles.
use std::sync::Arc;

use gpui_kit::component::{
    Icon,
    button::{Button, ButtonVariants as _},
    h_flex,
    tooltip::Tooltip,
    v_flex,
};
use gpui_kit::{TestSupportExt as _, prelude::FluentBuilder as _, *};

use super::{
    Workbench,
    git_blame::{BlameStore, short_hash},
    relative_time::{local_time, now, relative_time},
};
use crate::{
    codicons::Codicon,
    git::{BlameCommit, CommitDetails, Person},
    theme::colors,
};

/// `editor.hover.delay`.
pub(crate) const HOVER_DELAY: std::time::Duration = std::time::Duration::from_millis(300);
/// `.markdown-hover > .hover-contents { max-width: 500px }`.
const MAX_WIDTH: f32 = 500.;
/// `.monaco-hover p { margin: 8px 0 }`.
const PARAGRAPH_GAP: f32 = 8.;

/// What the hover needs to show one blamed line's commit and act on it.
#[derive(Clone)]
pub(crate) struct BlameHoverSource {
    pub commit: Arc<BlameCommit>,
    /// The file it was opened from, relative to the root: the commit tab
    /// scrolls to it.
    pub path: SharedString,
    pub store: Entity<BlameStore>,
    pub workbench: WeakEntity<Workbench>,
}

impl BlameHoverSource {
    /// The tooltip builder for an element with this hover.
    pub(crate) fn builder(self) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
        move |_, cx| {
            let source = self.clone();
            cx.new(|cx| BlameHover::new(source, cx)).into()
        }
    }
}

pub(crate) struct BlameHover {
    source: BlameHoverSource,
    /// Read when the hover opens; until then it shows what blame knows.
    details: Option<Arc<CommitDetails>>,
    _observation: Subscription,
}

impl BlameHover {
    fn new(source: BlameHoverSource, cx: &mut Context<Self>) -> Self {
        let hash: SharedString = source.commit.hash.clone().into();
        let details = source.store.update(cx, |store, cx| store.details(&hash, cx));
        let observation = cx.observe(&source.store, move |this, store, cx| {
            if this.details.is_none() {
                this.details = store.update(cx, |store, cx| store.details(&hash, cx));
                cx.notify();
            }
        });
        Self {
            source,
            details,
            _observation: observation,
        }
    }
}

/// `editorHoverWidget.border`: `editorWidget.border`, the widget's
/// foreground at 20%.
fn border() -> Hsla {
    rgba(0xCCCCCC33).into()
}

/// VS Code's `<hr>` between the hover's parts: `margin: 4px -8px -4px`.
fn rule() -> Div {
    div().mx(px(-8.)).my(px(4.)).h(px(1.)).bg(border())
}

/// `$(account) **name**`. No wrapping row: a wrapping flex row measures its
/// height as if every item took a line of its own.
fn person(person_icon: Codicon, name: &str) -> Div {
    h_flex()
        .child(Icon::new(person_icon).size(px(13.)).mr(px(4.)))
        .child(div().font_weight(FontWeight::BOLD).child(name.to_owned()))
}

/// `已更改 32 个文件, 590 行插入(+), 142 行删除(-)`: the git extension's
/// singular and plural messages, which the language pack words 「个」 and
/// 「行」. (Its singular 「{0} file changed」 reads as the plural.)
fn stat_parts(files: u32, insertions: u32, deletions: u32) -> (String, Option<String>, Option<String>) {
    let changed = format!("已更改 {files} 个文件");
    let inserted = (insertions > 0).then(|| {
        let text = if insertions == 1 {
            format!("{insertions} 个插入{}", "(+)")
        } else {
            format!("{insertions} 行插入{}", "(+)")
        };
        format!(", {text}")
    });
    let deleted = (deletions > 0).then(|| {
        let text = if deletions == 1 {
            format!("{deletions} 个删除{}", "(-)")
        } else {
            format!("{deletions} 行删除{}", "(-)")
        };
        format!(", {text}")
    });
    (changed, inserted, deleted)
}

/// The git extension's 「Co-author」, which its hover puts in parentheses.
const CO_AUTHOR: &str = "共同创作者";

impl Render for BlameHover {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let commit = &self.source.commit;
        let details = self.details.as_deref();
        let author = details.map_or(commit.author_name.as_str(), |details| &details.author.name);
        let time = details.map_or(commit.author_time, |details| details.author_time);
        let when = format!("{} ({})", relative_time(time, now()), local_time(time).long());
        let message = details.map_or(commit.summary.as_str(), |details| details.message.as_str());
        let co_authors: &[Person] = details.map_or(&[], |details| &details.co_authors);
        let hash: SharedString = commit.hash.clone().into();
        let link = rgb(0x3794FF);

        // `$(account) **name**, $(history) when`: the comma follows the name.
        let header = person(Codicon::Account, author)
            .id("blame-hover-author")
            .test_support()
            .aria_label(format!("{author}, {when}"))
            .child(div().mr(px(4.)).child(","))
            .child(Icon::new(Codicon::History).size(px(13.)).mr(px(4.)))
            .child(when);
        // VS Code makes each line of the message a paragraph.
        let paragraphs = message
            .lines()
            .filter(|line| !line.trim().is_empty())
            .map(|line| div().child(line.to_owned()));
        let stats = details.map(|details| {
            let (changed, inserted, deleted) =
                stat_parts(details.stat.files, details.stat.insertions, details.stat.deletions);
            let label: SharedString = format!(
                "{changed}{}{}",
                inserted.as_deref().unwrap_or_default(),
                deleted.as_deref().unwrap_or_default()
            )
            .into();
            h_flex()
                .id("blame-hover-stats")
                .test_support()
                .aria_label(label)
                .child(changed)
                // `scmGraph.historyItemHoverAdditionsForeground` / `…Deletions…`.
                .children(inserted.map(|text| div().text_color(rgb(0x81B88B)).child(text)))
                .children(deleted.map(|text| div().text_color(rgb(0xC74E39)).child(text)))
        });

        let workbench = self.source.workbench.clone();
        let path = self.source.path.clone();
        let open = {
            let (workbench, hash, path) = (workbench.clone(), hash.clone(), path.clone());
            Button::new("blame-hover-open-commit")
                .ghost()
                .compact()
                .text_color(link)
                .child(
                    h_flex()
                        .gap(px(4.))
                        .child(Icon::new(Codicon::GitCommit).size(px(13.)))
                        .child(short_hash(&hash).to_owned()),
                )
                .tooltip("打开提交")
                .on_click(move |_, window, cx| {
                    let (hash, path) = (hash.clone(), path.clone());
                    workbench
                        .update(cx, |workbench, cx| {
                            workbench.open_commit(hash, Some(path), window, cx)
                        })
                        .ok();
                })
        };
        let copy = {
            let hash = hash.clone();
            Button::new("blame-hover-copy")
                .ghost()
                .compact()
                .text_color(link)
                .child(Icon::new(Codicon::Copy).size(px(13.)))
                .tooltip("复制提交哈希")
                .on_click(move |_, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(hash.to_string()))
                })
        };
        let settings = Button::new("blame-hover-settings")
            .ghost()
            .compact()
            .text_color(link)
            .child(Icon::new(Codicon::Gear).size(px(13.)))
            .tooltip("打开“设置”")
            .on_click(move |_, window, cx| {
                workbench
                    .update(cx, |workbench, cx| {
                        workbench.open_settings_with_query("git.blame", window, cx)
                    })
                    .ok();
            });

        v_flex()
            .id("blame-hover")
            .test_support()
            .aria_label(message.lines().next().unwrap_or_default().to_owned())
            .max_w(px(MAX_WIDTH))
            .px(px(8.))
            .py(px(4.))
            .text_size(px(13.))
            .line_height(relative(1.5))
            .text_color(rgb(0xCCCCCC))
            .bg(colors::quick_input_background())
            .border_1()
            .border_color(border())
            .rounded(px(8.))
            .shadow(vec![BoxShadow {
                color: rgba(0x0000001F).into(),
                offset: point(px(0.), px(0.)),
                blur_radius: px(8.),
                spread_radius: px(0.),
                inset: false,
            }])
            .child(header)
            .children(co_authors.iter().enumerate().map(|(ix, co_author)| {
                person(Codicon::Account, &co_author.name)
                    .id(("blame-hover-co-author", ix))
                    .test_support()
                    .aria_label(format!("{} ({CO_AUTHOR})", co_author.name))
                    .mt(px(PARAGRAPH_GAP))
                    .child(div().ml(px(4.)).italic().child(format!("({CO_AUTHOR})")))
            }))
            .child(
                v_flex()
                    .id("blame-hover-message")
                    .test_support()
                    .aria_label(message.to_owned())
                    .mt(px(PARAGRAPH_GAP))
                    .gap(px(PARAGRAPH_GAP))
                    .children(paragraphs),
            )
            .when_some(stats, |this, stats| this.child(rule()).child(stats))
            .child(rule())
            .child(
                h_flex()
                    .items_center()
                    .child(open)
                    .child(copy)
                    .child(div().px(px(4.)).child("|"))
                    .child(settings),
            )
    }
}

/// The status bar item's hover for a line not committed yet.
pub(crate) fn uncommitted_tooltip(window: &mut Window, cx: &mut App) -> AnyView {
    Tooltip::new("Git 责任信息").build(window, cx)
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn counts_in_the_language_pack_s_words() {
        assert_eq!(
            stat_parts(32, 590, 142),
            (
                "已更改 32 个文件".to_owned(),
                Some(", 590 行插入(+)".to_owned()),
                Some(", 142 行删除(-)".to_owned())
            )
        );
        assert_eq!(
            stat_parts(1, 1, 1),
            (
                "已更改 1 个文件".to_owned(),
                Some(", 1 个插入(+)".to_owned()),
                Some(", 1 个删除(-)".to_owned())
            )
        );
        assert_eq!(stat_parts(2, 0, 0), ("已更改 2 个文件".to_owned(), None, None));
    }
}
