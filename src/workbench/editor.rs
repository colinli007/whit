//! The editor area: the tabs, the active tab's path as breadcrumbs, and its
//! content, a diff or a file to edit.
use gpui_kit::component::{
    ActiveTheme as _, Icon, Sizable as _,
    button::{Button, ButtonVariants as _},
    diff::{Diff, DiffHunkSeparator},
    h_flex,
    input::{Editor, EditorState},
    menu::{ContextMenuExt as _, DropdownMenu as _, PopupMenu},
    v_flex,
};
use serde_json::Value;
use gpui_kit::{TestSupportExt as _, prelude::FluentBuilder as _, *};

use super::{
    CommitView, LoadState, Repository, Workbench, git_blame, paths_of, replace_preview, save_conflict, tab_actions,
    tab_menu::tab_menu,
    editor_group::{OutputTab, Rev, TabKey, display_path, home_dir},
    file_buffer::{Content, FileBuffer, Reopen},
    image_preview::render_preview,
    scm_panel::{TITLE_ACTION_SIZE, icon_button},
};
use crate::{
    CloseAllTabsInGroup, CloseSavedTabs, ConfigureEditors, GoToNextChange, GoToPreviousChange,
    OpenMarkdownPreview,
    ShowOpenTabs, StageDiffFile, ToggleInlineView, TogglePreviewEditors,
    ToggleUseInlineViewWhenSpaceIsLimited, UnstageDiffFile,
    codicons::Codicon,
    file_icons,
    git::{ChangeGroup, ChangedFile, StatusLetter},
    settings::SettingsStore,
    theme::{self, colors},
};

/// VS Code's notice for a file its editor cannot show.
pub(super) const UNSUPPORTED_FILE: &str =
    "此文件是二进制文件或使用了不受支持的文本编码，所以无法在文本编辑器中显示。";

/// Where a dragged tab goes: beside the tab at `index`, on `side`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct DropTarget {
    index: usize,
    right: bool,
}

/// A tab being dragged, and what its drag image shows.
#[derive(Clone)]
pub(super) struct DraggedTab {
    key: TabKey,
    title: SharedString,
    icon: TabIcon,
}

#[derive(Clone)]
enum TabIcon {
    Codicon(Codicon),
    File(SharedString),
}

impl TabIcon {
    fn render(&self) -> AnyElement {
        match self {
            TabIcon::Codicon(codicon) => Icon::new(*codicon).size(px(16.)).into_any_element(),
            TabIcon::File(path) => img(path.clone()).size(px(16.)).flex_none().into_any_element(),
        }
    }
}

impl Render for DraggedTab {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        h_flex()
            .h(px(35.))
            .pl(px(10.))
            .pr(px(10.))
            .gap(px(6.))
            .bg(theme.tab_active)
            .text_color(theme.tab_active_foreground)
            .text_size(px(13.))
            .opacity(0.8)
            .child(self.icon.render())
            .child(self.title.clone())
    }
}

