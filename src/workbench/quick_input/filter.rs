// Adapted from Visual Studio Code (MIT, Copyright (c) Microsoft Corporation);
// see THIRD-PARTY-NOTICES.md.
//! How the quick pick matches and orders items, as VS Code's quick input
//! does: `matchesFuzzy` from `src/vs/base/common/filters.ts` for matching a
//! label, and `compareEntries` with the first steps of `compareAnything`
//! (`quickInputTree.ts`, `comparers.ts`) for ordering by match.
use std::{cmp::Ordering, ops::Range};

use regex::Regex;

/// The typed text, trimmed, ready to match labels: VS Code's `matchesFuzzy`
/// with separate substring matching off.
pub(super) struct Query {
    word: String,
    /// The text as a case-insensitive pattern in which `*` matches anything,
    /// VS Code's `convertSimple2RegExpPattern`; built once per query, as its
    /// `fuzzyRegExpCache` does.
    pattern: Option<Regex>,
}

impl Query {
    pub(super) fn new(typed: &str) -> Self {
        let word = typed.trim().to_owned();
        let pattern = (!word.is_empty()).then(|| {
            let escaped: Vec<String> = word.split('*').map(regex::escape).collect();
            Regex::new(&format!("(?i){}", escaped.join(".*"))).expect("an escaped pattern")
        });
        Self { word, pattern }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.word.is_empty()
    }

    /// Where `target` matches, as byte ranges; `None` when it does not. The
    /// pattern first, then the camel case of `target`'s words.
    pub(super) fn matches(&self, target: &str) -> Option<Vec<Range<usize>>> {
        let found = self.pattern.as_ref()?.find(target);
        if let Some(found) = found {
            return Some(vec![found.range()]);
        }
        matches_camel_case(&self.word, target)
    }
}

fn is_lower(c: char) -> bool {
    c.is_ascii_lowercase()
}

fn is_upper(c: char) -> bool {
    c.is_ascii_uppercase()
}

fn is_number(c: char) -> bool {
    c.is_ascii_digit()
}

fn is_whitespace(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r')
}

fn is_alphanumeric(c: char) -> bool {
    is_lower(c) || is_upper(c) || is_number(c)
}

