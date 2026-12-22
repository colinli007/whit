//! The explorer side bar view as VS Code draws it: the title, the folder's
//! section, and its tree with git colors (`explorer`).
use std::{ops::Range, time::Duration};

use gpui_kit::component::{
    ActiveTheme as _, Icon,
    button::{Button, ButtonVariants as _},
    h_flex,
    menu::{ContextMenuExt as _, PopupMenu, PopupMenuItem},
    v_flex,
};
use gpui_kit::{TestSupportExt as _, prelude::FluentBuilder as _, *};

use super::{
    OpenAs,
    Repository, SideView, Workbench,
    editor_group::TabKey,
    explorer::{self, Row},
    markdown_links::is_markdown,
};
use crate::{
    CopyPath, CopyRelativePath, FindInFolder, OpenMarkdownPreview, RevealInFinder, codicons::Codicon, file_icons, git::StatusLetter,
    theme::colors,
};

/// The tree's keys beyond a list's.
pub const EXPLORER_CONTEXT: &str = "Explorer";

const ROW_HEIGHT: f32 = 22.;
/// `workbench.tree.indent`'s default.
const INDENT: f32 = 8.;
/// The row's padding before the first level of indent.
const ROW_INSET: f32 = 8.;
/// The folder arrow's box, `.monaco-tl-twistie`.
const TWISTIE: f32 = 16.;
/// How long a typed word lasts after its last key, VS Code's type
/// navigation `Event.debounce(…, 800)`.
const TYPE_PAUSE: Duration = Duration::from_millis(800);
/// `explorer.autoRevealExclude`'s default: the active file is not revealed
/// in or under these folders.
const AUTO_REVEAL_EXCLUDED: &[&str] = &["node_modules", "bower_components"];

/// The element id of an explorer row.
pub(super) fn explorer_row_id(path: &str) -> SharedString {
    format!("explorer-{path}").into()
}

/// The element id of a segment of a chain row, by the folder it stands for.
pub(super) fn explorer_segment_id(path: &str) -> SharedString {
    format!("explorer-segment-{path}").into()
}

/// The element id of an indent guide of a row, by its level.
pub(super) fn explorer_guide_id(path: &str, level: usize) -> SharedString {
    format!("explorer-guide-{level}-{path}").into()
}

/// What to do once folders are read.
pub(super) enum AfterRead {
    /// Show what they hold.
    Show,
    /// The folder was expanded unread: its single folders below open too.
    Expand(String),
    /// Focus, select and scroll to this path.
    Reveal(String),
    /// The folder a new entry is being named in was expanded unread: it
    /// opens as `Expand` does, and the box comes into view.
    Create(String),
}

/// A key of the tree, as VS Code's `list.*` commands take them on macOS.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ExplorerKey {
    /// ↓, ⌃N: `list.focusDown`.
    FocusNext,
    /// ↑, ⌃P: `list.focusUp`.
    FocusPrevious,
    /// Home: `list.focusFirst`, or a chain's first segment.
    FocusFirst,
    /// End: `list.focusLast`, or a chain's last segment.
    FocusLast,
    PageDown,
    PageUp,
    /// →: `list.expand`, or a chain's next segment.
    Expand,
    /// ←, ⌘↑: `list.collapse`, or a chain's previous segment.
    Collapse,
    /// ⌘←: `list.collapseAll`.
    CollapseAll,
    /// Space: `list.toggleExpand`, which selects a file.
    Toggle,
    /// ⌘↓: `explorer.openAndPassFocus` for a file, `list.select` for a
    /// folder.
    Open,
    /// Esc: `list.clear`.
    Clear,
    /// A character that may be typed: type navigation.
    Type(char),
}

impl ExplorerKey {
    /// The key `keystroke` is, if the tree takes it. Enter is not one: VS
    /// Code binds it to renaming, which Whit does not have yet.
    fn of(keystroke: &Keystroke) -> Option<Self> {
        let modifiers = keystroke.modifiers;
        let none = modifiers == Modifiers::none();
        let only = |held: Modifiers| modifiers == held;
        Some(match keystroke.key.as_str() {
            "down" if none => Self::FocusNext,
            "n" if only(Modifiers::control()) => Self::FocusNext,
            "up" if none => Self::FocusPrevious,
            "p" if only(Modifiers::control()) => Self::FocusPrevious,
            "home" if none => Self::FocusFirst,
            "end" if none => Self::FocusLast,
            "pagedown" if none => Self::PageDown,
            "pageup" if none => Self::PageUp,
            "right" if none => Self::Expand,
            "left" if none => Self::Collapse,
            "up" if only(Modifiers::command()) => Self::Collapse,
            "left" if only(Modifiers::command()) => Self::CollapseAll,
            "space" if none => Self::Toggle,
            "down" if only(Modifiers::command()) => Self::Open,
            "escape" if none => Self::Clear,
            _ => {
                // VS Code's `mightProducePrintableCharacter`: no ⌘, ⌃ or ⌥,
                // and not space, which expands.
                if modifiers.platform || modifiers.control || modifiers.alt || modifiers.function {
                    return None;
                }
                let mut chars = keystroke.key_char.as_deref()?.chars();
                let ch = chars.next().filter(|ch| !ch.is_whitespace() && !ch.is_control())?;
                if chars.next().is_some() {
                    return None;
                }
                Self::Type(ch)
            }
        })
    }
}

