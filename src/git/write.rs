//! Changes to the repository: the index, commits and remotes. These run git
//! with the user's own configuration, hooks and signing, exactly as the same
//! command typed in a terminal would.
use std::{
    ffi::OsString,
    io::{self, Write as _},
    os::unix::process::CommandExt as _,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    time::Instant,
};

use super::{GitError, base_command, finish, run, spawn_failed};
#[cfg(test)]
use super::FailureCode;

/// A command that changes the repository. Unlike reading, it takes the locks it
/// needs and lets fsmonitor run as configured.
pub(super) fn write_command(root: &Path) -> Command {
    base_command(root)
}

/// A command that talks to a remote. It runs without a controlling terminal:
/// `GIT_TERMINAL_PROMPT=0` only stops git's own prompts, while ssh asks for
/// passphrases and host keys on `/dev/tty` directly and would wait there
/// forever. Detached, ssh fails at once unless the user's agent, keychain or
/// credential helper can answer without asking.
pub(super) fn remote_command(root: &Path) -> Command {
    let mut command = write_command(root);
    // SAFETY: `setsid` is async-signal-safe and touches no memory of the
    // forked child, which is all `pre_exec` permits.
    unsafe {
        command.pre_exec(|| {
            if libc::setsid() == -1 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
    command
}

/// Paths are literal names, never pathspec patterns.
fn with_paths<'a>(command: &'a mut Command, paths: &[String]) -> &'a mut Command {
    command.arg("--").args(paths)
}

/// Stages the given paths, deletions included.
pub fn stage(root: &Path, paths: &[String]) -> Result<(), GitError> {
    run(
        with_paths(
            write_command(root).args(["--literal-pathspecs", "add", "--all"]),
            paths,
        ),
        &[0],
    )
    .map(drop)
}

/// Stages every change, untracked files included.
pub fn stage_all(root: &Path) -> Result<(), GitError> {
    run(write_command(root).args(["add", "--all"]), &[0]).map(drop)
}

/// Returns the given paths' index entries to HEAD, or removes them from the
/// index before the first commit. The working tree is left alone.
pub fn unstage(root: &Path, paths: &[String], has_commits: bool) -> Result<(), GitError> {
    let mut command = write_command(root);
    command.arg("--literal-pathspecs");
    if has_commits {
        command.args(["restore", "--staged"]);
    } else {
        command.args(["rm", "--cached", "-r", "-q"]);
    }
    run(with_paths(&mut command, paths), &[0]).map(drop)
}

/// Returns tracked files to their index contents and moves untracked ones to
/// the Trash, as VS Code does by default. Staged changes are kept.
pub fn discard(root: &Path, tracked: &[String], untracked: &[String]) -> Result<(), GitError> {
    if !tracked.is_empty() {
        run(
            with_paths(
                write_command(root).args(["--literal-pathspecs", "restore", "--worktree"]),
                tracked,
            ),
            &[0],
        )?;
    }
    // Only the listed files: `git clean` would also take whatever else an
    // untracked directory holds.
    for path in untracked {
        trash(&root.join(path)).map_err(GitError::Io)?;
    }
    Ok(())
}

/// Moves `path` to the Trash, where Finder can put it back. A volume with no
/// Trash is an error, never a deletion.
///
/// NSFileManager's call waits and reports why it failed; Zed's `trash_file`
/// uses NSWorkspace's `recycleURLs`, which answers asynchronously and is
/// called without a handler, so it cannot tell.
///
/// Resolves to where it went: the Trash renames an item whose name is taken.
pub fn trash(path: &Path) -> io::Result<PathBuf> {
    use objc2_foundation::{NSFileManager, NSURL};

    let url = NSURL::from_file_path(path)
        .ok_or_else(|| io::Error::other(format!("无效的路径：{}", path.display())))?;
    let mut trashed = None;
    NSFileManager::defaultManager()
        .trashItemAtURL_resultingItemURL_error(&url, Some(&mut trashed))
        .map_err(|error| io::Error::other(error.localizedDescription().to_string()))?;
    trashed
        .and_then(|url| url.to_file_path())
        .ok_or_else(|| io::Error::other("废纸篓没有给出文件的新位置"))
}

/// Appends `paths` (relative to the root) to the root's `.gitignore`, one a
/// line, as VS Code's `git.ignore` does: `[` escaped so the path matches
/// itself, after a line break unless the last line is blank. Creates the
/// file when there is none.
pub fn ignore(root: &Path, paths: &[String]) -> Result<(), GitError> {
    let file = root.join(".gitignore");
    let existing = match std::fs::read_to_string(&file) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(GitError::Io(error)),
    };
    let lines: Vec<String> = paths.iter().map(|path| path.replace('[', "\\[")).collect();
    let last_line = existing.rsplit('\n').next().unwrap_or_default();
    let separator = if last_line.trim().is_empty() { "" } else { "\n" };
    let appended = format!("{existing}{separator}{}\n", lines.join("\n"));
    std::fs::write(&file, appended).map_err(GitError::Io)
}