/// What a tab shows of itself.
pub(super) struct TabLabel {
    pub(super) title: SharedString,
    /// The folder, for telling apart open files of the same name.
    folder: Option<SharedString>,
    /// A diff's status letter.
    letter: Option<(&'static str, Hsla)>,
    dirty: bool,
    deleted: bool,
}

impl Workbench {
    /// The editor area. With no folder open and no tab, it shows the
    /// welcome page, as Zed's empty pane does (`crates/workspace/src/
    /// pane.rs`, the welcome page in the placeholder of a pane without
    /// worktrees).
    pub(super) fn render_editor(&self, cx: &mut Context<Self>) -> AnyElement {
        let repository = self.repository.as_ref();
        let active = self.editors.group.active().cloned();
        let welcome = (repository.is_none() && active.is_none())
            .then(|| self.render_welcome(cx).into_any_element());
        let (danger, muted, background) = {
            let theme = cx.theme();
            (theme.danger, theme.muted_foreground, theme.background)
        };
        // A commit that could not be read says why, as a failed load does.
        let commit_error = match &active {
            Some(TabKey::Commit { hash }) => match self.editors.commits.get(hash) {
                Some(CommitView { patch: Some(Err(error)), .. }) => Some(error.clone()),
                _ => None,
            },
            _ => None,
        };
        let message = repository.and_then(|repository| {
            match (&repository.load_state, &active) {
                (
                    _,
                    Some(
                        TabKey::File(_)
                        | TabKey::Revision { .. }
                        | TabKey::Compare { .. }
                        | TabKey::Settings
                        | TabKey::SaveConflict(_)
                        | TabKey::ReplacePreview(_)
                        | TabKey::Output(_),
                    ),
                ) => None,
                (_, Some(TabKey::Commit { .. })) => commit_error.map(|error| (error, danger)),
                (LoadState::Failed(message), _) => Some((message.clone(), danger)),
                (LoadState::Loading, _) if repository.snapshot.is_none() => {
                    Some(("正在读取改动…".into(), muted))
                }
                (_, None) if repository.files().is_empty() => {
                    Some(("没有未提交的改动".into(), muted))
                }
                (_, None) => Some(("在左侧选择一个文件".into(), muted)),
                _ => None,
            }
        });
        let output = match &active {
            Some(TabKey::Output(output)) => self.editors.outputs.get(output),
            _ => None,
        };
        let file = match (self.editors.active_revision(), output) {
            (Some(view), _) => {
                let view = view.read(cx);
                Some(render_content(view.content(), view.editor(), true, cx))
            }
            (None, Some(view)) => Some(render_text(view.read(cx).editor(), true)),
            (None, None) => self.editors.active_buffer().map(|buffer| {
                let buffer = buffer.read(cx);
                match buffer.preview() {
                    Some(preview) => preview.clone().into_any_element(),
                    None => render_content(buffer.content(), buffer.editor(), false, cx),
                }
            }),
        };
        let image_diff = self.render_image_diff(cx);
        // A commit shows each file under its header, as VS Code's multi-diff
        // editor does; a diff tab holds one file and needs none.
        let headers = matches!(active, Some(TabKey::Commit { .. }));
        let settings = matches!(active, Some(TabKey::Settings))
            .then(|| self.editors.settings.as_ref())
            .flatten()
            .map(|open| open.editor.clone());

        v_flex()
            .size_full()
            .bg(background)
            .when_some(active, |this, active| {
                // A comparison's path is its right side's, as a diff's.
                let path = match &active {
                    TabKey::Compare { right, .. } => right.clone(),
                    _ => self.tab_path(&active),
                };
                // The settings page and a commit have no path to show.
                let breadcrumbs =
                    !matches!(active, TabKey::Settings | TabKey::Commit { .. } | TabKey::Output(_));
                this.child(self.render_tab_bar(&active, cx))
                    .when(breadcrumbs, |this| this.child(render_breadcrumbs(&path, cx)))
            })
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    // The diff stays mounted whatever shows, the welcome page
                    // too: it measures its viewport while painting and asks
                    // for a relayout from there, which GPUI drops mid-draw.
                    // Mounting it only once a diff tab is active can leave it
                    // blank until some unrelated event redraws.
                    .child(
                        Diff::new(&self.editors.diff)
                            .size_full()
                            .header_visible(headers)
                            .hunk_separator(DiffHunkSeparator::LineInfo)
                            .change_colors(theme::colors::diff())
                            // VS Code's macOS line height: the font size times 1.5.
                            .line_height_ratio(1.5)
                            .guides(theme::colors::guides())
                            .overview_ruler(true)
                            .border_0(),
                    )
                    // What covers the diff takes the pointer over it: the diff
                    // below would take the keyboard on a press.
                    .when_some(file, |this, file| {
                        this.child(div().absolute().inset_0().occlude().bg(background).child(file))
                    })
                    .when_some(image_diff, |this, images| {
                        this.child(div().absolute().inset_0().occlude().bg(background).child(images))
                    })
                    .when_some(settings, |this, settings| {
                        this.child(div().absolute().inset_0().occlude().bg(background).child(settings))
                    })
                    .when_some(message, |this, (message, color)| {
                        this.child(centered_message("diff-message", message, color, background))
                    })
                    .when_some(welcome, |this, welcome| {
                        this.child(div().absolute().inset_0().occlude().bg(background).child(welcome))
                    }),
            )
            .into_any_element()
    }

    /// How a tab's path shows: a diff's as git names it, a file's relative
    /// to the repository or from `~` outside it.
    pub(super) fn tab_path(&self, key: &TabKey) -> SharedString {
        match key {
            TabKey::Diff { path, .. } | TabKey::Revision { path, .. } => path.clone(),
            TabKey::Commit { hash } => self.commit_title(hash),
            TabKey::Compare { left, right } => format!("{left} ↔ {right}").into(),
            TabKey::Settings => "设置".into(),
            TabKey::Output(output) => output.title().into(),
            TabKey::File(path) | TabKey::SaveConflict(path) | TabKey::ReplacePreview(path) => {
                let root = self.repository.as_ref().map(|repository| repository.root.as_path());
                display_path(path, root, home_dir().as_deref()).into()
            }
        }
    }

