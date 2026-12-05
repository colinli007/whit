//! VS Code 1.117's settings editor, opened as an editor tab (specs
//! `settings-editor`): a search box over the 「用户」 page, a table of
//! contents and the settings, each with its title, description and control.
//! It shows what the settings store holds and asks the window to write
//! changes, which may be refused (`Workbench::write_setting`).
//!
//! Sizes are VS Code's `settings-editor` styles. The settings are a static
//! table walked on every render; there are ten, so no virtual list.
use gpui_kit::component::{
    ActiveTheme as _, Icon, Sizable as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    input::{Escape, Input, InputEvent, InputState},
    menu::{DropdownMenu as _, PopupMenu, PopupMenuItem},
    tooltip::Tooltip,
    v_flex,
};
use gpui_kit::{TestSupportExt as _, prelude::FluentBuilder as _, *};
use serde_json::Value;
use std::{
    cell::Cell,
    collections::{BTreeSet, HashMap},
    rc::Rc,
    time::Duration,
};

use crate::{
    FocusSettingsList, FocusSettingsSearch, ShowSettingMenu,
    codicons::Codicon,
    settings::{self, Category, Group, Kind, SETTINGS, SettingItem, SettingsStore},
    settings_search::{self, MODIFIED, Query},
    theme::colors,
};

/// The key context the page's own bindings (⌘F, ⇧F9) apply in.
pub const SETTINGS_EDITOR_CONTEXT: &str = "SettingsEditor";
/// The search box, where ↓ goes to the list.
pub const SETTINGS_SEARCH_CONTEXT: &str = "SettingsSearch > Input";

/// `SettingsEditor2.TOC_RESET_WIDTH`.
const TOC_WIDTH: f32 = 200.;
/// `SettingsEditor2.NARROW_TOTAL_WIDTH`: narrower, the contents go.
const NARROW_WIDTH: f32 = 700.;
/// `.settings-header` and `.monaco-tl-contents`: centered, at most this wide.
const MAX_WIDTH: f32 = 1400.;
/// `.monaco-tl-contents`' side padding.
const CONTENT_INSET: f32 = 24.;
/// `.setting-toolbar-container`: the gear left of a setting.
const GEAR_SIZE: f32 = 22.;
/// `.setting-item-enum select` is 320px wide, 26px tall.
const SELECT_WIDTH: f32 = 320.;
const SELECT_HEIGHT: f32 = 26.;
/// `.setting-item-text .setting-item-control`.
const TEXT_WIDTH: f32 = 420.;
/// `SettingsEditor2.SETTING_UPDATE_SLOW_DEBOUNCE`: a text setting is written
/// once typing pauses this long.
const TEXT_WRITE_DELAY: Duration = Duration::from_millis(1000);

pub(crate) enum SettingsEditorEvent {
    /// The user changed a setting; the window writes it.
    Write { id: &'static str, value: Value },
}

pub(crate) struct SettingsEditor {
    focus_handle: FocusHandle,
    /// The table of contents, which takes the keyboard when clicked.
    toc_focus: FocusHandle,
    /// The list of settings, which has the keyboard on a row.
    list_focus: FocusHandle,
    pub(super) search: Entity<InputState>,
    /// The search box's text as last searched for.
    query: String,
    /// What it found, worked out when the text changes and kept until it
    /// changes again: a setting reset under `@modified` stays listed.
    /// `None` with nothing searched for.
    found: Option<Found>,
    /// The table of contents' pick, which is the list's filter.
    filter: Option<TocNode>,
    /// The groups whose categories the table of contents shows.
    expanded: BTreeSet<Group>,
    list_scroll: ScrollHandle,
    hovered: Option<&'static str>,
    /// The setting whose title is under the pointer, VS Code's `mouseover`.
    title_hovered: Option<&'static str>,
    /// The setting whose gear is under the pointer.
    gear_hovered: Option<&'static str>,
    /// The open menu: a gear's, or a drop-down's.
    menu: Option<OpenMenu>,
    /// The list's focused row: the one last clicked or moved to.
    focused_row: Option<&'static str>,
    /// The keyboard is on the focused row's control rather than the row
    /// (VS Code's `focusSettingControl`).
    in_control: bool,
    /// The focused row is to be scrolled into view.
    reveal_row: bool,
    /// Whether the editor was too narrow for the table of contents, at the
    /// last layout.
    narrow: Rc<Cell<bool>>,
    /// The input box of each text setting, built once.
    text_inputs: Vec<(&'static str, Entity<InputState>)>,
    /// A text setting typed into and not written yet, with the write that
    /// waits for typing to pause.
    pending_text: Option<(&'static str, Task<()>)>,
    _subscriptions: Vec<Subscription>,
}

/// A menu open on the page.
struct OpenMenu {
    setting: &'static str,
    kind: MenuKind,
    menu: Entity<PopupMenu>,
    /// Forgets the menu once dismissed.
    _dismissed: Subscription,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum MenuKind {
    Gear,
    Select,
}

/// A search's results.
struct Found {
    items: Vec<&'static SettingItem>,
    /// How many of them each entry of the table of contents holds.
    counts: HashMap<TocNode, usize>,
}

/// An entry of the table of contents.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum TocNode {
    Group(Group),
    Category(Category),
}

impl TocNode {
    /// Whether `item` is listed under it (VS Code's `settingContainedInGroup`).
    fn contains(self, item: &SettingItem) -> bool {
        match self {
            TocNode::Group(group) => item.category.group() == group,
            TocNode::Category(category) => item.category == category,
        }
    }

    fn label(self) -> &'static str {
        match self {
            TocNode::Group(group) => group.label(),
            TocNode::Category(category) => category.label(),
        }
    }
}

/// The table of contents' first group with a setting: picked on opening.
fn first_group() -> Option<Group> {
    Group::ALL
        .into_iter()
        .find(|group| SETTINGS.iter().any(|item| item.category.group() == *group))
}

impl EventEmitter<SettingsEditorEvent> for SettingsEditor {}

impl Focusable for SettingsEditor {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl SettingsEditor {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("搜索设置"));
        let mut subscriptions = vec![
            cx.subscribe(&search, |this, search, event, cx| {
                if matches!(event, InputEvent::Change) {
                    let text = search.read(cx).value().to_string();
                    this.searched(text, cx);
                }
            }),
            cx.observe_global_in::<SettingsStore>(window, |this, window, cx| {
                this.sync_text_inputs(window, cx);
                cx.notify();
            }),
        ];
        let values = SettingsStore::global(cx).values().clone();
        let text_inputs: Vec<_> = SETTINGS
            .iter()
            .filter(|item| matches!(item.kind, Kind::Text))
            .map(|item| {
                let text = item.value(&values).as_str().unwrap_or_default().to_owned();
                let input = cx.new(|cx| InputState::new(window, cx).default_value(text));
                (item.id, input)
            })
            .collect();
        for (id, input) in &text_inputs {
            let id = *id;
            subscriptions.push(cx.subscribe_in(
                input,
                window,
                move |this, input, event, window, cx| {
                    if matches!(event, InputEvent::Change) {
                        this.text_typed(id, input.clone(), window, cx);
                    }
                },
            ));
        }
        Self {
            focus_handle: cx.focus_handle(),
            toc_focus: cx.focus_handle(),
            list_focus: cx.focus_handle(),
            search,
            query: String::new(),
            found: None,
            // VS Code opens on its first category, the contents folded.
            filter: first_group().map(TocNode::Group),
            expanded: BTreeSet::new(),
            list_scroll: ScrollHandle::new(),
            hovered: None,
            title_hovered: None,
            gear_hovered: None,
            menu: None,
            focused_row: None,
            in_control: false,
            reveal_row: false,
            narrow: Rc::new(Cell::new(false)),
            text_inputs,
            pending_text: None,
            _subscriptions: subscriptions,
        }
    }

