//! The text to find, compiled the way VS Code has `rg` compile it
//! (`getRgArgs` in `ripgrepTextSearchEngine.ts`): Rust's engine first, PCRE2
//! when that cannot do it.
use std::ops::Range;

use grep_matcher::{Captures as _, Matcher};
use grep_searcher::{BinaryDetection, Searcher, SearcherBuilder, Sink};

use super::SearchQuery;

pub struct Pattern {
    engine: Engine,
    multi_line: bool,
}

enum Engine {
    Rust(grep_regex::RegexMatcher),
    Pcre2(grep_pcre2::RegexMatcher),
}

/// Runs `$body` with `$matcher` bound to whichever engine compiled.
macro_rules! with_matcher {
    ($engine:expr, $matcher:ident => $body:expr) => {
        match $engine {
            Engine::Rust($matcher) => $body,
            Engine::Pcre2($matcher) => $body,
        }
    };
}

impl Pattern {
    pub fn new(query: &SearchQuery) -> Result<Self, String> {
        let multi_line = spans_lines(query);
        let mut regex = match query.regex {
            true => query.pattern.clone(),
            false => escape_regex(&query.pattern),
        };
        if query.whole_word {
            let is_word = |c: Option<char>| c.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
            let (first, last) = (regex.chars().next(), regex.chars().next_back());
            if is_word(last) {
                regex.push_str("\\b");
            }
            if is_word(first) {
                regex.insert_str(0, "\\b");
            }
        }
        let regex = any_line_break(&unicode_escapes(&regex));

        let mut rust = grep_regex::RegexMatcherBuilder::new();
        rust.multi_line(true).unicode(true).octal(false).case_insensitive(!query.case_sensitive);
        match multi_line {
            true => rust.crlf(true).line_terminator(None),
            false => rust.line_terminator(Some(b'\n')).crlf(true),
        };
        let rust_error = match rust.build(&regex) {
            Ok(matcher) => return Ok(Self { engine: Engine::Rust(matcher), multi_line }),
            Err(error) => error.to_string(),
        };
        let pcre2 = grep_pcre2::RegexMatcherBuilder::new()
            .multi_line(true)
            .caseless(!query.case_sensitive)
            .utf(true)
            .ucp(true)
            .crlf(true)
            .jit_if_available(true)
            .max_jit_stack_size(Some(10 * (1 << 20)))
            .build(&regex);
        match pcre2 {
            Ok(matcher) => Ok(Self { engine: Engine::Pcre2(matcher), multi_line }),
            // Rust's message is about the mistake, unless it is only that the
            // pattern needs PCRE2.
            Err(error) if ["look-around", "backreferences"].iter().any(|s| rust_error.contains(s)) => {
                Err(error.to_string())
            }
            Err(_) => Err(reason(&rust_error)),
        }
    }

    pub fn searcher(&self) -> Searcher {
        SearcherBuilder::new()
            .line_terminator(grep_matcher::LineTerminator::crlf())
            .line_number(true)
            .multi_line(self.multi_line)
            .binary_detection(BinaryDetection::quit(0))
            .build()
    }

    pub fn search_file<S: Sink>(
        &self,
        searcher: &mut Searcher,
        path: &std::path::Path,
        sink: S,
    ) -> Result<(), S::Error> {
        with_matcher!(&self.engine, matcher => searcher.search_path(matcher, path, sink))
    }

    pub fn search_text<S: Sink>(
        &self,
        searcher: &mut Searcher,
        text: &str,
        sink: S,
    ) -> Result<(), S::Error> {
        with_matcher!(&self.engine, matcher => {
            searcher.search_slice(matcher, text.as_bytes(), sink)
        })
    }

    /// Every match starting in `lines`, which the searcher found at least one
    /// in. `found` returns whether to go on. The same bounds `rg --json` uses:
    /// a single line is searched without its line break, several with a little
    /// of what follows, for look-ahead.
    pub fn each_match(
        &self,
        buffer: &[u8],
        lines: Range<usize>,
        mut found: impl FnMut(Range<usize>) -> bool,
    ) {
        const LOOK_AHEAD: usize = 128;
        let end = match self.multi_line {
            true => buffer.len().min(lines.end + LOOK_AHEAD),
            false => lines.start + without_line_break(&buffer[lines.clone()]).len(),
        };
        // A match that cannot run (PCRE2's limits) ends the search of these
        // lines, as `rg` does.
        with_matcher!(&self.engine, matcher => {
            let _ = matcher.find_iter_at(&buffer[..end], lines.start, |found_at| {
                found_at.start() < lines.end && found(found_at.start()..found_at.end())
            });
        })
    }

