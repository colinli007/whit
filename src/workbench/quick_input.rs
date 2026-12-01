//! VS Code's Quick Input: the picker and the input box that drop from the top
//! of the window. Callers await the answer, so a flow of several questions
//! reads top to bottom, as VS Code's `await showQuickPick(...)` does.
use std::{collections::HashSet, ops::Range, sync::Arc};

use futures_channel::oneshot;
use gpui_kit::component::{
    ActiveTheme as _, Icon, IndexPath, Sizable as _,
    command::{Command, CommandItem, CommandState},
    h_flex,
    input::{
        Escape, Input, InputEvent, InputState, MovePageDown, MovePageUp, MoveToEnd, MoveToStart,
    },
    v_flex,
};
use gpui_kit::{prelude::FluentBuilder as _, *};

use super::{Workbench, scm_panel::icon_button};
use crate::theme::colors;
use filter::{Query, compare_by_match};

mod filter;

/// VS Code's quick input width: 62% of the window, at most 600 pixels.
const MAX_WIDTH: f32 = 600.;
const WIDTH_RATIO: f32 = 0.62;
const LIST_MAX_HEIGHT: f32 = 440.;
/// How far PageUp and PageDown move the highlight.
const PAGE_ITEMS: usize = 10;
/// A row button: a 16px codicon with `.action-label`'s 2px around it.
const ROW_BUTTON_SIZE: f32 = 20.;
/// The key context of a picker gone through with ⌃Tab, VS Code's
/// `inEditorsPicker` with `quickNavigate`.
pub const QUICK_NAVIGATE_CONTEXT: &str = "EditorsPicker";

actions!(
    quick_input,
    [
        /// ⌃Tab while the picker is up: the next row.
        NavigateNext,
        /// ⌃⇧Tab: the row before.
        NavigatePrevious,
        /// Enter on a picker without its field.
        AcceptPick,
        /// Escape on a picker without its field.
        CancelPick,
    ]
);

/// How a picker opens.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PickMode {
    /// With its field, the first row highlighted.
    #[default]
    Search,
    /// VS Code's `quickNavigate`: no field, and letting go of ⌃ takes the
    /// highlighted row; the second one at first (⌃Tab), or the last
    /// (⌃⇧Tab).
    QuickNavigate { from_last: bool },
}

/// What a row button does; `true` takes its row out.
pub type OnButtonClick = Arc<dyn Fn(&mut Window, &mut App) -> bool + Send + Sync>;

/// A button at the end of a row, VS Code's `IQuickInputButton` on an item.
#[derive(Clone)]
pub struct PickButton {
    pub icon: Icon,
    pub tooltip: SharedString,
    /// Shown on every row, not only the highlighted or hovered one.
    pub always_visible: bool,
    /// Run on a click; `true` takes the row out, the picker staying open,
    /// as VS Code's `removeItem()` from `onDidTriggerItemButton`.
    pub on_click: OnButtonClick,
}

/// One row of a picker.
#[derive(Clone)]
pub struct PickItem {
    pub icon: Option<Icon>,
    /// A picture in the icon's place, drawn in its own colors: a file icon.
    pub image: Option<SharedString>,
    pub label: SharedString,
    /// The label in italics, as a preview tab's.
    pub italic: bool,
    /// Muted text after the label.
    pub description: Option<SharedString>,
    /// Muted second line.
    pub detail: Option<SharedString>,
    pub buttons: Vec<PickButton>,
}

impl PickItem {
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self {
            icon: None,
            image: None,
            label: label.into(),
            italic: false,
            description: None,
            detail: None,
            buttons: Vec::new(),
        }
    }

    pub fn button(mut self, button: PickButton) -> Self {
        self.buttons.push(button);
        self
    }

    pub fn icon(mut self, icon: impl Into<Icon>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    pub fn image(mut self, path: impl Into<SharedString>) -> Self {
        self.image = Some(path.into());
        self
    }

    pub fn italic(mut self, italic: bool) -> Self {
        self.italic = italic;
        self
    }

    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    pub fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into());
        self
    }
}

