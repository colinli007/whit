//! Reading stored file versions by name, such as `HEAD:a.png` or `:a.png`
//! (the index), as VS Code's git extension reads them for its `git:` URIs.
use std::{io::Write, path::Path, process::Stdio, time::Instant};

use super::{GitError, finish, git_command, spawn_failed};

/// The bytes of each named object, `None` where it does not exist, read with
/// one `git cat-file --batch`.
pub fn objects(root: &Path, names: &[String]) -> Result<Vec<Option<Vec<u8>>>, GitError> {
    let mut command = git_command(root);
    command
        .args(["cat-file", "--batch"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let started = Instant::now();
    let mut child = command.spawn().map_err(spawn_failed)?;
    let request: String = names.iter().map(|name| format!("{name}\n")).collect();
    child
        .stdin
        .take()
        .expect("piped stdin")
        .write_all(request.as_bytes())
        .map_err(GitError::Io)?;
    let output = child.wait_with_output().map_err(GitError::Io)?;
    let output = finish(&command, output, &[0], started)?;
    let mut objects = parse_batch(&output);
    objects.resize(names.len(), None);
    Ok(objects)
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
    use super::super::fixtures::{commit_all, git, new_repository, write};
    use super::*;

    #[test]
    fn reads_head_and_index_versions_by_name() {
        let repository = new_repository();
        let path = repository.path();
        write(path, "dir name/a.png", [0u8, 1, 2]);
        commit_all(path);
        write(path, "dir name/a.png", [0u8, 3]);
        git(path, &["add", "--all"]);
        let names = ["HEAD:dir name/a.png", ":dir name/a.png", "HEAD:gone.png"].map(String::from);
        assert_eq!(
            objects(path, &names).expect("objects"),
            [Some(vec![0, 1, 2]), Some(vec![0, 3]), None]
        );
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
