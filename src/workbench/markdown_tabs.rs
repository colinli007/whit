//! Markdown previews as the window opens them (`markdown-preview`): from the
//! tab bar's button and ⇧⌘V on the active tab, from the context menus of the
//! explorer and the tabs, and from the links of a preview.
use std::{path::Path, sync::Arc};

use gpui_kit::*;

use super::{
    OpenAs, SideView, Workbench,
    editor_group::TabKey,
    file_buffer::{Content, FileBuffer, PreviewRequest, Reveal},
    markdown_links::{LinkTarget, is_markdown},
    tab_menu::{Scheme, scheme},
};
use crate::{
    OpenMarkdownPreview, SettingsStore,
    git::StatusLetter,
    settings::MarkdownView,
};

impl Workbench {
    /// Whether the active tab shows the source of a Markdown file.
    pub(super) fn can_preview_active(&self, cx: &App) -> bool {
        self.editors.active_buffer().is_some_and(|buffer| buffer.read(cx).can_preview())
    }

    /// The tab bar's button and ⇧⌘V: the same tab, rendered.
    pub(super) fn open_active_preview(&mut self, _: &OpenMarkdownPreview, window: &mut Window, cx: &mut Context<Self>) {
        let Some(TabKey::File(path)) = self.editors.group.active().cloned() else {
            return;
        };
        self.show_preview_of(&path, None, window, cx);
        self.focus_active_tab(window, cx);
    }

    /// Whether the menu of `key`'s tab offers 「打开预览」: its file is a
    /// Markdown file on disk that does not show rendered already.
    pub(super) fn can_preview_tab(&self, key: &TabKey, cx: &App) -> bool {
        if scheme(key) != Some(Scheme::File) || !self.disk_path(key).is_some_and(|path| is_markdown(&path)) {
            return false;
        }
        match key {
            TabKey::File(path) => self.editors.buffers.get(path).is_some_and(|open| {
                let buffer = open.buffer.read(cx);
                let readable = matches!(buffer.content(), Content::Loading | Content::Text(_));
                readable && !buffer.is_deleted() && !buffer.previews()
            }),
            TabKey::Diff { group, path } => self
                .repository
                .as_ref()
                .and_then(|repository| repository.file(*group, path))
                .is_none_or(|changed| changed.letter != StatusLetter::Deleted),
            _ => true,
        }
    }

    /// `path`'s file tab, rendered: opened for good, or brought forward when
    /// it is open; at the heading `heading` names, if any.
    pub(super) fn open_markdown_preview(
        &mut self,
        path: Arc<Path>,
        heading: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_tab(TabKey::File(path.clone()), OpenAs::Open, window, cx);
        self.show_preview_of(&path, heading, window, cx);
        self.focus_active_tab(window, cx);
    }

    /// Has the open tab of `path` show its file rendered, now or once it is
    /// read.
    pub(super) fn show_preview_of(
        &mut self,
        path: &Path,
        heading: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let request = self.preview_request(heading);
        if let Some(buffer) = self.buffer_of(path) {
            buffer.update(cx, |buffer, cx| buffer.show_preview(request, window, cx));
        }
        // Blame and the status bar follow the source only.
        self.sync_blame(cx);
        cx.notify();
    }

    /// Reads the file of a tab being opened. A Markdown one shows as
    /// `markdown.defaultView` says until something asks for a side: a place
    /// to go to, a restored tab. VS Code looks `workbench.editorAssociations`
    /// up at the same moment, so a tab open already keeps how it shows.
    pub(super) fn open_buffer(&self, path: Arc<Path>, window: &mut Window, cx: &mut Context<Self>) -> Entity<FileBuffer> {
        let buffer = FileBuffer::open(path, window, cx);
        if SettingsStore::global(cx).values().markdown_default_view == MarkdownView::Preview {
            let request = self.preview_request(None);
            buffer.update(cx, |buffer, cx| buffer.show_preview(request, window, cx));
        }
        buffer
    }

    /// What a preview of a file of this window is opened with.
    fn preview_request(&self, heading: Option<String>) -> PreviewRequest {
        let root = self.repository.as_ref().map(|repository| repository.root.clone());
        PreviewRequest { root, heading }
    }

    /// Has the open tab of `path` show its file rendered or its source,
    /// whatever `markdown.defaultView` opened it as.
    pub(super) fn set_previewed(&mut self, path: &Path, previewed: bool, window: &mut Window, cx: &mut Context<Self>) {
        if previewed {
            self.show_preview_of(path, None, window, cx);
        } else if let Some(buffer) = self.buffer_of(path) {
            buffer.update(cx, |buffer, cx| buffer.show_source(cx));
        }
    }

    /// A link of a preview that leads out of its document.
    pub(super) fn open_link(&mut self, target: LinkTarget, window: &mut Window, cx: &mut Context<Self>) {
        match target {
            LinkTarget::External(url) => cx.open_url(&url),
            LinkTarget::Markdown { path, heading } => {
                self.open_markdown_preview(path.into(), heading, window, cx)
            }
            LinkTarget::File { path, line } => {
                let path: Arc<Path> = path.into();
                let checked = path.clone();
                let is_dir = cx.background_spawn(async move { checked.is_dir() });
                cx.spawn_in(window, async move |this, cx| {
                    let is_dir = is_dir.await;
                    let opened = this.update_in(cx, |this, window, cx| match is_dir {
                        true => this.show_linked_folder(&path, window, cx),
                        false => this.open_linked_file(path, line, window, cx),
                    });
                    if let Err(error) = opened {
                        log::warn!("window closed before a link was opened: {error:#}");
                    }
                })
                .detach();
            }
            // Its own preview goes there.
            LinkTarget::Heading(_) => {}
        }
    }

    fn open_linked_file(&mut self, path: Arc<Path>, line: Option<usize>, window: &mut Window, cx: &mut Context<Self>) {
        self.open_tab(TabKey::File(path.clone()), OpenAs::Open, window, cx);
        if let Some(line) = line
            && let Some(buffer) = self.buffer_of(&path)
        {
            buffer.update(cx, |buffer, cx| buffer.reveal(Reveal::Line(line - 1), window, cx));
        }
    }

    /// A folder of the open one is selected in the explorer; one elsewhere
    /// has nowhere to show.
    fn show_linked_folder(&mut self, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let inside = self.repository.as_ref().and_then(|repository| repository.relative(path));
        if let Some(path) = inside.filter(|path| !path.is_empty()) {
            self.show_side_view(SideView::Explorer, cx);
            window.focus(&self.explorer_focus, cx);
            self.reveal_in_explorer(path, cx);
        }
    }
}