/// A titled run of items; the title shows at the right of its first row.
pub struct PickGroup<T> {
    pub label: Option<SharedString>,
    pub items: Vec<(PickItem, T)>,
}

/// What a picker offers: `actions` are always shown, whatever was typed, and
/// come first until something is typed, then after the matching groups.
pub struct PickList<T> {
    pub actions: Vec<(PickItem, T)>,
    pub groups: Vec<PickGroup<T>>,
    /// Typing matches the description too, VS Code's `matchOnDescription`.
    pub match_on_description: bool,
    /// The row highlighted at first, VS Code's `activeItem`.
    pub active: usize,
    pub sort: PickSort,
}

/// How rows are ordered once something is typed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PickSort {
    /// As given, in their groups: VS Code's `sortByLabel = false`, as git's
    /// checkout and `pickRef` set.
    #[default]
    Keep,
    /// One list, by how well each label matches: VS Code's default
    /// `sortByLabel`, for its plain `showQuickPick`.
    ByLabel,
}

impl<T> Default for PickList<T> {
    fn default() -> Self {
        Self {
            actions: Vec::new(),
            groups: Vec::new(),
            match_on_description: false,
            active: 0,
            sort: PickSort::Keep,
        }
    }
}

impl<T> PickList<T> {
    /// Separates what is drawn from the values handed back, numbering items
    /// actions first, then each group in order.
    fn split(self) -> (Entries, Vec<T>) {
        let mut values = Vec::new();
        let mut take = |items: Vec<(PickItem, T)>| -> Vec<PickItem> {
            items
                .into_iter()
                .map(|(item, value)| {
                    values.push(value);
                    item
                })
                .collect()
        };
        let actions = take(self.actions);
        let groups = self
            .groups
            .into_iter()
            .map(|group| (group.label, take(group.items)))
            .collect();
        let match_on_description = self.match_on_description;
        let entries = Entries {
            actions,
            groups,
            match_on_description,
            active: self.active,
            sort: self.sort,
        };
        (entries, values)
    }
}

struct Entries {
    actions: Vec<PickItem>,
    groups: Vec<(Option<SharedString>, Vec<PickItem>)>,
    match_on_description: bool,
    active: usize,
    sort: PickSort,
}

impl Entries {
    /// The item numbered `id`: actions first, then each group in order.
    fn item(&self, id: usize) -> Option<&PickItem> {
        self.actions
            .iter()
            .chain(self.groups.iter().flat_map(|(_, items)| items))
            .nth(id)
    }
}

/// The confirmed item, the text typed and the keys held when it was
/// confirmed: VS Code's `onKeyMods` (⌘ for a new window, ⌥ for this one).
pub struct Picked<T> {
    pub value: T,
    pub query: String,
    pub modifiers: Modifiers,
}

/// What the picker hands back: the item's number, the query, the keys held.
type Answer = (usize, String, Modifiers);

enum Row<'a> {
    Separator,
    Item {
        id: usize,
        item: &'a PickItem,
        group: Option<SharedString>,
    },
}


pub struct QuickPick {
    state: Entity<CommandState>,
    mode: PickMode,
    /// The picker's own focus while it has no field to type in.
    focus_handle: FocusHandle,
    /// The row to highlight once the list has taken the rows in: the
    /// command list only takes a highlight among rows it has.
    pending_highlight: Option<usize>,
    placeholder: SharedString,
    /// `None` while the items are still being read.
    entries: Option<Entries>,
    query: SharedString,
    /// `query` ready to match labels with.
    filter: Query,
    /// The id of each item row as last rendered, which is how the command
    /// list's row index maps back to an item.
    shown_ids: Vec<usize>,
    /// Items taken out by one of their buttons.
    removed: HashSet<usize>,
    done: Option<oneshot::Sender<Answer>>,
}

impl EventEmitter<DismissEvent> for QuickPick {}

