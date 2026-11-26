//! Whit as git's commit message editor, end to end: git runs the built
//! executable with `--git-editor`, the helper asks over the socket, and the
//! answer this test gives — as the window does when the tab closes — lets
//! git commit, or give up. The window's side is the view's tests; this is
//! the part between git and the window, which unit tests cannot run (their
//! scheduler refuses the listening thread).
use std::{
    path::Path,
    process::{Command, Output},
    thread,
};

use whit::git_editor::EditorServer;

fn git(directory: &Path, arguments: &[&str]) -> String {
    let output = Command::new("git")
        .current_dir(directory)
        .args(arguments)
        .output()
        .expect("git runs");
    assert!(output.status.success(), "git {arguments:?} failed");
    String::from_utf8(output.stdout).expect("utf-8")
}

/// A repository with `a.txt` staged and nothing committed yet.
fn repository() -> tempfile::TempDir {
    let repository = tempfile::tempdir().expect("temporary directory");
    let path = repository.path();
    git(path, &["init", "--quiet", "--initial-branch=main"]);
    git(path, &["config", "user.name", "Test"]);
    git(path, &["config", "user.email", "test@example.com"]);
    git(path, &["config", "commit.gpgsign", "false"]);
    std::fs::write(path.join("a.txt"), "a\n").unwrap();
    git(path, &["add", "a.txt"]);
    repository
}

/// `git commit` with Whit as its editor, on a thread of its own: it waits
/// for the answer this test gives.
fn commit_in_editor(path: &Path, server: &EditorServer) -> thread::JoinHandle<Output> {
    let variables = server.variables(Path::new(env!("CARGO_BIN_EXE_whit")));
    let path = path.to_owned();
    thread::spawn(move || {
        Command::new("git")
            .current_dir(path)
            .arg("commit")
            .envs(variables)
            .env("LC_ALL", "C")
            .output()
            .expect("git runs")
    })
}

#[test]
fn the_message_written_in_whit_is_committed() {
    let repository = repository();
    let path = repository.path();
    let (server, requests) = EditorServer::start().expect("listening");
    let git_commit = commit_in_editor(path, &server);

    let request = requests.recv_blocking().expect("git asks for the message");
    assert!(request.path.ends_with(".git/COMMIT_EDITMSG"), "{:?}", request.path);
    let prepared = std::fs::read_to_string(&request.path).unwrap();
    assert!(prepared.contains("# Please enter the commit message"), "{prepared}");
    std::fs::write(&request.path, format!("fix: typo\n{prepared}")).unwrap();
    request.reply.done();

    let output = git_commit.join().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert_eq!(git(path, &["log", "-1", "--format=%B"]).trim(), "fix: typo");
}

#[test]
fn no_answer_gives_the_commit_up() {
    let repository = repository();
    let path = repository.path();
    let (server, requests) = EditorServer::start().expect("listening");
    let git_commit = commit_in_editor(path, &server);

    let request = requests.recv_blocking().expect("git asks for the message");
    std::fs::write(&request.path, "fix: typo\n").unwrap();
    // The window or the repository went away.
    drop(request);

    let output = git_commit.join().unwrap();
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("problem with the editor"), "{stderr}");
    let commits = Command::new("git")
        .current_dir(path)
        .args(["rev-parse", "--verify", "--quiet", "HEAD"])
        .output()
        .unwrap();
    assert!(!commits.status.success(), "nothing was committed");
}

#[test]
fn a_server_git_never_asked_stops_listening() {
    let (server, requests) = EditorServer::start().expect("listening");
    drop(server);
    // The listening thread ended, and its end of the channel with it.
    assert!(requests.recv_blocking().is_err());
}
