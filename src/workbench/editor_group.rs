//! The tabs of the editor area as VS Code keeps them: in display order with
//! the sticky (pinned) tabs first, at most one preview tab that the next
//! preview open replaces, the order of use, which decides the tab that takes
//! over when the active one closes, and the tabs closed lately, to reopen.
//!
//! Zed's `Pane` (`crates/workspace/src/pane.rs`: `items`, `preview_item_id`,
//! `activation_history`, `pinned_tab_count`) has the same parts; this is a
//! rewrite for the kinds of tab Whit has, keyed by what they show. The rules
//! of the sticky tabs are those of VS Code's `editorGroupModel`.
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui_kit::SharedString;

use crate::git::ChangeGroup;

/// What a tab shows, which is also what makes it unique.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum TabKey {
    /// A file on disk, editable, by its absolute path: in the repository
    /// or not, it is the same tab whatever folder is open.
    File(Arc<Path>),
    /// A changed file of the open repository in one group, read-only; the
    /// path is relative to the root.
    Diff {
        group: ChangeGroup,
        path: SharedString,
    },
    /// A file of the open repository as stored in HEAD or the index,
    /// read-only, as VS Code opens a `git:` URI; the path is relative to the
    /// root.
    Revision { path: SharedString, rev: Rev },
    /// One commit's changes against its first parent, read-only, by its
    /// full hash; one per commit.
    Commit { hash: SharedString },
    /// A file on disk against its editor's text, after a save found it
    /// changed on disk: VS Code's 「解决保存冲突」 diff, by the file's
    /// absolute path; read-only.
    SaveConflict(Arc<Path>),
    /// A file against what replacing its search results would make of it, VS
    /// Code's replace preview, by its absolute path; read-only.
    ReplacePreview(Arc<Path>),
    /// Two files of the open repository side by side, read-only: VS
    /// Code's 「与已选项目进行比较」, the one picked first on the left. The
    /// paths are relative to the root; swapping them is another tab.
    Compare { left: SharedString, right: SharedString },
    /// The settings page; one in the window.
    Settings,
    /// Git's output, read-only.
    Output(OutputTab),
}

/// Which of git's output an output tab shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum OutputTab {
    /// The window's 「Git」 log; one in the window.
    GitLog,
    /// A failed command and its error output, VS Code's
    /// `git-output:/git-error-<milliseconds>`, by the time it opened.
    CommandOutput(u64),
}

impl OutputTab {
    /// Its title, VS Code's channel name or document name.
    pub(crate) fn title(self) -> String {
        match self {
            OutputTab::GitLog => "Git".to_owned(),
            OutputTab::CommandOutput(millis) => format!("git-error-{millis}"),
        }
    }
}

/// Which stored version a revision tab shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Rev {
    Head,
    Index,
}

impl Rev {
    /// The object name git reads it by: `HEAD:<path>` or `:<path>`.
    pub(crate) fn object(self, path: &str) -> String {
        match self {
            Rev::Head => format!("HEAD:{path}"),
            Rev::Index => format!(":{path}"),
        }
    }
}

/// How a file's path shows in its tab, its tooltip and the breadcrumbs:
/// relative to the repository root inside it, from the home folder as `~`
/// outside, as VS Code shows a file outside the workspace.
pub(crate) fn display_path(path: &Path, root: Option<&Path>, home: Option<&Path>) -> String {
    let slashed = |relative: &Path| {
        relative
            .components()
            .map(|part| part.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/")
    };
    if let Some(relative) = root.and_then(|root| path.strip_prefix(root).ok()) {
        return slashed(relative);
    }
    match home.and_then(|home| path.strip_prefix(home).ok()) {
        Some(relative) => format!("~/{}", slashed(relative)),
        None => path.to_string_lossy().into_owned(),
    }
}

/// The home folder `display_path` shortens to `~`.
pub(crate) fn home_dir() -> Option<PathBuf> {
    dirs::home_dir()
}

/// How many closed tabs ⇧⌘T can bring back, VS Code's
/// `MAX_RECENTLY_CLOSED_EDITORS`.
const MAX_CLOSED: usize = 20;

/// A closed tab, to reopen where it was.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ClosedTab {
    pub(crate) key: TabKey,
    pub(crate) index: usize,
    pub(crate) sticky: bool,
    /// The words after its name it had, such as 「HEAD」.
    pub(crate) suffix: Option<&'static str>,
}

