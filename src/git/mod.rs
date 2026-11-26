//! Runs the local `git`. Reading lives in [`read`], changes to the repository
//! in [`write`]; every command is built here so they share the same
//! environment and error classification.
mod blame;
mod branches;
mod commits;
mod objects;
mod read;
mod refs;
mod write;

use std::{
    fmt, io,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
};

pub use blame::{Blame, BlameCommit, blame, revisions};
pub use objects::objects;
pub use commits::{CommitDetails, CommitPatch, Person, commit_details, commit_patch};
pub use branches::{
    checkout, checkout_detached, checkout_tracking, create_branch, delete_branch,
    delete_remote_branch, discard_everything, merge, merge_abort, rebase, rebase_abort,
    rebase_continue, rename_branch, stash_all, stash_pop,
};
pub use read::{
    BranchStatus, ChangeGroup, ChangedFile, Head, InProgress, Remote, Snapshot, StatusLetter,
    head_commit, load_snapshot, remotes, trimmed, unchanged,
};
pub use refs::{RefKind, Reference, list_references, sanitize_branch_name};
pub use write::{
    CommitOptions, commit, commit_in_editor, discard, fetch, ignore, publish, pull, push, stage,
    stage_all, unstage,
};

#[derive(Debug)]
pub enum GitError {
    GitNotFound,
    NotARepository,
    CommandFailed {
        command: String,
        stderr: String,
    },
    Io(io::Error),
    /// Git produced a patch the diff parser does not understand.
    Parse(String),
    /// Publishing needs a remote and the repository has none.
    NoRemote,
    /// A checkout would overwrite local changes.
    DirtyWorkTree,
    /// `branch -d` refused a branch whose commits are not merged anywhere.
    BranchNotFullyMerged,
    /// A merge, rebase or stash pop stopped with unmerged paths.
    Conflict,
    /// The commit editor was closed with no message.
    EmptyCommitMessage,
}

impl fmt::Display for GitError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GitError::GitNotFound => write!(formatter, "找不到 git 命令，请先安装 git"),
            GitError::NotARepository => write!(formatter, "该文件夹不是 git 仓库"),
            GitError::CommandFailed { command, stderr } => {
                write!(formatter, "执行 {command} 失败：{}", stderr.trim())
            }
            GitError::Io(error) => write!(formatter, "执行 git 时出错：{error}"),
            GitError::Parse(error) => write!(formatter, "解析 diff 失败：{error}"),
            GitError::NoRemote => write!(formatter, "仓库未配置任何要发布到的远程仓库。"),
            GitError::DirtyWorkTree => write!(formatter, "签出会覆盖本地更改。"),
            GitError::BranchNotFullyMerged => write!(formatter, "分支未被完全合并。"),
            GitError::Conflict => {
                write!(formatter, "存在合并冲突。请先解决这些问题，然后再提交更改。")
            }
            GitError::EmptyCommitMessage => write!(formatter, "由于提交消息为空，已取消提交操作。"),
        }
    }
}

impl std::error::Error for GitError {}

impl GitError {
    /// Whether git stopped because it needed credentials it could not ask for.
    pub fn needs_authentication(&self) -> bool {
        const SIGNS: &[&str] = &[
            "terminal prompts disabled",
            "could not read Username",
            "could not read Password",
            "Authentication failed",
            "Permission denied (publickey",
            "Host key verification failed",
        ];
        matches!(self, GitError::CommandFailed { stderr, .. }
            if SIGNS.iter().any(|sign| stderr.contains(sign)))
    }
}

/// Returns the working tree root of the repository containing `folder`.
pub fn repository_root(folder: &Path) -> Result<PathBuf, GitError> {
    let output = run(
        git_command(folder).args(["rev-parse", "--show-toplevel"]),
        &[0],
    )?;
    let root = String::from_utf8_lossy(&output);
    Ok(PathBuf::from(root.trim_end_matches('\n')))
}

/// Git's folders for the repository at `root`: its own, and the one a
/// linked working tree shares with the main one, when they differ.
pub fn git_dirs(root: &Path) -> Result<Vec<PathBuf>, GitError> {
    let output = run(
        git_command(root).args([
            "rev-parse",
            "--path-format=absolute",
            "--git-dir",
            "--git-common-dir",
        ]),
        &[0],
    )?;
    let mut dirs: Vec<PathBuf> = String::from_utf8_lossy(&output)
        .lines()
        .map(PathBuf::from)
        .collect();
    dirs.dedup();
    Ok(dirs)
}

/// What every git command shares, whether it reads or writes.
fn base_command(directory: &Path) -> Command {
    let mut command = Command::new("git");
    command
        .current_dir(directory)
        .stdin(Stdio::null())
        // Error classification reads git's messages, so keep them untranslated.
        .env("LC_ALL", "C")
        .env("GIT_TERMINAL_PROMPT", "0")
        .arg("--no-pager")
        .args(["-c", "core.quotepath=false"]);
    command
}