/// What a key does to the tree.
enum Step {
    /// Moves the focus to a row.
    Focus(usize),
    /// Moves the focused chain row's active segment.
    Segment(usize),
    /// Opens or closes a folder.
    Toggle(String),
    CollapseAll,
    /// Selects the row: a file opens, a folder opens or closes.
    Choose(Row),
    /// Neither focus nor selection.
    Clear,
}

/// How a row looks this frame.
struct RowLook {
    name_color: Hsla,
    decoration: Option<StatusLetter>,
    /// The selection background.
    selected: Option<Hsla>,
    /// `list.focusOutline`: the focused row of the focused tree.
    outlined: bool,
    /// The underlined segment of the focused chain row.
    active_segment: Option<usize>,
    /// The color of each level's guide, `None` where it does not show.
    guides: Vec<Option<Hsla>>,
}

impl Workbench {
    pub(super) fn render_explorer(
        &self,
        repository: &Repository,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let (sidebar, sidebar_border) = {
            let theme = cx.theme();
            (theme.sidebar, theme.sidebar_border)
        };
        let folder = repository
            .root
            .file_name()
            .map(|name| name.to_string_lossy().to_uppercase())
            .unwrap_or_default();
        let collapsed = repository.explorer_collapsed;
        let count = repository.explorer.rows().len();
        let focused = self.explorer_focus.contains_focused(window, cx);
        // VS Code's `.pane:hover` and `.pane:focus-within` over an expanded
        // header.
        let buttons = !collapsed && (self.explorer_pane_hovered || focused);

        let title = self.side_bar_title(repository, "EXPLORER", None, cx);

        let section = h_flex()
            .id("explorer-section")
            .test_support()
            .aria_label(SharedString::from(folder.clone()))
            .h(px(ROW_HEIGHT))
            .flex_none()
            .pl(px(2.))
            .pr(px(8.))
            .gap(px(2.))
            .bg(colors::side_bar_section_header())
            .cursor_pointer()
            .child(
                Icon::new(if collapsed {
                    Codicon::ChevronRight
                } else {
                    Codicon::ChevronDown
                })
                .size(px(16.)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(11.))
                    .font_weight(FontWeight::BOLD)
                    .child(folder),
            )
            .when(buttons, |this| {
                this.child(
                    section_button("explorer-new-file", Codicon::NewFile, "新建文件...").on_click(cx.listener(
                        |this, _, window, cx| {
                            cx.stop_propagation();
                            this.start_creating(false, window, cx)
                        },
                    )),
                )
                .child(
                    section_button("explorer-new-folder", Codicon::NewFolder, "新建文件夹...").on_click(cx.listener(
                        |this, _, window, cx| {
                            cx.stop_propagation();
                            this.start_creating(true, window, cx)
                        },
                    )),
                )
                .child(
                    section_button("explorer-refresh", Codicon::Refresh, "刷新资源管理器")
                        .on_click(cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            this.refresh_explorer(cx)
                        })),
                )
                .child(
                    section_button("explorer-collapse-all", Codicon::CollapseAll, "在资源管理器中折叠文件夹")
                        .on_click(cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            this.collapse_all_folders(cx)
                        })),
                )
            })
            .on_click(cx.listener(|this, _, _, cx| {
                if let Some(repository) = this.repository.as_mut() {
                    repository.explorer_collapsed = !repository.explorer_collapsed;
                    cx.notify();
                }
            }));

        let tree = (!collapsed).then(|| {
            div()
                .id("explorer-tree")
                .test_support()
                .track_focus(&self.explorer_focus)
                .flex_1()
                .min_h_0()
                .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                    this.explorer_hovered = *hovered;
                    cx.notify();
                }))
                .key_context(EXPLORER_CONTEXT)
                .on_key_down(cx.listener(Self::explorer_key_down))
                .on_scroll(cx.listener(|this, _: &ScrollEvent, window, cx| {
                    this.cancel_creating_out_of_view(window, cx)
                }))
                .on_action(cx.listener(|this, _: &FindInFolder, window, cx| this.find_in_focused_folder(window, cx)))
                // A right click focuses what is under the pointer, nothing on
                // the blank below the rows, before any menu is built (VS
                // Code's list `onContextMenu`); a row then takes the focus.
                .capture_any_mouse_down(cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    if event.button == MouseButton::Right
                        && let Some(repository) = this.repository.as_mut()
                    {
                        repository.explorer.focus(None);
                        cx.notify();
                    }
                }))
                // Rows keep their clicks: what comes here is the blank's. A
                // key's click, space or Enter on the focused tree, is not.
                .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                    if let ClickEvent::Mouse(click) = event {
                        this.blank_clicked(click.up.click_count, window, cx)
                    }
                }))
                .child(
                    uniform_list(
                        "explorer-rows",
                        count,
                        cx.processor(move |this, range: Range<usize>, _, cx| {
                            this.render_explorer_rows(range, focused, cx)
                        }),
                    )
                    .size_full()
                    // VS Code's `paddingBottom: ITEM_HEIGHT`: a blank row to
                    // click below the last.
                    .pb(px(ROW_HEIGHT))
                    .track_scroll(&repository.explorer_scroll),
                )
                .context_menu({
                    let this = cx.entity().downgrade();
                    move |menu, _, cx| explorer_menu(menu, &this, cx)
                })
        });

        let pane = v_flex()
            .id("explorer-pane")
            .flex_1()
            .min_h_0()
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                this.explorer_pane_hovered = *hovered;
                cx.notify();
            }))
            .child(section)
            .children(tree);

        v_flex()
            .size_full()
            .bg(sidebar)
            .border_r_1()
            .border_color(sidebar_border)
            .child(title)
            .child(pane)
    }

    fn render_explorer_rows(
        &mut self,
        range: Range<usize>,
        focused: bool,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let Some(repository) = self.repository.as_ref() else {
            return Vec::new();
        };
        let theme = cx.theme();
        let (foreground, list_hover) = (theme.foreground, theme.list_hover);
        let selected_background = if focused {
            colors::list_focused_selection()
        } else {
            theme.list_active
        };
        let explorer = &repository.explorer;
        let rows = explorer.rows();
        let (focused_ix, selected_ix) = (explorer.focused_ix(), explorer.selected_ix());
        range
            .map(|ix| {
                let row = &rows[ix];
                if row.is_new {
                    let indent = ROW_INSET + row.depth as f32 * INDENT;
                    let guides = self.explorer_guides(ix);
                    let guides = guide_lines(super::explorer_create::NEW_ENTRY_INPUT, &guides);
                    return self.render_new_row(row, indent, TWISTIE, guides, cx);
                }
                let ignored = repository
                    .snapshot
                    .as_ref()
                    .is_some_and(|snapshot| snapshot.is_ignored(&row.path));
                let decoration = repository.decorations.get(&row.path);
                let is_focused = focused_ix == Some(ix);
                let look = RowLook {
                    name_color: match decoration {
                        Some(letter) => letter.color(),
                        None if ignored => colors::ignored(),
                        None => foreground,
                    },
                    decoration,
                    selected: (selected_ix == Some(ix)).then_some(selected_background),
                    outlined: focused && is_focused,
                    active_segment: is_focused
                        .then(|| explorer.active_segment())
                        .flatten()
                        .filter(|_| row.segments.len() > 1),
                    guides: self.explorer_guides(ix),
                };
                self.render_explorer_row(row, look, list_hover, cx)
            })
            .collect()
    }

    /// The color of each level's indent guide on row `ix`, `None` where it
    /// does not show: the level of the focused and selected rows at all
    /// times, the others while the pointer is over the tree. Each level's
    /// guide belongs to the row's ancestor at that depth, found up the
    /// parents.
    pub(super) fn explorer_guides(&self, ix: usize) -> Vec<Option<Hsla>> {
        let Some(repository) = self.repository.as_ref() else {
            return Vec::new();
        };
        let explorer = &repository.explorer;
        let rows = explorer.rows();
        let active = explorer.active_levels();
        let mut guides = vec![None; rows[ix].depth];
        let mut parent = rows[ix].parent;
        while let Some(ancestor) = parent {
            guides[rows[ancestor].depth] = if active.contains(&Some(ancestor)) {
                Some(colors::tree_indent_guide())
            } else {
                self.explorer_hovered.then(colors::tree_inactive_indent_guide)
            };
            parent = rows[ancestor].parent;
        }
        guides
    }

    fn render_explorer_row(
        &self,
        row: &Row,
        look: RowLook,
        list_hover: Hsla,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let icon = if row.is_dir {
            file_icons::folder_icon(row.expanded)
        } else {
            file_icons::icon_for(&row.path)
        };
        let indent = ROW_INSET + row.depth as f32 * INDENT;
        let path = row.path.clone();
        let is_dir = row.is_dir;

        h_flex()
            .id(explorer_row_id(&row.path))
            .test_support()
            .aria_label(SharedString::from(row.name()))
            .aria_selected(look.selected.is_some())
            .relative()
            .h(px(ROW_HEIGHT))
            .w_full()
            .pl(px(indent))
            .pr(px(12.))
            .gap(px(6.))
            .cursor_pointer()
            .map(|this| match look.selected {
                Some(background) => this.bg(background),
                None => this.hover(move |style| style.bg(list_hover)),
            })
            // `list.focusOutline` inside the row, as in the source control view.
            .when(look.outlined, |this| {
                this.child(
                    div()
                        .absolute()
                        .inset_0()
                        .border_1()
                        .border_color(colors::list_focus_outline()),
                )
            })
            .children(guide_lines(&row.path, &look.guides))
            .child(
                div()
                    .w(px(TWISTIE))
                    .flex_none()
                    .flex()
                    .justify_center()
                    .when(is_dir, |this| {
                        this.child(
                            Icon::new(if row.expanded {
                                Codicon::ChevronDown
                            } else {
                                Codicon::ChevronRight
                            })
                            .size(px(16.)),
                        )
                    }),
            )
            .child(img(icon).size(px(16.)).flex_none())
            .child(self.render_row_name(row, look.name_color, look.active_segment, cx))
            .when_some(look.decoration, |this, letter| {
                // Folders carry a dot of their most urgent change, files the
                // letter.
                this.child(
                    div()
                        .w(px(12.))
                        .flex_none()
                        .text_size(px(12.))
                        .text_color(letter.color())
                        .child(if is_dir { "●" } else { letter.as_str() }),
                )
            })
            .on_click(cx.listener({
                let path = path.clone();
                move |this, event: &ClickEvent, window, cx| {
                    cx.stop_propagation();
                    window.focus(&this.explorer_focus, cx);
                    this.explorer_clicked(path.clone(), is_dir, event.click_count(), window, cx)
                }
            }))
            // A right click focuses and selects the row first, at its last
            // segment; a segment under the pointer then takes over, in the
            // bubbling after this capture (VS Code's `onContextMenu` picks
            // `last()` unless a segment was pressed).
            .capture_any_mouse_down(cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                if event.button != MouseButton::Right {
                    return;
                }
                window.focus(&this.explorer_focus, cx);
                if let Some(repository) = this.repository.as_mut() {
                    repository.explorer.focus_and_select(&path);
                    repository.explorer.set_active_segment(None);
                    cx.notify();
                }
            }))
            .context_menu({
                let this = cx.entity().downgrade();
                move |menu, _, cx| explorer_menu(menu, &this, cx)
            })
            .into_any_element()
    }

    /// A row's name; a chain row's, one element per segment, each taking
    /// the mouse as VS Code's `.label-name` does, with fainter `/` between.
    fn render_row_name(
        &self,
        row: &Row,
        color: Hsla,
        active_segment: Option<usize>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let name = div().flex_1().min_w_0().truncate().text_color(color);
        if row.segments.len() == 1 {
            return name.child(row.segments[0].clone()).into_any_element();
        }
        let mut parts = Vec::new();
        for (ix, segment) in row.segments.iter().enumerate() {
            if ix > 0 {
                parts.push(div().mx(px(2.)).opacity(0.5).child("/").into_any_element());
            }
            let row_path = row.path.clone();
            parts.push(
                div()
                    .id(explorer_segment_id(row.segment_path(ix)))
                    .test_support()
                    .aria_label(SharedString::from(segment.clone()))
                    .aria_selected(active_segment == Some(ix))
                    .when(active_segment == Some(ix), |this| this.underline())
                    .hover(|style| style.underline())
                    // A press on a segment makes it the row's active one;
                    // the row's click then opens or closes the whole row.
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                            this.press_segment(&row_path, ix, cx)
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener({
                            let row_path = row.path.clone();
                            move |this, _: &MouseDownEvent, _, cx| this.press_segment(&row_path, ix, cx)
                        }),
                    )
                    .child(segment.clone())
                    .into_any_element(),
            );
        }
        name.flex().children(parts).into_any_element()
    }

    fn press_segment(&mut self, row_path: &str, segment: usize, cx: &mut Context<Self>) {
        if let Some(repository) = self.repository.as_mut() {
            repository.explorer.focus(Some(row_path.to_owned()));
            repository.explorer.set_active_segment(Some(segment));
            cx.notify();
        }
    }

    pub(super) fn show_side_view(&mut self, view: SideView, cx: &mut Context<Self>) {
        if let Some(repository) = self.repository.as_mut() {
            repository.side_view = view;
            self.sync_search_visible(cx);
            cx.notify();
        }
    }

    /// A click focuses and selects the row: a folder opens or closes, a
    /// file opens in a preview tab, or for good on a double click, which
    /// also moves the keyboard into the editor.
    fn explorer_clicked(
        &mut self,
        path: String,
        is_dir: bool,
        clicks: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(repository) = self.repository.as_mut() else {
            return;
        };
        repository.explorer.focus_and_select(&path);
        if is_dir {
            if clicks == 1 {
                self.toggle_folder(&path, cx);
            }
        } else if let Some(key) = self.file_key(&path) {
            let open_as = if clicks < 2 { OpenAs::Peek } else { OpenAs::Open };
            self.open_tab(key, open_as, window, cx);
        }
        cx.notify();
    }

    /// A click below the rows, as VS Code's list `onViewPointer` without an
    /// element: no focus and no selection, the keyboard in the tree; a double
    /// click starts a new file there, in the root (`onMouseDblClick`).
    fn blank_clicked(&mut self, clicks: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(repository) = self.repository.as_mut() else {
            return;
        };
        window.focus(&self.explorer_focus, cx);
        repository.explorer.focus(None);
        repository.explorer.select(None);
        cx.notify();
        if clicks == 2 {
            self.start_creating(false, window, cx);
        }
    }

    fn toggle_folder(&mut self, folder: &str, cx: &mut Context<Self>) {
        let Some(repository) = self.repository.as_mut() else {
            return;
        };
        if repository.explorer.is_expanded(folder) {
            repository.explorer.collapse(folder);
        } else {
            repository.explorer.expand(folder);
            if !repository.explorer.is_read(folder) {
                self.read_folders(vec![folder.to_owned()], AfterRead::Expand(folder.to_owned()), cx);
            }
        }
        cx.notify();
    }

    fn collapse_all_folders(&mut self, cx: &mut Context<Self>) {
        if let Some(repository) = self.repository.as_mut() {
            repository.explorer.collapse_all();
            cx.notify();
        }
    }

    /// 「刷新资源管理器」: every folder on screen read again.
    fn refresh_explorer(&mut self, cx: &mut Context<Self>) {
        let Some(repository) = self.repository.as_ref() else {
            return;
        };
        let shown = repository.explorer.shown_folders().map(str::to_owned).collect();
        self.read_folders(shown, AfterRead::Show, cx);
    }

    /// Reads `folders` in the background, each with the chain of single
    /// folders below it, and shows what they hold; then does `then`.
    pub(super) fn read_folders(&mut self, folders: Vec<String>, then: AfterRead, cx: &mut Context<Self>) {
        let Some(repository) = self.repository.as_ref() else {
            return;
        };
        let root = repository.root.clone();
        let read = cx.background_spawn({
            let root = root.clone();
            async move {
                folders
                    .iter()
                    .flat_map(|folder| explorer::read_chain(&root, folder))
                    .collect::<Vec<_>>()
            }
        });
        cx.spawn(async move |this, cx| {
            let read = read.await;
            let shown = this.update(cx, |this, cx| {
                // Another repository may have opened meanwhile.
                let Some(repository) = this.repository.as_mut().filter(|r| r.root == root) else {
                    return;
                };
                repository.explorer.set_read(read);
                match then {
                    AfterRead::Show => {}
                    AfterRead::Expand(folder) => {
                        if repository.explorer.is_expanded(&folder) {
                            repository.explorer.expand(&folder);
                        }
                    }
                    AfterRead::Reveal(path) => repository.select_in_explorer(&path),
                    AfterRead::Create(folder) => {
                        if repository.explorer.is_expanded(&folder) {
                            repository.explorer.expand(&folder);
                        }
                        repository.scroll_to_new_row();
                    }
                }
                cx.notify();
            });
            if let Err(error) = shown {
                log::warn!("view released before a folder was read: {error:#}");
            }
        })
        .detach();
    }

    /// VS Code's `explorer.autoReveal`: shows the active tab's file in the
    /// tree, expanding the folders above it, but not in or under the folders
    /// of `explorer.autoRevealExclude`.
    pub(super) fn reveal_active_file(&mut self, cx: &mut Context<Self>) {
        let Some(repository) = self.repository.as_mut() else {
            return;
        };
        // Files outside the repository are not in the tree.
        let path = match self.editors.group.active() {
            // A comparison, as a diff, shows its right side's file.
            Some(TabKey::Diff { path, .. } | TabKey::Compare { right: path, .. }) => path.to_string(),
            Some(TabKey::File(path) | TabKey::SaveConflict(path)) => match repository.relative(path) {
                Some(path) => path,
                None => return,
            },
            // A stored version is no file in the tree, as a `git:` URI is not.
            Some(TabKey::Revision { .. } | TabKey::Commit { .. } | TabKey::Settings | TabKey::Output(_) | TabKey::ReplacePreview(_))
            | None => return,
        };
        if path.split('/').any(|part| AUTO_REVEAL_EXCLUDED.contains(&part)) {
            return;
        }
        self.reveal_in_explorer(path, cx);
    }

    /// Shows `path` (relative to the root) in the tree, expanding the
    /// folders above it, ignored ones too.
    pub(super) fn reveal_in_explorer(&mut self, path: String, cx: &mut Context<Self>) {
        let Some(repository) = self.repository.as_mut() else {
            return;
        };
        if explorer::is_excluded(&path) {
            return;
        }
        let unread: Vec<String> = explorer::ancestors(&path)
            .filter(|folder| !repository.explorer.is_read(folder))
            .map(str::to_owned)
            .collect();
        for folder in explorer::ancestors(&path) {
            repository.explorer.expand(folder);
        }
        if unread.is_empty() {
            repository.select_in_explorer(&path);
        } else {
            self.read_folders(unread, AfterRead::Reveal(path), cx);
        }
    }

    /// The tree's keys, as in VS Code's lists: arrows and the like move the
    /// focus and leave the selection.
    fn explorer_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // The tree's own keys, not those of the box naming a new entry in it.
        if !self.explorer_focus.is_focused(window) {
            return;
        }
        let Some(key) = ExplorerKey::of(&event.keystroke) else {
            return;
        };
        cx.stop_propagation();
        if let ExplorerKey::Type(ch) = key {
            self.explorer_typed(ch, cx);
            return;
        }
        let Some(step) = self.explorer_step(key) else {
            return;
        };
        let Some(repository) = self.repository.as_mut() else {
            return;
        };
        match step {
            Step::Focus(ix) => repository.focus_explorer_row(ix),
            Step::Segment(segment) => repository.explorer.set_active_segment(Some(segment)),
            Step::Toggle(folder) => self.toggle_folder(&folder, cx),
            Step::CollapseAll => repository.explorer.collapse_all(),
            Step::Choose(row) => {
                repository.explorer.select(Some(row.path.clone()));
                if row.is_dir {
                    self.toggle_folder(&row.path, cx);
                } else if let Some(tab) = self.file_key(&row.path) {
                    // Space has a look; ⌘↓ opens for good.
                    let open_as = if key == ExplorerKey::Toggle { OpenAs::Peek } else { OpenAs::Open };
                    self.open_tab(tab, open_as, window, cx);
                }
            }
            Step::Clear => {
                repository.explorer.focus(None);
                repository.explorer.select(None);
            }
        }
        cx.notify();
    }

    /// What `key` does to the tree as it stands.
    fn explorer_step(&self, key: ExplorerKey) -> Option<Step> {
        let repository = self.repository.as_ref()?;
        let explorer = &repository.explorer;
        let rows = explorer.rows();
        let last_row = rows.len().checked_sub(1)?;
        let focused = explorer.focused_ix();
        let row = focused.map(|ix| &rows[ix]);
        // Only a chain row has segments to move between.
        let segment = explorer.active_segment().unwrap_or(0);
        let last_segment = row.map_or(0, Row::last_segment);
        Some(match (key, row) {
            (ExplorerKey::FocusNext, _) => Step::Focus(focused.map_or(0, |ix| (ix + 1).min(last_row))),
            (ExplorerKey::FocusPrevious, _) => Step::Focus(focused.map_or(0, |ix| ix.saturating_sub(1))),
            (ExplorerKey::FocusFirst, Some(_)) if segment > 0 => Step::Segment(0),
            (ExplorerKey::FocusFirst, _) => Step::Focus(0),
            (ExplorerKey::FocusLast, Some(_)) if segment < last_segment => Step::Segment(last_segment),
            (ExplorerKey::FocusLast, _) => Step::Focus(last_row),
            (ExplorerKey::PageDown, _) => Step::Focus(repository.explorer_page(focused, true)),
            (ExplorerKey::PageUp, _) => Step::Focus(repository.explorer_page(focused, false)),
            (ExplorerKey::Expand, Some(_)) if segment < last_segment => Step::Segment(segment + 1),
            (ExplorerKey::Expand, Some(row)) if row.is_dir && !row.expanded => Step::Toggle(row.path.clone()),
            // An open folder: down to its first entry, if it has one.
            (ExplorerKey::Expand, Some(row)) if row.is_dir => {
                let next = focused? + 1;
                rows.get(next).filter(|child| child.parent == focused)?;
                Step::Focus(next)
            }
            (ExplorerKey::Collapse, Some(_)) if segment > 0 => Step::Segment(segment - 1),
            (ExplorerKey::Collapse, Some(row)) if row.is_dir && row.expanded => Step::Toggle(row.path.clone()),
            (ExplorerKey::Collapse, Some(row)) => Step::Focus(row.parent?),
            (ExplorerKey::CollapseAll, _) => Step::CollapseAll,
            (ExplorerKey::Toggle, Some(row)) if row.is_dir => Step::Toggle(row.path.clone()),
            (ExplorerKey::Toggle | ExplorerKey::Open, Some(row)) => Step::Choose(row.clone()),
            (ExplorerKey::Clear, _) => Step::Clear,
            _ => return None,
        })
    }

    /// Type navigation: `ch` added to the word typed so far moves the focus
    /// to the next row whose name matches, as VS Code's
    /// `TypeNavigationController.onInput`. A new word looks from the row
    /// after the focused one, a longer one from the focused row on.
    fn explorer_typed(&mut self, ch: char, cx: &mut Context<Self>) {
        let (mut word, fresh) = match self.explorer_typed.take() {
            Some((word, _)) => (word, false),
            None => (String::new(), true),
        };
        word.push(ch);
        let clear = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(TYPE_PAUSE).await;
            this.update(cx, |this, _| this.explorer_typed = None).ok();
        });
        self.explorer_typed = Some((word.clone(), clear));
        let Some(repository) = self.repository.as_mut() else {
            return;
        };
        let rows = repository.explorer.rows();
        let start = repository.explorer.focused_ix().unwrap_or(0) + usize::from(fresh);
        let found = (0..rows.len())
            .map(|step| (start + step) % rows.len())
            .find(|&ix| explorer::type_matches(&word, &rows[ix].name()));
        if let Some(ix) = found {
            repository.focus_explorer_row(ix);
            cx.notify();
        }
    }
}