    /// Typing in a text setting's box: writes it once typing pauses. Setting
    /// a box's value from the store is not typing and comes here too, so a
    /// value equal to the store's writes nothing.
    fn text_typed(
        &mut self,
        id: &'static str,
        input: Entity<InputState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(item) = settings::item(id) else {
            return;
        };
        let typed = input.read(cx).value().to_string();
        let stored = item.value(SettingsStore::global(cx).values());
        if stored.as_str() == Some(typed.as_str()) {
            self.pending_text.take_if(|(pending, _)| *pending == id);
            return;
        }
        let task = cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(TEXT_WRITE_DELAY).await;
            this.update_in(cx, |this, window, cx| {
                this.pending_text = None;
                this.write(id, Value::String(typed), cx);
                // A refused write leaves the store as it was: the box goes
                // back to it, as a checkbox does.
                cx.defer_in(window, |this, window, cx| this.sync_text_inputs(window, cx));
            })
            .ok();
        });
        self.pending_text = Some((id, task));
    }

    /// Puts what the store holds in every text box that is not waiting to
    /// write what was typed in it.
    fn sync_text_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let values = SettingsStore::global(cx).values().clone();
        let pending = self.pending_text.as_ref().map(|(id, _)| *id);
        for (id, input) in &self.text_inputs {
            let Some(item) = settings::item(id).filter(|_| pending != Some(*id)) else {
                continue;
            };
            let stored = item.value(&values);
            let stored = stored.as_str().unwrap_or_default();
            if input.read(cx).value().as_ref() != stored {
                let stored = stored.to_owned();
                input.update(cx, |input, cx| input.set_value(stored, window, cx));
            }
        }
    }

    /// Puts the keyboard in the search box with its text selected.
    pub(crate) fn focus_search(&self, window: &mut Window, cx: &mut App) {
        self.search.update(cx, |search, cx| {
            search.focus(window, cx);
            search.select_all(window, cx);
        });
    }

    /// Replaces the search text. Setting it is not typing, so the search
    /// box tells nothing: the search follows here.
    pub(crate) fn set_query(&mut self, text: String, window: &mut Window, cx: &mut Context<Self>) {
        self.search
            .update(cx, |search, cx| search.set_value(text.clone(), window, cx));
        self.searched(text, cx);
    }

    /// The search text changed: what it finds is worked out once, here.
    /// Searching shows every entry of the table of contents and picks none;
    /// no search folds them (VS Code's `onDidFinishSearch` and the empty
    /// branch of `triggerSearch`).
    fn searched(&mut self, text: String, cx: &mut Context<Self>) {
        let query = Query::parse(&text);
        self.query = text;
        self.filter = None;
        if query.is_empty() {
            self.found = None;
            self.expanded.clear();
        } else {
            let store = SettingsStore::global(cx);
            let items = settings_search::search(&query, SETTINGS, store.values(), |id| store.is_configured(id));
            let mut counts = HashMap::new();
            for item in &items {
                for node in [TocNode::Group(item.category.group()), TocNode::Category(item.category)] {
                    *counts.entry(node).or_insert(0) += 1;
                }
            }
            self.found = Some(Found { items, counts });
            self.expanded = Group::ALL.into_iter().collect();
        }
        self.list_scroll.set_offset(Point::default());
        cx.notify();
    }

    fn write(&mut self, id: &'static str, value: Value, cx: &mut Context<Self>) {
        cx.emit(SettingsEditorEvent::Write { id, value });
    }

    /// A click in the table of contents: the list shows that entry alone,
    /// from its top; a group also folds or unfolds.
    fn pick(&mut self, node: TocNode, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.toc_focus, cx);
        self.filter = Some(node);
        if let TocNode::Group(group) = node
            && !self.expanded.remove(&group)
        {
            self.expanded.insert(group);
        }
        self.list_scroll.set_offset(Point::default());
        cx.notify();
    }

    /// Whether `@modified` is among the search's words.
    fn modified_only(&self) -> bool {
        self.query.split_whitespace().any(|word| word == MODIFIED)
    }

    /// The settings listed: the search's, or all of them, under the filter.
    fn listed(&self) -> Vec<&'static SettingItem> {
        let all: Vec<&'static SettingItem> = match &self.found {
            Some(found) => found.items.clone(),
            None => SETTINGS.iter().collect(),
        };
        all.into_iter()
            .filter(|item| self.filter.is_none_or(|filter| filter.contains(item)))
            .collect()
    }

    /// The table of contents' entries, top to bottom: the groups with
    /// settings (searching, with results), each with whether it is
    /// unfolded, and the categories of unfolded ones.
    fn toc_nodes(&self) -> Vec<(TocNode, Option<bool>)> {
        let shown = |node: TocNode| match &self.found {
            Some(found) => found.counts.get(&node).copied().unwrap_or(0) > 0,
            None => SETTINGS.iter().any(|item| node.contains(item)),
        };
        let mut nodes = Vec::new();
        for group in Group::ALL {
            if !shown(TocNode::Group(group)) {
                continue;
            }
            let expanded = self.expanded.contains(&group);
            nodes.push((TocNode::Group(group), Some(expanded)));
            if expanded {
                for category in Category::ALL.into_iter().filter(|category| category.group() == group) {
                    if shown(TocNode::Category(category)) {
                        nodes.push((TocNode::Category(category), None));
                    }
                }
            }
        }
        nodes
    }

    /// Whether the keyboard is on `id`'s control.
    fn control_focused(&self, id: &str) -> bool {
        self.in_control && self.focused_row == Some(id)
    }

    /// ↓ in the search box, Enter in the table of contents: the keyboard
    /// on the list, on its focused row if still listed, else the first.
    fn focus_list(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let listed = self.listed();
        if !self.focused_row.is_some_and(|id| listed.iter().any(|item| item.id == id)) {
            self.focused_row = listed.first().map(|item| item.id);
        }
        self.in_control = false;
        self.reveal_row = true;
        window.focus(&self.list_focus, cx);
        cx.notify();
    }

    /// The keys of the list (VS Code's list keys and `settings.action.*`):
    /// on a row, ↑↓ move, Enter goes to its control, ← to the table of
    /// contents, Esc a level up; on a control, Space and Enter work it and
    /// Esc goes back to the row.
    fn list_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        if keystroke.modifiers.modified() {
            return;
        }
        let listed = self.listed();
        let at = self.focused_row.and_then(|id| listed.iter().position(|item| item.id == id));
        let focused = at.map(|ix| listed[ix]);
        match (self.in_control, keystroke.key.as_str()) {
            (false, "down" | "up") => {
                let next = match (at, keystroke.key.as_str()) {
                    (None, _) => 0,
                    (Some(ix), "down") => (ix + 1).min(listed.len().saturating_sub(1)),
                    (Some(ix), _) => ix.saturating_sub(1),
                };
                self.focused_row = listed.get(next).map(|item| item.id);
                self.reveal_row = true;
            }
            (false, "enter") => {
                let Some(item) = focused else { return };
                self.in_control = true;
                if let Some((_, input)) = self.text_inputs.iter().find(|(id, _)| *id == item.id) {
                    input.update(cx, |input, cx| input.focus(window, cx));
                }
            }
            (false, "left") if !self.narrow.get() => window.focus(&self.toc_focus, cx),
            // A level up: the table of contents, or with none shown, the
            // search box.
            (false, "escape") => {
                if self.narrow.get() {
                    self.focus_search(window, cx);
                } else {
                    window.focus(&self.toc_focus, cx);
                }
            }
            (true, "space" | "enter") => {
                let Some(item) = focused else { return };
                match item.kind {
                    Kind::Bool => {
                        let checked = item.value(SettingsStore::global(cx).values()).as_bool().unwrap_or_default();
                        self.write(item.id, (!checked).into(), cx);
                    }
                    Kind::Enum(_) => self.open_select(item, window, cx),
                    Kind::Text => return,
                }
            }
            (true, "escape") => self.in_control = false,
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    /// The keys of the table of contents (VS Code's tree keys): ↑↓ move and
    /// filter the list, ← folds or goes to the group, → unfolds, Enter goes
    /// to the list, Esc to the search box.
    fn toc_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        if keystroke.modifiers.modified() {
            return;
        }
        let nodes = self.toc_nodes();
        let at = self.filter.and_then(|filter| nodes.iter().position(|(node, _)| *node == filter));
        let move_to = |this: &mut Self, ix: usize| {
            if let Some((node, _)) = nodes.get(ix) {
                this.filter = Some(*node);
                this.list_scroll.set_offset(Point::default());
            }
        };
        match keystroke.key.as_str() {
            "down" => move_to(self, at.map_or(0, |ix| (ix + 1).min(nodes.len().saturating_sub(1)))),
            "up" => move_to(self, at.map_or(0, |ix| ix.saturating_sub(1))),
            "left" => match self.filter {
                Some(TocNode::Group(group)) => {
                    self.expanded.remove(&group);
                }
                Some(TocNode::Category(category)) => {
                    self.filter = Some(TocNode::Group(category.group()));
                    self.list_scroll.set_offset(Point::default());
                }
                None => return,
            },
            "right" => match self.filter {
                Some(TocNode::Group(group)) => {
                    self.expanded.insert(group);
                }
                _ => return,
            },
            "enter" => self.focus_list(window, cx),
            "escape" => self.focus_search(window, cx),
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    /// Where the keyboard is: `search`, `toc`, `list`, a row's `control`,
    /// or `none` outside the page; with the focused row.
    #[cfg(test)]
    pub(super) fn keyboard(&self, window: &Window, cx: &App) -> (&'static str, Option<&'static str>) {
        let search = self.search.read(cx).focus_handle(cx);
        let input_focused = self
            .text_inputs
            .iter()
            .any(|(_, input)| input.read(cx).focus_handle(cx).is_focused(window));
        let area = if search.is_focused(window) {
            "search"
        } else if self.toc_focus.is_focused(window) {
            "toc"
        } else if self.in_control && (input_focused || self.list_focus.is_focused(window)) {
            "control"
        } else if self.list_focus.is_focused(window) {
            "list"
        } else {
            "none"
        };
        (area, self.focused_row)
    }

    /// The table of contents' pick, and the open menu's setting and kind.
    #[cfg(test)]
    pub(super) fn picked(&self) -> (Option<&'static str>, Option<(&'static str, &'static str)>) {
        let menu = self.menu.as_ref().map(|open| {
            (open.setting, if open.kind == MenuKind::Gear { "gear" } else { "select" })
        });
        (self.filter.map(TocNode::label), menu)
    }

    /// ⇧F9: the focused row's gear menu.
    fn show_setting_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(item) = self.focused_row.and_then(settings::item) {
            self.open_gear_menu(item, window, cx);
        }
    }

    fn render_header(&self, count: Option<usize>, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let muted = theme.muted_foreground;
        let modified_only = self.modified_only();
        let editor = cx.entity().downgrade();
        let count_text: Option<SharedString> = count.map(|count| match count {
            0 => "未找到设置".into(),
            1 => "找到 1 个设置".into(),
            n => format!("找到 {n} 个设置").into(),
        });
        let filter = Button::new("settings-filter")
            .ghost()
            .xsmall()
            .icon(Icon::new(Codicon::Filter))
            .tooltip("筛选器设置")
            .dropdown_menu(move |menu: PopupMenu, _, _| {
                let editor = editor.clone();
                menu.item(
                    PopupMenuItem::new("已更改")
                        .checked(modified_only)
                        .on_click(move |_, window, cx| {
                            if let Some(editor) = editor.upgrade() {
                                editor.update(cx, |editor, cx| {
                                    editor.toggle_modified(window, cx)
                                });
                            }
                        }),
                )
            });
        let search = Input::new(&self.search)
            .cleanable(true)
            .suffix(
                h_flex()
                    .gap(px(3.))
                    .when_some(count_text, |this, text| {
                        this.child(
                            div()
                                .id("settings-count")
                                .test_support()
                                .aria_label(text.clone())
                                .text_size(px(12.))
                                .text_color(muted)
                                .child(text),
                        )
                    })
                    .child(filter),
            );

        v_flex()
            .w_full()
            .max_w(px(MAX_WIDTH))
            .mx_auto()
            // `.settings-header`: 11px margin, 3px padding above.
            .pt(px(14.))
            .px(px(CONTENT_INSET))
            .child(
                div()
                    .key_context("SettingsSearch")
                    .capture_action(cx.listener(|this, _: &Escape, window, cx| {
                        if !this.query.is_empty() {
                            cx.stop_propagation();
                            this.set_query(String::new(), window, cx);
                        }
                    }))
                    .child(search),
            )
            .child(
                // `.settings-header-controls`: the scope tabs over a line.
                h_flex()
                    .mt(px(10.))
                    .border_b_1()
                    .border_color(colors::settings_header_border())
                    .child(
                        div()
                            .id("settings-target-user")
                            .test_support()
                            .aria_label("用户")
                            .aria_selected(true)
                            .px(px(8.))
                            .pt(px(7.))
                            .pb(px(6.))
                            .text_size(px(13.))
                            .text_color(colors::settings_header_foreground())
                            .border_b_1()
                            .border_color(colors::settings_header_foreground())
                            .child("用户"),
                    ),
            )
    }

    /// The filter menu's 「已更改」: `@modified` added at the end, or taken
    /// out; the keyboard back in the search box (`createToggleAction`).
    fn toggle_modified(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = if self.modified_only() {
            self.without_modified()
        } else {
            format!("{} {MODIFIED}", self.query.trim_end()).trim_start().to_owned()
        };
        self.set_query(text, window, cx);
        self.focus_search(window, cx);
    }

    /// The search text without `@modified`, VS Code's `clearSearchFilters`.
    fn without_modified(&self) -> String {
        self.query
            .split_whitespace()
            .filter(|word| *word != MODIFIED)
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// 「清除筛选」 after 「未找到设置」.
    fn clear_filters(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.without_modified();
        self.set_query(text, window, cx);
    }

    /// VS Code's `.no-results-message`: 「未找到设置」, and 「清除筛选」 when
    /// `@modified` narrowed the search.
    fn render_no_results(&self, cx: &mut Context<Self>) -> AnyElement {
        // `a { color: textLink.foreground }`, underlined as `a.prominent`.
        let link = cx.theme().link;
        h_flex()
            .id("settings-no-results")
            .test_support()
            .w_full()
            .max_w(px(MAX_WIDTH))
            .mx_auto()
            .mt(px(20.))
            .px(px(CONTENT_INSET))
            .text_color(cx.theme().foreground)
            .child("未找到设置")
            .when(self.modified_only(), |this| {
                this.child(" - ").child(
                    div()
                        .id("settings-clear-filters")
                        .test_support()
                        .aria_label("清除筛选")
                        .cursor_pointer()
                        .underline()
                        .text_color(link)
                        .child("清除筛选")
                        .on_click(cx.listener(|this, _, window, cx| this.clear_filters(window, cx))),
                )
            })
            .into_any_element()
    }

    /// The table of contents: the groups with settings, and the categories
    /// of unfolded ones; searching, only those with results, each with its
    /// count.
    fn render_toc(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let foreground = cx.theme().foreground;
        let focused = self.toc_focus.is_focused(window);
        let rows: Vec<AnyElement> = self
            .toc_nodes()
            .into_iter()
            .map(|(node, expanded)| self.toc_row(node, expanded, focused, cx))
            .collect();
        v_flex()
            .id("settings-toc")
            .test_support()
            .track_focus(&self.toc_focus)
            .on_key_down(cx.listener(Self::toc_key_down))
            .w(px(TOC_WIDTH))
            .flex_none()
            .h_full()
            .text_color(foreground)
            .children(rows)
            .into_any_element()
    }

    /// One entry: a group with its twistie (`expanded`), a category below.
    fn toc_row(&self, node: TocNode, expanded: Option<bool>, toc_focused: bool, cx: &mut Context<Self>) -> AnyElement {
        let label = node.label();
        let selected = self.filter == Some(node);
        let count = self.found.as_ref().map(|found| found.counts.get(&node).copied().unwrap_or(0));
        h_flex()
            .id(SharedString::from(format!("settings-toc-{label}")))
            .test_support()
            .aria_label(label)
            .aria_selected(selected)
            .h(px(22.))
            // The tree's focused entry, outlined while it has the keyboard.
            .border_1()
            .border_color(if selected && toc_focused { colors::focus_border() } else { transparent_black() })
            // A category sits under its group's twistie and label.
            .pl(px(if expanded.is_some() { 8. } else { 8. + 16. + 2. }))
            .gap(px(2.))
            .cursor_pointer()
            .when(!selected, |this| this.opacity(0.9))
            .when(selected, |this| this.font_weight(FontWeight::BOLD))
            .when_some(expanded, |this, expanded| {
                let twistie = if expanded { Codicon::ChevronDown } else { Codicon::ChevronRight };
                this.child(Icon::new(twistie).size(px(16.)))
            })
            .child(label)
            // `.settings-toc-count`: shown while searching, 3px after, 80%.
            .when_some(count, |this, count| {
                let text = SharedString::from(format!("({count})"));
                this.child(
                    div()
                        .id(SharedString::from(format!("settings-toc-count-{label}")))
                        .test_support()
                        .aria_label(text.clone())
                        .ml(px(3.))
                        .opacity(0.8)
                        .child(text),
                )
            })
            .on_click(cx.listener(move |this, _, window, cx| this.pick(node, window, cx)))
            .into_any_element()
    }

    /// The list's children: the settings the search and the filter leave;
    /// not searching, under the headings of their group and category.
    fn render_list(
        &self,
        items: &[&'static SettingItem],
        cx: &mut Context<Self>,
    ) -> Vec<(Option<&'static str>, AnyElement)> {
        let row = |item: &'static SettingItem, cx: &mut Context<Self>| (Some(item.id), self.render_item(item, cx));
        if self.found.is_some() {
            return items.iter().map(|item| row(item, cx)).collect();
        }
        let mut children = Vec::new();
        for group in Group::ALL {
            // `groupIsRelatedToCategory`: the group of the pick, or below it.
            let related = match self.filter {
                None => true,
                Some(TocNode::Group(picked)) => picked == group,
                Some(TocNode::Category(picked)) => picked.group() == group,
            };
            let in_group: Vec<&'static SettingItem> =
                items.iter().copied().filter(|item| item.category.group() == group).collect();
            if !related || in_group.is_empty() {
                continue;
            }
            children.push((None, heading(group.label(), 26.)));
            for category in Category::ALL {
                let in_category: Vec<&'static SettingItem> =
                    in_group.iter().copied().filter(|item| item.category == category).collect();
                if in_category.is_empty() {
                    continue;
                }
                children.push((None, heading(category.label(), 22.)));
                children.extend(in_category.into_iter().map(|item| row(item, cx)));
            }
        }
        children
    }

    fn render_item(&self, item: &'static SettingItem, cx: &mut Context<Self>) -> AnyElement {
        let foreground = cx.theme().foreground;
        let store = SettingsStore::global(cx);
        let value = item.value(store.values());
        let configured = store.is_configured(item.id);
        let hovered = self.hovered == Some(item.id);
        let focused = self.focused_row == Some(item.id);
        let is_bool = matches!(item.kind, Kind::Bool);
        let is_text = matches!(item.kind, Kind::Text);
        let id = item.id;
        // The title's tooltip is the setting's ID, with VS Code's untranslated
        // ` - Modified` (`renderSettingElement`).
        let title_tooltip = title_tooltip(id, configured);
        let title = h_flex()
            .id(SharedString::from(format!("setting-{id}-title")))
            .test_support()
            .tooltip(move |window, cx| Tooltip::new(title_tooltip.clone()).build(window, cx))
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                let now = hovered.then_some(id);
                if this.title_hovered != now && (*hovered || this.title_hovered == Some(id)) {
                    this.title_hovered = now;
                    cx.notify();
                }
            }))
            .text_color(colors::settings_header_foreground())
            .font_weight(FontWeight::SEMIBOLD)
            .pb(px(2.))
            .when(!item.title.0.is_empty(), |this| {
                this.child(div().opacity(0.9).child(format!("{}: ", item.title.0)))
            })
            .child(item.title.1);
        let control = match item.kind {
            Kind::Bool => {
                let checked = value.as_bool().unwrap_or_default();
                // `.setting-value-checkbox`: 18px, 3px corners, 9px before
                // the description, which toggles it too.
                h_flex()
                    .id(SharedString::from(format!("setting-{id}-control")))
                    .test_support()
                    .aria_label(item.description)
                    .aria_selected(checked)
                    .items_start()
                    .cursor_pointer()
                    .child(
                        div()
                            .size(px(18.))
                            .flex_none()
                            .mr(px(9.))
                            .rounded(px(3.))
                            .border_1()
                            .border_color(if self.control_focused(id) {
                                colors::focus_border()
                            } else {
                                colors::settings_control()
                            })
                            .bg(colors::settings_control())
                            .text_color(colors::settings_control_foreground())
                            .flex()
                            .items_center()
                            .justify_center()
                            .when(checked, |this| {
                                this.child(Icon::new(Codicon::Check).size(px(14.)))
                            }),
                    )
                    .child(div().opacity(0.9).child(item.description))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.write(id, (!checked).into(), cx)
                    }))
                    .into_any_element()
            }
            Kind::Enum(_) => self.render_select(item, &value, cx),
            Kind::Text => self.render_text(item),
        };

        v_flex()
            .id(SharedString::from(format!("setting-{id}")))
            .test_support()
            .aria_label(id)
            .relative()
            .pt(px(12.))
            .px(px(14.))
            .pb(px(if is_bool { 26. } else { 18. }))
            .text_color(foreground)
            // VS Code outlines the focused row by 1px; a transparent line
            // elsewhere keeps rows from moving when focus does.
            .border_1()
            .border_color(transparent_black())
            .when(focused, |this| {
                this.bg(colors::settings_focused_row())
                    .border_color(colors::focus_border())
            })
            .when(hovered && !focused, |this| this.bg(colors::settings_row_hover()))
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                let now = hovered.then_some(id);
                if this.hovered != now && (*hovered || this.hovered == Some(id)) {
                    this.hovered = now;
                    cx.notify();
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, window, cx| {
                    this.focused_row = Some(id);
                    this.in_control = false;
                    // A text box takes the keyboard itself.
                    if !is_text {
                        window.focus(&this.list_focus, cx);
                    }
                    cx.notify();
                }),
            )
            .when(configured, |this| {
                this.child(
                    div()
                        .id(SharedString::from(format!("setting-{id}-modified")))
                        .test_support()
                        .absolute()
                        .left(px(5.))
                        .top(px(15.))
                        .bottom(px(if is_bool { 23. } else { 18. }))
                        .w(px(2.))
                        .bg(colors::settings_modified())
                        .tooltip(|window, cx| {
                            Tooltip::new("该设置已在当前作用域中配置。").build(window, cx)
                        }),
                )
            })
            .child(self.render_gear(item, cx))
            .child(title)
            .when(!is_bool, |this| {
                // A description of several lines, such as a template's
                // variables, shows them one per line.
                this.child(
                    v_flex()
                        .text_color(foreground)
                        .opacity(0.9)
                        .pb(px(8.))
                        .children(item.description.lines()),
                )
            })
            .child(control)
            .into_any_element()
    }

    /// VS Code's 「更多操作...」 gear left of a setting. It shows while the
    /// pointer is on the title or on it, the row has the focus, or its menu
    /// is open (the four `.setting-toolbar-container` rules).
    fn render_gear(&self, item: &'static SettingItem, cx: &mut Context<Self>) -> AnyElement {
        let id = item.id;
        let open_menu = self.open_menu(id, MenuKind::Gear);
        let shown = self.gear_shown(id);
        div()
            .id(SharedString::from(format!("setting-{id}-gear")))
            .absolute()
            .left(px(-GEAR_SIZE))
            .top(px(8.))
            .size(px(GEAR_SIZE))
            .when(!shown, |this| this.opacity(0.))
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                let now = hovered.then_some(id);
                if this.gear_hovered != now && (*hovered || this.gear_hovered == Some(id)) {
                    this.gear_hovered = now;
                    cx.notify();
                }
            }))
            .child(
                Button::new(SharedString::from(format!("setting-{id}-more")))
                    .ghost()
                    .size(px(GEAR_SIZE))
                    .p_0()
                    .tooltip("更多操作...")
                    .child(Icon::new(Codicon::Gear).size(px(16.)))
                    .on_click(cx.listener(move |this, _, window, cx| this.open_gear_menu(item, window, cx))),
            )
            .when_some(open_menu, |this, menu| this.child(below(GEAR_SIZE, menu)))
            .into_any_element()
    }

    /// The menu open for `setting`, when it is of `kind`.
    fn open_menu(&self, setting: &str, kind: MenuKind) -> Option<Entity<PopupMenu>> {
        self.menu
            .as_ref()
            .filter(|open| open.setting == setting && open.kind == kind)
            .map(|open| open.menu.clone())
    }

    /// Opens `menu` for `setting`, with the keyboard in it; dismissed, it
    /// goes and the keyboard is back on the list, as on VS Code's row.
    fn show_menu(
        &mut self,
        setting: &'static str,
        kind: MenuKind,
        menu: Entity<PopupMenu>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        menu.focus_handle(cx).focus(window, cx);
        let dismissed = cx.subscribe_in(&menu, window, |this, _, _: &DismissEvent, _, cx| {
            this.menu = None;
            cx.notify();
        });
        self.menu = Some(OpenMenu { setting, kind, menu, _dismissed: dismissed });
        cx.notify();
    }

    /// Whether the gear of `id` shows.
    pub(super) fn gear_shown(&self, id: &str) -> bool {
        self.title_hovered == Some(id)
            || self.focused_row == Some(id)
            || self.gear_hovered == Some(id)
            || self.open_menu(id, MenuKind::Gear).is_some()
    }

    /// The gear's menu, VS Code's `settingActions`: the same four items
    /// whether the setting is in the file or not.
    fn open_gear_menu(&mut self, item: &'static SettingItem, window: &mut Window, cx: &mut Context<Self>) {
        let editor = cx.entity().downgrade();
        let id = item.id;
        // Closed, the keyboard goes back to the list, as to VS Code's row.
        let list = self.list_focus.clone();
        let menu = PopupMenu::build(window, cx, move |menu, _, _| {
            menu.action_context(list).item(PopupMenuItem::new("重置此设置").on_click(move |_, _, cx| {
                // In the file or not: removing a key that is not there
                // leaves the file alone.
                if let Some(editor) = editor.upgrade() {
                    editor.update(cx, |editor, cx| editor.write(id, item.default_value(), cx));
                }
            }))
            .separator()
            .item(PopupMenuItem::new("复制设置 id").on_click(move |_, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(id.to_owned()))
            }))
            .item(PopupMenuItem::new("将设置复制为 JSON 文本").on_click(move |_, _, cx| {
                let text = item.json_text(SettingsStore::global(cx).values());
                cx.write_to_clipboard(ClipboardItem::new_string(text))
            }))
            .item(PopupMenuItem::new("将设置复制为 URL").on_click(move |_, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(setting_url(id)))
            }))
        });
        self.show_menu(id, MenuKind::Gear, menu, window, cx);
    }

    /// An enum setting's drop-down: the value now, and the values with what
    /// each does when open.
    /// A text setting's box, `.setting-item-text`: 420px wide, as tall as
    /// the dropdowns.
    fn render_text(&self, item: &'static SettingItem) -> AnyElement {
        let input = self
            .text_inputs
            .iter()
            .find(|(id, _)| *id == item.id)
            .map(|(_, input)| input)
            .expect("every text setting has a box");
        div()
            .id(SharedString::from(format!("setting-{}-control", item.id)))
            .test_support()
            .aria_label(item.id)
            .w(px(TEXT_WIDTH))
            .child(
                Input::new(input)
                    .h(px(SELECT_HEIGHT))
                    .rounded(px(2.))
                    .bg(colors::settings_control())
                    .border_color(colors::settings_control())
                    .text_color(colors::settings_control_foreground()),
            )
            .into_any_element()
    }

    /// An enum setting's drop-down: the value now; open, the values with
    /// what each does.
    fn render_select(
        &self,
        item: &'static SettingItem,
        value: &Value,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let current = value.as_str().unwrap_or_default().to_owned();
        let id = item.id;
        let open = self.open_menu(id, MenuKind::Select);
        div()
            .relative()
            .w(px(SELECT_WIDTH))
            .child(
                Button::new(SharedString::from(format!("setting-{id}-control")))
                    .w(px(SELECT_WIDTH))
                    .h(px(SELECT_HEIGHT))
                    .px(px(6.))
                    .rounded(px(2.))
                    .bg(colors::settings_control())
                    .border_1()
                    .border_color(if self.control_focused(id) {
                        colors::focus_border()
                    } else {
                        colors::settings_control()
                    })
                    .text_color(colors::settings_control_foreground())
                    .child(
                        h_flex()
                            .w_full()
                            .child(div().flex_1().child(current))
                            .child(Icon::new(Codicon::ChevronDown).size(px(16.))),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| this.open_select(item, window, cx))),
            )
            .when_some(open, |this, menu| this.child(below(SELECT_HEIGHT, menu)))
            .into_any_element()
    }

    /// The drop-down's menu: each value with what it does, the current one
    /// checked; ↑↓ and Enter choose, as in the menu anywhere.
    fn open_select(&mut self, item: &'static SettingItem, window: &mut Window, cx: &mut Context<Self>) {
        let Kind::Enum(options) = item.kind else {
            return;
        };
        let id = item.id;
        let current = item.value(SettingsStore::global(cx).values());
        let editor = cx.entity().downgrade();
        let list = self.list_focus.clone();
        let menu = PopupMenu::build(window, cx, move |menu, _, cx| {
            let muted = cx.theme().muted_foreground;
            options.iter().fold(
                menu.action_context(list).min_w(px(SELECT_WIDTH)),
                |menu, (option, description)| {
                    let editor = editor.clone();
                    menu.item(
                        PopupMenuItem::element(move |_, _| {
                            v_flex()
                                .id(SharedString::from(format!("setting-{id}-option-{option}")))
                                .test_support()
                                .aria_label(*option)
                                .child(*option)
                                .child(div().text_size(px(12.)).text_color(muted).child(*description))
                        })
                        .checked(current.as_str() == Some(*option))
                        .on_click(move |_, _, cx| {
                            if let Some(editor) = editor.upgrade() {
                                editor.update(cx, |editor, cx| editor.write(id, (*option).into(), cx));
                            }
                        }),
                    )
                },
            )
        });
        self.show_menu(id, MenuKind::Select, menu, window, cx);
    }
}