impl QuickPick {
    fn new(
        placeholder: SharedString,
        mode: PickMode,
        done: oneshot::Sender<Answer>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let state = cx.new(|cx| {
            let mut state = CommandState::new(window, cx);
            state.set_loading(true, window, cx);
            state
        });
        let focus_handle = cx.focus_handle();
        match mode {
            PickMode::Search => state.update(cx, |state, cx| state.focus(window, cx)),
            PickMode::QuickNavigate { .. } => window.focus(&focus_handle, cx),
        }
        Self {
            state,
            mode,
            focus_handle,
            pending_highlight: None,
            placeholder,
            entries: None,
            query: SharedString::default(),
            filter: Query::new(""),
            shown_ids: Vec::new(),
            removed: HashSet::new(),
            done: Some(done),
        }
    }

    fn set_entries(&mut self, entries: Entries, window: &mut Window, cx: &mut Context<Self>) {
        let active = entries.active;
        self.entries = Some(entries);
        self.state
            .update(cx, |state, cx| state.set_loading(false, window, cx));
        self.pending_highlight = match self.mode {
            // VS Code's `itemActivation: SECOND` (with one row, that one), or
            // `LAST`.
            PickMode::QuickNavigate { from_last } => Some(if from_last { usize::MAX } else { 1 }),
            PickMode::Search => (active > 0).then_some(active),
        };
        cx.notify();
    }

    /// Moves the highlight `step` rows, round from the last to the first.
    fn step(&mut self, step: isize, window: &mut Window, cx: &mut Context<Self>) {
        let count = self.shown_ids.len() as isize;
        if count == 0 {
            return;
        }
        let row = (self.highlighted_row(cx) as isize + step).rem_euclid(count) as usize;
        self.highlight(row, window, cx);
    }

