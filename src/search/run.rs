//! Running a query over a folder.
use std::{
    io,
    ops::Range,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};

use grep_searcher::{Searcher, Sink, SinkMatch};
use ignore::{DirEntry, WalkBuilder, WalkState};

use super::{FileMatches, MAX_RESULTS, Match, Position, SearchQuery, paths, pattern::Pattern};

/// VS Code's `charsPerLine`: how much of a long line to keep after a match.
const LINE_LIMIT: usize = 1_000;
const REGEX_LINE_LIMIT: usize = 10_000;

/// A file with a tab.
#[derive(Clone)]
pub struct OpenFile {
    pub path: Arc<Path>,
    /// What its editor holds, searched instead of the disk. `None` while the
    /// tab has no editor.
    pub text: Option<Arc<str>>,
}

/// A query ready to run. Cheap to share; holds nothing of the folder.
pub struct CompiledQuery {
    pub query: SearchQuery,
    pattern: Pattern,
}

impl CompiledQuery {
    /// The error is for the user: what is wrong with the expression.
    pub fn new(query: SearchQuery) -> Result<Self, String> {
        Ok(Self { pattern: Pattern::new(&query)?, query })
    }

    /// Searches `root`, blocking the calling thread while others do the work,
    /// and hands each file's matches to `found` from any of them as they come.
    /// Returns whether the limit cut the search short. `cancelled` ends it at
    /// the next file or match.
    pub fn run(
        &self,
        root: &Path,
        open_files: &[OpenFile],
        cancelled: &AtomicBool,
        found: &(dyn Fn(FileMatches) + Sync),
    ) -> Result<bool, String> {
        let scopes = paths::scopes(&self.query, root)?;
        let run = Run { compiled: self, cancelled, count: AtomicUsize::new(0), found };

        for file in open_files {
            let included = scopes.iter().any(|scope| {
                let inside = file.path.strip_prefix(&scope.root);
                inside.is_ok_and(|path| !scope.open_files.matched(path, false).is_ignore())
            });
            if !included {
                continue;
            }
            let matches = match &file.text {
                Some(text) => run.search(|searcher, sink| {
                    self.pattern.search_text(searcher, text, sink)
                }),
                None => run.search(|searcher, sink| {
                    self.pattern.search_file(searcher, &file.path, sink)
                }),
            };
            run.report(file.path.clone(), matches);
        }
        if self.query.open_editors_only {
            return Ok(run.hit_limit());
        }

        // As many as `rg` takes.
        let threads = std::thread::available_parallelism().map_or(1, |cpus| cpus.get().min(12));
        for scope in scopes {
            let mut walk = WalkBuilder::new(&scope.root);
            walk.threads(threads).follow_links(true).overrides(scope.walk);
            // Ignore files of this folder count, whether or not it is a
            // repository; those above it and the user's global one do not.
            walk.standard_filters(self.query.use_excludes)
                .hidden(false)
                .parents(false)
                .git_global(false)
                .require_git(false)
                .ignore_case_insensitive(true);
            if self.query.use_excludes {
                walk.add_custom_ignore_filename(".rgignore");
            }
            let visit = |entry: Result<DirEntry, ignore::Error>| {
                if run.stopped() {
                    return WalkState::Quit;
                }
                // What cannot be read has no matches to show.
                let Ok(entry) = entry else { return WalkState::Continue };
                let is_file = entry.file_type().is_some_and(|kind| kind.is_file());
                if is_file && !open_files.iter().any(|file| *file.path == *entry.path()) {
                    let matches = run.search(|searcher, sink| {
                        self.pattern.search_file(searcher, entry.path(), sink)
                    });
                    run.report(entry.into_path().into(), matches);
                }
                WalkState::Continue
            };
            walk.build_parallel().run(|| Box::new(visit));
        }
        Ok(run.hit_limit())
    }

    /// The matches in one text.
    pub fn search_text(&self, text: &str) -> Vec<Match> {
        let never = AtomicBool::new(false);
        let run =
            Run { compiled: self, cancelled: &never, count: AtomicUsize::new(0), found: &|_| {} };
        run.search(|searcher, sink| self.pattern.search_text(searcher, text, sink))
    }

    /// The groups of a match in its own lines, the whole match first. Its
    /// surroundings count, so look-around sees what it saw in the search.
    pub(super) fn groups(&self, found: &Match) -> Option<Vec<Option<Range<usize>>>> {
        let groups = self.pattern.groups(&found.text, found.text_range.start)?;
        (groups[0].as_ref() == Some(&found.text_range)).then_some(groups)
    }

    fn line_limit(&self) -> usize {
        if self.query.regex { REGEX_LINE_LIMIT } else { LINE_LIMIT }
    }
}

/// What the threads of one search share.
struct Run<'a> {
    compiled: &'a CompiledQuery,
    cancelled: &'a AtomicBool,
    count: AtomicUsize,
    found: &'a (dyn Fn(FileMatches) + Sync),
}