/// VS Code's commit options that Whit uses.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CommitOptions {
    pub amend: bool,
    /// 「创建空提交」: a commit with no changes.
    pub allow_empty: bool,
}

fn commit_command(root: &Path, options: CommitOptions) -> Command {
    let mut command = write_command(root);
    command.arg("commit");
    if options.amend {
        command.arg("--amend");
    }
    if options.allow_empty {
        command.arg("--allow-empty");
    }
    command
}

/// Commits the index with the message typed in the commit field, passed
/// through stdin so no quoting or length limit applies.
pub fn commit(root: &Path, message: &str, options: CommitOptions) -> Result<(), GitError> {
    let mut command = commit_command(root, options);
    command
        .args(["--file", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let started = Instant::now();
    let mut child = command.spawn().map_err(spawn_failed)?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(message.as_bytes()).map_err(GitError::Io)?;
    }
    let output = child.wait_with_output().map_err(GitError::Io)?;
    committed(&command, output, started)
}

/// Commits the index with the message written in the editor these
/// variables name: git prepares the file as in a terminal, with
/// `commit.template`, the `prepare-commit-msg` hook and, amending, the last
/// message. Git waits on the editor, and so on the user, for as long as the
/// message takes: awaited, the wait holds no thread, as Zed awaits git
/// (`crates/git/src/repository.rs`, `GitBinary::run`).
pub async fn commit_in_editor(
    root: &Path,
    editor: &[(&'static str, OsString)],
    options: CommitOptions,
) -> Result<(), GitError> {
    let mut command = commit_command(root, options);
    command.envs(editor.iter().map(|(name, value)| (name, value)));
    // async-process takes the command; the same arguments describe a failure.
    let described = commit_command(root, options);
    let started = Instant::now();
    let output = async_process::Command::from(command)
        .output()
        .await
        .map_err(spawn_failed)?;
    committed(&described, output, started)
}

fn committed(command: &Command, output: Output, started: Instant) -> Result<(), GitError> {
    // An editor closed on an empty file: VS Code's `EmptyCommitMessage`.
    if !output.status.success()
        && String::from_utf8_lossy(&output.stderr).contains("Aborting commit due to empty commit message")
    {
        // Logged all the same.
        super::log::record(super::described(command), started, &output.stderr);
        return Err(GitError::EmptyCommitMessage);
    }
    finish(command, output, &[0], started).map(drop)
}

/// `git pull`, following the user's configuration such as `pull.rebase`.
/// Stopping for conflicts is a conflict, not a failure.
pub fn pull(root: &Path) -> Result<(), GitError> {
    super::branches::stopping_on_conflict(root, remote_command(root).arg("pull"))
}

/// Pushes the current branch to its upstream.
pub fn push(root: &Path) -> Result<(), GitError> {
    run(remote_command(root).arg("push"), &[0])
        .map(drop)
        .map_err(GitError::pushing)
}

/// Pushes `branch`, which has no upstream yet, to `remote` and makes the
/// remote branch its upstream.
pub fn publish(root: &Path, remote: &str, branch: &str) -> Result<(), GitError> {
    run(
        remote_command(root).args(["push", "--set-upstream", remote, branch]),
        &[0],
    )
    .map(drop)
    .map_err(GitError::pushing)
}

/// Updates remote-tracking branches without touching the working tree.
pub fn fetch(root: &Path) -> Result<(), GitError> {
    run(remote_command(root).arg("fetch"), &[0]).map(drop)
}

#[cfg(test)]
mod tests {
    use super::super::fixtures::{
        Trashed, add_remote, clone_of, commit_all, git, git_output, new_repository, write,
    };
    use std::fs;
    use super::super::{load_snapshot, read::ChangeGroup, remotes};
    use super::*;
    use futures_lite::future::block_on;
    use std::time::{Duration, Instant};

    /// Group, path and letter of every changed file.
    fn groups(root: &Path) -> Vec<(ChangeGroup, String, &'static str)> {
        load_snapshot(root, None)
            .expect("load snapshot")
            .expect("a snapshot")
            .files
            .iter()
            .map(|changed| {
                (
                    changed.group,
                    changed.file.path().to_string(),
                    changed.letter.as_str(),
                )
            })
            .collect()
    }

    fn paths(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| name.to_string()).collect()
    }

    use ChangeGroup::{Changes, Staged};

    #[test]
    fn staging_and_unstaging_move_files_between_groups() {
        let repository = new_repository();
        let path = repository.path();
        write(path, "a.txt", "a\n");
        write(path, "gone.txt", "g\n");
        commit_all(path);
        write(path, "a.txt", "changed\n");
        fs::remove_file(path.join("gone.txt")).expect("delete");
        write(path, "new [1].txt", "n\n");

        stage(path, &paths(&["a.txt", "gone.txt", "new [1].txt"])).expect("stage");
        assert_eq!(
            groups(path),
            vec![
                (Staged, "a.txt".into(), "M"),
                (Staged, "gone.txt".into(), "D"),
                (Staged, "new [1].txt".into(), "A"),
            ]
        );
        assert_eq!(fs::read_to_string(path.join("a.txt")).unwrap(), "changed\n");

        unstage(path, &paths(&["a.txt", "new [1].txt"]), true).expect("unstage");
        assert_eq!(
            groups(path),
            vec![
                (Staged, "gone.txt".into(), "D"),
                (Changes, "a.txt".into(), "M"),
                (Changes, "new [1].txt".into(), "U"),
            ]
        );
    }

    #[test]
    fn unstaging_before_the_first_commit() {
        let repository = new_repository();
        let path = repository.path();
        write(path, "a.txt", "a\n");
        stage_all(path).expect("stage all");
        assert_eq!(groups(path), vec![(Staged, "a.txt".into(), "A")]);

        unstage(path, &paths(&["a.txt"]), false).expect("unstage");
        assert_eq!(groups(path), vec![(Changes, "a.txt".into(), "U")]);
    }

    #[test]
    fn discarding_keeps_staged_changes_and_trashes_untracked_files() {
        let repository = new_repository();
        let path = repository.path();
        let lines: String = (1..=10).map(|line| format!("{line}\n")).collect();
        write(path, "a.txt", &lines);
        commit_all(path);
        let staged = lines.replace("1\n", "one\n");
        write(path, "a.txt", &staged);
        git(path, &["add", "a.txt"]);
        write(path, "a.txt", staged.replace("10\n", "ten\n"));
        let tmp = Trashed::new("discard");
        let untracked = format!("dir/{}", tmp.name());
        write(path, &untracked, "t\n");
        write(path, "dir/keep.txt", "k\n");

        discard(path, &paths(&["a.txt"]), std::slice::from_ref(&untracked)).expect("discard");
        assert_eq!(fs::read_to_string(path.join("a.txt")).unwrap(), staged);
        assert!(!path.join(&untracked).exists());
        // In the Trash, where Finder can put it back.
        assert_eq!(fs::read_to_string(tmp.in_trash()).unwrap(), "t\n");
        assert!(path.join("dir/keep.txt").exists());
        assert_eq!(
            groups(path),
            vec![
                (Staged, "a.txt".into(), "M"),
                (Changes, "dir/keep.txt".into(), "U"),
            ]
        );
    }

    #[test]
    fn ignoring_appends_one_line_a_path() {
        let repository = new_repository();
        let path = repository.path();
        // No file yet.
        ignore(path, &paths(&["debug.log"])).expect("ignore");
        assert_eq!(fs::read_to_string(path.join(".gitignore")).unwrap(), "debug.log\n");
        // A file ending with a line break.
        ignore(path, &paths(&["a [1].txt", "dir/b.txt"])).expect("ignore");
        assert_eq!(
            fs::read_to_string(path.join(".gitignore")).unwrap(),
            "debug.log\na \\[1].txt\ndir/b.txt\n"
        );
        // One that ends without, which gets a line break first.
        write(path, ".gitignore", "target");
        ignore(path, &paths(&["c.txt"])).expect("ignore");
        assert_eq!(fs::read_to_string(path.join(".gitignore")).unwrap(), "target\nc.txt\n");
    }

    #[test]
    fn trashing_a_missing_file_fails() {
        let directory = tempfile::tempdir().expect("temporary directory");
        assert!(trash(&directory.path().join("missing.txt")).is_err());
    }

    #[test]
    fn commit_message_is_kept_verbatim() {
        let repository = new_repository();
        let path = repository.path();
        write(path, "a.txt", "a\n");
        stage_all(path).expect("stage");
        let message = "修复 \"quoted\" $HOME `x`\n\nsecond paragraph";

        commit(path, message, CommitOptions::default()).expect("commit");
        assert_eq!(
            git_output(path, &["log", "-1", "--format=%B"]).trim_end(),
            message
        );
    }

    #[test]
    fn commit_contains_only_the_index() {
        let repository = new_repository();
        let path = repository.path();
        write(path, "a.txt", "a\n");
        write(path, "b.txt", "b\n");
        commit_all(path);
        write(path, "a.txt", "a2\n");
        write(path, "b.txt", "b2\n");
        stage(path, &paths(&["a.txt"])).expect("stage");

        commit(path, "fix", CommitOptions::default()).expect("commit");
        assert_eq!(
            git_output(path, &["show", "--name-only", "--format=", "HEAD"]).trim(),
            "a.txt"
        );
        assert_eq!(groups(path), vec![(Changes, "b.txt".into(), "M")]);
    }

    #[test]
    fn amending_keeps_or_replaces_the_message() {
        let repository = new_repository();
        let path = repository.path();
        write(path, "a.txt", "a\n");
        stage_all(path).expect("stage");
        commit(path, "feat", CommitOptions::default()).expect("commit");

        // Amending in the editor, which starts from the last message.
        let amend = CommitOptions {
            amend: true,
            ..CommitOptions::default()
        };
        write(path, "c.txt", "c\n");
        stage_all(path).expect("stage");
        let editor = unchanged_editor();
        block_on(commit_in_editor(path, &editor, amend)).expect("amend");
        assert_eq!(
            git_output(path, &["rev-list", "--count", "HEAD"]).trim(),
            "1"
        );
        assert_eq!(
            git_output(path, &["log", "-1", "--format=%s"]).trim(),
            "feat"
        );
        assert_eq!(
            git_output(path, &["show", "--name-only", "--format=", "HEAD"]).trim(),
            "a.txt\nc.txt"
        );

        commit(path, "feat: better", amend).expect("amend");
        assert_eq!(
            git_output(path, &["log", "-1", "--format=%s"]).trim(),
            "feat: better"
        );
    }

    #[test]
    fn a_failing_hook_reports_its_output() {
        let repository = new_repository();
        let path = repository.path();
        git(path, &["config", "core.hooksPath", ".git/hooks"]);
        write(
            path,
            ".git/hooks/pre-commit",
            "#!/bin/sh\necho 'hook says no' >&2\nexit 1\n",
        );
        std::process::Command::new("chmod")
            .args(["+x", ".git/hooks/pre-commit"])
            .current_dir(path)
            .status()
            .expect("chmod");
        write(path, "a.txt", "a\n");
        stage_all(path).expect("stage");

        let error = commit(path, "blocked", CommitOptions::default()).unwrap_err();
        match error {
            GitError::CommandFailed { stderr, code, .. } => {
                assert!(stderr.contains("hook says no"), "{stderr}");
                assert_eq!(code, None);
            }
            other => panic!("unexpected error: {other:?}"),
        }
    }

    #[test]
    fn nothing_staged_is_reported() {
        let repository = new_repository();
        let path = repository.path();
        write(path, "a.txt", "a\n");
        commit_all(path);

        // Git says so on stdout, which the error keeps beside stderr.
        match commit(path, "empty", CommitOptions::default()).unwrap_err() {
            GitError::CommandFailed { stdout, .. } => assert!(stdout.contains("nothing"), "{stdout}"),
            other => panic!("unexpected error: {other:?}"),
        }

        // 「创建空提交」.
        let options = CommitOptions {
            allow_empty: true,
            ..CommitOptions::default()
        };
        commit(path, "chore: trigger ci", options).expect("empty commit");
        assert_eq!(git_output(path, &["log", "-1", "--format=%s"]).trim(), "chore: trigger ci");
        assert_eq!(git_output(path, &["show", "--name-only", "--format=", "HEAD"]).trim(), "");
    }

    /// An editor that leaves the file as git prepared it.
    fn unchanged_editor() -> [(&'static str, OsString); 1] {
        [("GIT_EDITOR", "true".into())]
    }

    #[test]
    fn an_editor_left_empty_cancels_the_commit() {
        let repository = new_repository();
        let path = repository.path();
        write(path, "a.txt", "a\n");
        stage_all(path).expect("stage");
        let editor = unchanged_editor();
        let error = block_on(commit_in_editor(path, &editor, CommitOptions::default())).unwrap_err();
        assert!(matches!(error, GitError::EmptyCommitMessage), "{error}");
    }

    #[test]
    fn the_editor_gets_the_template() {
        let repository = new_repository();
        let path = repository.path();
        write(path, "template.txt", "feat: from the template\n");
        git(path, &["config", "commit.template", "template.txt"]);
        write(path, "a.txt", "a\n");
        git(path, &["add", "a.txt"]);
        // Git leaves an untouched template alone too; this editor appends.
        let editor = [("GIT_EDITOR", OsString::from("echo body >>"))];
        block_on(commit_in_editor(path, &editor, CommitOptions::default())).expect("commit");
        assert_eq!(
            git_output(path, &["log", "-1", "--format=%B"]).trim(),
            "feat: from the template\n\nbody"
        );
    }

    #[test]
    fn push_pull_and_publish_with_a_local_remote() {
        let repository = new_repository();
        let path = repository.path();
        write(path, "a.txt", "a\n");
        commit_all(path);
        assert!(remotes(path).unwrap().is_empty());

        let remote = add_remote(path);
        let found = remotes(path).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].name, "origin");
        assert_eq!(found[0].push_url, remote.path().to_str().unwrap());
        write(path, "a.txt", "local\n");
        commit_all(path);
        push(path).expect("push");
        let other = clone_of(remote.path());
        assert_eq!(
            fs::read_to_string(other.path().join("a.txt")).unwrap(),
            "local\n"
        );

        write(other.path(), "b.txt", "remote\n");
        commit_all(other.path());
        git(other.path(), &["push", "--quiet"]);
        fetch(path).expect("fetch");
        let snapshot = load_snapshot(path, None).unwrap().unwrap();
        assert_eq!(
            snapshot.branch.upstream.map(|upstream| upstream.behind),
            Some(1)
        );
        pull(path).expect("pull");
        assert!(path.join("b.txt").exists());

        git(path, &["checkout", "--quiet", "-b", "feature"]);
        publish(path, "origin", "feature").expect("publish");
        let upstream = load_snapshot(path, None).unwrap().unwrap().branch.upstream;
        assert_eq!(
            upstream.map(|upstream| upstream.name),
            Some("origin/feature".into())
        );
    }

    #[test]
    fn ssh_cannot_wait_on_the_terminal() {
        let repository = new_repository();
        let path = repository.path();
        write(path, "a.txt", "a\n");
        commit_all(path);
        // An ssh that asks on the terminal, as ssh does for a passphrase.
        git(
            path,
            &[
                "config",
                "core.sshCommand",
                "sh -c 'exec 3</dev/tty; read answer <&3'",
            ],
        );
        git(
            path,
            &["remote", "add", "origin", "ssh://example.invalid/repo.git"],
        );
        git(path, &["config", "branch.main.remote", "origin"]);
        git(path, &["config", "branch.main.merge", "refs/heads/main"]);

        let started = Instant::now();
        assert!(push(path).is_err());
        assert!(fetch(path).is_err());
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn a_push_the_remote_rejects_is_classified() {
        let repository = new_repository();
        let path = repository.path();
        write(path, "a.txt", "a\n");
        commit_all(path);
        let remote = add_remote(path);
        let other = clone_of(remote.path());
        write(other.path(), "b.txt", "b\n");
        commit_all(other.path());
        git(other.path(), &["push", "--quiet"]);

        write(path, "c.txt", "c\n");
        commit_all(path);
        let error = push(path).unwrap_err();
        assert_eq!(error.code(), Some(FailureCode::PushRejected), "{error:?}");
        let error = publish(path, "origin", "main").unwrap_err();
        assert_eq!(error.code(), Some(FailureCode::PushRejected), "{error:?}");
        // Deleting a remote branch is a push too, but never classified so.
        let error = crate::git::delete_remote_branch(path, "origin", "missing").unwrap_err();
        assert_eq!(error.code(), None, "{error:?}");
    }

    #[test]
    fn a_pull_that_stops_for_conflicts_is_a_conflict() {
        let repository = new_repository();
        let path = repository.path();
        git(path, &["config", "pull.rebase", "false"]);
        write(path, "a.txt", "a\n");
        commit_all(path);
        let remote = add_remote(path);
        let other = clone_of(remote.path());
        write(other.path(), "a.txt", "theirs\n");
        commit_all(other.path());
        git(other.path(), &["push", "--quiet"]);

        write(path, "a.txt", "ours\n");
        commit_all(path);
        assert!(matches!(pull(path), Err(GitError::Conflict)));
    }
}