    fn render_tab_bar(&self, active: &TabKey, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let tab_bar = theme.tab_bar;
        let group = &self.editors.group;
        // VS Code sets the sticky tabs off with `tab.lastPinnedBorder` when
        // ordinary tabs follow them.
        let last_sticky = (group.sticky_count() < group.tabs().len())
            .then(|| group.sticky_count().checked_sub(1))
            .flatten();
        let tabs: Vec<AnyElement> = group
            .tabs()
            .iter()
            .enumerate()
            .map(|(ix, key)| {
                let label = self.tab_label(key, cx);
                self.render_tab(ix, key, key == active, Some(ix) == last_sticky, label, cx)
            })
            .collect();
        // Past the last tab, a drop moves the tab to the end.
        let last = self.editors.group.tabs().len().saturating_sub(1);
        let tail = div()
            .id("editor-tabs-tail")
            .test_support()
            .flex_1()
            .min_w(px(20.))
            .h_full()
            .on_drag_move(cx.listener(move |this, event: &DragMoveEvent<DraggedTab>, _, cx| {
                if event.bounds.contains(&event.event.position) {
                    this.set_drop_target(Some(DropTarget { index: last, right: true }), cx);
                }
            }))
            .on_drop(cx.listener(|this, dragged: &DraggedTab, window, cx| {
                this.drop_tab(&dragged.key, window, cx)
            }));
        let tools = match active {
            TabKey::Diff { .. } | TabKey::Commit { .. } | TabKey::Compare { .. } => self
                .repository
                .as_ref()
                .map(|repository| self.render_diff_tools(repository, cx)),
            TabKey::Settings => Some(render_settings_tools(cx)),
            TabKey::File(_) => self.render_file_tools(cx),
            TabKey::Revision { path, .. } => Some(self.render_revision_tools(path, cx)),
            TabKey::Output(_) | TabKey::ReplacePreview(_) => None,
            TabKey::SaveConflict(path) => Some(self.render_save_conflict_tools(path, cx)),
        };
        // Every tab's bar ends with 「更多操作...」.
        let tools = tools
            .unwrap_or_else(editor_actions)
            .child(self.render_more_actions(active, cx));

        h_flex()
            .h(px(35.))
            .flex_none()
            .bg(tab_bar)
            .child(
                h_flex()
                    .id("editor-tabs")
                    .h_full()
                    .flex_1()
                    .min_w_0()
                    .overflow_x_scroll()
                    .track_scroll(&self.editors.tab_scroll)
                    .children(tabs)
                    .child(tail),
            )
            .child(tools)
            .into_any_element()
    }