/// The context menu of the focused row (a chain's active segment), VS
/// Code's `explorer/context` with the items Whit has, in its groups:
/// `navigation`'s 「在 Finder 中显示」, `3_compare` for files, `4_search` for
/// folders, `6_copypath`.
fn explorer_menu(menu: PopupMenu, this: &WeakEntity<Workbench>, cx: &App) -> PopupMenu {
    let Some(workbench) = this.upgrade() else {
        return menu;
    };
    let workbench = workbench.read(cx);
    let Some(repository) = workbench.repository.as_ref() else {
        return menu;
    };
    let explorer = &repository.explorer;
    // Without a focused row, the root's, as on the blank below the rows.
    let (target, is_dir) = match (explorer.target(), explorer.focused_ix()) {
        (Some(target), Some(ix)) => (target, explorer.rows()[ix].is_dir),
        _ => ("", true),
    };
    let relative = target.to_owned();
    // `join("")` would end the root's path with a slash.
    let absolute = match target {
        "" => repository.root.clone(),
        _ => repository.root.join(target),
    };
    let menu = menu
        // `navigation`'s first, at orders 4 and 6.
        .when(is_dir, |menu| {
            menu.item(menu_item("新建文件...", this, |this, window, cx| this.start_creating(false, window, cx)))
                .item(menu_item("新建文件夹...", this, |this, window, cx| this.start_creating(true, window, cx)))
        })
        // Without an `order`, before what has one in `navigation`.
        .when(!is_dir && is_markdown(&absolute), |menu| {
            let absolute: std::sync::Arc<std::path::Path> = absolute.as_path().into();
            menu.item(
                menu_item("打开预览", this, move |this, window, cx| {
                    this.open_markdown_preview(absolute.clone(), None, window, cx)
                })
                .action(Box::new(OpenMarkdownPreview)),
            )
        })
        .item(
            menu_item("在 Finder 中显示", this, {
                let absolute = absolute.clone();
                move |_, _, cx| super::tab_actions::show_in_finder(&absolute, cx)
            })
            .action(Box::new(RevealInFinder)),
        )
        .separator();
    let menu = if is_dir {
        menu.item(
            menu_item("在文件夹中查找...", this, move |this, window, cx| {
                this.find_in_folder(&relative, window, cx)
            })
            .action(Box::new(FindInFolder)),
        )
        .separator()
    } else {
        menu.when(repository.compare_source.is_some(), |menu| {
            menu.item(menu_item("与已选项目进行比较", this, {
                let relative = relative.clone();
                move |this, window, cx| this.compare_with_selected(relative.clone(), window, cx)
            }))
        })
        .item(menu_item("选择以进行比较", this, move |this, _, cx| {
            this.select_for_compare(relative.clone(), cx)
        }))
        .separator()
    };
    menu.item(
        menu_item("复制路径", this, {
            let absolute = absolute.clone();
            move |this, _, cx| this.copy_path_of(&absolute, false, cx)
        })
        .action(Box::new(CopyPath)),
    )
    .item(
        menu_item("复制相对路径", this, move |this, _, cx| this.copy_path_of(&absolute, true, cx))
            .action(Box::new(CopyRelativePath)),
    )
}

