//! What a match becomes: VS Code's `ReplacePattern` (`replace.ts`) and
//! `buildReplaceStringWithCasePreserved` (`search.ts`), and writing it into a
//! file's bytes.
use std::ops::Range;

use super::{CompiledQuery, Match, Position, SearchQuery};

/// The replacement as typed, read once for all matches.
pub struct Replacer {
    /// With `\n`, `\t` and `\\` already what they stand for.
    template: String,
    /// Whether `template` has groups to fill in; if not it is plain text.
    has_groups: bool,
    preserve_case: bool,
}

impl Replacer {
    pub fn new(replacement: &str, query: &SearchQuery, preserve_case: bool) -> Self {
        let (template, has_groups) = match query.regex {
            true => unescape(replacement),
            false => (replacement.to_owned(), false),
        };
        Self { template, has_groups, preserve_case }
    }

    /// Nothing to put in a match's place: it is taken out.
    pub fn is_empty(&self) -> bool {
        self.template.is_empty()
    }

    pub fn replacement(&self, query: &CompiledQuery, found: &Match) -> String {
        let template = match self.preserve_case {
            true => with_case_of(found.matched_text(), &self.template),
            false => self.template.clone(),
        };
        if !self.has_groups {
            return template;
        }
        let groups = query.groups(found).unwrap_or_else(|| vec![Some(found.text_range.clone())]);
        fill_in(&template, &groups, &found.text)
    }
}

/// Turns the escapes into what they stand for, and tells whether there is a
/// `$&` or `$1`.
fn unescape(replacement: &str) -> (String, bool) {
    let (mut out, mut has_groups) = (String::new(), false);
    let mut chars = replacement.chars().peekable();
    while let Some(c) = chars.next() {
        let escaped = match (c, chars.peek()) {
            ('\\', Some('n')) => '\n',
            ('\\', Some('t')) => '\t',
            ('\\', Some('\\')) => '\\',
            (c, next) => {
                has_groups |= c == '$' && next.is_some_and(|c| *c == '&' || c.is_ascii_digit());
                out.push(c);
                continue;
            }
        };
        chars.next();
        out.push(escaped);
    }
    (out, has_groups)
}

/// Fills in the groups as JavaScript's `String.replace` does, changing the case
/// of those with `\u`, `\l`, `\U` or `\L` before them.
fn fill_in(template: &str, groups: &[Option<Range<usize>>], text: &str) -> String {
    let mut out = String::new();
    // Not yet known to be before a group; only text if they are not.
    let mut operations = String::new();
    let mut rest = template;
    while let Some(c) = rest.chars().next() {
        let after = &rest[c.len_utf8()..];
        let next = after.chars().next();
        let mut length = c.len_utf8();
        match (c, next) {
            ('\\', Some('u' | 'U' | 'l' | 'L')) => {
                operations.push_str(&rest[..2]);
                rest = &rest[2..];
                continue;
            }
            ('$', Some('$')) => {
                out.push_str(&std::mem::take(&mut operations));
                out.push('$');
                length = 2;
            }
            ('$', Some('&' | '0'..='9')) => {
                // Two digits when there is such a group, else one.
                let digits = after.bytes().take(2).take_while(u8::is_ascii_digit).count();
                let group = (1..=digits).rev().find_map(|digits| {
                    let index: usize = after[..digits].parse().ok()?;
                    Some((digits, groups.get(index)?))
                });
                let group = if digits == 0 { Some((1, &groups[0])) } else { group };
                match group {
                    Some((digits, range)) => {
                        let group = range.clone().map_or("", |range| &text[range]);
                        out.push_str(&with_case_operations(&operations, group));
                        length = 1 + digits;
                    }
                    None => {
                        out.push_str(&operations);
                        out.push('$');
                    }
                }
                operations.clear();
            }
            (c, _) => {
                out.push_str(&std::mem::take(&mut operations));
                out.push(c);
            }
        }
        rest = &rest[length..];
    }
    out + &operations
}

/// `\u` and `\l` change one character each, `\U` and `\L` all that are left.
fn with_case_operations(operations: &str, text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    for operation in operations.chars().filter(|c| *c != '\\') {
        let Some(first) = rest.chars().next() else { break };
        let (first, after) = rest.split_at(first.len_utf8());
        match operation {
            'U' => return out + &rest.to_uppercase(),
            'L' => return out + &rest.to_lowercase(),
            'u' => out.push_str(&first.to_uppercase()),
            _ => out.push_str(&first.to_lowercase()),
        }
        rest = after;
    }
    out + rest
}

/// Gives `text` the case of `matched`: all of it, or its first letter, and part
/// by part when both are written with the same number of `-` or `_`.
fn with_case_of(matched: &str, text: &str) -> String {
    let (Some(first), Some(text_first)) = (matched.chars().next(), text.chars().next()) else {
        return text.to_owned();
    };
    let parts = |separator: char| {
        let count = matched.matches(separator).count();
        count > 0 && text.matches(separator).count() == count
    };
    let by_part = |separator: char| {
        let parts = matched.split(separator).zip(text.split(separator));
        let parts: Vec<_> = parts.map(|(matched, text)| with_case_of(matched, text)).collect();
        parts.join(&separator.to_string())
    };
    let rest = &text[text_first.len_utf8()..];
    match (parts('-'), parts('_')) {
        (true, false) => by_part('-'),
        (false, true) => by_part('_'),
        _ if matched.to_uppercase() == matched => text.to_uppercase(),
        _ if matched.to_lowercase() == matched => text.to_lowercase(),
        _ if first.is_uppercase() => text_first.to_uppercase().chain(rest.chars()).collect(),
        _ if first.is_lowercase() => text_first.to_lowercase().chain(rest.chars()).collect(),
        _ => text.to_owned(),
    }
}

/// Writes the replacements over the places the search found, changing no other
/// byte. The places are not checked against the search, as in VS Code: in a
/// file changed since, they are what is there now.
pub fn apply_to_bytes(contents: &str, edits: &[(Range<Position>, String)]) -> String {
    let body = contents.strip_prefix('\u{feff}').unwrap_or(contents);
    let bom = contents.len() - body.len();
    let starts: Vec<usize> =
        std::iter::once(0).chain(body.match_indices('\n').map(|(ix, _)| ix + 1)).collect();
    let offset = |position: Position| {
        let Some(start) = starts.get(position.line) else { return body.len() };
        let end = starts.get(position.line + 1).map_or(body.len(), |next| next - 1);
        let line = &body[*start..end];
        let line = line.strip_suffix('\r').unwrap_or(line);
        start + clamp(line, position.column)
    };
    let mut edits: Vec<_> =
        edits.iter().map(|(range, text)| (offset(range.start)..offset(range.end), text)).collect();
    edits.sort_by_key(|(range, _)| (range.start, range.end));

    // A line break typed into the replacement is written as the file's own.
    let crlf = body.contains("\r\n");
    let mut out = String::with_capacity(contents.len());
    out.push_str(&contents[..bom]);
    let mut written = 0;
    for (range, text) in edits {
        let start = range.start.max(written);
        out.push_str(&body[written..start]);
        match crlf {
            true => out.push_str(&text.replace("\r\n", "\n").replace('\n', "\r\n")),
            false => out.push_str(text),
        }
        written = range.end.max(start);
    }
    out + &body[written..]
}

/// A column of the line, or the nearest one before it that it has.
pub fn clamp(line: &str, column: usize) -> usize {
    line.floor_char_boundary(column)
}