fn lower(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

/// A match in `chars` positions, `start..end`.
type CharMatch = Range<usize>;

/// Prepends `head`, merging it with the first match it touches.
fn join(head: CharMatch, mut tail: Vec<CharMatch>) -> Vec<CharMatch> {
    match tail.first_mut() {
        None => tail.push(head),
        Some(first) if first.start == head.end => first.start = head.start,
        Some(_) => tail.insert(0, head),
    }
    tail
}

/// The next place from `start` a word of `word` begins: an uppercase letter,
/// a digit, or anything after a character that is not a letter or digit.
fn next_anchor(word: &[char], start: usize) -> usize {
    (start..word.len())
        .find(|&i| {
            is_upper(word[i]) || is_number(word[i]) || (i > 0 && !is_alphanumeric(word[i - 1]))
        })
        .unwrap_or(word.len())
}

fn camel_case_from(pattern: &[char], word: &[char], i: usize, j: usize) -> Option<Vec<CharMatch>> {
    if i == pattern.len() {
        return Some(Vec::new());
    }
    if j == word.len() || pattern[i] != lower(word[j]) {
        return None;
    }
    let mut result = camel_case_from(pattern, word, i + 1, j + 1);
    let mut next = j + 1;
    while result.is_none() {
        next = next_anchor(word, next);
        if next >= word.len() {
            break;
        }
        result = camel_case_from(pattern, word, i + 1, next);
        next += 1;
    }
    result.map(|tail| join(j..j + 1, tail))
}

struct Analysis {
    upper: f64,
    lower: f64,
    alpha: f64,
    numeric: f64,
}

fn analyze(word: &[char]) -> Analysis {
    let share = |test: fn(char) -> bool| {
        word.iter().filter(|&&c| test(c)).count() as f64 / word.len() as f64
    };
    Analysis {
        upper: share(is_upper),
        lower: share(is_lower),
        alpha: share(is_alphanumeric),
        numeric: share(is_number),
    }
}

/// VS Code's guess that typed text could be meant as camel case.
fn is_camel_case_pattern(pattern: &str) -> bool {
    let upper = pattern.chars().filter(|&c| is_upper(c)).count();
    let lower = pattern.chars().filter(|&c| is_lower(c)).count();
    let whitespace = pattern.chars().filter(|&c| is_whitespace(c)).count();
    if (upper == 0 || lower == 0) && whitespace == 0 {
        pattern.chars().count() <= 30
    } else {
        upper <= 5
    }
}

/// VS Code's `matchesCamelCase`: `pattern` taken in parts, each from the start
/// of one of `target`'s words, as `fl` in `featureLogin` or `feature-login`.
fn matches_camel_case(pattern: &str, target: &str) -> Option<Vec<Range<usize>>> {
    let target_chars: Vec<char> = target.trim().chars().collect();
    if target_chars.is_empty() || !is_camel_case_pattern(pattern) {
        return None;
    }
    // Only the first 60 characters, as VS Code.
    let mut word: Vec<char> = target_chars.into_iter().take(60).collect();
    let analysis = analyze(&word);
    let camel = analysis.lower > 0.2 && analysis.upper < 0.8 && analysis.alpha > 0.6 && analysis.numeric < 0.2;
    if !camel {
        let upper_case = analysis.lower == 0.0 && analysis.upper > 0.6;
        if !upper_case {
            return None;
        }
        word = word.into_iter().map(lower).collect();
    }
    let pattern: Vec<char> = pattern.chars().map(lower).collect();
    let mut start = 0;
    let found = loop {
        if start >= word.len() {
            break None;
        }
        if let Some(found) = camel_case_from(&pattern, &word, 0, start) {
            break Some(found);
        }
        start = next_anchor(&word, start + 1);
    }?;
    // Back to byte ranges of `target`, past what trimming took off.
    let offset = target.len() - target.trim_start().len();
    let bytes: Vec<usize> = target.trim().char_indices().map(|(at, _)| at + offset).collect();
    let byte = |at: usize| bytes.get(at).copied().unwrap_or(target.trim_end().len());
    Some(found.into_iter().map(|range| byte(range.start)..byte(range.end)).collect())
}

/// VS Code's `compareEntries` when sorting by label: matched labels first,
/// then `compareAnything` on the labels with the lowercased typed text.
pub(super) fn compare_by_match(
    a: &str,
    a_matched: bool,
    b: &str,
    b_matched: bool,
    typed: &str,
) -> Ordering {
    match (a_matched, b_matched) {
        (true, false) => return Ordering::Less,
        (false, true) => return Ordering::Greater,
        (false, false) => return Ordering::Equal,
        (true, true) => {}
    }
    let (a, b) = (a.to_lowercase(), b.to_lowercase());
    // Starting with the text first, the shorter first among those.
    let (a_starts, b_starts) = (a.starts_with(typed), b.starts_with(typed));
    if a_starts != b_starts {
        return if a_starts { Ordering::Less } else { Ordering::Greater };
    }
    if a_starts && b_starts && a.len() != b.len() {
        return a.len().cmp(&b.len());
    }
    // Then ending with it.
    let (a_ends, b_ends) = (a.ends_with(typed), b.ends_with(typed));
    if a_ends != b_ends {
        return if a_ends { Ordering::Less } else { Ordering::Greater };
    }
    // Then natural order, numbers by value, VS Code's `compareFileNames`.
    natord::compare_ignore_case(&a, &b)
}

// A match of one range is a `Vec` of one range, not the range's numbers.
#[allow(clippy::single_range_in_vec_init)]
#[cfg(test)]
mod tests {
    use super::*;

    fn matched(typed: &str, target: &str) -> Option<Vec<Range<usize>>> {
        Query::new(typed).matches(target)
    }

    #[test]
    fn a_contiguous_run_ignoring_case() {
        assert_eq!(matched("MAIN", "main-next"), Some(vec![0..4]));
        assert_eq!(matched("login", "feature/Login"), Some(vec![8..13]));
        assert_eq!(matched("分支", "中文分支"), Some(vec![6..12]));
        assert_eq!(matched("main", "dev"), None);
        assert_eq!(matched("", "dev"), None);
        // Surrounding blanks are not typed text.
        assert_eq!(matched("  main ", "main"), Some(vec![0..4]));
    }

    #[test]
    fn a_star_matches_anything() {
        assert_eq!(matched("f*login", "feature/login"), Some(vec![0..13]));
        assert_eq!(matched("f*login", "fix/login"), Some(vec![0..9]));
        assert_eq!(matched("f*login", "feature/logout"), None);
    }

    #[test]
    fn other_symbols_match_themselves() {
        assert_eq!(matched("a.b", "a.b"), Some(vec![0..3]));
        assert_eq!(matched("a.b", "axb"), None);
        assert_eq!(matched("c++", "c++/x"), Some(vec![0..3]));
        assert_eq!(matched("(x)", "a(x)"), Some(vec![1..4]));
    }

    #[test]
    fn camel_case_takes_the_start_of_each_word() {
        assert_eq!(matched("fl", "featureLogin"), Some(vec![0..1, 7..8]));
        assert_eq!(matched("fl", "feature-login"), Some(vec![0..1, 8..9]));
        assert_eq!(matched("fl", "dev"), None);
        // Consecutive letters of a word join into one range.
        assert_eq!(matched("felo", "featureLogin"), Some(vec![0..2, 7..9]));
        // An upper-case word is taken lower-cased.
        assert_eq!(matched("hd", "HEAD-DETACHED"), Some(vec![0..1, 5..6]));
    }

    #[test]
    fn ordering_by_match() {
        let mut labels = [("origin/main", true), ("domain", true), ("main-next", true), ("dev", false), ("main", true)];
        labels.sort_by(|a, b| compare_by_match(a.0, a.1, b.0, b.1, "main"));
        let order: Vec<&str> = labels.iter().map(|label| label.0).collect();
        assert_eq!(order, ["main", "main-next", "domain", "origin/main", "dev"]);
        // Then natural order.
        assert_eq!(compare_by_match("v10x", true, "v9x", true, "x"), Ordering::Greater);
    }
}
