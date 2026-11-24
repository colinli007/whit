//! One commit, read whole: its details for the blame hover, and its changes for
//! the commit tab, the way VS Code's `git.viewCommit` diffs a commit against
//! its first parent.
use std::{path::Path, sync::Arc};

use gpui_kit::component::diff::DiffFile;

use super::{
    GitError, git_command,
    read::{DIFF_ARGS, EMPTY_TREE},
    run,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Person {
    pub name: String,
    pub email: String,
}

/// What `git diff --shortstat` counts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ShortStat {
    pub files: u32,
    pub insertions: u32,
    pub deletions: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommitDetails {
    pub hash: String,
    /// Empty for a root commit.
    pub parents: Vec<String>,
    pub author: Person,
    /// Seconds since the epoch.
    pub author_time: i64,
    /// From the message's `Co-authored-by` trailers.
    pub co_authors: Vec<Person>,
    /// The whole message, without trailing blank lines.
    pub message: String,
    /// Against the first parent, or the empty tree for a root commit.
    pub stat: ShortStat,
}

impl CommitDetails {
    /// The first line of the message.
    pub fn subject(&self) -> &str {
        self.message.lines().next().unwrap_or_default()
    }
}

const FIELD: char = '\0';
const TRAILER: char = '\u{1}';

pub fn commit_details(root: &Path, hash: &str) -> Result<CommitDetails, GitError> {
    let output = run(
        git_command(root).args([
            "log",
            "-1",
            "--format=%H%x00%P%x00%an%x00%ae%x00%at%x00\
             %(trailers:key=Co-authored-by,valueonly,separator=%x01)%x00%B%x00",
            "--shortstat",
            // A merge's numbers against its first parent, as its commit tab shows.
            "--diff-merges=first-parent",
            hash,
            "--",
        ]),
        &[0],
    )?;
    parse_details(&String::from_utf8_lossy(&output))
        .ok_or_else(|| GitError::Parse(format!("unexpected `git log` output for {hash}")))
}

fn parse_details(output: &str) -> Option<CommitDetails> {
    let mut fields = output.split(FIELD);
    let hash = fields.next()?.to_owned();
    let parents = fields.next()?.split_whitespace().map(str::to_owned).collect();
    let author = Person {
        name: fields.next()?.to_owned(),
        email: fields.next()?.to_owned(),
    };
    let author_time = fields.next()?.parse().ok()?;
    let co_authors = fields
        .next()?
        .split(TRAILER)
        .filter_map(parse_person)
        .collect();
    let message = fields.next()?.trim_end().to_owned();
    let stat = parse_shortstat(fields.next().unwrap_or_default());
    Some(CommitDetails {
        hash,
        parents,
        author,
        author_time,
        co_authors,
        message,
        stat,
    })
}

/// `Name <email>`, or a bare name.
fn parse_person(value: &str) -> Option<Person> {
    let value = value.trim();
    if value.is_empty() {
        return None;
    }
    Some(match value.split_once('<') {
        Some((name, email)) => Person {
            name: name.trim().to_owned(),
            email: email.trim_end_matches('>').trim().to_owned(),
        },
        None => Person {
            name: value.to_owned(),
            email: String::new(),
        },
    })
}

/// ` 2 files changed, 3 insertions(+), 6 deletions(-)`; git leaves out a
/// count that is zero, except for a change of binary files only.
fn parse_shortstat(output: &str) -> ShortStat {
    let mut stat = ShortStat::default();
    for part in output.trim().split(", ") {
        let Some((count, what)) = part.split_once(' ') else {
            continue;
        };
        let Ok(count) = count.parse() else {
            continue;
        };
        if what.starts_with("file") {
            stat.files = count;
        } else if what.starts_with("insertion") {
            stat.insertions = count;
        } else if what.starts_with("deletion") {
            stat.deletions = count;
        }
    }
    stat
}

/// A commit's changes, one file each.
pub struct CommitPatch {
    /// The text the files were parsed from.
    pub patch: Arc<str>,
    pub files: Vec<DiffFile>,
}

/// `hash` against `first_parent`, or against the empty tree for a root commit.
pub fn commit_patch(
    root: &Path,
    hash: &str,
    first_parent: Option<&str>,
) -> Result<CommitPatch, GitError> {
    let base = first_parent.unwrap_or(EMPTY_TREE);
    let output = run(
        git_command(root)
            .args(["diff", base, hash])
            .args(DIFF_ARGS)
            .arg("--"),
        &[0],
    )?;
    let patch: Arc<str> = String::from_utf8_lossy(&output).into();
    let files = if patch.is_empty() {
        Vec::new()
    } else {
        DiffFile::parse(&patch).map_err(|error| GitError::Parse(error.to_string()))?
    };
    Ok(CommitPatch { patch, files })
}

#[cfg(test)]
mod tests {
    use super::super::fixtures::{git, git_output, new_repository, write};
    use super::*;
    use gpui_kit::component::diff::DiffFileStatus;

    fn commit(path: &Path, message: &str) -> String {
        git(path, &["add", "--all"]);
        git(path, &["commit", "--quiet", "--message", message]);
        git_output(path, &["rev-parse", "HEAD"]).trim().to_owned()
    }

    #[test]
    fn details_carry_co_authors_and_counts() {
        let repository = new_repository();
        let path = repository.path();
        write(path, "a.txt", "one\n");
        let first = commit(path, "first");
        write(path, "a.txt", "one\ntwo\nthree\n");
        write(path, "b.txt", "b\n");
        let second = commit(
            path,
            "Add lines\n\nMore words.\n\nCo-authored-by: Li Fei <li@example.com>\nCo-authored-by: Zhang <zhang@example.com>\n",
        );

        let details = commit_details(path, &second).expect("details");
        assert_eq!(details.hash, second);
        assert_eq!(details.parents, std::slice::from_ref(&first));
        assert_eq!(details.author.name, "Test");
        assert_eq!(details.author.email, "test@example.com");
        assert_eq!(details.subject(), "Add lines");
        assert!(details.message.starts_with("Add lines\n\nMore words."));
        assert_eq!(
            details.co_authors,
            [
                Person { name: "Li Fei".into(), email: "li@example.com".into() },
                Person { name: "Zhang".into(), email: "zhang@example.com".into() },
            ]
        );
        assert_eq!(
            details.stat,
            ShortStat { files: 2, insertions: 3, deletions: 0 }
        );

        let root = commit_details(path, &first).expect("details");
        assert!(root.parents.is_empty());
        assert!(root.co_authors.is_empty());
        assert_eq!(root.stat, ShortStat { files: 1, insertions: 1, deletions: 0 });
    }

    #[test]
    fn deletions_only_and_binary_only() {
        let repository = new_repository();
        let path = repository.path();
        write(path, "a.txt", "one\ntwo\n");
        write(path, "image.bin", b"\0\x01\x02".as_slice());
        commit(path, "first");
        write(path, "a.txt", "one\n");
        let deletion = commit(path, "delete");
        write(path, "image.bin", b"\0\x03\x04".as_slice());
        let binary = commit(path, "binary");

        assert_eq!(
            commit_details(path, &deletion).unwrap().stat,
            ShortStat { files: 1, insertions: 0, deletions: 1 }
        );
        assert_eq!(
            commit_details(path, &binary).unwrap().stat,
            ShortStat { files: 1, insertions: 0, deletions: 0 }
        );
    }

    #[test]
    fn patch_of_root_merge_and_rename_commits() {
        let repository = new_repository();
        let path = repository.path();
        write(path, "a.txt", "a\n");
        write(path, "old.txt", "same content\nfor the rename\n");
        let root = commit(path, "root");
        let root_patch = commit_patch(path, &root, None).expect("patch");
        let statuses: Vec<_> = root_patch.files.iter().map(DiffFile::status).collect();
        assert_eq!(statuses, [DiffFileStatus::Added, DiffFileStatus::Added]);

        git(path, &["mv", "old.txt", "new.txt"]);
        let rename = commit(path, "rename");
        let rename_patch = commit_patch(path, &rename, Some(&root)).expect("patch");
        assert!(rename_patch.patch.contains("rename from old.txt"));
        assert_eq!(rename_patch.files[0].status(), DiffFileStatus::Renamed);

        git(path, &["checkout", "--quiet", "-b", "feature", &root]);
        write(path, "feature.txt", "f\n");
        commit(path, "feature");
        git(path, &["checkout", "--quiet", "main"]);
        git(path, &["merge", "--quiet", "--no-ff", "--no-edit", "feature"]);
        let merge = git_output(path, &["rev-parse", "HEAD"]).trim().to_owned();
        let details = commit_details(path, &merge).expect("details");
        assert_eq!(details.parents.len(), 2);
        let merge_patch =
            commit_patch(path, &merge, details.parents.first().map(String::as_str))
                .expect("patch");
        // Against the first parent only: what the merge brought into main.
        assert_eq!(merge_patch.files.len(), 1);
        assert!(merge_patch.patch.contains("feature.txt"));
        assert_eq!(details.stat.files, 1);
    }
}