    /// The rows for the current query, in VS Code's order: with nothing typed,
    /// the actions and then every group; otherwise the matching items of each
    /// group, then the actions after a separator, or, sorting by label, every
    /// matching item and action in one list by how well its label matches.
    fn rows(&self) -> Vec<Row<'_>> {
        let Some(entries) = self.entries.as_ref() else {
            return Vec::new();
        };
        let filter = &self.filter;
        let label_matches = |item: &PickItem| filter.matches(&item.label).is_some();
        let matches = |item: &PickItem| {
            filter.is_empty()
                || label_matches(item)
                || (entries.match_on_description
                    && item.description.as_ref().is_some_and(|description| filter.matches(description).is_some()))
        };
        let action_rows = entries
            .actions
            .iter()
            .enumerate()
            .filter(|(id, _)| !self.removed.contains(id))
            .map(|(id, item)| Row::Item {
                id,
                item,
                group: None,
            });
        if entries.sort == PickSort::ByLabel && !filter.is_empty() {
            // Actions always show; VS Code's `alwaysShow`.
            let mut items: Vec<(usize, &PickItem)> = action_rows
                .filter_map(|row| match row {
                    Row::Item { id, item, .. } => Some((id, item)),
                    Row::Separator => None,
                })
                .collect();
            let mut id = entries.actions.len();
            for (_, group) in &entries.groups {
                for item in group {
                    if !self.removed.contains(&id) && matches(item) {
                        items.push((id, item));
                    }
                    id += 1;
                }
            }
            let typed = self.query.to_lowercase();
            items.sort_by(|(_, a), (_, b)| {
                compare_by_match(&a.label, label_matches(a), &b.label, label_matches(b), &typed)
            });
            return items
                .into_iter()
                .map(|(id, item)| Row::Item { id, item, group: None })
                .collect();
        }
        let mut group_rows = Vec::new();
        let mut id = entries.actions.len();
        for (label, items) in &entries.groups {
            let mut first = true;
            for item in items {
                if !self.removed.contains(&id) && matches(item) {
                    if first && !group_rows.is_empty() {
                        group_rows.push(Row::Separator);
                    }
                    group_rows.push(Row::Item {
                        id,
                        item,
                        group: if first { label.clone() } else { None },
                    });
                    first = false;
                }
                id += 1;
            }
        }
        let mut rows: Vec<Row> = Vec::new();
        if filter.is_empty() {
            rows.extend(action_rows);
            if !rows.is_empty() && !group_rows.is_empty() {
                rows.push(Row::Separator);
            }
            rows.extend(group_rows);
        } else {
            rows.extend(group_rows);
            if !rows.is_empty() && !entries.actions.is_empty() {
                rows.push(Row::Separator);
            }
            rows.extend(action_rows);
        }
        rows
    }

    fn confirm(&mut self, row: usize, modifiers: Modifiers, cx: &mut Context<Self>) {
        let Some(&id) = self.shown_ids.get(row) else {
            return;
        };
        if let Some(done) = self.done.take()
            && done.send((id, self.query.to_string(), modifiers)).is_err()
        {
            log::warn!("nobody awaited the picked item");
        }
        cx.emit(DismissEvent);
    }

    /// A click on button `ix` of item `id`: what it does, and the row out
    /// if it says so.
    fn trigger_button(&mut self, id: usize, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let on_click = self
            .entries
            .as_ref()
            .and_then(|entries| entries.item(id))
            .and_then(|item| item.buttons.get(ix))
            .map(|button| button.on_click.clone());
        if let Some(on_click) = on_click
            && on_click(window, cx)
        {
            self.removed.insert(id);
            cx.notify();
        }
    }

    /// Moves the highlight to the `row`-th item, clamped to the list.
    fn highlight(&mut self, row: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(last) = self.shown_ids.len().checked_sub(1) else {
            return;
        };
        let path = IndexPath::new(row.min(last)).section(0);
        self.state.update(cx, |state, cx| {
            state.set_selected_index(Some(path), window, cx)
        });
    }

    fn highlighted_row(&self, cx: &App) -> usize {
        self.state
            .read(cx)
            .selected_index()
            .map_or(0, |path| path.row)
    }

    /// The labels of the rows as shown, separators as `—`, a group title as
    /// `label [title]`.
    #[cfg(test)]
    pub(super) fn shown_labels(&self) -> Vec<String> {
        self.rows()
            .iter()
            .map(|row| match row {
                Row::Separator => "—".to_owned(),
                Row::Item {
                    item,
                    group: Some(group),
                    ..
                } => format!("{} [{group}]", item.label),
                Row::Item { item, .. } => item.label.to_string(),
            })
            .collect()
    }

    /// Confirms the item labelled `label`, as clicking it would.
    #[cfg(test)]
    pub(super) fn choose(&mut self, label: &str, cx: &mut Context<Self>) {
        let row = self
            .rows()
            .iter()
            .filter(|row| matches!(row, Row::Item { .. }))
            .position(|row| matches!(row, Row::Item { item, .. } if item.label == label))
            .unwrap_or_else(|| panic!("no item {label:?} in {:?}", self.shown_labels()));
        self.confirm(row, Modifiers::default(), cx);
    }

    #[cfg(test)]
    pub(super) fn placeholder(&self) -> &SharedString {
        &self.placeholder
    }

    /// The label of the row under the pointer.
    #[cfg(test)]
    pub(super) fn hovered(&self, cx: &App) -> Option<SharedString> {
        let row = self.state.read(cx).hovered_index()?.row;
        let id = *self.shown_ids.get(row)?;
        self.rows().into_iter().find_map(|shown| match shown {
            Row::Item { id: shown, item, .. } if shown == id => Some(item.label.clone()),
            _ => None,
        })
    }

    /// The label of the highlighted row.
    #[cfg(test)]
    pub(super) fn highlighted(&self, cx: &App) -> Option<SharedString> {
        let id = *self.shown_ids.get(self.highlighted_row(cx))?;
        self.rows().into_iter().find_map(|row| match row {
            Row::Item { id: shown, item, .. } if shown == id => Some(item.label.clone()),
            _ => None,
        })
    }

    #[cfg(test)]
    pub(super) fn shows_field(&self) -> bool {
        self.mode == PickMode::Search
    }

    /// Whether the row labelled `label` shows in italics.
    #[cfg(test)]
    pub(super) fn is_italic(&self, label: &str) -> bool {
        self.rows()
            .iter()
            .any(|row| matches!(row, Row::Item { item, .. } if item.label == label && item.italic))
    }

    #[cfg(test)]
    pub(super) fn is_loading(&self, cx: &App) -> bool {
        self.state.read(cx).is_loading()
    }
}

