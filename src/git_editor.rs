//! Whit as git's commit message editor. VS Code's git extension makes itself
//! `GIT_EDITOR` (`extensions/git`, `GitEditor`, MIT) and Zed its SSH askpass
//! (`crates/askpass/src/askpass.rs`, GPL: the structure only) the same way:
//! git runs the app's own executable with a flag, and that helper asks the
//! running app over a Unix socket, then waits for its answer.
//!
//! Here git runs `<whit> --git-editor <file>`; the helper sends the file's
//! path, the window opens it in a tab, and closing the tab answers `ok`, on
//! which the helper exits 0 and git reads the file. A connection closed
//! without an answer — the repository or the window went away — makes the
//! helper fail, and git gives the commit up.
use std::{
    ffi::{OsStr, OsString},
    io::{self, BufRead as _, BufReader, Write as _},
    os::unix::{
        ffi::{OsStrExt as _, OsStringExt as _},
        net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
    thread,
};

use tempfile::TempDir;

/// The flag git's editor command runs Whit with.
const HELPER_FLAG: &str = "--git-editor";
/// Where the helper finds the window's socket.
const SOCKET_VARIABLE: &str = "WHIT_GIT_EDITOR_SOCKET";

/// Run by git as its editor (`<exe> --git-editor <file>`), acts as the
/// helper and exits with its answer for git; otherwise returns. Every
/// executable that opens the window calls it first, since git runs the one
/// that started the commit.
pub fn exit_if_run_by_git() {
    let mut arguments = std::env::args_os().skip(1);
    if arguments.next().as_deref() == Some(OsStr::new(HELPER_FLAG)) {
        let file = arguments.next().unwrap_or_default();
        std::process::exit(run_helper(&file));
    }
}

/// The helper: asks the window to edit `file` and waits. Returns the exit
/// code for git.
fn run_helper(file: &OsStr) -> i32 {
    let Some(socket) = std::env::var_os(SOCKET_VARIABLE) else {
        eprintln!("whit: {SOCKET_VARIABLE} is not set");
        return 1;
    };
    // Git names the file relative to where it runs the editor.
    let path = match std::env::current_dir() {
        Ok(directory) => directory.join(file),
        Err(error) => {
            eprintln!("whit: {error}");
            return 1;
        }
    };
    match ask_window(Path::new(&socket), &path) {
        Ok(true) => 0,
        Ok(false) => 1,
        Err(error) => {
            eprintln!("whit: {error}");
            1
        }
    }
}

fn ask_window(socket: &Path, path: &Path) -> io::Result<bool> {
    let mut stream = UnixStream::connect(socket)?;
    let mut request = path.as_os_str().as_bytes().to_vec();
    request.push(b'\n');
    stream.write_all(&request)?;
    let mut answer = String::new();
    BufReader::new(stream).read_line(&mut answer)?;
    Ok(answer.trim_end() == "ok")
}

/// Git waiting for a file to be edited.
pub struct EditRequest {
    pub path: PathBuf,
    pub reply: EditReply,
}

/// The answer git waits for. Dropped unanswered, it gives the commit up.
pub struct EditReply(UnixStream);

impl EditReply {
    /// The file is written: git goes on with it.
    pub fn done(mut self) {
        if let Err(error) = self.0.write_all(b"ok\n") {
            log::warn!("git stopped waiting for the commit message: {error}");
        }
    }

    /// A reply whose other end a test reads, with no socket file or thread.
    #[cfg(test)]
    pub fn pair() -> io::Result<(Self, UnixStream)> {
        let (reply, git) = UnixStream::pair()?;
        Ok((Self(reply), git))
    }
}

/// Listens for the editor request of one git command, on a thread of its
/// own that hands the request to the window over a channel, as the file
/// watcher hands its batches. Dropping it stops the listening.
pub struct EditorServer {
    socket: PathBuf,
    _directory: TempDir,
}

impl EditorServer {
    pub fn start() -> io::Result<(Self, async_channel::Receiver<EditRequest>)> {
        let directory = tempfile::Builder::new().prefix("whit-editor").tempdir()?;
        let socket = directory.path().join("socket");
        let listener = UnixListener::bind(&socket)?;
        let (sender, requests) = async_channel::bounded(1);
        thread::Builder::new()
            .name("git-editor".into())
            .spawn(move || {
                let Ok((stream, _)) = listener.accept() else {
                    return;
                };
                let mut line = Vec::new();
                if BufReader::new(&stream).read_until(b'\n', &mut line).is_err() {
                    return;
                }
                if line.pop() != Some(b'\n') {
                    // The wake-up of a dropped server, or a helper gone.
                    return;
                }
                let request = EditRequest {
                    path: PathBuf::from(OsString::from_vec(line)),
                    reply: EditReply(stream),
                };
                if sender.send_blocking(request).is_err() {
                    log::warn!("the window stopped listening for the commit editor");
                }
            })?;
        Ok((
            Self {
                socket,
                _directory: directory,
            },
            requests,
        ))
    }

    /// The variables that make git run `executable` as its editor here.
    /// `GIT_EDITOR` comes before `core.editor`, as VS Code relies on.
    pub fn variables(&self, executable: &Path) -> Vec<(&'static str, OsString)> {
        let editor = format!("{} {HELPER_FLAG}", shell_quote(&executable.to_string_lossy()));
        vec![
            ("GIT_EDITOR", editor.into()),
            (SOCKET_VARIABLE, self.socket.clone().into_os_string()),
        ]
    }
}

impl Drop for EditorServer {
    /// Wakes the listening thread when git never asked, so it ends.
    fn drop(&mut self) {
        let _ = UnixStream::connect(&self.socket);
    }
}

/// `text` as one shell word: git runs the editor through the shell, and an
/// app's path may hold spaces.
fn shell_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    #[test]
    fn paths_are_quoted_for_the_shell() {
        assert_eq!(shell_quote("/Applications/Whit.app/whit"), "'/Applications/Whit.app/whit'");
        assert_eq!(shell_quote("/a b/it's"), "'/a b/it'\\''s'");
    }

    #[test]
    fn a_reply_answers_ok() {
        let (reply, git) = EditReply::pair().unwrap();
        reply.done();
        let mut answer = String::new();
        BufReader::new(git).read_line(&mut answer).unwrap();
        assert_eq!(answer, "ok\n");
    }
}