/// The title's tooltip: the setting's ID, with VS Code's untranslated
/// ` - Modified` when it is in the file.
fn title_tooltip(id: &str, configured: bool) -> SharedString {
    if configured { format!("{id} - Modified").into() } else { SharedString::from(id.to_owned()) }
}

/// VS Code's 「将设置复制为 URL」: `<product's URL scheme>://settings/<id>`.
pub(crate) fn setting_url(id: &str) -> String {
    format!("whit://settings/{id}")
}

/// `menu` drawn `offset` below the top of what it opens from.
fn below(offset: f32, menu: Entity<PopupMenu>) -> AnyElement {
    div()
        .absolute()
        .top(px(offset))
        .child(deferred(anchored().snap_to_window_with_margin(px(8.)).child(menu)).with_priority(1))
        .into_any_element()
}

/// A group heading of the list, VS Code's `.settings-group-title-label`.
fn heading(label: &'static str, size: f32) -> AnyElement {
    div()
        .id(SharedString::from(format!("settings-heading-{label}")))
        .test_support()
        .aria_label(label)
        .pt(px(10.))
        .pr(px(10.))
        .pb(px(10.))
        .pl(px(15.))
        .text_size(px(size))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(colors::settings_header_foreground())
        .child(label)
        .into_any_element()
}