    fn render_tab(
        &self,
        index: usize,
        key: &TabKey,
        is_active: bool,
        last_sticky: bool,
        label: TabLabel,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        let (background, foreground) = if is_active {
            (theme.tab_active, theme.tab_active_foreground)
        } else {
            (theme.tab, theme.tab_foreground)
        };
        let muted = theme.muted_foreground;
        let hovered = self.editors.hovered_tab.as_ref() == Some(key);
        let id = tab_id(key);
        let id = id.as_ref();
        let path = self.tab_path(key);
        let icon = match key {
            TabKey::Settings => TabIcon::Codicon(Codicon::Settings),
            TabKey::Commit { .. } => TabIcon::Codicon(Codicon::DiffMultiple),
            TabKey::Compare { right, .. } => TabIcon::File(file_icons::icon_for(right)),
            _ => TabIcon::File(file_icons::icon_for(&path)),
        };
        let dragged = DraggedTab {
            key: key.clone(),
            title: label.title.clone(),
            icon: icon.clone(),
        };
        let icon = icon.render();
        // VS Code's 1px line beside the tab a drag would drop at
        // (`tab.dragAndDropBorder`), on the half the pointer is over.
        let drop_line = self
            .editors
            .drop_target
            .filter(|target| target.index == index && cx.has_active_drag())
            .map(|target| {
                div()
                    .id(SharedString::from(format!("{id}-drop-{}", if target.right { "right" } else { "left" })))
                    .test_support()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .w(px(1.))
                    .map(|this| if target.right { this.right_0() } else { this.left_0() })
                    .bg(colors::tab_drag_and_drop_border())
            });
        let tooltip: SharedString = if label.deleted {
            format!("{path} (已删除)").into()
        } else {
            path
        };
        let sticky = self.editors.group.is_sticky(key);
        // VS Code's dirty dot takes the close button's place until the
        // pointer is over the tab. A sticky tab has its pin there instead,
        // always shown, dirty while the file has unsaved edits.
        let slot = if sticky {
            let unstick = key.clone();
            let icon = if label.dirty && !hovered {
                Codicon::PinnedDirty
            } else {
                Codicon::Pinned
            };
            Button::new(SharedString::from(format!("{id}-unpin")))
                .ghost()
                .xsmall()
                .icon(Icon::new(icon))
                .tooltip("取消固定编辑器")
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.unstick_tab(&unstick, cx)
                }))
                .into_any_element()
        } else if label.dirty && !hovered {
            div()
                .id(SharedString::from(format!("{id}-dirty")))
                .test_support()
                .size(px(8.))
                .rounded_full()
                .bg(foreground)
                .into_any_element()
        } else if is_active || hovered {
            let close = key.clone();
            Button::new(SharedString::from(format!("{id}-close")))
                .ghost()
                .xsmall()
                .icon(Icon::new(Codicon::Close))
                .tooltip("关闭")
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.request_close_tab(close.clone(), window, cx)
                }))
                .into_any_element()
        } else {
            div().into_any_element()
        };
        let hover_key = key.clone();
        let click_key = key.clone();
        let middle_key = key.clone();
        let enable_preview = SettingsStore::global(cx).values().enable_preview;
        let menu_sections = tab_menu(key, &self.editors.group, enable_preview, self.can_preview_tab(key, cx));
        let (menu_target, menu_this, menu_focus) =
            (key.clone(), cx.entity().downgrade(), self.focus_handle.clone());

        h_flex()
            .id(SharedString::from(id.to_owned()))
            .test_support()
            .aria_label(label.title.clone())
            .relative()
            .h_full()
            .flex_none()
            .pl(px(10.))
            .pr(px(4.))
            .gap(px(6.))
            .bg(background)
            .text_color(foreground)
            .border_r_1()
            .border_color(if last_sticky {
                theme::colors::tab_last_pinned_border()
            } else {
                theme::colors::tab_border()
            })
            .cursor_pointer()
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                let editors = &mut this.editors;
                let now = hovered.then(|| hover_key.clone());
                if editors.hovered_tab != now
                    && (*hovered || editors.hovered_tab.as_ref() == Some(&hover_key))
                {
                    editors.hovered_tab = now;
                    cx.notify();
                }
            }))
            // A double click keeps a preview tab, as in VS Code.
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                if event.click_count() >= 2 {
                    this.keep_tab(&click_key, cx);
                }
                this.activate_tab(&click_key, window, cx);
            }))
            // Not a sticky tab, VS Code's `preventPinnedEditorClose`.
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(move |this, _, window, cx| {
                    if !this.editors.group.is_sticky(&middle_key) {
                        this.request_close_tab(middle_key.clone(), window, cx)
                    }
                }),
            )
            .tooltip(move |window, cx| {
                gpui_kit::component::tooltip::Tooltip::new(tooltip.clone()).build(window, cx)
            })
            .on_drag(dragged, |dragged, _, _, cx| cx.new(|_| dragged.clone()))
            .on_drag_move(cx.listener(move |this, event: &DragMoveEvent<DraggedTab>, _, cx| {
                let bounds = event.bounds;
                let pointer = event.event.position;
                if bounds.contains(&pointer) {
                    // VS Code's `getTabDragOverLocation`: the left half or the right.
                    let right = pointer.x - bounds.left() > bounds.size.width / 2.;
                    this.set_drop_target(Some(DropTarget { index, right }), cx);
                }
            }))
            .on_drop(cx.listener(|this, dragged: &DraggedTab, window, cx| {
                this.drop_tab(&dragged.key, window, cx)
            }))
            .children(drop_line)
            // The menu acts on this tab; the active one stays.
            .context_menu(move |menu, _, _| {
                tab_actions::tab_context_menu(
                    menu.action_context(menu_focus.clone()),
                    &menu_this,
                    &menu_target,
                    &menu_sections,
                )
            })
            .child(icon)
            .child(
                div()
                    .when(self.editors.group.is_preview(key), |this| this.italic())
                    .when(label.deleted, |this| this.line_through())
                    .child(label.title),
            )
            .when_some(label.folder, |this, folder| {
                this.child(
                    div()
                        .id(SharedString::from(format!("{id}-folder")))
                        .test_support()
                        .aria_label(folder.clone())
                        .text_size(px(12.))
                        .text_color(muted)
                        .child(folder),
                )
            })
            .when_some(label.letter, |this, (letter, color)| {
                this.child(div().text_size(px(12.)).text_color(color).child(letter))
            })
            .child(
                h_flex()
                    .size(px(20.))
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .child(slot),
            )
            .into_any_element()
    }

    pub(super) fn tab_label(&self, key: &TabKey, cx: &App) -> TabLabel {
        let title = |key: &TabKey| -> SharedString {
            let path = self.tab_path(key);
            let name = path.rsplit('/').next().unwrap_or_default().to_owned();
            match key {
                // Named as it was opened: 「new.rs (未跟踪)」, 「old.rs (已删除)」.
                TabKey::File(_) | TabKey::Revision { .. } => match self.editors.group.suffix(key) {
                    Some(suffix) => format!("{name} ({suffix})").into(),
                    None => name.into(),
                },
                TabKey::Settings | TabKey::Output(_) => name.into(),
                TabKey::Commit { .. } => path,
                // VS Code's `sideBySideLabels`, 「{0} ↔ {1}」.
                TabKey::Compare { left, right } => {
                    let name = |path: &str| path.rsplit('/').next().unwrap_or_default().to_owned();
                    format!("{} ↔ {}", name(left), name(right)).into()
                }
                TabKey::SaveConflict(path) => save_conflict::title(path).into(),
                TabKey::ReplacePreview(path) => replace_preview::title(path).into(),
                TabKey::Diff { group, .. } => {
                    let side = match group {
                        ChangeGroup::Staged => "索引",
                        ChangeGroup::Changes | ChangeGroup::Merge => "工作树",
                    };
                    format!("{name} ({side})").into()
                }
            }
        };
        let own = title(key);
        // VS Code adds the folder when another open tab has the same label.
        let folder = self
            .editors
            .group
            .tabs()
            .iter()
            .any(|other| other != key && title(other) == own)
            .then(|| {
                self.tab_path(key)
                    .rsplit_once('/')
                    .map(|(folder, _)| folder.to_owned().into())
            })
            .flatten();
        let (letter, dirty, deleted) = match key {
            TabKey::Diff { group, path } => (
                self.repository
                    .as_ref()
                    .and_then(|repository| repository.file(*group, path))
                    .map(|changed| (changed.letter.as_str(), changed.letter.color())),
                false,
                false,
            ),
            TabKey::Revision { .. }
            | TabKey::Settings
            | TabKey::Commit { .. }
            | TabKey::Compare { .. }
            | TabKey::SaveConflict(_)
            | TabKey::ReplacePreview(_)
            | TabKey::Output(_) => (None, false, false),
            TabKey::File(path) => {
                let buffer = self.editors.buffers.get(path).map(|open| open.buffer.read(cx));
                (
                    None,
                    buffer.is_some_and(|buffer| buffer.is_dirty(cx)),
                    buffer.is_some_and(FileBuffer::is_deleted),
                )
            }
        };
        TabLabel {
            title: own,
            folder,
            letter,
            dirty,
            deleted,
        }
    }

    fn set_drop_target(&mut self, target: Option<DropTarget>, cx: &mut Context<Self>) {
        // A drag moves every frame: only a change redraws.
        if self.editors.drop_target != target {
            self.editors.drop_target = target;
            cx.notify();
        }
    }

    /// A tab dropped where the line is: moved there, as VS Code's `onDrop`
    /// takes one place off when the tab came from the left, and active.
    fn drop_tab(&mut self, key: &TabKey, window: &mut Window, cx: &mut Context<Self>) {
        let Some(target) = self.editors.drop_target.take() else {
            return;
        };
        let Some(from) = self.editors.group.tabs().iter().position(|tab| tab == key) else {
            return;
        };
        let mut to = target.index + usize::from(target.right);
        if from < to {
            to -= 1;
        }
        self.editors.group.move_to(key, to);
        self.activate_tab(key, window, cx);
    }

    /// A commit tab's title, VS Code's `<short hash> - <subject>`; the hash
    /// alone until the commit is read.
    pub(super) fn commit_title(&self, hash: &SharedString) -> SharedString {
        let short = git_blame::short_hash(hash);
        match self.editors.commits.get(hash).and_then(|view| view.details.as_ref()) {
            Some(details) => format!("{short} - {}", details.subject()).into(),
            None => short.to_owned().into(),
        }
    }

    /// A diff tab's title bar, VS Code's `editor/title` of a text diff in
    /// its order: 「打开文件」 (git's, `navigation` without an order, so
    /// first), the previous and next change (10, 11), the whitespace and
    /// unchanged-region toggles (20, 22) and 「更多操作...」. A commit tab, a
    /// multi-diff editor, has the change buttons and the inline toggle.
    fn render_diff_tools(&self, repository: &Repository, cx: &mut Context<Self>) -> Div {
        let active = self.editors.group.active();
        let commit = matches!(active, Some(TabKey::Commit { .. }));
        let has_changes = self.editors.diff.read(cx).has_changes();
        let values = SettingsStore::global(cx).values().clone();
        // As on the change's row, a deleted file has nothing to open.
        let open_path = repository
            .diff_of(active)
            .filter(|changed| changed.letter != StatusLetter::Deleted)
            .map(|changed| changed.file.path().clone());
        // An image has no changes to step through or lay out inline.
        let text = !self.is_image_diff();
        let change_button = |id: &'static str, icon, label: &str, key: &str| {
            icon_button(id, icon, TITLE_ACTION_SIZE, !has_changes).tooltip(format!("{label} ({key})"))
        };
        editor_actions()
            .when_some(open_path, |this, path| {
                this.child(
                    title_action("open-file", Codicon::GoToFile, "打开文件").on_click(
                        cx.listener(move |this, _, window, cx| {
                            this.open_changed_file(&path, super::OpenFrom::TitleBar, window, cx)
                        }),
                    ),
                )
            })
            .when(text, |this| {
                this.child(
                    change_button("previous-change", Codicon::ArrowUp, "上一个更改", "⇧⌥F5")
                        .on_click(cx.listener(|this, _, _, cx| this.move_to_change(false, cx))),
                )
                .child(
                    change_button("next-change", Codicon::ArrowDown, "下一个更改", "⌥F5")
                        .on_click(cx.listener(|this, _, _, cx| this.move_to_change(true, cx))),
                )
            })
            .when(text && commit, |this| {
                let split = values.diff_render_side_by_side;
                this.child(
                    title_action(
                        "toggle-inline",
                        if split {
                            Codicon::SplitVertical
                        } else {
                            Codicon::SplitHorizontal
                        },
                        if split {
                            "切换为内联视图"
                        } else {
                            "切换为并排视图"
                        },
                    )
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.toggle_inline_view(&ToggleInlineView, window, cx)
                    })),
                )
            })
            .when(text && !commit, |this| {
                this.child(
                    title_toggle(
                        "toggle-whitespace",
                        Codicon::Whitespace,
                        "显示前导/尾随空格差异",
                        !values.diff_ignore_trim_whitespace,
                    )
                    .on_click(cx.listener(|this, _, window, cx| {
                        let ignore = SettingsStore::global(cx).values().diff_ignore_trim_whitespace;
                        let value = Value::Bool(!ignore);
                        this.write_setting("diffEditor.ignoreTrimWhitespace", value, window, cx);
                    })),
                )
                .child(
                    title_toggle(
                        "toggle-unchanged-regions",
                        Codicon::Map,
                        "切换折叠未更改的区域",
                        values.diff_hide_unchanged_regions,
                    )
                    .on_click(cx.listener(|this, _, window, cx| {
                        let hide = SettingsStore::global(cx).values().diff_hide_unchanged_regions;
                        let id = "diffEditor.hideUnchangedRegions.enabled";
                        this.write_setting(id, Value::Bool(!hide), window, cx);
                    })),
                )
            })
    }

    /// 「更多操作...」, the end of every tab's bar: VS Code's `EditorTitle`
    /// menu, its groups in order. A text diff has its own two first
    /// (`1_diff`); git's stage items follow (`2_git`); then the editor
    /// area's (`3_open`, `5_close`, `7_settings`, `9_configure`).
    fn render_more_actions(&self, active: &TabKey, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let values = SettingsStore::global(cx).values().clone();
        let diff = matches!(active, TabKey::Diff { .. } | TabKey::Compare { .. }) && !self.is_image_diff();
        let narrow = self.editors.diff.read(cx).breakpoint_reached();
        let git_items = self.git_items(active);
        let busy = self.repository.as_ref().is_some_and(Repository::is_busy);
        let focus = self.focus_handle.clone();
        title_action("editor-more", Codicon::Ellipsis, "更多操作...").dropdown_menu(
            move |menu: PopupMenu, _, _| {
                menu.action_context(focus.clone())
                    .when(diff, |menu| {
                        menu.menu_with_check(
                            "内联视图",
                            !values.diff_render_side_by_side,
                            Box::new(ToggleInlineView),
                        )
                        .when(narrow, |menu| {
                            menu.menu_with_check(
                                "空间受限时使用内联视图",
                                values.diff_use_inline_view_when_space_is_limited,
                                Box::new(ToggleUseInlineViewWhenSpaceIsLimited),
                            )
                        })
                        .separator()
                    })
                    .when(!git_items.is_empty(), |mut menu| {
                        for (label, action) in &git_items {
                            menu = menu.menu_with_disabled(*label, action.boxed_clone(), busy);
                        }
                        menu.separator()
                    })
                    .menu("显示打开的编辑器", Box::new(ShowOpenTabs))
                    .separator()
                    .menu("全部关闭", Box::new(CloseAllTabsInGroup))
                    .menu("关闭已保存", Box::new(CloseSavedTabs))
                    .separator()
                    .menu_with_check(
                        "启用预览编辑器",
                        values.enable_preview,
                        Box::new(TogglePreviewEditors),
                    )
                    .separator()
                    .menu("配置编辑器", Box::new(ConfigureEditors))
            },
        )
    }

    /// git's `git.stage` and `git.unstage` in 「更多操作...」 (`2_git`): on a
    /// diff, by the side the right one is, the working file or the index;
    /// on a file's tab, by the groups the file is in (`file-editor`「文件标签
    /// 的暂存操作」).
    fn git_items(&self, active: &TabKey) -> Vec<(&'static str, Box<dyn Action>)> {
        let stage = || ("暂存更改", Box::new(StageDiffFile) as Box<dyn Action>);
        let unstage = || ("取消暂存更改", Box::new(UnstageDiffFile) as Box<dyn Action>);
        match active {
            TabKey::Diff { group: ChangeGroup::Changes, .. } => vec![stage()],
            TabKey::Diff { group: ChangeGroup::Staged, .. } => vec![unstage()],
            TabKey::File(_) => [
                self.active_change(ChangeGroup::Changes).map(|_| stage()),
                self.active_change(ChangeGroup::Staged).map(|_| unstage()),
            ]
            .into_iter()
            .flatten()
            .collect(),
            _ => Vec::new(),
        }
    }

    /// A 「解决保存冲突」 tab's buttons, VS Code's `acceptLocalChanges` and
    /// `revertLocalChanges`.
    fn render_save_conflict_tools(&self, path: &std::sync::Arc<std::path::Path>, cx: &mut Context<Self>) -> Div {
        let (accept, revert) = (path.clone(), path.clone());
        editor_actions()
            .child(
                title_action("accept-local-changes", Codicon::Check, "使用所做的更改并覆盖文件内容")
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.accept_local_changes(accept.clone(), window, cx)
                    })),
            )
            .child(
                title_action("revert-local-changes", Codicon::Discard, "放弃所做的更改并恢复到文件内容")
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.revert_local_changes(revert.clone(), window, cx)
                    })),
            )
    }

    /// A revision tab's 「打开文件」, as on a diff tab: the file as it is on
    /// disk, unless the change deleted it.
    fn render_revision_tools(&self, path: &SharedString, cx: &mut Context<Self>) -> Div {
        let deleted = self.repository.as_ref().is_none_or(|repository| {
            repository.files().iter().any(|changed| {
                changed.file.path() == path && changed.letter == StatusLetter::Deleted
            })
        });
        let path = path.clone();
        editor_actions()
            .when(!deleted, |this| {
                this.child(
                    title_action("open-file", Codicon::GoToFile, "打开文件").on_click(
                        cx.listener(move |this, _, window, cx| {
                            this.open_changed_file(&path, super::OpenFrom::TitleBar, window, cx)
                        }),
                    ),
                )
            })
    }

    /// A file tab's switch between its source and how it shows otherwise: a
    /// Markdown file's preview (`markdown.showPreview`, `markdown.showSource`),
    /// or an SVG's image (`imagePreview.reopenAsText`, `reopenAsPreview`).
    fn render_file_tools(&self, cx: &mut Context<Self>) -> Option<Div> {
        let buffer = self.editors.active_buffer()?.clone();
        if buffer.read(cx).preview().is_some() {
            return Some(editor_actions().child(
                title_action("show-source", Codicon::GoToFile, "显示源").on_click(cx.listener(
                    move |this, _, window, cx| {
                        buffer.update(cx, |buffer, cx| buffer.show_source(cx));
                        this.focus_active_tab(window, cx);
                    },
                )),
            ));
        }
        if buffer.read(cx).can_preview() {
            return Some(editor_actions().child(
                icon_button("open-preview", Codicon::Preview, TITLE_ACTION_SIZE, false)
                    .tooltip(format!("{} ({})", "打开预览", "⇧⌘V"))
                    .on_click(cx.listener(
                    |this, _, window, cx| this.open_active_preview(&OpenMarkdownPreview, window, cx),
                )),
            ));
        }
        let (icon, tooltip) = match buffer.read(cx).can_reopen(cx)? {
            Reopen::AsText => (Codicon::GoToFile, "以源文本形式重新打开"),
            Reopen::AsPreview => (Codicon::Preview, "以图像预览形式重新打开"),
        };
        Some(
            editor_actions().child(title_action("reopen-file", icon, tooltip).on_click(cx.listener(
                move |this, _, window, cx| {
                    buffer.update(cx, |buffer, cx| buffer.reopen(window, cx));
                    this.focus_active_tab(window, cx);
                },
            ))),
        )
    }

    fn move_to_change(&mut self, next: bool, cx: &mut Context<Self>) {
        self.editors.diff.update(cx, |diff, cx| diff.go_to_change(next, cx));
    }

    /// ⌥F5 and ⇧⌥F5: on whatever has the keyboard, while a diff shows.
    pub(super) fn go_to_next_change(&mut self, _: &GoToNextChange, _: &mut Window, cx: &mut Context<Self>) {
        if self.shows_diff() {
            self.move_to_change(true, cx);
        }
    }

    pub(super) fn go_to_previous_change(
        &mut self,
        _: &GoToPreviousChange,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.shows_diff() {
            self.move_to_change(false, cx);
        }
    }

    /// Whether the active tab is a diff or a commit tab, VS Code's
    /// `textCompareEditorVisible`; an image's diff has no text to compare.
    fn shows_diff(&self) -> bool {
        matches!(
            self.editors.group.active(),
            Some(TabKey::Diff { .. } | TabKey::Commit { .. } | TabKey::Compare { .. })
        ) && !self.is_image_diff()
    }

    /// 「内联视图」: `diffEditor.renderSideBySide` turned over.
    pub(super) fn toggle_inline_view(&mut self, _: &ToggleInlineView, window: &mut Window, cx: &mut Context<Self>) {
        let side_by_side = SettingsStore::global(cx).values().diff_render_side_by_side;
        self.write_setting("diffEditor.renderSideBySide", Value::Bool(!side_by_side), window, cx);
    }

    /// 「空间受限时使用内联视图」: `useInlineViewWhenSpaceIsLimited` turned over.
    pub(super) fn toggle_use_inline_view_when_space_is_limited(
        &mut self,
        _: &ToggleUseInlineViewWhenSpaceIsLimited,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let inline = SettingsStore::global(cx).values().diff_use_inline_view_when_space_is_limited;
        let id = "diffEditor.useInlineViewWhenSpaceIsLimited";
        self.write_setting(id, Value::Bool(!inline), window, cx);
    }

    /// The change in `group` the active tab shows: a diff's of that group,
    /// or a file tab's file there.
    fn active_change(&self, group: ChangeGroup) -> Option<&ChangedFile> {
        let repository = self.repository.as_ref()?;
        match self.editors.group.active()? {
            TabKey::Diff { group: shown, .. } if *shown == group => self.active_diff(),
            TabKey::File(path) => repository.file(group, &repository.relative(path)?),
            _ => None,
        }
    }

    /// 「暂存更改」 of 「更多操作...」, the row button's: the whole file.
    pub(super) fn stage_diff_file(&mut self, _: &StageDiffFile, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(changed) = self.active_change(ChangeGroup::Changes).cloned() {
            self.stage_changes(vec![changed], window, cx);
        }
    }

    /// 「取消暂存更改」 of 「更多操作...」.
    pub(super) fn unstage_diff_file(&mut self, _: &UnstageDiffFile, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(changed) = self.active_change(ChangeGroup::Staged) {
            let paths = vec![paths_of(changed)];
            self.unstage(paths, window, cx);
        }
    }
}

