//! Hands a folder to Ghostty instead of embedding a terminal: macOS cannot
//! host another app's window, and the user's own terminal is better than any
//! built-in one. VS Code's 「打开新的外部终端」 (`openNativeConsole`) does the
//! same with the system's terminal.
use std::{ffi::OsString, path::Path};

const TERMINAL_APP: &str = "Ghostty";

/// `open`'s arguments: Ghostty, and the folder to start in if there is one.
/// Ghostty registers itself as a handler for folders, so Launch Services
/// passes the folder on as the new window's working directory; without one
/// Ghostty starts where it is set to.
fn arguments(folder: Option<&Path>) -> Vec<OsString> {
    let mut arguments = vec![OsString::from("-a"), OsString::from(TERMINAL_APP)];
    arguments.extend(folder.map(|folder| folder.as_os_str().to_owned()));
    arguments
}

/// Opens a Ghostty window in `folder`, or wherever Ghostty starts without
/// one. The error is what `open` says, for the notice.
#[cfg(not(test))]
pub fn open(folder: Option<&Path>) -> Result<(), String> {
    let output = std::process::Command::new("open")
        .args(arguments(folder))
        .output()
        .map_err(|error| format!("无法执行 open：{error}"))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).trim().to_owned())
    }
}

#[cfg(test)]
thread_local! {
    static OPENED: std::cell::RefCell<Vec<Vec<OsString>>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// In unit tests nothing starts: the arguments `open` would get are kept
/// for [`opened`]. The deterministic scheduler runs everything on the
/// test's thread.
#[cfg(test)]
pub fn open(folder: Option<&Path>) -> Result<(), String> {
    OPENED.with(|opened| opened.borrow_mut().push(arguments(folder)));
    Ok(())
}

/// The arguments of each `open` since the last call, in unit tests.
#[cfg(test)]
pub fn opened() -> Vec<Vec<OsString>> {
    OPENED.with(|opened| opened.take())
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    #[test]
    fn ghostty_starts_in_the_folder_or_its_own() {
        assert_eq!(arguments(Some(Path::new("/code/app"))), ["-a", "Ghostty", "/code/app"]);
        assert_eq!(arguments(None), ["-a", "Ghostty"]);
    }
}
