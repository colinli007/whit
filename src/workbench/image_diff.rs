//! A diff tab of an image: both versions side by side, as VS Code's diff
//! editor puts two image previews; a new or deleted image alone, as its git
//! extension opens a change with one side only (`resolveChangeCommand`, with
//! the `leftUri` and `rightUri` of `Resource`).
use std::{path::PathBuf, sync::Arc};

use gpui_kit::component::h_flex;
use gpui_kit::{prelude::FluentBuilder as _, *};

use super::{
    Workbench,
    image_preview::{IMAGE_LOAD_ERROR, PreviewImage, image_format, render_preview},
};
use crate::{
    git::{self, ChangeGroup, ChangedFile},
    theme,
};

/// One version: `None` while it is read.
type Version = Option<Result<PreviewImage, SharedString>>;

/// The versions of the image a diff tab shows.
pub(super) struct ImageDiff {
    /// The patch they were read for. Its `index` line names both versions'
    /// contents, so a new patch means a version changed.
    patch: Arc<str>,
    /// `None` when the change has no such side: a new file has no original.
    original: Option<Version>,
    modified: Option<Version>,
    _load: Task<()>,
}

impl ImageDiff {
    /// Frees both textures.
    pub(super) fn release(self, cx: &mut App) {
        // Each side there is, read, and decoded.
        let images = [self.original, self.modified]
            .into_iter()
            .flatten()
            .flatten()
            .flatten();
        for image in images {
            image.release(cx);
        }
    }
}

/// Where a version is read from, as VS Code's git URIs name it.
enum Source {
    /// A stored version, such as `HEAD:a.png` or `:a.png` (the index).
    Object(String),
    WorkTree(PathBuf),
}

/// The sides of `changed` and where each is read: the index against the
/// working tree in Changes, HEAD against the index when staged, HEAD against
/// the working tree when conflicted.
fn sources(changed: &ChangedFile, root: &std::path::Path) -> [Option<Source>; 2] {
    let original = changed
        .file
        .original_path()
        .map(|path| match changed.group {
            ChangeGroup::Changes => Source::Object(format!(":{path}")),
            ChangeGroup::Staged | ChangeGroup::Merge => Source::Object(format!("HEAD:{path}")),
        });
    let modified = changed
        .file
        .modified_path()
        .map(|path| match changed.group {
            ChangeGroup::Staged => Source::Object(format!(":{path}")),
            ChangeGroup::Changes | ChangeGroup::Merge => Source::WorkTree(root.join(path.as_ref())),
        });
    [original, modified]
}

/// Reads and decodes each side there is.
fn read(
    root: PathBuf,
    sources: [Option<Source>; 2],
    format: ImageFormat,
    svg_renderer: SvgRenderer,
) -> [Option<Result<PreviewImage, SharedString>>; 2] {
    let names: Vec<String> = sources
        .iter()
        .flatten()
        .filter_map(|source| match source {
            Source::Object(name) => Some(name.clone()),
            Source::WorkTree(_) => None,
        })
        .collect();
    let mut objects = match names.is_empty() {
        true => Ok(Vec::new()),
        false => git::objects(&root, &names).map_err(|error| SharedString::from(error.to_string())),
    }
    .map(Vec::into_iter);
    sources.map(|source| {
        let bytes = match source? {
            Source::Object(_) => match &mut objects {
                Ok(objects) => objects.next().flatten().ok_or(IMAGE_LOAD_ERROR.into()),
                Err(error) => Err(error.clone()),
            },
            Source::WorkTree(path) => std::fs::read(path).map_err(|error| error.to_string().into()),
        };
        Some(bytes.and_then(|bytes| PreviewImage::decode(bytes, format, &svg_renderer)))
    })
}

impl Workbench {
    /// Reads the versions of the active diff tab's image, unless they are
    /// read for its patch already. Other tabs leave them, as they leave the
    /// diff.
    pub(super) fn sync_image_diff(&mut self, cx: &mut Context<Self>) {
        let Some(repository) = self.repository.as_mut() else {
            return;
        };
        let Some(changed) = repository.diff_of(self.editors.group.active()) else {
            return;
        };
        let Some(format) = image_format(changed.file.path()) else {
            return;
        };
        if repository
            .image_diff
            .as_ref()
            .is_some_and(|images| images.patch == changed.patch)
        {
            return;
        }
        let patch = changed.patch.clone();
        let sources = sources(changed, &repository.root);
        let [original, modified] = sources
            .each_ref()
            .map(|source| source.as_ref().map(|_| None));
        let root = repository.root.clone();
        let svg_renderer = cx.svg_renderer();
        let read = super::spawn_git(cx.background_executor(), &self.git_log, move || {
            read(root, sources, format, svg_renderer)
        });
        let read_for = patch.clone();
        let load = cx.spawn(async move |this, cx| {
            let [original, modified] = read.await;
            this.update(cx, |this, cx| {
                let images = this
                    .repository
                    .as_mut()
                    .and_then(|repository| repository.image_diff.as_mut())
                    .filter(|images| images.patch == read_for);
                // Replaced while it was read: what was read goes unused.
                let Some(images) = images else {
                    for image in [original, modified].into_iter().flatten().flatten() {
                        image.release(cx);
                    }
                    return;
                };
                images.original = images.original.as_ref().map(|_| original);
                images.modified = images.modified.as_ref().map(|_| modified);
                cx.notify();
            })
            .ok();
        });
        let replaced = repository.image_diff.replace(ImageDiff {
            patch,
            original,
            modified,
            _load: load,
        });
        if let Some(replaced) = replaced {
            replaced.release(cx);
        }
    }

    /// The active diff tab's image versions, when it shows an image; empty
    /// until they are read for its patch.
    pub(super) fn render_image_diff(&self, cx: &App) -> Option<AnyElement> {
        let repository = self.repository.as_ref()?;
        let changed = repository.diff_of(self.editors.group.active())?;
        image_format(changed.file.path())?;
        let images = repository
            .image_diff
            .as_ref()
            .filter(|images| images.patch == changed.patch);
        let Some(images) = images else {
            return Some(div().size_full().into_any_element());
        };
        let side = |id: &'static str, version: &Version| {
            div()
                .flex_1()
                .min_w_0()
                .h_full()
                .child(render_preview(id, version.as_ref(), cx))
        };
        let both = images.original.is_some() && images.modified.is_some();
        Some(
            h_flex()
                .size_full()
                .when_some(images.original.as_ref(), |this, version| {
                    this.child(side("image-original", version))
                })
                .when(both, |this| {
                    this.child(
                        div()
                            .w(px(1.))
                            .h_full()
                            .bg(theme::colors::side_by_side_border()),
                    )
                })
                .when_some(images.modified.as_ref(), |this, version| {
                    this.child(side("image-modified", version))
                })
                .into_any_element(),
        )
    }

    /// Whether the active tab is a diff of an image, which has no changes
    /// to step through or lay out inline.
    pub(super) fn is_image_diff(&self) -> bool {
        self.active_diff()
            .is_some_and(|changed| image_format(changed.file.path()).is_some())
    }
}
