//! Who last changed each line of a file as HEAD has it, and the HEAD and index
//! versions the editor's text is compared with to find the lines that are not
//! committed yet. VS Code's git extension works the same way: it blames the
//! committed version once per commit and maps the editor's lines onto it
//! (`extensions/git`, `blame2` and `_updateTextEditorBlameInformation`).
//! Parsing `--incremental` output follows Zed's `crates/git/src/blame.rs`;
//! this is a rewrite.
use std::{
    collections::HashMap,
    io::Write,
    path::Path,
    process::Stdio,
    sync::Arc,
};

use super::{GitError, finish, git_command, spawn_failed};

/// A commit as blame reports it: enough for the line-end text and the status
/// bar without another git call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlameCommit {
    pub hash: String,
    pub author_name: String,
    pub author_email: String,
    /// Seconds since the epoch.
    pub author_time: i64,
    /// The first line of the message.
    pub summary: String,
}

/// Consecutive lines of the blamed version that one commit last changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Hunk {
    /// The first line, counted from 0.
    start: u32,
    len: u32,
    commit: usize,
}

/// The blame of one file at one commit.
#[derive(Clone, Debug, Default)]
pub struct Blame {
    /// Sorted by `start`, not overlapping.
    hunks: Vec<Hunk>,
    commits: Vec<Arc<BlameCommit>>,
}

impl Blame {
    /// The commit that last changed `line` (from 0) of the blamed version.
    pub fn at(&self, line: u32) -> Option<&Arc<BlameCommit>> {
        let ix = self.hunks.partition_point(|hunk| hunk.start <= line);
        let hunk = self.hunks.get(ix.checked_sub(1)?)?;
        (line < hunk.start + hunk.len).then(|| &self.commits[hunk.commit])
    }
}

/// Blames `path` (relative to `root`) as it is in `commit`. `-w` leaves out
/// commits that only changed whitespace. Text conversion programs come from
/// repository configuration and are not run.
pub fn blame(
    root: &Path,
    commit: &str,
    path: &str,
    ignore_whitespace: bool,
) -> Result<Blame, GitError> {
    let mut command = git_command(root);
    command.args(["blame", "--root", "--incremental", "--no-textconv"]);
    if ignore_whitespace {
        command.arg("-w");
    }
    command.args([commit, "--", path]);
    let output = super::run(&mut command, &[0])?;
    Ok(parse_incremental(&String::from_utf8_lossy(&output)))
}