impl Render for QuickPick {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rows = self.rows();
        let weak = cx.entity().downgrade();
        let quick_navigate = matches!(self.mode, PickMode::QuickNavigate { .. });
        let mut command = Command::new(&self.state)
            .placeholder(self.placeholder.clone())
            .searchable(!quick_navigate)
            .filterable(false)
            .bordered(false)
            .search_icon(false)
            .max_h(px(LIST_MAX_HEIGHT))
            .empty(|_, _, cx| {
                div()
                    .px(px(11.))
                    .py(px(4.))
                    .text_color(cx.theme().muted_foreground)
                    .child("没有匹配的结果")
            })
            .on_query({
                let weak = weak.clone();
                move |query, _, cx| {
                    let updated = weak.update(cx, |this, cx| {
                        this.query = SharedString::from(query.to_owned());
                        this.filter = Query::new(query);
                        cx.notify();
                    });
                    if let Err(error) = updated {
                        log::warn!("picker released while typing: {error:#}");
                    }
                }
            })
            .on_confirm({
                let weak = weak.clone();
                move |path, window, cx| {
                let modifiers = window.modifiers();
                if let Err(error) = weak.update(cx, |this, cx| this.confirm(path.row, modifiers, cx)) {
                    log::warn!("picker released while confirming: {error:#}");
                }
            }});
        // Read here, not in a row: the rows are drawn inside the list's own
        // update. Reading them also redraws the picker when they move.
        let state = self.state.read(cx);
        let highlighted_row = state.selected_index().map(|path| path.row);
        let hovered_row = state.hovered_index().map(|path| path.row);
        let mut shown_ids = Vec::new();
        for row in rows {
            command = match row {
                Row::Separator => command.separator(),
                Row::Item { id, item, group } => {
                    let row = shown_ids.len();
                    shown_ids.push(id);
                    let highlight = self.filter.matches(&item.label).unwrap_or_default();
                    let item = item.clone();
                    let label = item.label.clone();
                    let weak = weak.clone();
                    // VS Code shows a row's buttons on `.focused, :hover`.
                    let active = highlighted_row == Some(row) || hovered_row == Some(row);
                    command.item(CommandItem::new().label(label).child(move |_, cx| {
                        let buttons = row_buttons(&item, id, active, weak.clone());
                        render_row(&item, highlight.clone(), group.clone(), buttons, cx)
                    }))
                }
            };
        }
        self.shown_ids = shown_ids;
        if self.state.read(cx).matched_count() > 0
            && let Some(row) = self.pending_highlight.take()
        {
            self.highlight(row, window, cx);
        }

        let width = (window.viewport_size().width * WIDTH_RATIO).min(px(MAX_WIDTH));
        frame(width, cx)
            .id("quick-pick")
            .capture_action(cx.listener(|_, _: &Escape, _, cx| {
                cx.stop_propagation();
                cx.emit(DismissEvent);
            }))
            .capture_action(cx.listener(|this, _: &MoveToStart, window, cx| {
                cx.stop_propagation();
                this.highlight(0, window, cx);
            }))
            .capture_action(cx.listener(|this, _: &MoveToEnd, window, cx| {
                cx.stop_propagation();
                this.highlight(usize::MAX, window, cx);
            }))
            .capture_action(cx.listener(|this, _: &MovePageUp, window, cx| {
                cx.stop_propagation();
                let row = this.highlighted_row(cx).saturating_sub(PAGE_ITEMS);
                this.highlight(row, window, cx);
            }))
            .capture_action(cx.listener(|this, _: &MovePageDown, window, cx| {
                cx.stop_propagation();
                let row = this.highlighted_row(cx).saturating_add(PAGE_ITEMS);
                this.highlight(row, window, cx);
            }))
            .on_mouse_down_out(cx.listener(|_, _, _, cx| cx.emit(DismissEvent)))
            .when(quick_navigate, |this| {
                this.track_focus(&self.focus_handle)
                    .key_context(QUICK_NAVIGATE_CONTEXT)
                    .on_action(cx.listener(|this, _: &NavigateNext, window, cx| this.step(1, window, cx)))
                    .on_action(
                        cx.listener(|this, _: &NavigatePrevious, window, cx| this.step(-1, window, cx)),
                    )
                    .on_action(cx.listener(|this, _: &AcceptPick, window, cx| {
                        let row = this.highlighted_row(cx);
                        this.confirm(row, window.modifiers(), cx)
                    }))
                    .on_action(cx.listener(|_, _: &CancelPick, _, cx| cx.emit(DismissEvent)))
                    // Letting go of ⌃ takes the highlighted row.
                    .on_modifiers_changed(cx.listener(|this, event: &ModifiersChangedEvent, _, cx| {
                        if !event.modifiers.control {
                            let row = this.highlighted_row(cx);
                            this.confirm(row, event.modifiers, cx);
                        }
                    }))
            })
            .child(command)
    }
}

