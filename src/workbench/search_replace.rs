//! Replacing what the search found (`search`「替换一处或一个文件」 to 「替换
//! 预览」): in the editor of a file with a tab, then saved; in its bytes on disk
//! otherwise. As in VS Code, at the places the search found, whatever is there
//! by now (`replaceService.ts`).
use std::{collections::HashMap, ops::Range, path::Path};

use gpui_kit::component::{WindowExt as _, notification::Notification};
use gpui_kit::*;

use super::{
    OpenAs,
    confirm::confirm,
    file_buffer::{self, SaveError, SaveOptions},
    file_name,
    search_panel::{Outcome, ReplaceAll, SearchPanel, SearchPanelEvent},
    search_results::Row,
};
use crate::search::{FileMatches, Match, Position, apply_to_bytes};

/// How much of the replacement the question before 「全部替换」 shows.
const MOST_LINES_ASKED: usize = 10;

/// What replacing in one file came to: what there is to find in it now.
type Replaced = (FileMatches, Result<Vec<Match>, SaveError>);

impl SearchPanel {
    pub(super) fn replace_focused(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(row) = self.focused_row() {
            self.replace_row(&row, window, cx)
        }
    }

    /// 「替换」 or 「全部替换」 of a row: it, or with it all that are selected.
    /// Then the next one is selected, and opened when it is a match.
    pub(super) fn replace_row(&mut self, row: &Row, window: &mut Window, cx: &mut Context<Self>) {
        if !self.replace_shown {
            return;
        }
        let going = self.targets(row);
        // VS Code goes on from the focused row if it is replaced, else from
        // the one whose button was pressed.
        let from = self.focused_row().filter(|focused| self.results.is_among(focused, &going));
        let next = self.results.row_after(&from.unwrap_or_else(|| row.clone()), &going);
        // Its place may move with the replacement before it on the line; its
        // turn among those left in its file does not.
        let turn = match &next {
            Some(Row::Match(path, range)) => self.results.file(path).map_or(0, |file| {
                let gone = going.iter().find(|gone| gone.path == *path);
                let before = file.matches.iter().take_while(|found| found.range != *range);
                before.filter(|found| gone.is_none_or(|gone| !gone.matches.contains(found))).count()
            }),
            _ => 0,
        };
        let replacing = self.replace_matches(going, window, cx);
        window.focus(&self.results_focus, cx);
        self.hovered_row = None;
        cx.spawn_in(window, async move |this, cx| {
            let replaced = replacing.await;
            this.update_in(cx, |this, window, cx| {
                this.take_replaced(replaced, window, cx);
                let next = match next {
                    Some(Row::Match(path, _)) => this.results.file(&path).and_then(|file| {
                        let found = file.matches.get(turn).or(file.matches.last())?;
                        Some(Row::Match(path.clone(), found.range.clone()))
                    }),
                    next => next,
                };
                if let Some(next) = next {
                    this.go_to(&next);
                    this.open(&next, OpenAs::Peek, cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// 「全部替换」 of everything listed, once the user agrees.
    pub(super) fn replace_all(&mut self, _: &ReplaceAll, window: &mut Window, cx: &mut Context<Self>) {
        if !self.replace_shown || !self.can_replace() {
            return;
        }
        let (files, matches) = (self.results.file_count(), self.results.match_count());
        let replacement = self.replace.text(cx);
        let question = question(matches, files, &replacement);
        let answer = confirm(window, PromptLevel::Info, &question, None, &["替换", "取消"], cx);
        cx.spawn_in(window, async move |this, cx| {
            if answer.await != Some(0) {
                return;
            }
            let replacing = this.update_in(cx, |this, window, cx| {
                let everything = this.results.files().cloned().collect();
                this.replace_matches(everything, window, cx)
            });
            let Ok(replacing) = replacing else { return };
            let replaced = replacing.await;
            this.update_in(cx, |this, window, cx| {
                this.take_replaced(replaced, window, cx);
                this.outcome = Outcome::Replaced(done(matches, files, &replacement));
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    /// Replaces `going` in their files. What is typed in the replace box counts
    /// even before the list shows it.
    fn replace_matches(
        &mut self,
        going: Vec<FileMatches>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Task<Vec<Replaced>> {
        let Some(query) = self.shown_query.clone() else { return Task::ready(Vec::new()) };
        self.read_replacement(cx);
        let text = self.replace.text(cx);
        self.replace.history.add(&text);
        let mut saves = HashMap::new();
        let mut on_disk = Vec::new();
        for file in going {
            let edits = self.edits(&file);
            let buffer = self.buffer_of(&file.path).filter(|buffer| buffer.read(cx).editor().is_some());
            match buffer {
                Some(buffer) => {
                    let saving = buffer.update(cx, |buffer, cx| {
                        buffer.replace_places(&edits, window, cx);
                        buffer.save(SaveOptions::default(), cx)
                    });
                    let text = buffer.read(cx).editor().map(|editor| editor.read(cx).value());
                    saves.insert(file.path.clone(), (file, saving, text.unwrap_or_default()));
                }
                None => on_disk.push((file, edits)),
            }
        }
        cx.spawn(async move |this, cx| {
            let searching = query.clone();
            let mut replaced = cx
                .background_spawn(async move {
                    let write = |(file, edits): (FileMatches, Vec<_>)| {
                        let written = file_buffer::rewrite(&file.path, |text| apply_to_bytes(text, &edits));
                        let left = written.map(|text| {
                            searching.search_text(text.strip_prefix('\u{feff}').unwrap_or(&text))
                        });
                        (file, left)
                    };
                    on_disk.into_iter().map(write).collect::<Vec<Replaced>>()
                })
                .await;
            for (path, (file, saving, text)) in saves {
                // The text is replaced even if the file could not be saved,
                // which the window tells about like any failed save.
                if let Err(error) = saving.await {
                    this.update(cx, |_, cx| cx.emit(SearchPanelEvent::SaveFailed { path, error })).ok();
                }
                let query = query.clone();
                let left = cx.background_spawn(async move { query.search_text(&text) }).await;
                replaced.push((file, Ok(left)));
            }
            replaced
        })
    }

    /// The places of a file's matches, each with what goes there.
    fn edits(&self, file: &FileMatches) -> Vec<(Range<Position>, String)> {
        let Some(query) = &self.shown_query else { return Vec::new() };
        let edit = |found: &Match| (found.range.clone(), self.replacer.replacement(query, found));
        file.matches.iter().map(edit).collect()
    }

    /// Takes what was replaced out of the list; what could not be written stays
    /// in it, with a notice.
    fn take_replaced(&mut self, replaced: Vec<Replaced>, window: &mut Window, cx: &mut Context<Self>) {
        let mut failures = Vec::new();
        for (file, left) in replaced {
            match left {
                Ok(left) => {
                    let path = file.path.clone();
                    self.results.remove(vec![file]);
                    // Those left in the file may have moved.
                    if self.results.file(&path).is_some() {
                        self.results.update_file(&path, left);
                    }
                }
                Err(error) => {
                    let name = file_name(&file.path);
                    let reason = match error {
                        SaveError::WriteLocked { .. } => "文件是只读的".to_owned(),
                        SaveError::PermissionDenied => "权限不足".to_owned(),
                        SaveError::Other(reason) => reason,
                        // Only asked for with a stamp to compare.
                        SaveError::Conflict => continue,
                    };
                    failures.push(format!("未能保存“{name}”: {reason}"));
                }
            }
        }
        if !failures.is_empty() {
            window.push_notification(Notification::error(failures.join("\n")), cx);
        }
        self.results_changed(cx);
    }

    /// Makes the right side of a file's preview out of what it holds now: all
    /// of its matches replaced. `None` once it has none.
    pub fn preview(&self, path: &Path) -> Option<impl FnOnce(&str) -> String + Send + 'static> {
        let edits = self.edits(self.results.file(path)?);
        Some(move |text: &str| apply_to_bytes(text, &edits))
    }
}

/// VS Code's `buildReplaceAllConfirmationMessage`.
fn question(matches: usize, files: usize, replacement: &str) -> String {
    let mut lines: Vec<&str> = replacement.split('\n').collect();
    if lines.len() > MOST_LINES_ASKED {
        lines.truncate(MOST_LINES_ASKED);
        lines.push("...");
    }
    let replacement = lines.join("\n");
    match (replacement.is_empty(), matches, files) {
        (true, _, 1) => format!("是否替换 {files} 文件中的 {matches} 个匹配项？"),
        (true, _, _) => format!("是否替换 {files} 文件中出现的 {matches}?"),
        (false, 2.., 2..) => format!("是否将 {files} 个文件中的 {matches} 次匹配替换为“{replacement}”?"),
        (false, _, _) => format!("是否将 {files} 文件中出现的 {matches} 替换为“{replacement}”?"),
    }
}

/// VS Code's `buildAfterReplaceAllMessage`.
fn done(matches: usize, files: usize, replacement: &str) -> String {
    match (replacement.is_empty(), matches, files) {
        (true, _, 1) => format!("已替换 {files} 文件中的 {matches} 个匹配项。"),
        (true, _, _) => format!("已替换 {files} 文件中出现的 {matches}。"),
        (false, 2.., 2..) => format!("已将 {files} 个文件中出现的 {matches} 处替换为“{replacement}”。"),
        (false, _, _) => format!("已将 {files} 文件中出现的 {matches} 替换为“{replacement}”。"),
    }
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    #[test]
    fn words_for_replacing_all() {
        assert_eq!(question(12, 5, "bar"), "是否将 5 个文件中的 12 次匹配替换为“bar”?");
        assert_eq!(question(3, 1, "bar"), "是否将 1 文件中出现的 3 替换为“bar”?");
        assert_eq!(question(12, 5, ""), "是否替换 5 文件中出现的 12?");
        assert_eq!(question(1, 1, ""), "是否替换 1 文件中的 1 个匹配项？");
        let long = question(2, 2, &["x"; 12].join("\n"));
        assert_eq!(long.matches('x').count(), 10);
        assert!(long.ends_with("x\n...”?"));
        assert_eq!(done(12, 5, "bar"), "已将 5 个文件中出现的 12 处替换为“bar”。");
        assert_eq!(done(12, 5, ""), "已替换 5 文件中出现的 12。");
    }
}
