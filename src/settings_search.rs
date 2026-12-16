// Adapted from Visual Studio Code (MIT, Copyright (c) Microsoft Corporation);
// see THIRD-PARTY-NOTICES.md.
//! The settings page's search, as VS Code 1.117 searches its settings
//! locally (`preferencesSearch.ts`'s `LocalSearchProvider` and
//! `SettingMatches`, `filters.ts`'s `matchesWords`): every setting gets a
//! match type, a bit set whose values are VS Code's `SettingMatchType`; the
//! best type matched on any setting's ID decides which results stay, and
//! they are ordered by match type, then by where they are listed.
//!
//! The settings page shows no highlights (VS Code's renders only the label),
//! so matching answers whether, not where.
use crate::settings::{Kind, SettingItem, Values};

/// VS Code's `@modified` filter.
pub const MODIFIED: &str = "@modified";

/// `SettingMatchType`.
const DESCRIPTION_OR_VALUE: u32 = 8;
const ALL_WORDS_IN_LABEL: u32 = 128;
const CONTIGUOUS_WORDS_IN_LABEL: u32 = 32;
const CONTIGUOUS_QUERY_IN_ID: u32 = 64;
const NON_CONTIGUOUS_WORDS_IN_LABEL: u32 = 16;
const NON_CONTIGUOUS_QUERY_IN_ID: u32 = 4;
const EXACT: u32 = 256;
/// `SettingKeyMatchTypes`: the types matched on the ID.
const KEY_MATCH_TYPES: u32 = 244;
/// Matched on the description, a value, or a language: always kept.
const ALWAYS_KEPT: u32 = 9;

/// What the search box holds, as VS Code's `triggerSearch` reads it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Query {
    /// `@modified`: only settings in the file.
    pub modified: bool,
    /// The text searched for, empty for none.
    text: String,
}

impl Query {
    pub fn parse(typed: &str) -> Self {
        // `›` as a space; then the first `@modified` taken out (`parseQuery`).
        let typed = typed.trim().replace('›', " ");
        let modified = typed.contains(MODIFIED);
        let rest = typed.replacen(MODIFIED, "", 1);
        let rest = rest.trim();
        let text = if rest.is_empty() || rest == "@" {
            String::new()
        } else {
            // A pasted `"id": value` line searches for its ID.
            normalize(json_setting_id(rest).unwrap_or(rest))
        };
        Self { modified, text }
    }

    /// Nothing to search for: the page shows every setting.
    pub fn is_empty(&self) -> bool {
        !self.modified && self.text.is_empty()
    }
}

/// `parseSettingFromJSON`: the ID of the first `"<id>": `, letters and dots.
fn json_setting_id(text: &str) -> Option<&str> {
    let mut rest = text;
    while let Some(open) = rest.find('"') {
        let after = &rest[open + 1..];
        let end = after
            .find(|c: char| !(c.is_ascii_alphabetic() || c == '.'))
            .unwrap_or(after.len());
        if end > 0 && after[end..].starts_with("\": ") {
            return Some(&after[..end]);
        }
        rest = after;
    }
    None
}

/// `LocalSearchProvider`'s filter: quotes and colons as spaces, each double
/// space as one, trimmed.
fn normalize(text: &str) -> String {
    text.replace(['"', ':'], " ").replace("  ", " ").trim().to_owned()
}

/// The settings `query` finds among `items` (listed in table-of-contents
/// order), in VS Code's order; with `@modified`, only those `is_configured`.
pub fn search(
    query: &Query,
    items: &'static [SettingItem],
    values: &Values,
    is_configured: impl Fn(&str) -> bool,
) -> Vec<&'static SettingItem> {
    let mut found: Vec<(usize, Match)> = if query.text.is_empty() {
        // Filters alone: every setting, in order.
        (0..items.len()).map(|ix| (ix, Match::default())).collect()
    } else {
        let words = words(&query.text);
        let matches: Vec<(usize, Match)> = items
            .iter()
            .enumerate()
            .filter_map(|(ix, item)| {
                let found = Match::of(&query.text, &words, item, values);
                (found.match_type != 0).then_some((ix, found))
            })
            .collect();
        let best = matches
            .iter()
            .map(|(_, found)| found.match_type & KEY_MATCH_TYPES)
            .max()
            .unwrap_or(0);
        let mut kept: Vec<(usize, Match)> = matches
            .into_iter()
            .filter(|(_, found)| {
                found.match_type & best != 0
                    || found.match_type & ALWAYS_KEPT != 0
                    || found.match_type == EXACT
            })
            .collect();
        // `SearchResultModel.sortResults`.
        kept.sort_by(|(a_ix, a), (b_ix, b)| {
            b.match_type.cmp(&a.match_type).then_with(|| {
                let by_words = a.match_type & (NON_CONTIGUOUS_WORDS_IN_LABEL | CONTIGUOUS_WORDS_IN_LABEL) != 0;
                let words = if by_words { b.key_match_score.cmp(&a.key_match_score) } else { std::cmp::Ordering::Equal };
                words.then(a_ix.cmp(b_ix))
            })
        });
        kept
    };
    if query.modified {
        found.retain(|(ix, _)| is_configured(items[*ix].id));
    }
    found.into_iter().map(|(ix, _)| &items[ix]).collect()
}

