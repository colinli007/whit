//! The read-only text tabs of git's output: the window's 「Git」 log, which
//! VS Code shows in its output panel (Whit has no panel; the editor area is
//! where long text can be scrolled, selected and copied), and a failed
//! command's 「显示命令输出」, which VS Code opens as a `git-output:` document.
//!
//! The log tab follows the log: each new entry is appended and each dropped
//! one taken off the top, with edits instead of setting the whole text
//! again, which would cost the whole log on every refresh.
use std::collections::VecDeque;

use gpui_kit::component::input::EditorState;
use gpui_kit::*;

use super::{OpenAs, Workbench, editor_group::{OutputTab, TabKey}};
use crate::git::log::GitLog;

impl Workbench {
    /// 「打开 GIT 日志」 and 「显示 GIT 输出」: the 「Git」 tab, opened or
    /// brought forward.
    pub(super) fn open_git_log(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.editors.outputs.contains_key(&OutputTab::GitLog) {
            let view = OutputView::log(self.git_log.clone(), window, cx);
            self.editors.outputs.insert(OutputTab::GitLog, view);
        }
        self.open_tab(TabKey::Output(OutputTab::GitLog), OpenAs::Open, window, cx);
    }

    /// 「显示命令输出」: a new tab with the command and its error output,
    /// VS Code's `> git <arguments>` and stderr.
    pub(super) fn open_command_output(
        &mut self,
        command: &str,
        stderr: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let millis = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64;
        let tab = OutputTab::CommandOutput(millis);
        let view = OutputView::text(format!("> {command}\n{stderr}"), window, cx);
        self.editors.outputs.insert(tab, view);
        self.open_tab(TabKey::Output(tab), OpenAs::Open, window, cx);
    }
}

pub(crate) struct OutputView {
    editor: Entity<EditorState>,
    /// The log it follows; `None` for a command's output.
    log: Option<GitLog>,
    /// The byte length of each log entry shown, oldest first.
    shown: VecDeque<usize>,
    /// The number of the next entry to show.
    next: u64,
    _follow: Task<()>,
}

impl OutputView {
    /// The 「Git」 tab: the whole log, then each entry as it comes.
    pub(crate) fn log(log: GitLog, window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx: &mut Context<Self>| {
            let news = log.subscribe();
            let follow = cx.spawn_in(window, async move |this, cx| {
                while news.recv().await.is_ok() {
                    if this.update_in(cx, |this, window, cx| this.catch_up(window, cx)).is_err() {
                        return;
                    }
                }
            });
            let mut view = Self::new(String::new(), window, cx);
            view.log = Some(log);
            view._follow = follow;
            view.catch_up(window, cx);
            view
        })
    }

    /// A command's output, as it was when the tab opened.
    pub(crate) fn text(text: String, window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| Self::new(text, window, cx))
    }

    fn new(text: String, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let editor = cx.new(|cx| {
            let mut editor = EditorState::new(window, cx).soft_wrap(false);
            editor.set_value(text, window, cx);
            editor
        });
        Self {
            editor,
            log: None,
            shown: VecDeque::new(),
            next: 0,
            _follow: Task::ready(()),
        }
    }

    pub(crate) fn editor(&self) -> &Entity<EditorState> {
        &self.editor
    }

    /// Shows the entries added since it last looked and drops the ones the
    /// log no longer keeps.
    fn catch_up(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(log) = &self.log else {
            return;
        };
        let since = log.since(self.next);
        let first_shown = self.next - self.shown.len() as u64;
        let dropped = (since.first.saturating_sub(first_shown) as usize).min(self.shown.len());
        let removed: usize = self.shown.drain(..dropped).sum();
        let mut added = String::new();
        for entry in &since.entries {
            let text = entry.text();
            self.shown.push_back(text.len());
            added.push_str(&text);
        }
        self.next = since.next;
        if added.is_empty() && removed == 0 {
            return;
        }
        self.editor.update(cx, |editor, cx| {
            // The tab renders the editor read-only, which refuses every
            // edit, the log's own included; only the user's are meant.
            editor.set_readonly(false, cx);
            let end = editor.text().len();
            editor.apply_edits(&[(end..end, added)], window, cx);
            if removed > 0 {
                editor.apply_edits(&[(0..removed, String::new())], window, cx);
            }
            editor.set_readonly(true, cx);
        });
        cx.notify();
    }

    #[cfg(test)]
    pub(crate) fn value(&self, cx: &App) -> String {
        self.editor.read(cx).value().to_string()
    }
}