/// A command that only reads. Opening a folder must neither run programs from
/// its configuration nor contend with the user's own git commands.
fn git_command(directory: &Path) -> Command {
    let mut command = base_command(directory);
    command
        // Reading must not take index.lock away from a git command the user is
        // running in a terminal at the same time.
        .arg("--no-optional-locks")
        // fsmonitor hooks are commands from repository configuration.
        .args(["-c", "core.fsmonitor=false"]);
    command
}

fn run(command: &mut Command, success_codes: &[i32]) -> Result<Vec<u8>, GitError> {
    let output = output(command)?;
    finish(command, output, success_codes)
}

/// Turns a finished command into its standard output or a classified error.
fn finish(command: &Command, output: Output, success_codes: &[i32]) -> Result<Vec<u8>, GitError> {
    match output.status.code() {
        Some(code) if success_codes.contains(&code) => Ok(output.stdout),
        _ => {
            let stderr = String::from_utf8_lossy(&output.stderr);
            if stderr.contains("not a git repository") {
                Err(GitError::NotARepository)
            } else if stderr.trim().is_empty() {
                // Some refusals, such as "nothing to commit", go to stdout.
                Err(command_failed(command, &output.stdout))
            } else {
                Err(command_failed(command, &output.stderr))
            }
        }
    }
}

fn output(command: &mut Command) -> Result<Output, GitError> {
    command.output().map_err(spawn_failed)
}

fn spawn_failed(error: io::Error) -> GitError {
    match error.kind() {
        io::ErrorKind::NotFound => GitError::GitNotFound,
        _ => GitError::Io(error),
    }
}

fn command_failed(command: &Command, stderr: &[u8]) -> GitError {
    let arguments = command
        .get_args()
        .map(|argument| argument.to_string_lossy())
        .collect::<Vec<_>>()
        .join(" ");
    GitError::CommandFailed {
        command: format!("git {arguments}"),
        stderr: String::from_utf8_lossy(stderr).into_owned(),
    }
}

/// Temporary repositories for tests of this module and of the view.
#[cfg(test)]
pub(crate) mod fixtures {
    use std::{fs, path::Path, process::Command};
    use tempfile::TempDir;

    pub(crate) fn git(directory: &Path, arguments: &[&str]) {
        let status = Command::new("git")
            .current_dir(directory)
            .args(arguments)
            .status()
            .expect("git should run");
        assert!(status.success(), "git {arguments:?} failed");
    }

    pub(crate) fn new_repository() -> TempDir {
        let directory = tempfile::tempdir().expect("temporary directory");
        let path = directory.path();
        git(path, &["init", "--quiet", "--initial-branch=main"]);
        git(path, &["config", "user.name", "Test"]);
        git(path, &["config", "user.email", "test@example.com"]);
        git(path, &["config", "commit.gpgsign", "false"]);
        directory
    }

    pub(crate) fn commit_all(path: &Path) {
        git(path, &["add", "--all"]);
        git(path, &["commit", "--quiet", "--message", "commit"]);
    }

    /// Standard output of a git command that must succeed.
    pub(crate) fn git_output(directory: &Path, arguments: &[&str]) -> String {
        let output = Command::new("git")
            .current_dir(directory)
            .args(arguments)
            .output()
            .expect("git should run");
        assert!(output.status.success(), "git {arguments:?} failed");
        String::from_utf8(output.stdout).expect("utf-8 output")
    }

    /// A file name no other test run uses, for an untracked file a test
    /// discards: discarding moves it to the user's Trash, where it is found by
    /// this name and taken out again when the guard drops, passed or failed.
    pub(crate) struct Trashed(String);

    impl Trashed {
        pub(crate) fn new(stem: &str) -> Self {
            use std::sync::atomic::{AtomicU32, Ordering};
            static NEXT: AtomicU32 = AtomicU32::new(0);
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("clock after 1970")
                .subsec_nanos();
            let next = NEXT.fetch_add(1, Ordering::Relaxed);
            Trashed(format!("whit-{stem}-{}-{nanos}-{next}.txt", std::process::id()))
        }

        pub(crate) fn name(&self) -> &str {
            &self.0
        }

        /// Where the Trash keeps it. The Trash cannot be listed without Full
        /// Disk Access, but a known name can be looked up.
        pub(crate) fn in_trash(&self) -> std::path::PathBuf {
            dirs::home_dir().expect("home directory").join(".Trash").join(&self.0)
        }
    }

    impl Drop for Trashed {
        fn drop(&mut self) {
            // Nothing to take out when the test never got to discard it.
            let _ = fs::remove_file(self.in_trash());
        }
    }