    /// The groups of the match starting at `at`, the whole match first. `None`
    /// when there is no match right there.
    pub fn groups(&self, text: &str, at: usize) -> Option<Vec<Option<Range<usize>>>> {
        with_matcher!(&self.engine, matcher => {
            let mut captures = matcher.new_captures().ok()?;
            let found = matcher.captures_at(text.as_bytes(), at, &mut captures).ok()?;
            let groups = (0..captures.len()).map(|ix| captures.get(ix).map(|m| m.start()..m.end()));
            let groups: Vec<_> = groups.collect();
            let here = found && groups.first()?.as_ref()?.start == at;
            here.then_some(groups)
        })
    }
}

pub fn without_line_break(line: &[u8]) -> &[u8] {
    let line = line.strip_suffix(b"\n").unwrap_or(line);
    line.strip_suffix(b"\r").unwrap_or(line)
}

/// The last line of the regex crate's drawing of the mistake.
fn reason(error: &str) -> String {
    let reason = error.rsplit("error: ").next().unwrap_or(error);
    reason.trim().to_owned()
}

/// VS Code's `isMultilineRegexSource`.
fn spans_lines(query: &SearchQuery) -> bool {
    if query.pattern.contains('\n') {
        return true;
    }
    let mut chars = query.pattern.chars();
    query.regex
        && std::iter::from_fn(|| chars.next().map(|c| (c, (c == '\\').then(|| chars.next()))))
            .any(|(_, escaped)| matches!(escaped, Some(Some('n' | 'r' | 'W'))))
}

/// VS Code's `escapeRegExpCharacters`.
pub fn escape_regex(text: &str) -> String {
    text.chars().fold(String::new(), |mut escaped, c| {
        if "\\{}*+?|^$.[]()".contains(c) {
            escaped.push('\\');
        }
        escaped.push(c);
        escaped
    })
}

/// `ሴ` and `\u{1234}` as `\x{1234}`, the form both engines read.
fn unicode_escapes(regex: &str) -> String {
    let mut out = String::new();
    let mut rest = regex;
    while let Some(ix) = rest.find('\\') {
        let (before, escape) = rest.split_at(ix);
        out.push_str(before);
        let hex = |text: &str| {
            let digits = text.get(..4)?;
            digits.bytes().all(|b| b.is_ascii_hexdigit()).then(|| digits.to_owned())
        };
        let unicode = escape.strip_prefix("\\u").or(escape.strip_prefix("\\U"));
        let bare = unicode.and_then(hex).map(|digits| (digits, 6));
        let braced = unicode
            .and_then(|text| text.strip_prefix('{'))
            .filter(|text| text.as_bytes().get(4) == Some(&b'}'))
            .and_then(hex)
            .map(|digits| (digits, 8));
        let length = match bare.or(braced) {
            Some((digits, length)) => {
                out.push_str(&format!("\\x{{{digits}}}"));
                length
            }
            None => {
                let length = 1 + escape[1..].chars().next().map_or(0, char::len_utf8);
                out.push_str(&escape[..length]);
                length
            }
        };
        rest = &escape[length..];
    }
    out + rest
}

/// Makes a line break in the pattern match both kinds, like VS Code's
/// `fixRegexNewline`. Not in a look-behind, which needs a fixed length.
fn any_line_break(regex: &str) -> String {
    const LINE_BREAK: &str = "(?:\\r?\\n)";
    let mut out = String::new();
    // For each open group, whether it is in a look-behind.
    let mut groups: Vec<bool> = Vec::new();
    let mut rest = regex;
    while let Some(c) = rest.chars().next() {
        let behind = groups.last() == Some(&true);
        let length = match c {
            '\\' => 1 + rest[1..].chars().next().map_or(0, char::len_utf8),
            '[' => class_length(rest),
            _ => c.len_utf8(),
        };
        let (piece, after) = rest.split_at(length);
        match c {
            '(' => {
                groups.push(behind || after.starts_with("?<=") || after.starts_with("?<!"));
                out.push_str(piece);
            }
            ')' => {
                groups.pop();
                out.push_str(piece);
            }
            '\\' | '\n' if !behind && ["\\n", "\n"].contains(&piece) => out.push_str(LINE_BREAK),
            '[' if !behind && has_line_break(piece) => out.push_str(&class_with_line_break(piece)),
            _ => out.push_str(piece),
        }
        rest = after;
    }
    out
}