/// The floating box both kinds of quick input share.
fn frame(width: Pixels, cx: &App) -> Div {
    let theme = cx.theme();
    v_flex()
        .occlude()
        .w(width)
        .p(px(6.))
        .gap(px(6.))
        .bg(colors::quick_input_background())
        .text_color(theme.foreground)
        .rounded(px(6.))
        // `.quick-input-widget { box-shadow: 0 0 8px 2px var(--vscode-widget-shadow) }`
        .shadow(vec![BoxShadow {
            color: colors::widget_shadow(),
            offset: point(px(0.), px(0.)),
            blur_radius: px(8.),
            spread_radius: px(2.),
            inset: false,
        }])
}

/// The buttons at the end of item `id`'s row: those always shown, and the
/// others while the row is highlighted. A hidden one keeps its place.
/// A row's buttons, shown while `active` (highlighted or hovered) unless
/// always visible.
fn row_buttons(item: &PickItem, id: usize, active: bool, picker: WeakEntity<QuickPick>) -> Option<Div> {
    if item.buttons.is_empty() {
        return None;
    }
    Some(h_flex().flex_none().children(item.buttons.iter().enumerate().map(|(ix, button)| {
        let picker = picker.clone();
        let tooltip = button.tooltip.clone();
        let element_id = SharedString::from(format!("pick-button-{id}-{ix}"));
        icon_button(element_id, button.icon.clone(), ROW_BUTTON_SIZE, false)
            .tooltip(tooltip)
            .when(!active && !button.always_visible, |this| this.invisible())
            .on_click(move |_, window, cx| {
                cx.stop_propagation();
                let triggered = picker.update(cx, |picker, cx| picker.trigger_button(id, ix, window, cx));
                if let Err(error) = triggered {
                    log::warn!("picker released before its button ran: {error:#}");
                }
            })
    })))
}

fn render_row(
    item: &PickItem,
    highlights: Vec<Range<usize>>,
    group: Option<SharedString>,
    buttons: Option<Div>,
    cx: &App,
) -> Div {
    let muted = cx.theme().muted_foreground;
    let label = StyledText::new(item.label.clone()).with_highlights(highlights.into_iter().map(|range| {
        (
            range,
            HighlightStyle {
                color: Some(colors::list_highlight()),
                font_weight: Some(FontWeight::BOLD),
                ..Default::default()
            },
        )
    }));
    v_flex()
        .flex_1()
        .min_w_0()
        .text_size(px(13.))
        .child(
            h_flex()
                .gap(px(6.))
                .min_w_0()
                .when_some(item.icon.clone(), |this, icon| {
                    this.child(icon.size(px(16.)).flex_none())
                })
                .when_some(item.image.clone(), |this, image| {
                    this.child(img(image).size(px(16.)).flex_none())
                })
                .child(div().flex_none().when(item.italic, |this| this.italic()).child(label))
                .when_some(item.description.clone(), |this, description| {
                    this.child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(px(12.))
                            .text_color(muted)
                            .child(description),
                    )
                })
                .child(div().flex_1())
                .when_some(group, |this, group| {
                    this.child(
                        div()
                            .flex_none()
                            .text_size(px(12.))
                            .text_color(muted)
                            .child(group),
                    )
                })
                .children(buttons),
        )
        .when_some(item.detail.clone(), |this, detail| {
            this.child(
                div()
                    .min_w_0()
                    .truncate()
                    .when(item.icon.is_some(), |this| this.pl(px(22.)))
                    .text_size(px(12.))
                    .text_color(muted)
                    .child(detail),
            )
        })
}