/// A menu item running `command` in the workbench.
fn menu_item(
    label: &'static str,
    this: &WeakEntity<Workbench>,
    command: impl Fn(&mut Workbench, &mut Window, &mut Context<Workbench>) + 'static,
) -> PopupMenuItem {
    let this = this.clone();
    PopupMenuItem::new(label).on_click(move |_, window, cx| {
        if let Some(this) = this.upgrade() {
            this.update(cx, |this, cx| command(this, window, cx));
        }
    })
}

/// The indent guides of a row, `key` naming their elements, each level's
/// where it shows.
fn guide_lines<'a>(key: &'a str, guides: &'a [Option<Hsla>]) -> impl Iterator<Item = AnyElement> + 'a {
    guides.iter().enumerate().filter_map(move |(level, color)| {
        let color = (*color)?;
        Some(
            div()
                .id(explorer_guide_id(key, level))
                .test_support()
                .absolute()
                .top_0()
                .bottom_0()
                .left(px(ROW_INSET + level as f32 * INDENT + TWISTIE / 2.))
                .w(px(1.))
                .bg(color)
                .into_any_element(),
        )
    })
}

/// A button of the section's title, as the source control view's.
fn section_button(id: &'static str, icon: Codicon, tooltip: &'static str) -> Button {
    Button::new(id)
        .ghost()
        .size(px(20.))
        .p_0()
        .child(Icon::new(icon).size(px(16.)))
        .tooltip(tooltip)
}