/// A title bar toggle: VS Code's editor title tool bar highlights a toggle
/// that is on (`highlightToggledItems`) with `actionBar.toggledBackground`.
fn title_toggle(id: &'static str, icon: impl Into<Icon>, tooltip: &'static str, on: bool) -> Button {
    title_action(id, icon, tooltip)
        .toggled(on)
        .when(on, |this| this.bg(colors::action_bar_toggled_background()))
}

/// The element id of a tab, by what it shows.
pub(super) fn tab_id(key: &TabKey) -> SharedString {
    match key {
        TabKey::File(path) => format!("tab-file-{}", path.display()).into(),
        TabKey::Diff { group, path } => format!("tab-{}-{path}", group.key()).into(),
        TabKey::Revision { path, rev } => {
            let rev = match rev {
                Rev::Head => "head",
                Rev::Index => "index",
            };
            format!("tab-{rev}-{path}").into()
        }
        TabKey::Commit { hash } => format!("tab-commit-{hash}").into(),
        TabKey::Compare { left, right } => format!("tab-compare-{left}-{right}").into(),
        TabKey::Settings => "tab-settings".into(),
        TabKey::Output(OutputTab::GitLog) => "tab-git-log".into(),
        TabKey::Output(OutputTab::CommandOutput(millis)) => format!("tab-git-error-{millis}").into(),
        TabKey::SaveConflict(path) => format!("tab-conflict-{}", path.display()).into(),
        TabKey::ReplacePreview(path) => format!("tab-replace-{}", path.display()).into(),
    }
}