impl Render for SettingsEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let background = cx.theme().background;
        let count = self.found.as_ref().map(|found| found.items.len());
        let nothing_found = self.found.as_ref().is_some_and(|found| found.items.is_empty());
        let body = if nothing_found {
            self.render_no_results(cx)
        } else {
            let toc = self.render_toc(window, cx);
            let items = self.listed();
            let children = self.render_list(&items, cx);
            if self.reveal_row {
                self.reveal_row = false;
                if let Some(ix) = children.iter().position(|(id, _)| id.is_some() && *id == self.focused_row) {
                    self.list_scroll.scroll_to_item(ix);
                }
            }
            // Each child centered, at most 1400px wide: the list's own
            // children, so a row can be scrolled to.
            let children = children.into_iter().map(|(_, child)| {
                div().w_full().max_w(px(MAX_WIDTH)).mx_auto().px(px(CONTENT_INSET)).child(child)
            });
            let list = div()
                .id("settings-list")
                .test_support()
                .track_focus(&self.list_focus)
                .on_key_down(cx.listener(Self::list_key_down))
                // Esc in a text setting's box goes back to its row.
                .capture_action(cx.listener(|this, _: &Escape, window, cx| {
                    if this.in_control {
                        cx.stop_propagation();
                        this.in_control = false;
                        window.focus(&this.list_focus, cx);
                        cx.notify();
                    }
                }))
                .flex_1()
                .min_w_0()
                .h_full()
                .overflow_y_scroll()
                .track_scroll(&self.list_scroll)
                .children(children)
                .into_any_element();
            // Narrow, only the contents go; the pick still filters.
            let narrow = self.narrow.clone();
            container_query(move |size, _, _| {
                narrow.set(size.width < px(NARROW_WIDTH));
                if narrow.get() {
                    div().size_full().flex().child(list).into_any_element()
                } else {
                    h_flex().size_full().child(toc).child(list).into_any_element()
                }
            })
            .into_any_element()
        };

        v_flex()
            .id("settings-editor")
            .key_context(SETTINGS_EDITOR_CONTEXT)
            .track_focus(&self.focus_handle)
            .size_full()
            .bg(background)
            .on_action(cx.listener(|this, _: &FocusSettingsSearch, window, cx| {
                this.focus_search(window, cx)
            }))
            .on_action(cx.listener(|this, _: &FocusSettingsList, window, cx| this.focus_list(window, cx)))
            .on_action(cx.listener(|this, _: &ShowSettingMenu, window, cx| {
                this.show_setting_menu(window, cx)
            }))
            .child(self.render_header(count, cx))
            .child(div().flex_1().min_h_0().mt(px(14.)).child(body))
    }

}

#[cfg(test)]
mod tests {
    use super::*;
    use core::prelude::v1::test;

    #[test]
    fn the_title_s_tooltip() {
        assert_eq!(title_tooltip("git.confirmSync", false), "git.confirmSync");
        assert_eq!(title_tooltip("git.confirmSync", true), "git.confirmSync - Modified");
        assert_eq!(setting_url("git.confirmSync"), "whit://settings/git.confirmSync");
    }
}