#[derive(Default)]
pub(crate) struct EditorGroup {
    /// In display order; the first `sticky` are the sticky tabs.
    tabs: Vec<TabKey>,
    /// How many tabs at the start are sticky. The preview tab never is.
    sticky: usize,
    preview: Option<TabKey>,
    /// Least recently active first; the last one is the active tab.
    used: Vec<TabKey>,
    /// The words after a tab's name, given when it opened: VS Code's
    /// `label` of `vscode.open`, which an editor open already keeps.
    suffixes: HashMap<TabKey, &'static str>,
    /// The tabs closed lately, the last one last. A preview replaced by
    /// another is not closed by the user and is not among them, as VS Code
    /// skips `EditorCloseContext.REPLACE`.
    closed: Vec<ClosedTab>,
}

/// The tab an open displaced.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Opened {
    /// A new tab, or one that was open already.
    Tab,
    /// The new tab took the place of this preview tab.
    Replaced(TabKey),
}

impl EditorGroup {
    pub(crate) fn tabs(&self) -> &[TabKey] {
        &self.tabs
    }

    pub(crate) fn active(&self) -> Option<&TabKey> {
        self.used.last()
    }

    pub(crate) fn is_preview(&self, key: &TabKey) -> bool {
        self.preview.as_ref() == Some(key)
    }

    pub(crate) fn is_sticky(&self, key: &TabKey) -> bool {
        self.position(key).is_some_and(|ix| ix < self.sticky)
    }

    /// How many tabs at the start are sticky.
    pub(crate) fn sticky_count(&self) -> usize {
        self.sticky
    }

    /// The tabs from the most recently used, the active one first.
    pub(crate) fn most_recently_used(&self) -> impl Iterator<Item = &TabKey> {
        self.used.iter().rev()
    }