/// The settings tab's button: VS Code's 「打开设置 (json)」, its
/// `preferences-open-settings` icon being `go-to-file`.
fn render_settings_tools(cx: &mut Context<Workbench>) -> Div {
    editor_actions().child(
        title_action("settings-open-json", Codicon::GoToFile, "打开设置 (json)").on_click(
            cx.listener(|this, _, window, cx| {
                this.open_user_settings_json(&crate::OpenUserSettingsJson, window, cx)
            }),
        ),
    )
}

/// The tab bar's actions as VS Code lays out `.editor-actions`: `padding: 0
/// 8px 0 4px`, and each `.action-item` with a 4px `margin-right`, the last
/// one's adding to the 8px.
fn editor_actions() -> Div {
    h_flex().h_full().pl(px(4.)).pr(px(12.)).gap(px(4.))
}

/// One of them: a 16px icon in a 22px square, as in every VS Code title bar.
fn title_action(id: &'static str, icon: impl Into<Icon>, tooltip: &'static str) -> Button {
    icon_button(id, icon, TITLE_ACTION_SIZE, false).tooltip(tooltip)
}

/// Text in the code editor, as a file, a revision and git's output show.
fn render_text(editor: &Entity<EditorState>, readonly: bool) -> AnyElement {
    Editor::new(editor)
        .size_full()
        .bordered(false)
        .appearance(false)
        .readonly(readonly)
        .into_any_element()
}