impl Run<'_> {
    fn hit_limit(&self) -> bool {
        self.count.load(Ordering::Relaxed) >= MAX_RESULTS
    }

    fn stopped(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed) || self.hit_limit()
    }

    fn search(
        &self,
        search: impl FnOnce(&mut Searcher, Collect) -> io::Result<()>,
    ) -> Vec<Match> {
        let mut matches = Vec::new();
        let mut searcher = self.compiled.pattern.searcher();
        // An unreadable file keeps the matches found before the failure.
        let _ = search(&mut searcher, Collect { run: self, matches: &mut matches });
        matches
    }

    fn report(&self, path: Arc<Path>, matches: Vec<Match>) {
        if !matches.is_empty() && !self.cancelled.load(Ordering::Relaxed) {
            (self.found)(FileMatches { path, matches });
        }
    }
}

struct Collect<'a> {
    run: &'a Run<'a>,
    matches: &'a mut Vec<Match>,
}

impl Sink for Collect<'_> {
    type Error = io::Error;

    /// One line, or a run of lines that matches reach across.
    fn matched(&mut self, _: &Searcher, found: &SinkMatch<'_>) -> Result<bool, io::Error> {
        let buffer = found.buffer();
        let lines = found.bytes_range_in_buffer();
        let first_line = found.line_number().unwrap_or(1) as usize - 1;
        let limit = self.run.compiled.line_limit();
        // One line can be megabytes long with thousands of matches, so
        // everything about it is carried from one match to the next.
        let mut line = Line { number: first_line, start: lines.start, ..Line::default() };
        line.measured = lines.start;

        self.run.compiled.pattern.each_match(buffer, lines.clone(), |at| {
            if self.run.stopped() {
                return false;
            }
            // Nothing but the end of the file's last line.
            if at.is_empty() && at.start == lines.end {
                return false;
            }
            line.advance(buffer, at.start);
            let matched = &buffer[at.clone()];
            let breaks = matched.iter().filter(|byte| **byte == b'\n').count();
            let end = match matched.iter().rposition(|byte| *byte == b'\n') {
                None => Position { line: line.number, column: line.column + width(matched) },
                Some(last) => {
                    Position { line: line.number + breaks, column: width(&matched[last + 1..]) }
                }
            };
            let text_end = match breaks {
                0 => *line.end.get_or_insert_with(|| line_end(buffer, at.end)),
                _ => line_end(buffer, at.end),
            };

            let (text, start) = if breaks == 0 && text_end - line.start > limit {
                // VS Code keeps the start of a line and what is around each
                // match; this much is all that is ever shown or copied.
                let start = floor(buffer, at.start.saturating_sub(limit / 5).max(line.start));
                let end = floor(buffer, text_end.min(at.start + limit)).max(at.end);
                let text = String::from_utf8_lossy(&buffer[start..end]).into();
                (text, width(&buffer[start..at.start]))
            } else {
                let whole = || Arc::from(String::from_utf8_lossy(&buffer[line.start..text_end]));
                let text = match breaks {
                    0 => line.text.get_or_insert_with(whole).clone(),
                    _ => whole(),
                };
                (text, line.column)
            };
            let text_range = start..(start + width(matched)).min(text.len());
            let start = Position { line: line.number, column: line.column };
            self.matches.push(Match { range: start..end, text, text_range });
            self.run.count.fetch_add(1, Ordering::Relaxed);
            true
        });
        Ok(!self.run.stopped())
    }
}

/// The line the last match started on.
#[derive(Default)]
struct Line {
    number: usize,
    start: usize,
    /// How far into the buffer `column` is measured.
    measured: usize,
    column: usize,
    /// Found with the line's first match.
    end: Option<usize>,
    text: Option<Arc<str>>,
}

impl Line {
    /// Moves on to the line `to` is on.
    fn advance(&mut self, buffer: &[u8], to: usize) {
        let between = &buffer[self.measured..to.max(self.measured)];
        if let Some(last) = between.iter().rposition(|byte| *byte == b'\n') {
            let breaks = between.iter().filter(|byte| **byte == b'\n').count();
            let start = self.measured + last + 1;
            *self = Line { number: self.number + breaks, start, measured: start, ..Line::default() };
        }
        self.column += width(&buffer[self.measured..to]);
        self.measured = to;
    }
}

/// Where the line that `from` is on ends, before its line break.
fn line_end(buffer: &[u8], from: usize) -> usize {
    let length = buffer[from..].iter().position(|byte| *byte == b'\n');
    let end = length.map_or(buffer.len(), |length| from + length);
    if end > from && buffer[end - 1] == b'\r' { end - 1 } else { end }
}

/// The length of the text once decoded: its bytes, unless they are not UTF-8.
fn width(text: &[u8]) -> usize {
    match std::str::from_utf8(text) {
        Ok(text) => text.len(),
        Err(_) => String::from_utf8_lossy(text).len(),
    }
}

/// The start of the character that the byte at `ix` is part of.
fn floor(text: &[u8], mut ix: usize) -> usize {
    while ix > 0 && ix < text.len() && text[ix] & 0xC0 == 0x80 {
        ix -= 1;
    }
    ix
}