/// How a typed value fares, checked after every keystroke. Only shown:
/// Enter accepts in any case.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Validation {
    Valid,
    /// Shown as a hint.
    Info(SharedString),
    /// Shown as an error.
    Error(SharedString),
}

pub struct InputOptions {
    pub placeholder: SharedString,
    pub prompt: SharedString,
    pub value: String,
    pub validate: Box<dyn Fn(&str) -> Validation>,
}

pub struct InputBox {
    input: Entity<InputState>,
    prompt: SharedString,
    validate: Box<dyn Fn(&str) -> Validation>,
    validation: Validation,
    done: Option<oneshot::Sender<String>>,
    _subscription: Subscription,
}

impl EventEmitter<DismissEvent> for InputBox {}

impl InputBox {
    fn new(
        options: InputOptions,
        done: oneshot::Sender<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let validation = (options.validate)(&options.value);
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(options.placeholder)
                .default_value(options.value)
        });
        input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        });
        let subscription = cx.subscribe_in(&input, window, |this, input, event, _, cx| {
            let value = input.read(cx).value();
            match event {
                InputEvent::Change => {
                    this.validation = (this.validate)(&value);
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => this.accept(value.to_string(), cx),
                _ => {}
            }
        });
        Self {
            input,
            prompt: options.prompt,
            validate: options.validate,
            validation,
            done: Some(done),
            _subscription: subscription,
        }
    }

    /// Enter takes the value whatever the validation says, as VS Code's
    /// branch name box (`createInputBox`, `onDidAccept`) does: the caller
    /// decides, git refusing a name taken.
    fn accept(&mut self, value: String, cx: &mut Context<Self>) {
        if let Some(done) = self.done.take()
            && done.send(value).is_err()
        {
            log::warn!("nobody awaited the typed value");
        }
        cx.emit(DismissEvent);
    }

    #[cfg(test)]
    pub(super) fn validation(&self) -> &Validation {
        &self.validation
    }

    /// Puts the caret back in the field after a test clicked elsewhere.
    #[cfg(test)]
    pub(super) fn focus_for_test(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |input, cx| input.focus(window, cx));
    }
}

impl Render for InputBox {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let width = (window.viewport_size().width * WIDTH_RATIO).min(px(MAX_WIDTH));
        let muted = cx.theme().muted_foreground;
        let message = match &self.validation {
            Validation::Valid => {
                div()
                    .px(px(4.))
                    .text_size(px(12.))
                    .text_color(muted)
                    .child(format!(
                        "{} (按 \"Enter\" 以确认或按 \"Esc\" 以取消)",
                        self.prompt
                    ))
            }
            // `inputValidation.info*` and `inputValidation.error*`, VS Code's dark defaults.
            Validation::Info(text) => validation_box(text.clone(), rgb(0x063B49), rgb(0x007ACC)),
            Validation::Error(text) => validation_box(text.clone(), rgb(0x5A1D1D), rgb(0xBE1100)),
        };
        frame(width, cx)
            .id("quick-input-box")
            .capture_action(cx.listener(|_, _: &Escape, _, cx| {
                cx.stop_propagation();
                cx.emit(DismissEvent);
            }))
            .child(Input::new(&self.input).small())
            .child(message)
    }
}

fn validation_box(text: SharedString, background: Rgba, border: Rgba) -> Div {
    div()
        .px(px(6.))
        .py(px(4.))
        .text_size(px(12.))
        .bg(background)
        .border_1()
        .border_color(border)
        .child(text)
}

/// The quick input on screen, if any.
pub(super) enum QuickInput {
    Pick(Entity<QuickPick>),
    Input(Entity<InputBox>),
}

impl QuickInput {
    pub(super) fn view(&self) -> AnyView {
        match self {
            QuickInput::Pick(pick) => pick.clone().into(),
            QuickInput::Input(input) => input.clone().into(),
        }
    }
}

impl Workbench {
    fn show_quick_input(
        &mut self,
        quick_input: QuickInput,
        subscription: Subscription,
        cx: &mut Context<Self>,
    ) {
        // Replacing an open one drops its sender, so whoever awaited it gets
        // no answer.
        self.quick_input = Some((quick_input, subscription));
        cx.notify();
    }

