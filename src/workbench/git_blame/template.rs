//! The blame text of the line end and the status bar, from the templates
//! `git.blame.editorDecoration.template` and `git.blame.statusBarItem.template`,
//! as VS Code's `formatBlameInformationMessage` fills them.
use crate::git::BlameCommit;
use crate::workbench::relative_time::{local_time, relative_time};

/// VS Code's `_subjectMaxLength`.
const SUBJECT_MAX_CHARS: usize = 50;
/// `git.commitShortHashLength`'s default; Whit has no such setting.
const SHORT_HASH_LEN: usize = 7;

pub(crate) fn short_hash(hash: &str) -> &str {
    hash.get(..SHORT_HASH_LEN).unwrap_or(hash)
}

/// Fills `${name}` from `commit`; a name it does not know stays as written.
pub(crate) fn format(template: &str, commit: &BlameCommit, now: i64) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(start) = rest.find("${") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        // The name has at least one character, as in VS Code's `/\$\{(.+?)\}/`:
        // the closing brace is looked for after the first one.
        let first = after.chars().next().map_or(0, char::len_utf8);
        let close = (first > 0)
            .then(|| after[first..].find('}'))
            .flatten()
            .map(|end| first + end);
        match close {
            Some(end) => {
                let name = &after[..end];
                match value(name, commit, now) {
                    Some(value) => out.push_str(&value),
                    None => out.push_str(&rest[start..start + 2 + end + 1]),
                }
                rest = &after[end + 1..];
            }
            None => {
                out.push_str(&rest[start..]);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}

fn value(name: &str, commit: &BlameCommit, now: i64) -> Option<String> {
    Some(match name {
        "hash" => commit.hash.clone(),
        "hashShort" => short_hash(&commit.hash).to_owned(),
        "subject" => truncate(&commit.summary, SUBJECT_MAX_CHARS),
        "authorName" => commit.author_name.clone(),
        "authorEmail" => commit.author_email.clone(),
        "authorDate" => local_time(commit.author_time).short(),
        "authorDateAgo" => relative_time(commit.author_time, now),
        _ => return None,
    })
}

/// The first `max` characters and `…` when there are more.
fn truncate(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: i64 = 24 * 60 * 60;

    fn commit(summary: &str) -> BlameCommit {
        BlameCommit {
            hash: "945f4be3d0123456789abcdef0123456789abcde".into(),
            author_name: "李飞".into(),
            author_email: "li@example.com".into(),
            author_time: 1_700_000_000,
            summary: summary.into(),
        }
    }

    #[test]
    fn default_templates() {
        let now = 1_700_000_000 + 4 * DAY;
        let commit = commit("数字人和声音");
        assert_eq!(
            format("${subject}, ${authorName} (${authorDateAgo})", &commit, now),
            "数字人和声音, 李飞 (4 天前)"
        );
        assert_eq!(
            format("${authorName} (${authorDateAgo})", &commit, now),
            "李飞 (4 天前)"
        );
    }

    #[test]
    fn every_variable() {
        let commit = commit("s");
        let now = commit.author_time;
        assert_eq!(
            format("${authorName} [${authorDateAgo}] • ${subject}", &commit, now),
            "李飞 [刚刚] • s"
        );
        assert_eq!(
            format("${hashShort} ${hash} ${authorEmail}", &commit, now),
            "945f4be 945f4be3d0123456789abcdef0123456789abcde li@example.com"
        );
        assert_eq!(
            format("${authorDate}", &commit, now),
            local_time(commit.author_time).short()
        );
    }

    #[test]
    fn unknown_and_unfinished_variables_stay() {
        let commit = commit("s");
        let now = commit.author_time;
        assert_eq!(format("${authorName} ${foo}", &commit, now), "李飞 ${foo}");
        assert_eq!(format("${} ${authorName", &commit, now), "${} ${authorName");
        assert_eq!(format("${中文}${authorName}", &commit, now), "${中文}李飞");
    }

    #[test]
    fn a_long_subject_is_cut_by_characters() {
        let long = "提".repeat(30) + &"x".repeat(30);
        let text = format("${subject}", &commit(&long), 0);
        assert_eq!(text.chars().count(), 51);
        assert_eq!(text, "提".repeat(30) + &"x".repeat(20) + "…");
        let exact = "y".repeat(50);
        assert_eq!(format("${subject}", &commit(&exact), 0), exact);
    }
}
