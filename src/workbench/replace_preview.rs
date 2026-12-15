//! The 「Replace Preview」 tab (`search`「替换预览」): a file as it is against
//! what replacing its search results would make of it, VS Code's
//! `ReplacePreviewContentProvider`. It shows what the results and the replace
//! box say, so it is made again when either changes and goes with the results.
use std::{fs, ops::Range, path::Path, sync::Arc};

use gpui_kit::component::diff::{DiffFile, DiffLinePosition, DiffSide};
use gpui_kit::*;

use super::{
    OpenAs, Workbench,
    editor_group::TabKey,
    file_buffer::{self, Decoded},
    file_name,
    text_patch::text_patch,
};
use crate::search::Position;

/// What an open preview still has to do; what it shows is in the shared diff.
pub(super) struct ReplacePreviewView {
    /// The match to bring into view once the diff shows.
    reveal: Option<Range<Position>>,
    /// The results or the replacement changed since the comparison.
    stale: bool,
    /// Replacing it drops a comparison still being made.
    _comparing: Task<()>,
}

/// The tab's title, VS Code's `fileReplaceChanges`.
pub(super) fn title(path: &Path) -> String {
    let name = file_name(path);
    format!("{name} ↔ {name} (Replace Preview)")
}

impl Workbench {
    /// Opens `path`'s preview at one of its matches.
    pub(super) fn open_replace_preview(
        &mut self,
        path: Arc<Path>,
        range: Range<Position>,
        open_as: OpenAs,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let view = self.editors.previews.entry(path.clone()).or_insert_with(|| ReplacePreviewView {
            reveal: None,
            stale: true,
            _comparing: Task::ready(()),
        });
        view.reveal = Some(range);
        self.open_tab(TabKey::ReplacePreview(path), open_as, window, cx);
    }

    /// Shows the active preview: compared again when it is stale or comes back
    /// to the diff, and scrolled to the match it was opened at.
    pub(super) fn show_replace_preview(&mut self, path: &Arc<Path>, cx: &mut Context<Self>) {
        let key = TabKey::ReplacePreview(path.clone());
        let shown = self.editors.diff_shown.as_ref().is_some_and(|(shown, _)| *shown == key);
        let Some(replace) = self
            .repository
            .as_ref()
            .and_then(|repository| repository.search.read(cx).preview(path))
        else {
            return;
        };
        let Some(view) = self.editors.previews.get_mut(path) else {
            return;
        };
        if shown && !view.stale {
            self.reveal_in_preview(path, cx);
            return;
        }
        view.stale = false;
        if !shown {
            // Not another tab's diff under this one's title meanwhile.
            self.editors.clear_diff(cx);
        }
        let open = self.buffer_of(path).and_then(|buffer| {
            let editor = buffer.read(cx).editor()?.clone();
            Some(editor.read(cx).value().to_string())
        });
        let (file, name) = (path.clone(), file_name(path));
        let compare = cx.background_spawn(async move {
            let text = open.unwrap_or_else(|| match fs::read(&file).map(file_buffer::decode) {
                Ok(Decoded::Text { text, .. }) => text,
                Ok(Decoded::Unsupported) | Err(_) => String::new(),
            });
            text_patch(&name, &text, &replace(&text))
        });
        let path = path.clone();
        let comparing = cx.spawn(async move |this, cx| {
            let patch: Arc<str> = compare.await.into();
            let shown = this.update(cx, |this, cx| {
                if this.editors.group.active() != Some(&key) {
                    return;
                }
                let files = || DiffFile::parse(&patch).unwrap_or_default();
                this.editors.show_in_diff(key.clone(), &patch, files, cx);
                this.reveal_in_preview(&path, cx);
                cx.notify();
            });
            if let Err(error) = shown {
                log::warn!("view released before a replace preview was made: {error:#}");
            }
        });
        if let Some(TabKey::ReplacePreview(path)) = self.editors.group.active()
            && let Some(view) = self.editors.previews.get_mut(path)
        {
            view._comparing = comparing;
        }
    }

    fn reveal_in_preview(&mut self, path: &Arc<Path>, cx: &mut Context<Self>) {
        let Some(range) = self.editors.previews.get_mut(path).and_then(|view| view.reveal.take()) else {
            return;
        };
        let line = DiffLinePosition::new(file_name(path), DiffSide::Original, range.start.line + 1);
        self.editors.diff.update(cx, |diff, cx| diff.scroll_to_line(line, cx));
    }

    /// The results or the replacement changed: the previews of files with no
    /// results left close, the others are made again when they show. With
    /// `all`, a new search began and every one closes.
    pub(super) fn replace_previews_changed(&mut self, all: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.editors.previews.is_empty() {
            return;
        }
        let Some(search) = self.repository.as_ref().map(|repository| repository.search.clone()) else {
            return;
        };
        let paths: Vec<Arc<Path>> = self.editors.previews.keys().cloned().collect();
        for path in paths {
            if all || search.read(cx).preview(&path).is_none() {
                self.close_tab(&TabKey::ReplacePreview(path), window, cx);
            } else if let Some(view) = self.editors.previews.get_mut(&path) {
                view.stale = true;
            }
        }
        if let Some(TabKey::ReplacePreview(path)) = self.editors.group.active().cloned() {
            self.show_replace_preview(&path, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    #[test]
    fn the_title_is_vs_code_s() {
        assert_eq!(title(Path::new("/code/a.rs")), "a.rs ↔ a.rs (Replace Preview)");
    }
}
