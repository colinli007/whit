//! One of the search view's four text fields with what was used in it before,
//! VS Code's `HistoryInputBox`.
use gpui_kit::component::input::{InputEvent, InputState, Position, TextareaState};
use gpui_kit::*;

use super::search_panel::SearchPanel;

/// The search and replace boxes grow up to 134 pixels: six lines of 20 and
/// their padding.
const MOST_LINES: usize = 6;

/// What a field remembers, VS Code's `HistoryNavigator`: each text once, the
/// last used last.
#[derive(Default)]
pub(super) struct History {
    used: Vec<String>,
    /// The entry the field shows, while ↑ and ↓ go through them.
    at: Option<usize>,
}

impl History {
    const MOST: usize = 100;

    pub fn new(used: Vec<String>) -> Self {
        Self { used, at: None }
    }

    pub fn used(&self) -> &[String] {
        &self.used
    }

    pub fn add(&mut self, text: &str) {
        self.at = None;
        if text.is_empty() {
            return;
        }
        self.used.retain(|used| used != text);
        self.used.push(text.to_owned());
        if self.used.len() > Self::MOST {
            self.used.remove(0);
        }
    }

    /// ↑ from `shown`: the one used before it. What was typed and never used
    /// is kept first, so that ↓ comes back to it.
    fn previous(&mut self, shown: &str) -> Option<String> {
        if !shown.is_empty() && !self.used.iter().any(|used| used == shown) {
            self.add(shown);
        }
        let mut at = self.at.unwrap_or(self.used.len());
        loop {
            at = at.checked_sub(1)?;
            if self.used[at] != shown {
                self.at = Some(at);
                return Some(self.used[at].clone());
            }
        }
    }

    /// ↓: the one used after it, and past the last an empty field.
    fn next(&mut self) -> String {
        self.at = self.at.map(|at| at + 1).filter(|at| *at < self.used.len());
        self.at.map(|at| self.used[at].clone()).unwrap_or_default()
    }
}

/// The search and replace boxes take several lines; the file patterns one.
#[derive(Clone)]
pub(super) enum FieldInput {
    Lines(Entity<TextareaState>),
    Line(Entity<InputState>),
}

pub(super) struct Field {
    pub input: FieldInput,
    pub history: History,
    placeholder: &'static str,
}

/// The same call on either kind of input.
macro_rules! with_input {
    ($input:expr, $state:ident => $body:expr) => {
        match $input {
            FieldInput::Lines($state) => $body,
            FieldInput::Line($state) => $body,
        }
    };
}

impl Field {
    pub fn lines(
        text: &str,
        history: Vec<String>,
        placeholder: &'static str,
        window: &mut Window,
        cx: &mut App,
    ) -> Self {
        let input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(1, MOST_LINES)
                .submit_on_enter(true)
                .default_value(text.to_owned())
        });
        Self::new(FieldInput::Lines(input), history, placeholder, window, cx)
    }

    pub fn line(
        text: &str,
        history: Vec<String>,
        placeholder: &'static str,
        window: &mut Window,
        cx: &mut App,
    ) -> Self {
        let input = cx.new(|cx| InputState::new(window, cx).default_value(text.to_owned()));
        Self::new(FieldInput::Line(input), history, placeholder, window, cx)
    }

    fn new(
        input: FieldInput,
        history: Vec<String>,
        placeholder: &'static str,
        window: &mut Window,
        cx: &mut App,
    ) -> Self {
        let field = Self { input, history: History::new(history), placeholder };
        field.show_placeholder(false, window, cx);
        field
    }

    /// Calls `on_event` with the panel for everything that happens in the field.
    pub fn subscribe(
        &self,
        window: &mut Window,
        cx: &mut Context<SearchPanel>,
        on_event: impl Fn(&mut SearchPanel, &InputEvent, &mut Window, &mut Context<SearchPanel>) + 'static,
    ) -> Subscription {
        with_input!(&self.input, input => cx.subscribe_in(input, window, move |this, _, event, window, cx| {
            on_event(this, event, window, cx)
        }))
    }

    pub fn text(&self, cx: &App) -> String {
        with_input!(&self.input, input => input.read(cx).value().to_string())
    }

    pub fn set_text(&self, text: &str, window: &mut Window, cx: &mut App) {
        let text = text.to_owned();
        with_input!(&self.input, input => input.update(cx, |input, cx| input.set_value(text, window, cx)))
    }

    /// Takes the keyboard, the cursor where it was.
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        with_input!(&self.input, input => input.update(cx, |input, cx| input.focus(window, cx)))
    }

    /// Takes the keyboard, all of the text selected.
    pub fn focus_and_select(&self, window: &mut Window, cx: &mut App) {
        with_input!(&self.input, input => input.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(window, cx);
        }))
    }

    pub fn is_focused(&self, window: &Window, cx: &App) -> bool {
        with_input!(&self.input, input => input.focus_handle(cx).is_focused(window))
    }

    /// Whether ↑ (or ↓, at the `end`) goes through the history rather than the
    /// text: always in one line, only from the text's edge in several.
    pub fn is_at(&self, end: bool, cx: &App) -> bool {
        with_input!(&self.input, input => {
            let input = input.read(cx);
            let edge = if end { input.value().len() } else { 0 };
            input.value().split('\n').nth(1).is_none() || input.cursor() == edge
        })
    }

    pub fn show_previous(&mut self, window: &mut Window, cx: &mut App) -> bool {
        let previous = self.history.previous(&self.text(cx));
        self.show(previous.as_deref(), window, cx)
    }

    pub fn show_next(&mut self, window: &mut Window, cx: &mut App) -> bool {
        let next = self.history.next();
        self.show(Some(&next), window, cx)
    }

    /// Shows `text` with the cursor at its end; whether that changed anything.
    fn show(&self, text: Option<&str>, window: &mut Window, cx: &mut App) -> bool {
        let Some(text) = text.filter(|text| *text != self.text(cx)) else { return false };
        self.set_text(text, window, cx);
        let last = text.rsplit('\n').next().unwrap_or_default().chars().count();
        let end = Position::new(text.matches('\n').count() as u32, last as u32);
        with_input!(&self.input, input => input.update(cx, |input, cx| input.set_cursor_position(end, window, cx)));
        true
    }

    /// With something used before, the focused field's placeholder tells how to
    /// get at it.
    pub fn show_placeholder(&self, focused: bool, window: &mut Window, cx: &mut App) {
        let pattern = matches!(self.input, FieldInput::Line(_));
        let hint = " (使用 ⇅ 查看历史记录)";
        let placeholder = match (focused, self.history.used.is_empty()) {
            // The examples show only where they can be followed.
            (false, _) if pattern => String::new(),
            (true, false) => format!("{}{hint}", self.placeholder),
            _ => self.placeholder.to_owned(),
        };
        with_input!(&self.input, input => input.update(cx, |input, cx| input.set_placeholder(placeholder, window, cx)))
    }
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    #[test]
    fn what_was_used_comes_back_in_turn() {
        let mut history = History::default();
        for text in ["foo", "bar", "foo", ""] {
            history.add(text);
        }
        assert_eq!(history.used(), ["bar", "foo"]);
        assert_eq!(history.previous("").as_deref(), Some("foo"));
        assert_eq!(history.previous("foo").as_deref(), Some("bar"));
        assert_eq!(history.previous("bar"), None);
        assert_eq!(history.next(), "foo");
        assert_eq!(history.next(), "");
        // Typed and not used: ↑ skips it, ↓ comes back to it.
        assert_eq!(history.previous("ba").as_deref(), Some("foo"));
        assert_eq!(history.next(), "ba");
    }
}