/// A file or revision tab's content: its editor, or why there is none.
fn render_content(
    content: &Content,
    editor: Option<&Entity<EditorState>>,
    readonly: bool,
    cx: &App,
) -> AnyElement {
    let theme = cx.theme();
    let (muted, danger, background) = (theme.muted_foreground, theme.danger, theme.background);
    match content {
        Content::Loading => div().into_any_element(),
        Content::Text(_) => render_text(editor.expect("text has an editor"), readonly),
        Content::Image(image) => render_preview("image-preview", Some(image), cx),
        Content::Unsupported => {
            centered_message("file-message", UNSUPPORTED_FILE.into(), muted, background)
        }
        Content::Failed(reason) => {
            centered_message("file-message", reason.clone(), danger, background)
        }
    }
}

fn centered_message(
    id: &'static str,
    message: SharedString,
    color: Hsla,
    background: Hsla,
) -> AnyElement {
    v_flex()
        .id(id)
        .test_support()
        .aria_label(message.clone())
        .absolute()
        .inset_0()
        .items_center()
        .justify_center()
        .px(px(20.))
        .bg(background)
        .text_color(color)
        .child(message)
        .into_any_element()
}

/// The open file's path, folder by folder, as VS Code's breadcrumbs.
fn render_breadcrumbs(path: &str, cx: &App) -> AnyElement {
    let theme = cx.theme();
    let segments: Vec<&str> = path.split('/').collect();
    let last = segments.len() - 1;
    let icon = file_icons::icon_for(path);
    h_flex()
        .id("breadcrumbs")
        .test_support()
        .aria_label(SharedString::from(path.to_owned()))
        .h(px(22.))
        .flex_none()
        .px(px(12.))
        .gap(px(2.))
        .text_size(px(12.))
        .text_color(theme.muted_foreground)
        .children(segments.into_iter().enumerate().map(move |(ix, segment)| {
            h_flex()
                .gap(px(2.))
                .when(ix == last, |this| {
                    this.child(img(icon.clone()).size(px(16.)))
                })
                .child(segment.to_owned())
                .when(ix < last, |this| {
                    this.child(Icon::new(Codicon::ChevronRight).size(px(14.)))
                })
        }))
        .into_any_element()
}
