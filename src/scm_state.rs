//! What source control remembers across launches and is no setting: each
//! repository's commit messages, which ↑ and ↓ bring back in the commit
//! field (VS Code keeps them as `scm.history` in the workspace's storage,
//! 100 a repository), and whether pushing a branch with no upstream asks
//! before publishing it (the git extension's `globalState`, flipped by
//! 「确定，且不再询问」).
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

use gpui_kit::Global;
use serde::{Deserialize, Serialize};

use crate::json_file;

/// How many messages a repository keeps, as VS Code's `new dB(r, 100)`.
const HISTORY_LIMIT: usize = 100;
const FILE_NAME: &str = "scm.json";

#[derive(Serialize, Deserialize)]
#[serde(default)]
struct Stored {
    version: u32,
    /// Oldest first, by the repository's root.
    histories: HashMap<PathBuf, Vec<String>>,
    confirm_branch_publish: bool,
}

impl Default for Stored {
    fn default() -> Self {
        Self {
            version: 1,
            histories: HashMap::new(),
            confirm_branch_publish: true,
        }
    }
}

/// One for the app: every window records into it.
pub struct ScmState {
    /// `None` when there is nowhere to keep it.
    file: Option<PathBuf>,
    stored: Stored,
}

impl Global for ScmState {}

impl ScmState {
    /// The state in `~/Library/Application Support/Whit`.
    pub fn load() -> Self {
        Self::load_from(json_file::data_file(FILE_NAME))
    }

    /// The state kept in `file`. A missing or unreadable file starts afresh.
    pub fn load_from(file: Option<PathBuf>) -> Self {
        let stored = file.as_deref().and_then(json_file::read).unwrap_or_default();
        Self { file, stored }
    }

    /// The messages committed in `root`, oldest first.
    pub fn history(&self, root: &Path) -> &[String] {
        self.stored.histories.get(root).map_or(&[], Vec::as_slice)
    }

    /// Adds a committed message as the newest, moving it there when it was
    /// committed before, and drops the oldest past the limit.
    pub fn record_message(&mut self, root: &Path, message: &str) {
        let history = self.stored.histories.entry(root.to_owned()).or_default();
        history.retain(|existing| existing != message);
        history.push(message.to_owned());
        let excess = history.len().saturating_sub(HISTORY_LIMIT);
        history.drain(..excess);
        self.save();
    }

    pub fn confirm_branch_publish(&self) -> bool {
        self.stored.confirm_branch_publish
    }

    /// 「确定，且不再询问」.
    pub fn stop_confirming_branch_publish(&mut self) {
        self.stored.confirm_branch_publish = false;
        self.save();
    }

    fn save(&self) {
        if let Some(file) = &self.file {
            json_file::write(file, &self.stored);
        }
    }
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    fn state(directory: &Path) -> ScmState {
        ScmState::load_from(Some(directory.join(FILE_NAME)))
    }

    #[test]
    fn messages_are_kept_newest_last_and_once() {
        let directory = tempfile::tempdir().unwrap();
        let root = Path::new("/repo");
        let mut scm = state(directory.path());
        for message in ["feat: a", "fix: b", "feat: a"] {
            scm.record_message(root, message);
        }
        // Kept across launches, the repeated one moved to the end.
        assert_eq!(state(directory.path()).history(root), ["fix: b", "feat: a"]);
        assert!(state(directory.path()).history(Path::new("/other")).is_empty());
    }

    #[test]
    fn a_hundred_messages_are_kept() {
        let directory = tempfile::tempdir().unwrap();
        let root = Path::new("/repo");
        let mut scm = state(directory.path());
        for n in 0..105 {
            scm.record_message(root, &format!("commit {n}"));
        }
        let history = state(directory.path()).history(root).to_vec();
        assert_eq!(history.len(), 100);
        assert_eq!(history[0], "commit 5");
        assert_eq!(history[99], "commit 104");
    }

    #[test]
    fn a_broken_file_starts_afresh() {
        let directory = tempfile::tempdir().unwrap();
        std::fs::write(directory.path().join(FILE_NAME), "{ not json").unwrap();
        let scm = state(directory.path());
        assert!(scm.history(Path::new("/repo")).is_empty());
        assert!(scm.confirm_branch_publish());
    }

    #[test]
    fn not_asking_again_is_kept() {
        let directory = tempfile::tempdir().unwrap();
        state(directory.path()).stop_confirming_branch_publish();
        assert!(!state(directory.path()).confirm_branch_publish());
    }
}