/// Parses `git blame --incremental`: each group opens with
/// `<hash> <source line> <result line> <count>`, then the commit's headers
/// the first time it appears, and ends with `filename`.
fn parse_incremental(output: &str) -> Blame {
    let mut blame = Blame::default();
    let mut by_hash: HashMap<String, usize> = HashMap::new();
    let mut pending: Vec<BlameCommit> = Vec::new();
    let mut current: Option<(usize, bool)> = None;
    for line in output.lines() {
        if let Some((ix, new)) = current {
            let (key, value) = line.split_once(' ').unwrap_or((line, ""));
            if new {
                let commit = &mut pending[ix];
                match key {
                    "author" => commit.author_name = value.to_owned(),
                    "author-mail" => {
                        commit.author_email = value
                            .trim_start_matches('<')
                            .trim_end_matches('>')
                            .to_owned();
                    }
                    "author-time" => commit.author_time = value.parse().unwrap_or(0),
                    "summary" => commit.summary = value.to_owned(),
                    _ => {}
                }
            }
            if key == "filename" {
                current = None;
            }
            continue;
        }
        let mut fields = line.split(' ');
        let (Some(hash), Some(_), Some(result), Some(count)) =
            (fields.next(), fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        let (Ok(result), Ok(count)) = (result.parse::<u32>(), count.parse::<u32>()) else {
            continue;
        };
        let (ix, new) = match by_hash.get(hash) {
            Some(&ix) => (ix, false),
            None => {
                let ix = pending.len();
                pending.push(BlameCommit {
                    hash: hash.to_owned(),
                    author_name: String::new(),
                    author_email: String::new(),
                    author_time: 0,
                    summary: String::new(),
                });
                by_hash.insert(hash.to_owned(), ix);
                (ix, true)
            }
        };
        blame.hunks.push(Hunk {
            start: result.saturating_sub(1),
            len: count,
            commit: ix,
        });
        current = Some((ix, new));
    }
    blame.hunks.sort_by_key(|hunk| hunk.start);
    blame.commits = pending.into_iter().map(Arc::new).collect();
    blame
}

/// The file's bytes in `commit` and in the index, `None` where it is not.
pub struct Revisions {
    pub head: Option<Vec<u8>>,
    pub index: Option<Vec<u8>>,
}

/// Reads both versions with one `git cat-file --batch`.
pub fn revisions(root: &Path, commit: &str, path: &str) -> Result<Revisions, GitError> {
    let mut command = git_command(root);
    command
        .args(["cat-file", "--batch"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().map_err(spawn_failed)?;
    let request = format!("{commit}:{path}\n:{path}\n");
    child
        .stdin
        .take()
        .expect("piped stdin")
        .write_all(request.as_bytes())
        .map_err(GitError::Io)?;
    let output = child.wait_with_output().map_err(GitError::Io)?;
    let output = finish(&command, output, &[0])?;
    let mut objects = parse_batch(&output).into_iter();
    Ok(Revisions {
        head: objects.next().flatten(),
        index: objects.next().flatten(),
    })
}

/// Splits `cat-file --batch` output into its objects: `<oid> <type> <size>`,
/// the content and a newline, or `<name> missing`.
fn parse_batch(output: &[u8]) -> Vec<Option<Vec<u8>>> {
    let mut objects = Vec::new();
    let mut rest = output;
    while let Some(end) = rest.iter().position(|&byte| byte == b'\n') {
        let header = String::from_utf8_lossy(&rest[..end]);
        rest = &rest[end + 1..];
        // A missing object's header ends in `missing`, which is no size.
        let size = header
            .rsplit(' ')
            .next()
            .and_then(|size| size.parse::<usize>().ok());
        match size {
            Some(size) if size <= rest.len() => {
                objects.push(Some(rest[..size].to_vec()));
                // The content is followed by a newline of its own.
                rest = rest.get(size + 1..).unwrap_or_default();
            }
            _ => objects.push(None),
        }
    }
    objects
}

#[cfg(test)]
mod tests {
    use super::super::fixtures::{commit_all, git, git_output, new_repository, write};
    use super::*;

    fn head(path: &Path) -> String {
        git_output(path, &["rev-parse", "HEAD"]).trim().to_owned()
    }

    fn commit(path: &Path, message: &str) {
        git(path, &["add", "--all"]);
        git(path, &["commit", "--quiet", "--message", message]);
    }

    #[test]
    fn each_line_belongs_to_the_commit_that_last_changed_it() {
        let repository = new_repository();
        let path = repository.path();
        write(path, "a.txt", "one\ntwo\nthree\n");
        commit(path, "first");
        let first = head(path);
        write(path, "a.txt", "one\nTWO\nthree\nfour\n");
        commit(path, "second\n\nbody");
        let second = head(path);

        let blame = blame(path, &second, "a.txt", false).expect("blame");
        let hashes: Vec<_> = (0..4)
            .map(|line| blame.at(line).map(|commit| commit.hash.clone()))
            .collect();
        assert_eq!(
            hashes,
            [
                Some(first.clone()),
                Some(second.clone()),
                Some(first.clone()),
                Some(second.clone())
            ]
        );
        assert_eq!(blame.at(4), None);
        let latest = blame.at(1).expect("line 2");
        assert_eq!(latest.summary, "second");
        assert_eq!(latest.author_name, "Test");
        assert_eq!(latest.author_email, "test@example.com");
        assert!(latest.author_time > 0);
        // A commit's headers are given once; later groups share them.
        assert!(Arc::ptr_eq(blame.at(1).unwrap(), blame.at(3).unwrap()));
    }

    #[test]
    fn ignoring_whitespace_skips_an_indentation_commit() {
        let repository = new_repository();
        let path = repository.path();
        write(path, "a.rs", "fn a() {\nx();\n}\n");
        commit(path, "content");
        let content = head(path);
        write(path, "a.rs", "fn a() {\n    x();\n}\n");
        commit(path, "indent");
        let indent = head(path);

        let plain = blame(path, &indent, "a.rs", false).expect("blame");
        assert_eq!(plain.at(1).unwrap().hash, indent);
        let ignoring = blame(path, &indent, "a.rs", true).expect("blame");
        assert_eq!(ignoring.at(1).unwrap().hash, content);
    }

    #[test]
    fn revisions_read_head_and_index() {
        let repository = new_repository();
        let path = repository.path();
        write(path, "dir name/a b.txt", "head\r\nline\r\n");
        commit_all(path);
        write(path, "dir name/a b.txt", "staged\n");
        git(path, &["add", "--all"]);
        write(path, "dir name/a b.txt", "working\n");
        let both = revisions(path, &head(path), "dir name/a b.txt").expect("revisions");
        // Bytes as git stores them; the editor's normalization is applied later.
        assert_eq!(both.head.as_deref(), Some(&b"head\r\nline\r\n"[..]));
        assert_eq!(both.index.as_deref(), Some(&b"staged\n"[..]));

        write(path, "new.txt", "new\n");
        git(path, &["add", "new.txt"]);
        let only_index = revisions(path, &head(path), "new.txt").expect("revisions");
        assert_eq!(only_index.head, None);
        assert_eq!(only_index.index.as_deref(), Some(&b"new\n"[..]));
    }

    #[test]
    fn empty_and_binary_contents_keep_their_bytes() {
        let output = b"aaa blob 0\n\nbbb blob 3\na\0b\nc:x missing\n";
        assert_eq!(
            parse_batch(output),
            [Some(Vec::new()), Some(b"a\0b".to_vec()), None]
        );
    }
}
