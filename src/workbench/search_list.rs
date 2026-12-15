//! The search view's results: the rows as VS Code's `searchResultsView.ts`
//! draws them, their keys, buttons and menus, and opening them (`search`「结果
//! 列表」 to 「从结果调整搜索范围」).
use std::{ops::Range, path::Path, sync::Arc};

use gpui_kit::component::{
    ActiveTheme as _, Icon, h_flex,
    menu::{ContextMenuExt as _, PopupMenu, PopupMenuItem},
    tooltip::Tooltip,
};
use gpui_kit::{TestSupportExt as _, prelude::FluentBuilder as _, *};

use super::{
    OpenAs, Repository,
    scm_panel::icon_button,
    search_panel::{
        CopyRow, CopyRowPath, Dismiss, FieldName, FocusPreviousInput, Replace, ReplaceAllInRow,
        RestrictToFolder, SEARCH_RESULTS_CONTEXT, SearchPanel, SearchPanelEvent, with_key,
    },
    search_results::{MatchPreview, Row, ShownRow},
};
use crate::{
    codicons::Codicon,
    file_icons,
    recent::display_path,
    search::{FileMatches, Match, Position, escape_glob},
    theme::colors,
};

const ROW_HEIGHT: f32 = 22.;
/// The tree's own measures, as in the explorer.
const INDENT: f32 = 8.;
const ROW_INSET: f32 = 8.;
const TWISTIE: f32 = 16.;
/// `.search-view .monaco-action-bar .action-label`: 16px and 2px around.
const ROW_ACTION_SIZE: f32 = 20.;
/// The line box of the 13px workbench font.
const MATCH_HEIGHT: f32 = 15.;
/// How much of a line its row's tooltip shows.
const TOOLTIP_LENGTH: usize = 999;

/// A folder under the root as a file pattern, VS Code's
/// `resolveResourcesForSearchIncludes`.
pub(super) fn folder_pattern(folder: &str) -> String {
    format!("./{}", escape_glob(folder))
}

impl SearchPanel {
    /// The element id of a row, by what it stands for.
    pub(super) fn row_id(&self, row: &Row) -> SharedString {
        let relative = |path: &Path| path.strip_prefix(&self.root).unwrap_or(path).display().to_string();
        match row {
            Row::Folder(folder) => format!("search-folder-{folder}"),
            Row::File(path) => format!("search-file-{}", relative(path)),
            Row::Match(path, range) => {
                format!("search-match-{}:{}:{}", relative(path), range.start.line + 1, range.start.column + 1)
            }
        }
        .into()
    }