/// The words of the filter, each once, in order (`new Set(filter.split(" "))`).
fn words(text: &str) -> Vec<&str> {
    let mut words: Vec<&str> = Vec::new();
    for word in text.split(' ') {
        if !words.contains(&word) {
            words.push(word);
        }
    }
    words
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Match {
    match_type: u32,
    /// How many words matched the ID's words.
    key_match_score: usize,
}

impl Match {
    /// `SettingMatches._doFindMatchesInSetting`, and the exact match of
    /// `LocalSearchProvider.searchModel`.
    fn of(filter: &str, words: &[&str], item: &SettingItem, values: &Values) -> Self {
        let mut found = Match::default();
        let label = key_to_label(item.id);
        let in_label = |contiguous: bool| {
            words
                .iter()
                .filter(|word| matches_words(word, &label, contiguous))
                .count()
        };
        let matched = in_label(true);
        if matched == words.len() {
            found.match_type |= ALL_WORDS_IN_LABEL;
        } else if matched >= 2 {
            found.match_type |= CONTIGUOUS_WORDS_IN_LABEL;
            found.key_match_score = matched;
        }
        let (query_alnum, key_alnum) = (alnum(filter), alnum(item.id));
        if contiguous_substring(&query_alnum, &key_alnum) {
            found.match_type |= CONTIGUOUS_QUERY_IN_ID;
        }
        if found.match_type == 0 {
            let matched = in_label(false);
            if matched >= 2 || (matched == 1 && words.len() == 1) {
                found.match_type |= NON_CONTIGUOUS_WORDS_IN_LABEL;
                found.key_match_score = matched;
            } else if subsequence(&query_alnum, &key_alnum) {
                found.match_type |= NON_CONTIGUOUS_QUERY_IN_ID;
            }
        }
        // Weakly matched on the ID, the description and values may match.
        if found.match_type < CONTIGUOUS_WORDS_IN_LABEL {
            let lines: Vec<String> = item.description.lines().map(str::to_lowercase).collect();
            let in_description = words
                .iter()
                .all(|word| lines.iter().any(|line| contiguous_substring(&word.to_lowercase(), line)));
            if in_description {
                found.match_type |= DESCRIPTION_OR_VALUE;
            }
            let all_in = |value: &str| {
                let value = value.to_lowercase();
                words.iter().all(|word| contiguous_substring(&word.to_lowercase(), &value))
            };
            let in_values = match item.kind {
                Kind::Enum(options) => options.iter().any(|(option, _)| all_in(option)),
                // A text setting's value in effect.
                Kind::Text => item.value(values).as_str().is_some_and(all_in),
                Kind::Bool => false,
            };
            if in_values {
                found.match_type |= DESCRIPTION_OR_VALUE;
            }
        }
        if found.match_type != 0 && filter.eq_ignore_ascii_case(item.id) {
            found.match_type = EXACT;
        }
        found
    }
}

/// `_keyToLabel`: `git.enableSmartCommit` as `git enable smart commit`.
pub fn key_to_label(key: &str) -> String {
    let chars: Vec<char> = key.chars().map(|c| if matches!(c, '-' | '.' | '_') { ' ' } else { c }).collect();
    let mut label = String::new();
    for (ix, &c) in chars.iter().enumerate() {
        if let Some(&before) = ix.checked_sub(1).and_then(|before| chars.get(before)) {
            let breaks = (before.is_ascii_lowercase() && c.is_ascii_uppercase())
                || (before.is_ascii_alphabetic() && c.is_ascii_digit())
                || (before.is_ascii_digit() && c.is_ascii_alphabetic());
            if breaks {
                label.push(' ');
            }
        }
        label.push(c);
    }
    label.to_lowercase()
}

/// `_toAlphaNumeric`: letters and digits of any script only.
fn alnum(text: &str) -> String {
    text.chars().filter(|c| c.is_alphanumeric()).collect()
}

/// `matchesContiguousSubString`, ignoring case: an empty `word` matches.
fn contiguous_substring(word: &str, target: &str) -> bool {
    word.chars().count() <= target.chars().count() && target.to_lowercase().contains(&word.to_lowercase())
}

/// `matchesSubString`: the characters of `word` in order, ignoring case; an
/// empty `word` does not count as a match.
fn subsequence(word: &str, target: &str) -> bool {
    if word.is_empty() || word.chars().count() > target.chars().count() {
        return false;
    }
    let mut target = target.chars().flat_map(char::to_lowercase);
    word.chars()
        .flat_map(char::to_lowercase)
        .all(|wanted| target.any(|got| got == wanted))
}

/// The separators of written text, `filters.ts`'s `wordSeparators`.
fn is_separator(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r') || "()[]{}<>`'\"-/;:,.?!".contains(c)
}

/// Two characters match when equal or both separators.
fn characters_match(a: char, b: char) -> bool {
    a == b || (is_separator(a) && is_separator(b))
}

/// The next place from `start` a word of `target` begins: a separator, or
/// what follows one (`nextWord`).
fn next_word(target: &[char], start: usize) -> usize {
    (start..target.len())
        .find(|&ix| is_separator(target[ix]) || (ix > 0 && is_separator(target[ix - 1])))
        .unwrap_or(target.len())
}

/// `matchesWords`: `word` from the start of one of `target`'s words on,
/// ignoring case; not contiguous, a mismatch may jump to a later word's
/// start. An empty word matches nothing.
fn matches_words(word: &str, target: &str, contiguous: bool) -> bool {
    let word: Vec<char> = word.to_lowercase().chars().collect();
    let target: Vec<char> = target.to_lowercase().chars().collect();
    if word.is_empty() || target.is_empty() {
        return false;
    }
    let mut start = 0;
    while start < target.len() {
        if words_from(&word, &target, 0, start, contiguous) {
            return true;
        }
        start = next_word(&target, start + 1);
    }
    false
}

fn words_from(word: &[char], target: &[char], i: usize, j: usize, contiguous: bool) -> bool {
    if i == word.len() {
        return true;
    }
    if j == target.len() || !characters_match(word[i], target[j]) {
        return false;
    }
    if words_from(word, target, i + 1, j + 1, contiguous) {
        return true;
    }
    if contiguous {
        return false;
    }
    let mut next = j + 1;
    loop {
        next = next_word(target, next);
        if next >= target.len() {
            return false;
        }
        if words_from(word, target, i + 1, next, contiguous) {
            return true;
        }
        next += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::SETTINGS;

    /// The IDs `typed` finds among Whit's settings, with `configured` in the
    /// file.
    fn found(typed: &str, configured: &[&str]) -> Vec<&'static str> {
        search(&Query::parse(typed), SETTINGS, &Values::default(), |id| configured.contains(&id))
            .into_iter()
            .map(|item| item.id)
            .collect()
    }

    #[test]
    fn a_key_as_words() {
        assert_eq!(key_to_label("git.enableSmartCommit"), "git enable smart commit");
        assert_eq!(key_to_label("workbench.activityBar.location"), "workbench activity bar location");
        assert_eq!(key_to_label("a1b-c_d"), "a 1 b c d");
    }

    #[test]
    fn words_start_at_word_starts() {
        // `.` meets a space: both are separators.
        assert!(matches_words("git.enable", "git enable smart commit", true));
        // From the start of a later word.
        assert!(matches_words("smart", "git enable smart commit", true));
        // Never from inside a word.
        assert!(!matches_words("mart", "git enable smart commit", true));
        // Not contiguous, a mismatch jumps to a later word's start.
        assert!(matches_words("gsc", "git enable smart commit", false));
        assert!(!matches_words("gsc", "git enable smart commit", true));
        assert!(!matches_words("gxc", "git enable smart commit", false));
    }

    #[test]
    fn a_query_as_vs_code_reads_it() {
        assert_eq!(Query::parse("  sync @modified "), Query { modified: true, text: "sync".into() });
        assert_eq!(Query::parse("\"git.confirmSync\": false"), Query { modified: false, text: "git.confirmSync".into() });
        // `›` as a space leaves three, and each pair of spaces becomes one
        // once: two stay, an empty word between them, as in VS Code.
        assert_eq!(Query::parse("Git › Blame"), Query { modified: false, text: "Git  Blame".into() });
        assert!(Query::parse("  ").is_empty());
        assert!(Query::parse("@").is_empty());
        assert!(!Query::parse("@modified").is_empty());
    }

    // Each scenario's results among Whit's fifteen settings. VS Code 1.117
    // searches its own thousands with the same rules, so its lists hold
    // other settings too; the tiers decide alike when one of these is the
    // best match.

    #[test]
    fn words_of_the_id() {
        assert_eq!(found("smart", &[]), ["git.enableSmartCommit", "git.suggestSmartCommit"]);
        assert_eq!(found("smartcommit", &[]), ["git.enableSmartCommit", "git.suggestSmartCommit"]);
        assert_eq!(found("git.confirm", &[]), ["git.confirmSync"]);
    }

    #[test]
    fn the_exact_id_comes_first_and_alone() {
        assert_eq!(found("git.enableSmartCommit", &[]), ["git.enableSmartCommit"]);
        assert_eq!(found("GIT.ENABLESMARTCOMMIT", &[]), ["git.enableSmartCommit"]);
        assert_eq!(found("\"git.confirmSync\": false", &[]), ["git.confirmSync"]);
    }

    #[test]
    fn a_prefix_of_ids() {
        assert_eq!(
            found("git.blame", &[]),
            [
                "git.blame.editorDecoration.disableHover",
                "git.blame.editorDecoration.enabled",
                "git.blame.editorDecoration.template",
                "git.blame.ignoreWhitespace",
                "git.blame.statusBarItem.enabled",
                "git.blame.statusBarItem.template",
            ]
        );
    }

    #[test]
    fn descriptions_and_values() {
        // 「提交」 is in the smart commit descriptions and in the templates'
        // variables (提交哈希, 提交消息的第一行).
        assert_eq!(
            found("提交", &[]),
            [
                "git.blame.editorDecoration.template",
                "git.blame.statusBarItem.template",
                "git.enableSmartCommit",
                "git.suggestSmartCommit",
            ]
        );
        // An enum value; and, the best match on any ID being a scattered
        // subsequence (h-i-d…unchange-d-r-e-gio-n-s), that one too.
        assert_eq!(
            found("hidden", &[]),
            ["workbench.activityBar.location", "diffEditor.hideUnchangedRegions.enabled"]
        );
        // A text setting's value.
        assert_eq!(
            found("authorDateAgo", &[]),
            ["git.blame.editorDecoration.template", "git.blame.statusBarItem.template"]
        );
    }

    #[test]
    fn only_the_best_tier_stays() {
        // Jumping between the starts of git, smart, commit outranks being a
        // scattered subsequence of the ID, as git.confirmSync only is.
        assert_eq!(found("gsc", &[]), ["git.enableSmartCommit", "git.suggestSmartCommit"]);
    }

    #[test]
    fn one_tier_in_table_order() {
        // In the ID of all but two: one tier, in table order. The status
        // bar template's ID has no `o`; its description and value do (the
        // variable `authorDateAgo`), a lower tier, so it comes last; the
        // status bar item's switch has none anywhere.
        assert_eq!(
            found("o", &[]),
            [
                "diffEditor.hideUnchangedRegions.enabled",
                "diffEditor.ignoreTrimWhitespace",
                "diffEditor.renderSideBySide",
                "diffEditor.useInlineViewWhenSpaceIsLimited",
                "workbench.activityBar.location",
                "workbench.editor.enablePreview",
                "git.blame.editorDecoration.disableHover",
                "git.blame.editorDecoration.enabled",
                "git.blame.editorDecoration.template",
                "git.blame.ignoreWhitespace",
                "git.confirmSync",
                "git.enableSmartCommit",
                "git.suggestSmartCommit",
                "markdown.defaultView",
                "git.blame.statusBarItem.template",
            ]
        );
    }

    #[test]
    fn nothing_found() {
        assert!(found("zzz", &[]).is_empty());
        // VS Code's own `editor.fontSize` would leave these weak matches
        // out; among Whit's settings they are the best there is.
        assert_eq!(
            found("font", &[]),
            ["diffEditor.ignoreTrimWhitespace", "diffEditor.useInlineViewWhenSpaceIsLimited"]
        );
    }

    #[test]
    fn modified_alone_or_with_words() {
        let configured = ["git.confirmSync", "workbench.activityBar.location"];
        assert_eq!(found("@modified", &configured), ["workbench.activityBar.location", "git.confirmSync"]);
        assert_eq!(found("sync @modified", &configured), ["git.confirmSync"]);
        assert!(found("@modified git", &[]).is_empty());
    }
}
