//! 「选择以进行比较」 and 「与已选项目进行比较」 (`explorer`「比较文件」): two
//! files of the repository in the diff, as VS Code's compare editor shows
//! them. git writes the patch (`git diff --no-index`), so it reads as every
//! other diff; it is made again in the background when either file changes
//! on disk, replacing the task so only the latest one shows. Zed's project
//! panel compares marked files too (`crates/git_ui/src/file_diff_view.rs`);
//! only the gesture is taken from it.
use std::{collections::hash_map::Entry, sync::Arc};

use gpui_kit::component::diff::DiffFile;
use gpui_kit::*;

use super::{OpenAs, TrimmedDiff, Workbench, editor_group::TabKey};
use crate::git;

/// What a comparison tab shows.
pub(super) struct CompareView {
    /// The latest patch read and its file; `None` until the first one is.
    content: Option<(Arc<str>, DiffFile)>,
    /// Reads the patch; replacing it drops the read before.
    _load: Task<()>,
}

impl CompareView {
    pub(super) fn content(&self) -> Option<(Arc<str>, DiffFile)> {
        self.content.clone()
    }
}

impl Workbench {
    /// 「选择以进行比较」: `path` waits on the left for the next comparison.
    pub(super) fn select_for_compare(&mut self, path: String, cx: &mut Context<Self>) {
        if let Some(repository) = self.repository.as_mut() {
            repository.compare_source = Some(path);
            cx.notify();
        }
    }

    /// 「与已选项目进行比较」: the file picked before on the left, `right` on
    /// the right, in a tab of its own.
    pub(super) fn compare_with_selected(&mut self, right: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(left) = self.repository.as_ref().and_then(|repository| repository.compare_source.clone()) else {
            return;
        };
        let key = TabKey::Compare {
            left: left.into(),
            right: right.into(),
        };
        self.open_tab(key, OpenAs::Open, window, cx);
    }

    /// Shows the active comparison in the diff, reading it the first time;
    /// at its first showing the diff goes to the first change. With
    /// `diffEditor.ignoreTrimWhitespace` on it shows `trimmed`, as a diff tab
    /// does, keeping what shows until that is ready.
    pub(super) fn show_compare(&mut self, key: &TabKey, trimmed: TrimmedDiff, cx: &mut Context<Self>) {
        let Some(view) = self.editors.compares.get(key) else {
            self.load_compare(key.clone(), cx);
            return;
        };
        let Some(content) = view.content() else {
            return;
        };
        let shown = self.editors.diff_shown.as_ref().map(|(shown, _)| shown);
        let (patch, file) = match trimmed {
            TrimmedDiff::Pending if shown == Some(key) => return,
            TrimmedDiff::Ready(Some(trimmed)) => trimmed,
            TrimmedDiff::Ready(None) | TrimmedDiff::Off | TrimmedDiff::Pending => content,
        };
        if self.editors.show_in_diff(key.clone(), &patch, || vec![file], cx) {
            self.editors.diff.update(cx, |diff, cx| diff.go_to_first_change(cx));
        }
    }

    /// Reads the comparison `key` in the background; what it showed stays
    /// until the new patch is ready.
    fn load_compare(&mut self, key: TabKey, cx: &mut Context<Self>) {
        let (TabKey::Compare { left, right }, Some(repository)) = (&key, self.repository.as_ref()) else {
            return;
        };
        let root = repository.root.clone();
        let (left, right) = (left.to_string(), right.to_string());
        let read = super::spawn_git(cx.background_executor(), &self.git_log, move || {
            let patch = git::compare(&root, &left, &right)?;
            let file = DiffFile::parse(&patch)
                .map_err(|error| git::GitError::Parse(error.to_string()))?
                .pop()
                .ok_or_else(|| git::GitError::Parse(format!("no file in the comparison of {left} and {right}")))?;
            Ok::<_, git::GitError>((Arc::<str>::from(patch), file))
        });
        let tab = key.clone();
        let load = cx.spawn(async move |this, cx| {
            let content = match read.await {
                Ok(content) => content,
                Err(error) => {
                    log::warn!("cannot compare {tab:?}: {error}");
                    return;
                }
            };
            let shown = this.update(cx, |this, cx| {
                let Some(view) = this.editors.compares.get_mut(&tab) else {
                    return;
                };
                view.content = Some(content);
                if this.editors.group.active() == Some(&tab) {
                    this.show_active_tab(cx);
                }
                cx.notify();
            });
            if let Err(error) = shown {
                log::warn!("view released before a comparison was read: {error:#}");
            }
        });
        match self.editors.compares.entry(key) {
            Entry::Occupied(mut view) => view.get_mut()._load = load,
            Entry::Vacant(view) => {
                view.insert(CompareView { content: None, _load: load });
            }
        }
    }

    /// Reads again each open comparison of a file that `changed` on disk
    /// (relative to the root).
    pub(super) fn compares_changed(&mut self, changed: impl Fn(&str) -> bool, cx: &mut Context<Self>) {
        let stale: Vec<TabKey> = self
            .editors
            .compares
            .keys()
            .filter(|key| matches!(key, TabKey::Compare { left, right } if changed(left) || changed(right)))
            .cloned()
            .collect();
        for key in stale {
            self.load_compare(key, cx);
        }
    }
}
