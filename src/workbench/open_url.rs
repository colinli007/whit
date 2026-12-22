//! What macOS hands Whit from outside: a `whit://settings/<id>` link, or a
//! file's `file://` address from `open -a Whit <file>`
//! (`file-editor`「从外部打开文件」).
use std::{
    ffi::OsString,
    os::unix::ffi::OsStringExt as _,
    path::{Path, PathBuf},
};

use gpui_kit::*;
use percent_encoding::percent_decode_str;

use super::{OpenAs, Workbench, editor_group::TabKey};
use crate::settings;

/// What an address asks for.
#[derive(Debug, PartialEq, Eq)]
enum Link<'a> {
    /// The settings page, on the setting with this id when there is one.
    Settings(&'a str),
    File(PathBuf),
}

impl<'a> Link<'a> {
    /// None for an address Whit does not open, a folder's among them: macOS
    /// ends those with `/`, so the disk need not be asked. Zed takes a
    /// `file://` address apart the same way (`OpenRequest::parse` in
    /// `crates/zed/src/zed/open_listener.rs`).
    fn parse(url: &'a str) -> Option<Self> {
        if let Some(path) = url.strip_prefix("whit://settings") {
            let id = path.trim_start_matches('/').split(['/', '?', '#']).next().unwrap_or_default();
            return Some(Self::Settings(id));
        }
        let path = url.strip_prefix("file://").filter(|path| path.starts_with('/') && !path.ends_with('/'))?;
        // A path is bytes, which need not be UTF-8.
        let path = OsString::from_vec(percent_decode_str(path).collect());
        Some(Self::File(path.into()))
    }
}

impl Workbench {
    /// Opens an address handed to the app. A setting's link opens as VS
    /// Code's `handleURL` opens `vscode://settings/<id>`: the settings page
    /// in the frontmost window, searching for the setting when it is one of
    /// Whit's. A file opens in a tab for good, as VS Code's `onOpenFiles`
    /// does with `pinned: true`.
    pub fn open_url(url: &str, cx: &mut App) {
        match Link::parse(url) {
            Some(Link::Settings(id)) => {
                let query = settings::item(id).map(|item| item.id);
                let window = Self::workbenches(None, cx).next();
                Self::show_in(window, cx, move |this, window, cx| this.open_settings_with(query, window, cx));
            }
            Some(Link::File(path)) => {
                let window = Self::window_for_file(&path, cx);
                Self::show_in(window, cx, move |this, window, cx| {
                    this.open_tab(TabKey::File(path.into()), OpenAs::Open, window, cx)
                });
            }
            None => log::warn!("not a link Whit opens: {url}"),
        }
    }

    /// The window a file from outside opens in, as VS Code's `doOpen` in
    /// `windowsMainService` picks it: of those whose repository holds the
    /// file the one with the deepest root, otherwise the frontmost.
    fn window_for_file(file: &Path, cx: &App) -> Option<(AnyWindowHandle, Entity<Self>)> {
        let depth = |view: &Entity<Self>| {
            let root = view.read(cx).root().filter(|root| file.starts_with(root))?;
            Some(root.components().count())
        };
        Self::workbenches(None, cx)
            .filter_map(|window| Some((depth(&window.1)?, window)))
            .max_by_key(|(depth, _)| *depth)
            .map(|(_, window)| window)
            .or_else(|| Self::workbenches(None, cx).next())
    }

    /// Brings `window` and Whit forward and runs `show` there; with no
    /// window, in a new one on the welcome page.
    fn show_in(
        window: Option<(AnyWindowHandle, Entity<Self>)>,
        cx: &mut App,
        show: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        match window {
            Some((handle, view)) => {
                let shown = handle.update(cx, |_, window, cx| {
                    window.activate_window();
                    view.update(cx, |this, cx| show(this, window, cx));
                });
                if let Err(error) = shown {
                    log::warn!("window gone before a link was opened in it: {error:#}");
                }
            }
            None => Self::in_new_window(cx, show),
        }
        cx.activate(true);
    }
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    fn file(path: &str) -> Option<Link<'static>> {
        Some(Link::File(path.into()))
    }

    #[test]
    fn a_file_address_is_decoded() {
        assert_eq!(Link::parse("file:///tmp/a.txt"), file("/tmp/a.txt"));
        assert_eq!(
            Link::parse("file:///tmp/%E4%B8%AD%E6%96%87%20%E7%9B%AE%E5%BD%95/100%25%23a.md"),
            file("/tmp/中文 目录/100%#a.md")
        );
    }

    #[test]
    fn a_folder_and_other_links_are_not_opened() {
        for url in ["file:///tmp/", "file:///", "file://", "whit://file/tmp/a.txt", "https://example.com/a.txt"] {
            assert_eq!(Link::parse(url), None, "{url}");
        }
    }

    #[test]
    fn a_settings_link_names_its_setting() {
        assert_eq!(Link::parse("whit://settings/git.confirmSync"), Some(Link::Settings("git.confirmSync")));
        assert_eq!(Link::parse("whit://settings"), Some(Link::Settings("")));
    }
}
