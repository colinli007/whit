//! Searching the text of a folder's files, and what its matches become when
//! replaced: the engine behind the search view, without any of its UI.
//!
//! VS Code runs the `rg` command; this runs the libraries `rg` is made of, set
//! up the way VS Code's arguments set up `rg`, so both find the same matches.
mod paths;
mod pattern;
mod replace;
mod run;

use std::{ops::Range, path::Path, sync::Arc};

pub use paths::escape_glob;
pub use pattern::{escape_regex, typing_delay_factor};
pub use replace::{Replacer, apply_to_bytes, clamp};
pub use run::{CompiledQuery, OpenFile};

/// VS Code's `search.maxResults`.
pub const MAX_RESULTS: usize = 20_000;

/// Everything a search depends on. Two equal queries are the same search.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchQuery {
    pub pattern: String,
    pub case_sensitive: bool,
    pub whole_word: bool,
    pub regex: bool,
    /// 「包含的文件」 and 「排除的文件」 as typed.
    pub include: String,
    pub exclude: String,
    /// 「仅在打开的编辑器中搜索」
    pub open_editors_only: bool,
    /// 「使用“排除设置”与“忽略文件”」
    pub use_excludes: bool,
}

impl Default for SearchQuery {
    fn default() -> Self {
        Self {
            pattern: String::new(),
            case_sensitive: false,
            whole_word: false,
            regex: false,
            include: String::new(),
            exclude: String::new(),
            open_editors_only: false,
            use_excludes: true,
        }
    }
}

/// A place in a file. The column counts UTF-8 bytes from the start of the line,
/// so it is the same on disk and in an editor, whose text has neither the
/// file's BOM nor its carriage returns.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Position {
    pub line: usize,
    pub column: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Match {
    pub range: Range<Position>,
    /// The lines the match is on, without the last line break; a piece around
    /// the match when the line is very long. Matches on one line share it.
    pub text: Arc<str>,
    /// Where the match is in `text`.
    pub text_range: Range<usize>,
}

impl Match {
    pub fn matched_text(&self) -> &str {
        &self.text[self.text_range.clone()]
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileMatches {
    pub path: Arc<Path>,
    pub matches: Vec<Match>,
}

#[cfg(test)]
mod tests;