    pub(super) fn render_results(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focused = self.results_focus.is_focused(window);
        div()
            .id("search-results")
            .test_support()
            .key_context(SEARCH_RESULTS_CONTEXT)
            .track_focus(&self.results_focus)
            .size_full()
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                this.list_hovered = *hovered;
                cx.notify();
            }))
            .on_key_down(cx.listener(Self::results_key_down))
            .on_action(cx.listener(Self::dismiss))
            .on_action(cx.listener(|this, _: &Replace, window, cx| this.replace_focused(window, cx)))
            .on_action(cx.listener(|this, _: &ReplaceAllInRow, window, cx| {
                if !matches!(this.focused_row(), Some(Row::Match(..))) {
                    this.replace_focused(window, cx)
                }
            }))
            .on_action(cx.listener(|this, _: &CopyRow, _, cx| {
                if let Some(row) = this.focused_row() {
                    this.copy_row(&row, cx)
                }
            }))
            .on_action(cx.listener(Self::copy_row_path))
            .on_action(cx.listener(|this, _: &RestrictToFolder, window, cx| {
                if let Some(Row::Folder(folder)) = this.focused_row() {
                    this.set_pattern(FieldName::Include, &folder_pattern(&folder), window, cx)
                }
            }))
            .child(
                uniform_list(
                    "search-rows",
                    self.results.shown().len(),
                    cx.processor(move |this, range: Range<usize>, _, cx| {
                        range.map(|ix| this.render_result(ix, focused, cx)).collect::<Vec<_>>()
                    }),
                )
                .size_full()
                .track_scroll(&self.scroll),
            )
    }

    fn render_result(&self, ix: usize, list_focused: bool, cx: &mut Context<Self>) -> AnyElement {
        let shown = &self.results.shown()[ix];
        let row = &shown.row;
        let theme = cx.theme();
        let (list_hover, list_active) = (theme.list_hover, theme.list_active);
        let selected = self.results.selection.is_selected(row);
        let focused = self.results.selection.focus() == Some(row);
        let hovered = self.hovered_row == Some(ix);
        let background = if list_focused { colors::list_focused_selection() } else { list_active };
        let content = match row {
            Row::Match(path, range) => self.render_match(path, range, cx),
            Row::File(path) => self.render_name(shown, file_icons::icon_for(&shown.name), Some(path), cx),
            Row::Folder(_) => {
                let icon = file_icons::folder_icon(!self.results.is_collapsed(row));
                self.render_name(shown, icon, None, cx)
            }
        };
        let is_match = matches!(row, Row::Match(..));
        // VS Code hides the number under the buttons, but not on a row only
        // selected.
        let badge = (!is_match && !hovered && !focused).then(|| {
            div()
                .id(SharedString::from(format!("{}-count", self.row_id(row))))
                .test_support()
                .aria_label(SharedString::from(shown.count.to_string()))
                .flex_none()
                .mr(px(12.))
                .min_w(px(18.))
                .h(px(18.))
                .px(px(5.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(11.))
                .text_size(px(11.))
                .line_height(px(11.))
                .bg(colors::badge_background())
                .text_color(colors::badge_foreground())
                .child(shown.count.to_string())
        });
        let actions = (hovered || focused || selected).then(|| self.render_row_actions(row, cx));
        let (clicked, pressed) = (row.clone(), row.clone());
        let tooltip = match row {
            Row::Match(path, range) => self.results.found(path, range).map(|found| tooltip_text(found, self.shown_replacement(found))),
            Row::File(path) => Some(display_path(path, dirs::home_dir().as_deref()).into()),
            Row::Folder(folder) => {
                Some(display_path(&self.root.join(&**folder), dirs::home_dir().as_deref()).into())
            }
        };

        h_flex()
            .id(self.row_id(row))
            .test_support()
            .aria_label(self.row_label(shown))
            .aria_selected(selected)
            .relative()
            .h(px(ROW_HEIGHT))
            .w_full()
            .pl(px(ROW_INSET + shown.depth as f32 * INDENT))
            .gap(px(6.))
            .cursor_pointer()
            .map(|this| match selected {
                true => this.bg(background),
                false => this.hover(move |style| style.bg(list_hover)),
            })
            .when(focused && list_focused, |this| {
                this.child(
                    div().absolute().inset_0().border_1().border_color(colors::list_focus_outline()),
                )
            })
            .children(self.guides(ix).into_iter().enumerate().filter_map(|(level, color)| {
                let line = div().absolute().top_0().bottom_0().w(px(1.)).bg(color?);
                Some(line.left(px(ROW_INSET + level as f32 * INDENT + TWISTIE / 2.)))
            }))
            .child(div().w(px(TWISTIE)).flex_none().when(!is_match, |this| {
                let open = !self.results.is_collapsed(row);
                let chevron = if open { Codicon::ChevronDown } else { Codicon::ChevronRight };
                this.child(Icon::new(chevron).size(px(16.)))
            }))
            .child(content)
            .children(badge)
            .children(actions)
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                match hovered {
                    true => this.hovered_row = Some(ix),
                    false => drop(this.hovered_row.take_if(|hovered| *hovered == ix)),
                }
                cx.notify();
            }))
            .when_some(tooltip, |this, tooltip: SharedString| {
                this.tooltip(move |window, cx| Tooltip::new(tooltip.clone()).build(window, cx))
            })
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                this.row_clicked(&clicked, event, window, cx)
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, _: &MouseDownEvent, window, cx| {
                    window.focus(&this.results_focus, cx);
                    match this.results.selection.is_selected(&pressed) {
                        true => this.results.selection.set_focus(Some(pressed.clone())),
                        false => this.results.selection.select(pressed.clone()),
                    }
                    cx.notify();
                }),
            )
            .context_menu({
                let (this, row) = (cx.entity().downgrade(), row.clone());
                move |menu, _, cx| results_menu(menu, &this, &row, cx)
            })
            .into_any_element()
    }

    /// A row for a screen reader and for tests: a name, or a match's line.
    fn row_label(&self, shown: &ShownRow) -> SharedString {
        match &shown.row {
            Row::Match(path, range) => {
                let Some(found) = self.results.found(path, range) else { return "".into() };
                let MatchPreview { before, inside, after, .. } = MatchPreview::of(found);
                let replaced = self.shown_replacement(found).unwrap_or_default();
                format!("{before}{inside}{replaced}{after}").into()
            }
            _ => shown.name.to_string().into(),
        }
    }

    /// Which levels' indent guides show, as the explorer's: the focused and
    /// selected rows' at all times, the others under the pointer.
    fn guides(&self, ix: usize) -> Vec<Option<Hsla>> {
        let shown = self.results.shown();
        let selection = &self.results.selection;
        let mut guides = vec![None; shown[ix].depth];
        let mut parent = shown[ix].parent;
        while let Some(above) = parent {
            let is_active = |row: &Row| selection.focus() == Some(row) || selection.is_selected(row);
            let active = is_active(&shown[above].row)
                || shown[above + 1..]
                    .iter()
                    .take_while(|inside| inside.depth > shown[above].depth)
                    .take(ROWS_LOOKED_AT)
                    .any(|inside| inside.parent == Some(above) && is_active(&inside.row));
            guides[shown[above].depth] = match active {
                true => Some(colors::tree_indent_guide()),
                false => self.list_hovered.then(colors::tree_inactive_indent_guide),
            };
            parent = shown[above].parent;
        }
        guides
    }

    /// A folder's or file's icon and name, with a file's folder after it in a
    /// list, in the colors of their git status.
    fn render_name(
        &self,
        shown: &ShownRow,
        icon: impl Into<ImageSource>,
        file: Option<&Arc<Path>>,
        cx: &App,
    ) -> AnyElement {
        let relative = match &shown.row {
            Row::Folder(folder) => Some(folder.to_string()),
            _ => file.and_then(|file| file.strip_prefix(&self.root).ok()).map(|path| path.to_string_lossy().into_owned()),
        };
        let workbench = self.workbench.upgrade();
        let repository = workbench.as_ref().and_then(|workbench| workbench.read(cx).repository.as_ref());
        let color = relative
            .as_deref()
            .zip(repository)
            .and_then(|(path, repository)| repository.name_color(path))
            .unwrap_or(cx.theme().foreground);
        // In a tree the rows above say where a file is.
        let folder = file.filter(|_| !self.results.is_tree()).and_then(|file| file.parent()).map(|folder| {
            match folder.strip_prefix(&self.root) {
                Ok(folder) => folder.display().to_string(),
                Err(_) => display_path(folder, dirs::home_dir().as_deref()),
            }
        });
        h_flex()
            .flex_1()
            .min_w_0()
            .gap(px(6.))
            .overflow_hidden()
            .text_color(color)
            .child(img(icon).size(px(16.)).flex_none())
            .child(div().flex_none().max_w_full().truncate().child(SharedString::from(shown.name.to_string())))
            .children(folder.filter(|folder| !folder.is_empty()).map(|folder| {
                div().min_w_0().truncate().text_size(px(11.7)).opacity(0.7).child(folder)
            }))
            .into_any_element()
    }

    fn render_match(&self, path: &Path, range: &Range<Position>, cx: &App) -> AnyElement {
        let Some(found) = self.results.found(path, range) else { return div().into_any_element() };
        let MatchPreview { before, inside, after, more_lines } = MatchPreview::of(found);
        let replacement = self.shown_replacement(found);
        let replacing = replacement.is_some();
        let text = |text: String| div().flex_none().child(SharedString::from(text));
        // Lit as high as the letters, not as the row.
        let lit = |words: String| text(words).line_height(px(MATCH_HEIGHT));
        h_flex()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .whitespace_nowrap()
            .text_color(cx.theme().foreground)
            .when(more_lines > 0, |this| {
                this.child(
                    div().flex_none().mr(px(4.)).text_size(px(11.7)).opacity(0.7).child(format!("+{more_lines}")),
                )
            })
            .child(text(before))
            .child(lit(inside).map(|this| match replacing {
                true => this
                    .line_through()
                    .bg(colors::replaced_text())
                    .border_1()
                    .border_color(colors::replaced_text()),
                false => this.bg(colors::find_match_highlight()),
            }))
            .children(replacement.map(|replacement| {
                // A row has room for its first line.
                lit(replacement.lines().next().unwrap_or_default().to_owned())
                    .bg(colors::replacement_text())
                    .border_1()
                    .border_color(colors::replacement_text_border())
            }))
            .child(text(after))
            .into_any_element()
    }

    /// What a match's row shows in its place; `None` while not replacing, or
    /// with nothing to replace it with.
    fn shown_replacement(&self, found: &Match) -> Option<String> {
        let query = self.shown_query.as_ref()?;
        if !self.replace_shown || !self.can_replace() || self.replacer.is_empty() {
            return None;
        }
        Some(self.replacer.replacement(query, found))
    }

    /// The buttons at the right of a row, VS Code's `SearchActionMenu`.
    fn render_row_actions(&self, row: &Row, cx: &mut Context<Self>) -> impl IntoElement {
        let id = |name: &str| SharedString::from(format!("{name}-{}", self.row_id(row)));
        let replace = self.replace_shown.then(|| {
            let (icon, label) = match row {
                Row::Match(..) => (Codicon::Replace, "替换"),
                _ => (Codicon::ReplaceAll, "全部替换"),
            };
            let row = row.clone();
            icon_button(id("replace"), icon, ROW_ACTION_SIZE, false).tooltip(with_key(label, "⇧⌘1")).on_click(cx.listener(
                move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.replace_row(&row, window, cx)
                },
            ))
        });
        let dismiss = {
            let row = row.clone();
            icon_button(id("dismiss"), Codicon::Close, ROW_ACTION_SIZE, false)
                .tooltip(with_key("消除", "⌘Backspace"))
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.dismiss_row(&row, window, cx)
                }))
        };
        h_flex().flex_none().pl(px(5.2)).pr(px(13.)).gap(px(2.6)).children(replace).child(dismiss)
    }

    /// A click selects the row: a match opens, anything else folds; ⌘ and ⇧
    /// only change the selection.
    fn row_clicked(&mut self, row: &Row, event: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.results_focus, cx);
        cx.notify();
        let modifiers = event.modifiers();
        if modifiers.platform {
            return self.results.selection.toggle(row.clone());
        }
        if modifiers.shift {
            let rows = self.results.rows().to_vec();
            return self.results.selection.extend(row.clone(), &rows);
        }
        self.results.selection.select(row.clone());
        match row {
            Row::Match(..) => {
                let open_as = if event.click_count() < 2 { OpenAs::Peek } else { OpenAs::Open };
                self.open(row, open_as, cx);
            }
            _ if event.click_count() < 2 => self.results.toggle(row),
            _ => {}
        }
    }

    /// Opens a match, in its file or its replace preview.
    pub(super) fn open(&mut self, row: &Row, open_as: OpenAs, cx: &mut Context<Self>) {
        self.open_focusing(row, open_as, open_as == OpenAs::Open, cx)
    }

    /// [`Self::open`], `focus` telling whether the keyboard goes along.
    fn open_focusing(&mut self, row: &Row, open_as: OpenAs, focus: bool, cx: &mut Context<Self>) {
        let Row::Match(path, range) = row else { return };
        self.current = Some((path.clone(), range.clone()));
        self.light_matches(cx);
        cx.emit(SearchPanelEvent::Open {
            path: path.clone(),
            range: range.clone(),
            open_as,
            focus,
            preview: self.replace_shown && !self.replace.text(cx).is_empty(),
        });
    }

    /// F4 and ⇧F4: the next match or the one before, the keyboard in its
    /// editor.
    pub fn open_beside(&mut self, forward: bool, cx: &mut Context<Self>) {
        let Some(row) = self.results.match_beside(forward) else { return };
        self.go_to(&row);
        self.open_focusing(&row, OpenAs::Peek, true, cx);
        cx.notify();
    }

    /// Selects a row wherever it is, opening what is folded around it.
    pub(super) fn go_to(&mut self, row: &Row) {
        if let Some(ix) = self.results.reveal(row.clone()) {
            self.scroll.scroll_to_item(ix, ScrollStrategy::Nearest);
        }
    }

    /// The list's keys, as VS Code's lists take them.
    fn results_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        let modifiers = keystroke.modifiers;
        let (none, shift) = (modifiers == Modifiers::none(), modifiers == Modifiers::shift());
        let (command, control) = (modifiers == Modifiers::command(), modifiers == Modifiers::control());
        let rows = self.results.rows().to_vec();
        let Some(last) = rows.len().checked_sub(1) else { return };
        let focused = self.focused_row();
        let at = focused.as_ref().and_then(|row| rows.iter().position(|shown| shown == row));
        let page = self.rows_in_view().saturating_sub(1).max(1);
        let is_match = matches!(focused, Some(Row::Match(..)));
        let is_open = focused.as_ref().is_some_and(|row| !is_match && !self.results.is_collapsed(row));
        let mut move_to = |this: &mut Self, ix: usize| this.move_focus(ix, cx);
        match (keystroke.key.as_str(), focused) {
            ("down" | "up", _) if shift => {
                let step = if keystroke.key == "down" { 1 } else { -1 };
                if let Some(row) = self.results.selection.step(step, true, &rows)
                    && let Some(ix) = rows.iter().position(|shown| *shown == row)
                {
                    self.scroll.scroll_to_item(ix, ScrollStrategy::Nearest);
                }
            }
            ("down", _) if none => move_to(self, at.map_or(0, |ix| (ix + 1).min(last))),
            ("n", _) if control => move_to(self, at.map_or(0, |ix| (ix + 1).min(last))),
            ("up", _) if none => move_to(self, at.map_or(0, |ix| ix.saturating_sub(1))),
            ("p", _) if control => move_to(self, at.map_or(0, |ix| ix.saturating_sub(1))),
            ("home", _) if none => move_to(self, 0),
            ("end", _) if none => move_to(self, last),
            ("pagedown", _) if none => move_to(self, at.map_or(0, |ix| (ix + page).min(last))),
            ("pageup", _) if none => move_to(self, at.map_or(0, |ix| ix.saturating_sub(page))),
            ("up", _) if command && at.is_none_or(|ix| ix == 0) => {
                self.focus_previous_input(&FocusPreviousInput, window, cx)
            }
            ("right", Some(row)) if none && !is_match => match (is_open, at) {
                (true, Some(ix)) => move_to(self, (ix + 1).min(last)),
                _ => self.results.set_collapsed(&row, false),
            },
            ("left" | "up", Some(row)) if (none || command) && is_open => self.results.set_collapsed(&row, true),
            ("left" | "up", Some(_)) if none || command => {
                if let Some(parent) = at.and_then(|ix| self.results.shown()[ix].parent) {
                    move_to(self, parent)
                }
            }
            ("a", _) if command => self.results.selection.select_all(rows.into_iter()),
            ("escape", _) if none => self.results.selection = Default::default(),
            ("space" | "enter", Some(row)) if none && !is_match => {
                self.results.selection.select(row.clone());
                self.results.toggle(&row);
            }
            ("down", Some(row)) if command && !is_match => self.results.toggle(&row),
            ("space", Some(row)) if none => {
                self.results.selection.select(row.clone());
                self.open(&row, OpenAs::Peek, cx);
            }
            ("enter", Some(row)) if none => {
                self.results.selection.select(row.clone());
                self.open(&row, OpenAs::Open, cx);
            }
            ("down", Some(row)) if command => {
                self.results.selection.select(row.clone());
                self.open(&row, OpenAs::Open, cx);
            }
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    /// Moves the keyboard to row `ix`. While the row it leaves is the only
    /// one selected, the selection goes along and a match opens (VS Code's
    /// `selectionNavigation`).
    fn move_focus(&mut self, ix: usize, cx: &mut Context<Self>) {
        let Some(row) = self.results.rows().get(ix).cloned() else { return };
        let selection = &self.results.selection;
        let follows = selection.focus().is_some_and(|row| selection.is_only_selected(row));
        if follows {
            self.results.selection.select(row.clone());
            self.open(&row, OpenAs::Peek, cx);
        } else {
            self.results.selection.set_focus(Some(row));
        }
        self.scroll.scroll_to_item(ix, ScrollStrategy::Nearest);
    }

    fn rows_in_view(&self) -> usize {
        let height = self.scroll.0.borrow().base_handle.bounds().size.height;
        (height / px(ROW_HEIGHT)) as usize
    }

    fn dismiss(&mut self, _: &Dismiss, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(row) = self.focused_row() {
            self.dismiss_row(&row, window, cx)
        }
    }

    /// 「消除」: `row`, or with it all that are selected, leave the list; their
    /// files stay as they are.
    pub(super) fn dismiss_row(&mut self, row: &Row, window: &mut Window, cx: &mut Context<Self>) {
        let going = self.targets(row);
        let focused = self.focused_row().unwrap_or_else(|| row.clone());
        // With the keyboard on a row that stays, it stays there.
        let next = match self.results.is_among(&focused, &going) {
            true => self.results.row_after(&focused, &going),
            false => None,
        };
        self.results.remove(going);
        if let Some(next) = next {
            self.go_to(&next);
        }
        window.focus(&self.results_focus, cx);
        self.hovered_row = None;
        self.results_changed(cx);
    }

    /// What a command on `row` acts on: every selected row when it is one.
    pub(super) fn targets(&self, row: &Row) -> Vec<FileMatches> {
        let rows = self.results.selection.targets(row, self.results.rows().iter());
        self.results.matches_of(&rows)
    }

    /// 「复制」: a match's line after its place, or a file with all of them.
    fn copy_row(&self, row: &Row, cx: &mut Context<Self>) {
        let text = match row {
            Row::Match(path, range) => self.results.found(path, range).map(|found| match_text(found, 0)),
            Row::File(path) => self.results.file(path).map(file_text),
            Row::Folder(_) => {
                let files = self.results.matches_of(std::slice::from_ref(row));
                Some(files.iter().map(file_text).collect::<Vec<_>>().join("\n\n"))
            }
        };
        if let Some(text) = text {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    fn copy_all(&self, cx: &mut Context<Self>) {
        let files: Vec<String> = self.results.files().map(file_text).collect();
        cx.write_to_clipboard(ClipboardItem::new_string(files.join("\n\n")));
    }

    fn path_of(&self, row: &Row) -> Option<String> {
        match row {
            Row::File(path) => Some(path.display().to_string()),
            Row::Folder(folder) => Some(self.root.join(&**folder).display().to_string()),
            Row::Match(..) => None,
        }
    }

    fn copy_row_path(&mut self, _: &CopyRowPath, _: &mut Window, cx: &mut Context<Self>) {
        match self.focused_row().and_then(|row| self.path_of(&row)) {
            Some(path) => cx.write_to_clipboard(ClipboardItem::new_string(path)),
            // On a match the keys are 「区分大小写」's.
            None => cx.propagate(),
        }
    }

    /// Adds a file's type to a file pattern, once.
    fn add_file_type(&mut self, name: FieldName, path: &Path, window: &mut Window, cx: &mut Context<Self>) {
        let pattern = file_type_pattern(path);
        let field = if name == FieldName::Include { &self.include } else { &self.exclude };
        let before = field.text(cx);
        let mut patterns: Vec<&str> = before.split(',').map(str::trim).filter(|text| !text.is_empty()).collect();
        if !patterns.contains(&pattern.as_str()) {
            patterns.push(&pattern);
        }
        self.set_pattern(name, &patterns.join(", "), window, cx);
    }
}

/// How far a row looks for the focused one among its siblings: enough for a
/// screen, so drawing stays cheap under a file with thousands of matches.
const ROWS_LOOKED_AT: usize = 200;

/// `*.<everything after the first dot>`, VS Code's `getFileExtension`-less
/// `*.${name.split('.').slice(1).join('.')}`; a name without one by itself.
fn file_type_pattern(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    match name.split_once('.') {
        Some((_, extension)) => format!("*.{extension}"),
        None => name.into_owned(),
    }
}

/// The line without its indent, as replacing would leave it, no longer than a
/// tooltip should be.
fn tooltip_text(found: &Match, replacement: Option<String>) -> SharedString {
    let line_start = found.text[..found.text_range.start].rfind('\n').map_or(0, |ix| ix + 1);
    let (before, after) = (&found.text[line_start..found.text_range.start], &found.text[found.text_range.end..]);
    let matched = replacement.as_deref().unwrap_or(found.matched_text());
    format!("{before}{matched}{after}").trim().chars().take(TOOLTIP_LENGTH).collect::<String>().into()
}

/// VS Code's `matchToString`: every line after its number, the first with the
/// column too, the numbers lined up.
fn match_text(found: &Match, indent: usize) -> String {
    let first = found.range.start.line + 1;
    // Characters, as an editor counts columns.
    let line_start = found.text[..found.text_range.start].rfind('\n').map_or(0, |ix| ix + 1);
    let column = found.text[line_start..found.text_range.start].encode_utf16().count() + 1;
    let lines: Vec<&str> = found.text[line_start..].lines().collect();
    let place = |ix: usize| match ix {
        0 => format!("{first},{column}"),
        _ => (first + ix).to_string(),
    };
    let width = (0..lines.len()).map(|ix| place(ix).len()).max().unwrap_or(0);
    let lines = lines.iter().enumerate().map(|(ix, line)| {
        let place = place(ix);
        format!("{}{place}: {}{line}", " ".repeat(indent), " ".repeat(width - place.len()))
    });
    lines.collect::<Vec<_>>().join("\n")
}

fn file_text(file: &FileMatches) -> String {
    let matches: Vec<String> = file.matches.iter().map(|found| match_text(found, 2)).collect();
    format!("{}\n{}", file.path.display(), matches.join("\n"))
}

/// The menu of a row, VS Code's `SearchContext` in its order.
fn results_menu(menu: PopupMenu, this: &WeakEntity<SearchPanel>, row: &Row, cx: &App) -> PopupMenu {
    let Some(panel) = this.upgrade() else { return menu };
    let replacing = panel.read(cx).replace_shown;
    let item = |label: &'static str, run: fn(&mut SearchPanel, &Row, &mut Window, &mut Context<SearchPanel>)| {
        let (this, row) = (this.clone(), row.clone());
        PopupMenuItem::new(label).on_click(move |_, window, cx| {
            this.update(cx, |this, cx| run(this, &row, window, cx)).ok();
        })
    };
    let is_match = matches!(row, Row::Match(..));
    let menu = menu
        .when(replacing, |menu| {
            let label = if is_match { "替换" } else { "全部替换" };
            menu.item(item(label, |this, row, window, cx| this.replace_row(row, window, cx)).action(Box::new(Replace)))
        })
        .item(item("消除", |this, row, window, cx| this.dismiss_row(row, window, cx)).action(Box::new(Dismiss)));
    let menu = match row {
        Row::Folder(_) => menu
            .item(
                item("将搜索限制为文件夹", |this, row, window, cx| {
                    if let Row::Folder(folder) = row {
                        this.set_pattern(FieldName::Include, &folder_pattern(folder), window, cx)
                    }
                })
                .action(Box::new(RestrictToFolder)),
            )
            .item(item("以递归方式展开", |this, row, _, cx| {
                if let Row::Folder(folder) = row {
                    this.results.expand_recursively(folder);
                    cx.notify();
                }
            }))
            .item(item("从搜索中排除文件夹", |this, row, window, cx| {
                if let Row::Folder(folder) = row {
                    this.set_pattern(FieldName::Exclude, &folder_pattern(folder), window, cx)
                }
            })),
        Row::File(_) => menu
            .item(item("从搜索中排除文件类型", |this, row, window, cx| {
                if let Row::File(path) = row {
                    this.add_file_type(FieldName::Exclude, path, window, cx)
                }
            }))
            .item(item("在搜索中包括文件类型", |this, row, window, cx| {
                if let Row::File(path) = row {
                    this.add_file_type(FieldName::Include, path, window, cx)
                }
            })),
        Row::Match(..) => menu,
    };
    menu.separator()
        .when(!matches!(row, Row::Folder(_)), |menu| {
            menu.item(item("复制", |this, row, _, cx| this.copy_row(row, cx)).action(Box::new(CopyRow)))
        })
        .when(!is_match, |menu| {
            let copy = item("复制路径", |this, row, _, cx| {
                if let Some(path) = this.path_of(row) {
                    cx.write_to_clipboard(ClipboardItem::new_string(path));
                }
            });
            menu.item(copy.action(Box::new(CopyRowPath)))
        })
        .item(item("全部复制", |this, _, _, cx| this.copy_all(cx)))
        .when(matches!(row, Row::File(_)), |menu| {
            menu.separator().item(item("在资源管理器视图中显示", |_, row, _, cx| {
                if let Row::File(path) = row {
                    cx.emit(SearchPanelEvent::RevealInExplorer(path.clone()))
                }
            }))
        })
}

impl Repository {
    /// The color of a name by its git status, as the explorer shows it.
    fn name_color(&self, path: &str) -> Option<Hsla> {
        let ignored = || self.snapshot.as_ref().is_some_and(|snapshot| snapshot.is_ignored(path));
        match self.decorations.get(path) {
            Some(letter) => Some(letter.color()),
            None => ignored().then(colors::ignored),
        }
    }
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    fn found(line: usize, text: &str, matched: &str) -> Match {
        let start = text.find(matched).unwrap();
        let at = |column| Position { line, column };
        Match { range: at(start)..at(start + matched.len()), text: text.into(), text_range: start..start + matched.len() }
    }

    #[test]
    fn copied_text() {
        assert_eq!(match_text(&found(11, "    foo();", "foo"), 0), "12,5:     foo();");
        assert_eq!(match_text(&found(0, "你foo", "foo"), 0), "1,2: 你foo");
        assert_eq!(match_text(&found(8, "  foo\nbar", "foo\nbar"), 2), "  9,3:   foo\n  10:  bar");
        let file = FileMatches {
            path: Path::new("/r/a.rs").into(),
            matches: vec![found(2, "foo", "foo"), found(11, "    foo();", "foo")],
        };
        assert_eq!(file_text(&file), "/r/a.rs\n  3,1: foo\n  12,5:     foo();");
    }

    #[test]
    fn file_types() {
        let pattern = |path: &str| file_type_pattern(Path::new(path));
        assert_eq!(["/r/a.md", "/r/a.test.ts", "/r/Makefile"].map(pattern), ["*.md", "*.test.ts", "Makefile"]);
    }
}