    /// What follows the tab's name in parentheses, such as 「未跟踪」.
    pub(crate) fn suffix(&self, key: &TabKey) -> Option<&'static str> {
        self.suffixes.get(key).copied()
    }

    /// [`Self::open`], naming a new tab with `suffix` after its name. A tab
    /// open already keeps its title, as VS Code activates it unchanged.
    pub(crate) fn open_with_suffix(
        &mut self,
        key: TabKey,
        preview: bool,
        suffix: Option<&'static str>,
    ) -> Opened {
        if let Some(suffix) = suffix
            && !self.tabs.contains(&key)
        {
            self.suffixes.insert(key.clone(), suffix);
        }
        self.open(key, preview)
    }

    /// Opens `key` and makes it active. A tab that is open already is reused;
    /// opened as a preview, a new tab replaces the current preview tab in
    /// place, otherwise it goes right of the active tab. Opening a preview
    /// tab for good keeps it.
    pub(crate) fn open(&mut self, key: TabKey, preview: bool) -> Opened {
        if self.tabs.contains(&key) {
            if !preview {
                self.keep(&key);
            }
            self.activate(&key);
            return Opened::Tab;
        }
        let replaced = match self.preview.take() {
            Some(previous) if preview => {
                let ix = self.position(&previous).expect("the preview tab is open");
                self.tabs[ix] = key.clone();
                self.used.retain(|used| used != &previous);
                self.suffixes.remove(&previous);
                Some(previous)
            }
            previous => {
                self.preview = previous;
                // Right of the active tab, but never among the sticky ones.
                let ix = self
                    .active()
                    .and_then(|active| self.position(active))
                    .map_or(self.tabs.len(), |ix| ix + 1)
                    .max(self.sticky);
                self.tabs.insert(ix, key.clone());
                None
            }
        };
        if preview {
            self.preview = Some(key.clone());
        }
        self.activate(&key);
        replaced.map_or(Opened::Tab, Opened::Replaced)
    }

    /// Keeps the preview tab, if there is one, open for good.
    pub(crate) fn keep_preview(&mut self) {
        self.preview = None;
    }

    /// Keeps `key` open when the next preview opens, VS Code's 「保持打开状态」.
    pub(crate) fn keep(&mut self, key: &TabKey) {
        if self.is_preview(key) {
            self.preview = None;
        }
    }

    pub(crate) fn activate(&mut self, key: &TabKey) {
        if self.tabs.contains(key) {
            self.used.retain(|used| used != key);
            self.used.push(key.clone());
        }
    }

    /// Closes `key`; the most recently used other tab becomes active, as
    /// with VS Code's `workbench.editor.focusRecentEditorAfterClose`. It is
    /// remembered, to reopen.
    pub(crate) fn close(&mut self, key: &TabKey) {
        let Some(index) = self.position(key) else {
            return;
        };
        let sticky = index < self.sticky;
        self.tabs.remove(index);
        if sticky {
            self.sticky -= 1;
        }
        self.used.retain(|used| used != key);
        let suffix = self.suffixes.remove(key);
        self.keep(key);
        self.closed.retain(|closed| closed.key != *key);
        if self.closed.len() == MAX_CLOSED {
            self.closed.remove(0);
        }
        self.closed.push(ClosedTab {
            key: key.clone(),
            index,
            sticky,
            suffix,
        });
    }

    /// Makes `key` sticky: kept, it goes after the sticky tabs there are.
    pub(crate) fn stick(&mut self, key: &TabKey) {
        if self.is_sticky(key) || !self.tabs.contains(key) {
            return;
        }
        self.keep(key);
        self.move_tab(key, self.sticky);
        self.sticky += 1;
    }

    /// Makes `key` an ordinary tab again, first after the sticky ones.
    pub(crate) fn unstick(&mut self, key: &TabKey) {
        if !self.is_sticky(key) {
            return;
        }
        self.move_tab(key, self.sticky - 1);
        self.sticky -= 1;
    }

    /// Moves `key` to `index`, counted once it is taken out, as dragging it
    /// or ⌘K ⇧⌘← / → does. Moved into the sticky tabs it becomes one, moved
    /// out of them it no longer is; either way it is kept, as VS Code's
    /// `moveEditor` and `doMoveEditorInsideGroup` do.
    pub(crate) fn move_to(&mut self, key: &TabKey, index: usize) {
        let Some(from) = self.position(key) else {
            return;
        };
        let index = index.min(self.tabs.len() - 1);
        let sticky = from < self.sticky;
        if sticky && index >= self.sticky {
            self.sticky -= 1;
        } else if !sticky && index < self.sticky {
            self.sticky += 1;
        }
        self.keep(key);
        self.move_tab(key, index);
    }

    /// Takes `key` out and puts it back at `index`.
    fn move_tab(&mut self, key: &TabKey, index: usize) {
        if let Some(from) = self.position(key) {
            let tab = self.tabs.remove(from);
            self.tabs.insert(index, tab);
        }
    }

    /// The last closed tab that is not open again, taken off the list.
    pub(crate) fn pop_closed(&mut self) -> Option<ClosedTab> {
        while let Some(closed) = self.closed.pop() {
            if !self.tabs.contains(&closed.key) {
                return Some(closed);
            }
        }
        None
    }

    /// Forgets the closed tabs `forget` picks, such as a repository's once
    /// another opens.
    pub(crate) fn forget_closed(&mut self, mut forget: impl FnMut(&TabKey) -> bool) {
        self.closed.retain(|closed| !forget(&closed.key));
    }

    /// Puts a closed tab back where it was, sticky again if it was, kept and
    /// active (VS Code's `doReopenLastClosedEditor`: `pinned`, `sticky`,
    /// `index`); opened meanwhile, it moves there.
    pub(crate) fn reopen(&mut self, closed: ClosedTab) {
        if let Some(ix) = self.position(&closed.key) {
            self.tabs.remove(ix);
            if ix < self.sticky {
                self.sticky -= 1;
            }
        }
        self.keep(&closed.key);
        if let Some(suffix) = closed.suffix {
            self.suffixes.insert(closed.key.clone(), suffix);
        }
        // A sticky tab goes back among the sticky ones, another after them.
        let index = if closed.sticky {
            closed.index.min(self.sticky)
        } else {
            closed.index.clamp(self.sticky, self.tabs.len())
        };
        self.tabs.insert(index, closed.key.clone());
        if closed.sticky {
            self.sticky += 1;
        }
        self.activate(&closed.key);
    }

    fn position(&self, key: &TabKey) -> Option<usize> {
        self.tabs.iter().position(|tab| tab == key)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    // `gpui_kit::SharedString` comes without GPUI's `test` macro, but keep
    // the built-in explicit as the other test modules do.
    use core::prelude::v1::test;

    fn file(path: &str) -> TabKey {
        TabKey::File(Path::new("/repo").join(path).into())
    }

    fn diff(path: &str) -> TabKey {
        TabKey::Diff {
            group: ChangeGroup::Changes,
            path: path.to_owned().into(),
        }
    }

    fn names(group: &EditorGroup) -> Vec<String> {
        group
            .tabs()
            .iter()
            .map(|tab| match tab {
                TabKey::File(path) => display_path(path, Some(Path::new("/repo")), None),
                TabKey::Diff { path, .. } => format!("{path} (diff)"),
                TabKey::Revision { path, .. } => format!("{path} (revision)"),
                TabKey::Commit { hash } => format!("{hash} (commit)"),
                TabKey::Compare { left, right } => format!("{left} <> {right}"),
                TabKey::SaveConflict(path) => {
                    format!("{} (conflict)", display_path(path, Some(Path::new("/repo")), None))
                }
                TabKey::ReplacePreview(path) => {
                    format!("{} (preview)", display_path(path, Some(Path::new("/repo")), None))
                }
                TabKey::Settings => "settings".to_owned(),
                TabKey::Output(output) => output.title(),
            })
            .collect()
    }

    #[test]
    fn files_and_diffs_are_separate_tabs() {
        let mut group = EditorGroup::default();
        group.open(file("a.rs"), false);
        group.open(diff("b.rs"), false);
        group.open(diff("a.rs"), false);
        assert_eq!(names(&group), ["a.rs", "b.rs (diff)", "a.rs (diff)"]);
        assert_eq!(group.active(), Some(&diff("a.rs")));
    }

    #[test]
    fn opening_an_open_tab_activates_it() {
        let mut group = EditorGroup::default();
        group.open(file("a.rs"), false);
        group.open(file("b.rs"), false);
        assert_eq!(group.open(file("a.rs"), false), Opened::Tab);
        assert_eq!(names(&group), ["a.rs", "b.rs"]);
        assert_eq!(group.active(), Some(&file("a.rs")));
    }

    #[test]
    fn new_tabs_go_right_of_the_active_one() {
        let mut group = EditorGroup::default();
        group.open(file("a.rs"), false);
        group.open(file("b.rs"), false);
        group.activate(&file("a.rs"));
        group.open(file("c.rs"), false);
        assert_eq!(names(&group), ["a.rs", "c.rs", "b.rs"]);
    }

    #[test]
    fn a_preview_replaces_the_preview_in_place() {
        let mut group = EditorGroup::default();
        group.open(file("x.rs"), false);
        group.open(file("a.rs"), true);
        group.activate(&file("x.rs"));
        assert_eq!(
            group.open(file("b.rs"), true),
            Opened::Replaced(file("a.rs"))
        );
        assert_eq!(names(&group), ["x.rs", "b.rs"]);
        assert!(group.is_preview(&file("b.rs")));
        assert_eq!(group.active(), Some(&file("b.rs")));
    }

    #[test]
    fn a_kept_preview_stays() {
        let mut group = EditorGroup::default();
        group.open(file("a.rs"), true);
        group.keep(&file("a.rs"));
        group.open(file("b.rs"), true);
        assert_eq!(names(&group), ["a.rs", "b.rs"]);
        assert!(!group.is_preview(&file("a.rs")));
        assert!(group.is_preview(&file("b.rs")));
    }

    #[test]
    fn opening_a_preview_for_good_keeps_it() {
        let mut group = EditorGroup::default();
        group.open(file("a.rs"), true);
        group.open(file("a.rs"), false);
        assert!(!group.is_preview(&file("a.rs")));
        // Opening it as a preview again does not make it one.
        group.open(file("a.rs"), true);
        assert!(!group.is_preview(&file("a.rs")));
    }

    #[test]
    fn closing_activates_the_most_recently_used_tab() {
        let mut group = EditorGroup::default();
        group.open(file("a.rs"), false);
        group.open(file("b.rs"), false);
        group.open(file("c.rs"), false);
        group.activate(&file("a.rs"));
        group.close(&file("a.rs"));
        assert_eq!(group.active(), Some(&file("c.rs")));
        assert_eq!(names(&group), ["b.rs", "c.rs"]);
    }

    #[test]
    fn closing_the_last_tab_leaves_none_active() {
        let mut group = EditorGroup::default();
        group.open(file("a.rs"), true);
        group.close(&file("a.rs"));
        assert!(group.tabs().is_empty());
        assert_eq!(group.active(), None);
        // The closed preview is gone: the next preview is a new tab.
        group.open(file("b.rs"), true);
        assert_eq!(names(&group), ["b.rs"]);
    }

    #[test]
    fn a_suffix_is_given_when_the_tab_opens() {
        let mut group = EditorGroup::default();
        group.open_with_suffix(file("new.rs"), false, Some("未跟踪"));
        assert_eq!(group.suffix(&file("new.rs")), Some("未跟踪"));
        // Opened again from elsewhere, the open tab keeps its title.
        group.open_with_suffix(file("new.rs"), false, None);
        group.open_with_suffix(file("new.rs"), false, Some("工作树"));
        assert_eq!(group.suffix(&file("new.rs")), Some("未跟踪"));
        // Closed, it is gone with the tab: the next open names it afresh.
        group.close(&file("new.rs"));
        assert_eq!(group.suffix(&file("new.rs")), None);
        group.open(file("new.rs"), false);
        assert_eq!(group.suffix(&file("new.rs")), None);
    }

    #[test]
    fn a_replaced_preview_takes_its_suffix_along() {
        let mut group = EditorGroup::default();
        group.open_with_suffix(file("new.rs"), true, Some("未跟踪"));
        group.open(file("b.rs"), true);
        assert_eq!(group.suffix(&file("new.rs")), None);
    }

    fn opened(names: &[&str]) -> EditorGroup {
        let mut group = EditorGroup::default();
        for name in names {
            group.open(file(name), false);
        }
        group
    }

    #[test]
    fn a_stuck_tab_goes_after_the_sticky_ones() {
        let mut group = opened(&["a.rs", "b.rs", "c.rs"]);
        group.stick(&file("c.rs"));
        assert_eq!(names(&group), ["c.rs", "a.rs", "b.rs"]);
        group.stick(&file("b.rs"));
        assert_eq!(names(&group), ["c.rs", "b.rs", "a.rs"]);
        assert_eq!(group.sticky_count(), 2);
        // Sticking a preview keeps it.
        group.open(file("d.rs"), true);
        group.stick(&file("d.rs"));
        assert!(!group.is_preview(&file("d.rs")));
        assert_eq!(names(&group), ["c.rs", "b.rs", "d.rs", "a.rs"]);
    }

    #[test]
    fn an_unstuck_tab_goes_first_after_the_sticky_ones() {
        let mut group = opened(&["a.rs", "b.rs", "c.rs"]);
        group.stick(&file("c.rs"));
        group.stick(&file("a.rs"));
        assert_eq!(names(&group), ["c.rs", "a.rs", "b.rs"]);
        group.unstick(&file("c.rs"));
        assert_eq!(names(&group), ["a.rs", "c.rs", "b.rs"]);
        assert!(!group.is_sticky(&file("c.rs")));
        assert!(group.is_sticky(&file("a.rs")));
    }

    #[test]
    fn moving_across_the_sticky_edge_sticks_or_unsticks() {
        // As VS Code's `moveEditor`: `t > sticky` leaves, `t <= sticky`
        // enters, `sticky` being the last sticky tab's index there.
        let mut group = opened(&["p.rs", "q.rs", "b.rs"]);
        group.stick(&file("p.rs"));
        group.stick(&file("q.rs"));
        // Within the sticky tabs, still sticky.
        group.move_to(&file("p.rs"), 1);
        assert_eq!(names(&group), ["q.rs", "p.rs", "b.rs"]);
        assert_eq!(group.sticky_count(), 2);
        // Past them, no longer.
        group.move_to(&file("q.rs"), 2);
        assert_eq!(names(&group), ["p.rs", "b.rs", "q.rs"]);
        assert_eq!(group.sticky_count(), 1);
        // An ordinary tab moved onto the last sticky one's place enters.
        group.move_to(&file("q.rs"), 0);
        assert_eq!(names(&group), ["q.rs", "p.rs", "b.rs"]);
        assert_eq!(group.sticky_count(), 2);
        // Right after them, it stays ordinary.
        group.move_to(&file("b.rs"), 2);
        assert_eq!(group.sticky_count(), 2);
        // A moved preview is kept.
        group.open(file("v.rs"), true);
        group.move_to(&file("v.rs"), 2);
        assert!(!group.is_preview(&file("v.rs")));
    }

    #[test]
    fn new_tabs_open_after_the_sticky_ones() {
        let mut group = opened(&["a.rs", "b.rs"]);
        group.stick(&file("a.rs"));
        group.stick(&file("b.rs"));
        group.activate(&file("a.rs"));
        group.open(file("c.rs"), false);
        assert_eq!(names(&group), ["a.rs", "b.rs", "c.rs"]);
        assert!(!group.is_sticky(&file("c.rs")));
        // Closing a sticky tab leaves one fewer.
        group.close(&file("a.rs"));
        assert_eq!(group.sticky_count(), 1);
        assert!(group.is_sticky(&file("b.rs")));
        assert!(!group.is_sticky(&file("c.rs")));
    }

    #[test]
    fn closed_tabs_reopen_where_they_were() {
        let mut group = opened(&["a.rs", "b.rs", "c.rs"]);
        group.stick(&file("c.rs"));
        group.close(&file("a.rs"));
        group.close(&file("c.rs"));
        assert_eq!(names(&group), ["b.rs"]);
        let closed = group.pop_closed().expect("c.rs");
        assert_eq!(closed, ClosedTab { key: file("c.rs"), index: 0, sticky: true, suffix: None });
        group.reopen(closed);
        assert!(group.is_sticky(&file("c.rs")));
        let closed = group.pop_closed().expect("a.rs");
        group.reopen(closed);
        assert_eq!(names(&group), ["c.rs", "a.rs", "b.rs"]);
        assert_eq!(group.active(), Some(&file("a.rs")));
        assert_eq!(group.pop_closed(), None);
    }

    #[test]
    fn twenty_closed_tabs_are_remembered() {
        let names: Vec<String> = (0..21).map(|n| format!("{n}.rs")).collect();
        let mut group = opened(&names.iter().map(String::as_str).collect::<Vec<_>>());
        for name in &names {
            group.close(&file(name));
        }
        let mut reopened = Vec::new();
        while let Some(closed) = group.pop_closed() {
            reopened.push(closed.key);
        }
        assert_eq!(reopened.len(), 20);
        assert_eq!(reopened.last(), Some(&file("1.rs")), "the oldest is gone");
    }

    #[test]
    fn a_replaced_preview_is_not_closed_and_an_open_tab_is_skipped() {
        let mut group = EditorGroup::default();
        group.open(file("a.rs"), true);
        group.open(file("b.rs"), true);
        assert_eq!(group.pop_closed(), None, "replaced, not closed");
        group.open(file("c.rs"), false);
        group.close(&file("c.rs"));
        group.close(&file("b.rs"));
        // Opened again meanwhile, it is passed over.
        group.open(file("b.rs"), false);
        assert_eq!(group.pop_closed().map(|closed| closed.key), Some(file("c.rs")));
    }

    #[test]
    fn a_left_repository_s_closed_tabs_are_forgotten() {
        let mut group = EditorGroup::default();
        group.open(diff("a.rs"), false);
        group.open(TabKey::Settings, false);
        group.close(&diff("a.rs"));
        group.close(&TabKey::Settings);
        group.forget_closed(|key| matches!(key, TabKey::Diff { .. }));
        assert_eq!(group.pop_closed().map(|closed| closed.key), Some(TabKey::Settings));
        assert_eq!(group.pop_closed(), None);
    }

    #[test]
    fn paths_show_from_the_root_or_home() {
        let root = Path::new("/Users/me/code/whit");
        let home = Path::new("/Users/me");
        let show = |path: &str| display_path(Path::new(path), Some(root), Some(home));
        assert_eq!(show("/Users/me/code/whit/src/main.rs"), "src/main.rs");
        assert_eq!(
            show("/Users/me/Library/Application Support/Whit/settings.json"),
            "~/Library/Application Support/Whit/settings.json"
        );
        assert_eq!(show("/etc/hosts"), "/etc/hosts");
        // Without a repository, files inside it are outside files too.
        assert_eq!(
            display_path(Path::new("/Users/me/code/whit/a.rs"), None, Some(home)),
            "~/code/whit/a.rs"
        );
        // A sibling whose name starts like the root is not inside it.
        assert_eq!(show("/Users/me/code/whit2/a.rs"), "~/code/whit2/a.rs");
    }
}