    /// Closes the quick input and gives focus back to the window.
    pub(super) fn dismiss_quick_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.quick_input.take().is_some() {
            window.focus(&self.focus_handle, cx);
            cx.notify();
        }
    }

    /// Dismisses a picker when the window loses focus, as VS Code does; an
    /// input box stays, so a name being typed survives a look elsewhere.
    pub(super) fn dismiss_picker_on_blur(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.quick_input, Some((QuickInput::Pick(_), _))) {
            self.dismiss_quick_input(window, cx);
        }
    }

    fn open_pick(
        &mut self,
        placeholder: SharedString,
        mode: PickMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (Entity<QuickPick>, oneshot::Receiver<Answer>) {
        let (sender, receiver) = oneshot::channel();
        let pick = cx.new(|cx| QuickPick::new(placeholder, mode, sender, window, cx));
        let subscription =
            cx.subscribe_in(&pick, window, |this, _, _: &DismissEvent, window, cx| {
                this.dismiss_quick_input(window, cx)
            });
        self.show_quick_input(QuickInput::Pick(pick.clone()), subscription, cx);
        (pick, receiver)
    }

    fn open_input(
        &mut self,
        options: InputOptions,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> oneshot::Receiver<String> {
        let (sender, receiver) = oneshot::channel();
        let input = cx.new(|cx| InputBox::new(options, sender, window, cx));
        let subscription =
            cx.subscribe_in(&input, window, |this, _, _: &DismissEvent, window, cx| {
                this.dismiss_quick_input(window, cx)
            });
        self.show_quick_input(QuickInput::Input(input), subscription, cx);
        receiver
    }
}

/// Shows a picker at once, fills it when `list` arrives, and returns the
/// confirmed value, or `None` when dismissed. A failure to read the list
/// closes the picker and reports it.
pub(super) async fn pick<T>(
    this: &WeakEntity<Workbench>,
    cx: &mut AsyncWindowContext,
    placeholder: impl Into<SharedString>,
    list: impl Future<Output = Result<PickList<T>, crate::git::GitError>>,
) -> Option<Picked<T>> {
    pick_in(this, cx, placeholder, PickMode::Search, list).await
}

/// [`pick`], opened as `mode` says.
pub(super) async fn pick_in<T>(
    this: &WeakEntity<Workbench>,
    cx: &mut AsyncWindowContext,
    placeholder: impl Into<SharedString>,
    mode: PickMode,
    list: impl Future<Output = Result<PickList<T>, crate::git::GitError>>,
) -> Option<Picked<T>> {
    let placeholder = placeholder.into();
    // Only the window holds the picker strongly: once it is dismissed or
    // replaced, it and its sender go, and `receiver` reports no answer.
    let (pick, receiver) = this
        .update_in(cx, |this, window, cx| {
            let (pick, receiver) = this.open_pick(placeholder, mode, window, cx);
            (pick.downgrade(), receiver)
        })
        .ok()?;
    let mut values = match list.await {
        Ok(list) => {
            let (entries, values) = list.split();
            pick.update_in(cx, |pick, window, cx| pick.set_entries(entries, window, cx))
                .ok()?;
            values
        }
        Err(error) => {
            let reported = this.update_in(cx, |this, window, cx| {
                this.dismiss_quick_input(window, cx);
                this.report_failure(error, window, cx);
            });
            if let Err(error) = reported {
                log::warn!("view released before reporting a picker failure: {error:#}");
            }
            return None;
        }
    };
    let (id, query, modifiers) = receiver.await.ok()?;
    (id < values.len()).then(|| Picked {
        value: values.swap_remove(id),
        query,
        modifiers,
    })
}

/// Shows an input box and returns the accepted text, or `None` on Escape.
pub(super) async fn input(
    this: &WeakEntity<Workbench>,
    cx: &mut AsyncWindowContext,
    options: InputOptions,
) -> Option<String> {
    let receiver = this
        .update_in(cx, |this, window, cx| this.open_input(options, window, cx))
        .ok()?;
    receiver.await.ok()
}