/// The length of the character class `text` starts with.
fn class_length(text: &str) -> usize {
    let mut chars = text.char_indices().skip(1).peekable();
    if chars.peek().is_some_and(|(_, c)| *c == '^') {
        chars.next();
    }
    // A `]` right at the start is an ordinary character.
    if chars.peek().is_some_and(|(_, c)| *c == ']') {
        chars.next();
    }
    let mut depth = 1;
    while let Some((ix, c)) = chars.next() {
        match c {
            '\\' => {
                chars.next();
            }
            '[' => depth += 1,
            ']' => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            return ix + 1;
        }
    }
    text.len()
}

fn has_line_break(class: &str) -> bool {
    let mut chars = class.chars();
    while let Some(c) = chars.next() {
        match c {
            '\n' => return true,
            '\\' if chars.next() == Some('n') => return true,
            _ => {}
        }
    }
    false
}

fn class_with_line_break(class: &str) -> String {
    // "Anything but a line break" also leaves out the carriage return before it.
    if let Some(inside) = class.strip_prefix("[^") {
        return format!("[^\\r{inside}");
    }
    let mut inside = String::new();
    let mut chars = class[1..class.len() - 1].chars();
    while let Some(c) = chars.next() {
        match (c, (c == '\\').then(|| chars.next()).flatten()) {
            ('\n', _) | (_, Some('n')) => {}
            (c, escaped) => inside.extend([Some(c), escaped].into_iter().flatten()),
        }
    }
    match inside.is_empty() {
        true => "(?:\\r?\\n)".into(),
        false => format!("(?:[{inside}]|\\r?\\n)"),
    }
}

/// How many times longer to wait before searching for what is being typed. An
/// expression that matches most single characters would find nearly everything,
/// so VS Code tries it on this text first (`onSearchInputChanged`).
pub fn typing_delay_factor(query: &SearchQuery) -> u32 {
    const SAMPLE: &str = "\
\t\t\t\t\t\t\t\t~!@#$%^&*()_+
\t\t\t\t\t\t\t\t`1234567890-=
\t\t\t\t\t\t\t\tqwertyuiop[]\\
\t\t\t\t\t\t\t\tQWERTYUIOP{}|
\t\t\t\t\t\t\t\tasdfghjkl;'
\t\t\t\t\t\t\t\tASDFGHJKL:\"
\t\t\t\t\t\t\t\tzxcvbnm,./
\t\t\t\t\t\t\t\tZXCVBNM<>? ";
    if !query.regex {
        return 1;
    }
    let Ok(pattern) = Pattern::new(query) else { return 1 };
    let mut matched = 0;
    for line in SAMPLE.lines() {
        pattern.each_match(line.as_bytes(), 0..line.len(), |_| {
            matched += 1;
            true
        });
    }
    match matched {
        100.. => 10,
        50.. => 5,
        _ => 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rewrites() {
        assert_eq!(unicode_escapes(r"\u4f60\\u0041\u{0041}"), r"\x{4f60}\\u0041\x{0041}");
        assert_eq!(any_line_break(r"a\nb"), r"a(?:\r?\n)b");
        assert_eq!(any_line_break(r"a\\nb"), r"a\\nb");
        assert_eq!(any_line_break(r"(?<=a\n)b\n"), r"(?<=a\n)b(?:\r?\n)");
        assert_eq!(any_line_break(r"[ab\n]+"), r"(?:[ab]|\r?\n)+");
        assert_eq!(any_line_break(r"[\n]"), r"(?:\r?\n)");
        assert_eq!(any_line_break(r"[^\n]*"), r"[^\r\n]*");
    }

    #[test]
    fn typing_delay() {
        let factor = |pattern: &str| {
            let query = SearchQuery { pattern: pattern.into(), regex: true, ..Default::default() };
            typing_delay_factor(&query)
        };
        assert_eq!((factor("."), factor(r"\w"), factor("foo"), factor("(")), (10, 5, 1, 1));
    }
}