impl Repository {
    /// Focuses and selects `path`'s row; scrolls it to the middle of the
    /// tree when it is out of view, as VS Code's `reveal(item, 0.5)`.
    pub(super) fn select_in_explorer(&mut self, path: &str) {
        self.explorer.focus_and_select(path);
        if let Some((ix, _)) = self.explorer.row(path) {
            self.explorer_scroll.scroll_to_item(ix, ScrollStrategy::Center);
        }
    }

    /// Whether any of row `ix` is in the tree's view, VS Code's
    /// `getRelativeTop` not being `null`.
    pub(super) fn row_in_view(&self, ix: usize) -> bool {
        let state = self.explorer_scroll.0.borrow();
        let handle = &state.base_handle;
        let (top, height) = (-handle.offset().y, handle.bounds().size.height);
        let row_top = px(ix as f32 * ROW_HEIGHT);
        row_top + px(ROW_HEIGHT) > top && row_top < top + height
    }

    /// Moves the keyboard to row `ix` and scrolls it into view.
    fn focus_explorer_row(&mut self, ix: usize) {
        let path = self.explorer.rows()[ix].path.clone();
        self.explorer.focus(Some(path));
        self.explorer_scroll.scroll_to_item(ix, ScrollStrategy::Nearest);
    }

    /// The row PageDown or PageUp focuses, as VS Code's `focusNextPage`
    /// and `focusPreviousPage`: the last (first) row in view, or, when the
    /// focus is already there, the last (first) row a page further.
    fn explorer_page(&self, focused: Option<usize>, down: bool) -> usize {
        let last_row = self.explorer.rows().len().saturating_sub(1);
        let state = self.explorer_scroll.0.borrow();
        let handle = &state.base_handle;
        let (top, height) = (-handle.offset().y, handle.bounds().size.height);
        let max_top = handle.max_offset().y;
        let at = |y: Pixels| ((y / px(ROW_HEIGHT)).floor().max(0.) as usize).min(last_row);
        // VS Code's `indexAt(bottom) - 1` and `indexAfter(top - 1)`.
        let last_in_view = |top: Pixels| at(top + height).saturating_sub(1);
        let first_in_view = |top: Pixels| if top <= px(0.) { 0 } else { (at(top - px(1.)) + 1).min(last_row) };
        if down {
            let last = last_in_view(top);
            match focused {
                Some(focused) if focused >= last => {
                    let next = (top + height).min(max_top.max(px(0.)));
                    if next == top { focused } else { last_in_view(next).max(focused) }
                }
                _ => last,
            }
        } else {
            let first = first_in_view(top);
            match focused {
                Some(focused) if focused <= first => {
                    let next = (top - height).max(px(0.));
                    if next == top { focused } else { first_in_view(next).min(focused) }
                }
                _ => first,
            }
        }
    }
}