    /// A bare repository added as `origin`, with `main` pushed and tracked.
    pub(crate) fn add_remote(path: &Path) -> TempDir {
        let remote = tempfile::tempdir().expect("temporary directory");
        git(
            remote.path(),
            &["init", "--quiet", "--bare", "--initial-branch=main"],
        );
        let url = remote.path().to_str().expect("utf-8 path");
        git(path, &["remote", "add", "origin", url]);
        git(
            path,
            &["push", "--quiet", "--set-upstream", "origin", "main"],
        );
        remote
    }

    /// A second clone of `remote` that can push commits the first one lacks.
    pub(crate) fn clone_of(remote: &Path) -> TempDir {
        let directory = tempfile::tempdir().expect("temporary directory");
        let url = remote.to_str().expect("utf-8 path");
        git(directory.path(), &["clone", "--quiet", url, "."]);
        git(directory.path(), &["config", "user.name", "Other"]);
        git(
            directory.path(),
            &["config", "user.email", "other@example.com"],
        );
        git(directory.path(), &["config", "commit.gpgsign", "false"]);
        directory
    }

    /// A red PNG two pixels wide and one high.
    pub(crate) const PNG_2X1: &[u8] = &[
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 2, 0, 0, 0, 1, 8,
        6, 0, 0, 0, 244, 34, 127, 138, 0, 0, 0, 14, 73, 68, 65, 84, 120, 156, 99, 248, 207, 192,
        240, 31, 132, 1, 17, 247, 3, 253, 227, 197, 245, 239, 0, 0, 0, 0, 73, 69, 78, 68, 174,
        66, 96, 130,
    ];
    /// A red PNG three pixels wide and two high.
    pub(crate) const PNG_3X2: &[u8] = &[
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 3, 0, 0, 0, 2, 8,
        6, 0, 0, 0, 157, 116, 102, 26, 0, 0, 0, 17, 73, 68, 65, 84, 120, 156, 99, 248, 207, 192,
        240, 31, 134, 25, 144, 57, 0, 155, 126, 11, 245, 114, 176, 185, 60, 0, 0, 0, 0, 73, 69,
        78, 68, 174, 66, 96, 130,
    ];

    pub(crate) fn write(path: &Path, relative: &str, content: impl AsRef<[u8]>) {
        let file = path.join(relative);
        if let Some(parent) = file.parent() {
            fs::create_dir_all(parent).expect("create parent directory");
        }
        fs::write(file, content).expect("write file");
    }
}

#[cfg(test)]
mod tests {
    use super::fixtures::new_repository;
    use super::*;
    use std::fs;

    #[test]
    fn missing_git_binary_is_reported() {
        let error = run(&mut Command::new("/nonexistent/git"), &[0]).unwrap_err();
        assert!(matches!(error, GitError::GitNotFound), "{error:?}");
    }

    #[test]
    fn folder_outside_repository_is_reported() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let error = repository_root(directory.path()).unwrap_err();
        assert!(matches!(error, GitError::NotARepository), "{error:?}");
    }

    #[test]
    fn failing_command_keeps_stderr() {
        let repository = new_repository();
        let error = run(
            git_command(repository.path()).args(["rev-parse", "--verify", "missing-revision"]),
            &[0],
        )
        .unwrap_err();
        match error {
            GitError::CommandFailed { command, stderr } => {
                assert!(command.contains("rev-parse"), "{command}");
                assert!(!stderr.trim().is_empty());
            }
            other => panic!("unexpected error: {other:?}"),
        }
    }

    #[test]
    fn subdirectory_resolves_to_repository_root() {
        let repository = new_repository();
        let subdirectory = repository.path().join("src/nested");
        fs::create_dir_all(&subdirectory).expect("create subdirectory");

        let root = repository_root(&subdirectory).expect("repository root");
        assert_eq!(
            root.canonicalize().expect("canonical root"),
            repository
                .path()
                .canonicalize()
                .expect("canonical repository"),
        );
    }

    #[test]
    fn a_linked_working_tree_has_two_git_folders() {
        let repository = new_repository();
        let path = repository.path();
        fixtures::write(path, "a.txt", "a\n");
        fixtures::commit_all(path);
        let canonical = |path: &Path| path.canonicalize().expect("canonical path");
        let main_git = canonical(&path.join(".git"));
        let own: Vec<PathBuf> = git_dirs(path)
            .expect("git folders")
            .iter()
            .map(|dir| canonical(dir))
            .collect();
        assert_eq!(own, std::slice::from_ref(&main_git));

        let linked = tempfile::tempdir().expect("temporary directory");
        let linked_path = linked.path().join("linked");
        fixtures::git(
            path,
            &["worktree", "add", "--quiet", "-b", "side", linked_path.to_str().unwrap()],
        );
        let dirs: Vec<PathBuf> = git_dirs(&linked_path)
            .expect("git folders")
            .iter()
            .map(|dir| canonical(dir))
            .collect();
        assert_eq!(dirs, [main_git.join("worktrees/linked"), main_git]);
    }
}
