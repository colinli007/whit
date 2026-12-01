//! A window's git log: every command git ran for it, as VS Code's 「Git」
//! output channel records them (`Git._exec` in `extensions/git/dist/main.js`):
//! a line `> git <arguments> [<n>ms]`, then the command's error output.
//!
//! Git functions take no window, so the window's log is set for the thread
//! running its work with [`GitLog::scope`] (or, across the awaits of a
//! future, [`GitLog::scoped`]); every command finishing inside is recorded
//! there. Outside any scope, as in this module's own tests, nothing is.
//!
//! Like Zed's language server logs (`crates/language_tools/src/lsp_log.rs`,
//! `MAX_STORED_LOG_ENTRIES`), the log keeps a bounded number of entries and
//! its readers take only what was added since they last looked.
use std::{
    cell::RefCell,
    collections::VecDeque,
    future::Future,
    pin::Pin,
    sync::{Arc, Mutex},
    task::{Context, Poll},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

/// How many commands a log keeps; the oldest go first.
pub const MAX_ENTRIES: usize = 10_000;

/// One command that ran.
#[derive(Clone, Debug)]
pub struct Entry {
    /// When it ended, which is when VS Code writes its line.
    pub at: SystemTime,
    /// `git` and its arguments.
    pub command: String,
    pub elapsed: Duration,
    pub stderr: String,
}

impl Entry {
    /// Its lines in the log, as VS Code's log output channel shows them:
    /// each message after the time and `[info]`.
    pub fn text(&self) -> String {
        let time = local_time(self.at);
        let mut text = format!(
            "{time} [info] > {} [{}ms]\n",
            self.command,
            self.elapsed.as_millis()
        );
        let stderr = self.stderr.trim_end();
        if !stderr.is_empty() {
            text.push_str(&format!("{time} [info] {stderr}\n"));
        }
        text
    }
}

#[derive(Default)]
struct Entries {
    entries: VecDeque<Entry>,
    /// The number the next entry gets; entries are numbered from 0.
    next: u64,
    /// Told after each new entry, while someone shows the log.
    listeners: Vec<async_channel::Sender<()>>,
}

/// A window's log, shared by every task running git for it.
#[derive(Clone, Default)]
pub struct GitLog(Arc<Mutex<Entries>>);

/// What [`GitLog::since`] found.
pub struct Since {
    /// The number of the first entry still kept.
    pub first: u64,
    /// The entries from the asked number on (or from `first`, when older
    /// ones were dropped), and the number the next entry will get.
    pub entries: Vec<Entry>,
    pub next: u64,
}

thread_local! {
    static CURRENT: RefCell<Option<GitLog>> = const { RefCell::new(None) };
}

impl GitLog {
    /// Runs `work` with this log recording the commands it runs.
    pub fn scope<R>(&self, work: impl FnOnce() -> R) -> R {
        struct Restore(Option<GitLog>);
        impl Drop for Restore {
            fn drop(&mut self) {
                CURRENT.with_borrow_mut(|current| *current = self.0.take());
            }
        }
        let previous = CURRENT.with_borrow_mut(|current| current.replace(self.clone()));
        let _restore = Restore(previous);
        work()
    }

    /// `future`, with this log recording what each of its polls runs: a
    /// thread's scope does not last across an await.
    pub fn scoped<F: Future>(&self, future: F) -> Scoped<F> {
        Scoped {
            log: self.clone(),
            future: Box::pin(future),
        }
    }

    /// The entries numbered `from` on, as far as they are kept.
    pub fn since(&self, from: u64) -> Since {
        let entries = self.0.lock().expect("git log lock");
        let first = entries.next - entries.entries.len() as u64;
        let skip = from.saturating_sub(first) as usize;
        Since {
            first,
            entries: entries.entries.iter().skip(skip).cloned().collect(),
            next: entries.next,
        }
    }

    /// A channel that receives after each new entry; dropping it stops that.
    pub fn subscribe(&self) -> async_channel::Receiver<()> {
        let (sender, receiver) = async_channel::bounded(1);
        self.0.lock().expect("git log lock").listeners.push(sender);
        receiver
    }

    fn push(&self, entry: Entry) {
        let mut entries = self.0.lock().expect("git log lock");
        entries.entries.push_back(entry);
        entries.next += 1;
        while entries.entries.len() > MAX_ENTRIES {
            entries.entries.pop_front();
        }
        // A full channel already has news waiting; a closed one is gone.
        entries
            .listeners
            .retain(|listener| !listener.is_closed() && (listener.try_send(()).is_ok() || listener.is_full()));
    }
}

/// See [`GitLog::scoped`].
pub struct Scoped<F> {
    log: GitLog,
    future: Pin<Box<F>>,
}

impl<F: Future> Future for Scoped<F> {
    type Output = F::Output;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<F::Output> {
        let log = self.log.clone();
        log.scope(|| self.future.as_mut().poll(cx))
    }
}

/// Records a command that ended, in the log of the current scope.
pub(super) fn record(command: String, started: Instant, stderr: &[u8]) {
    let Some(log) = CURRENT.with_borrow(Clone::clone) else {
        return;
    };
    log.push(Entry {
        at: SystemTime::now(),
        command,
        elapsed: started.elapsed(),
        stderr: String::from_utf8_lossy(stderr).into_owned(),
    });
}

/// `2026-11-24 10:00:00.123` in the local time zone, as VS Code's log shows.
fn local_time(at: SystemTime) -> String {
    let since_epoch = at.duration_since(UNIX_EPOCH).unwrap_or_default();
    let seconds = since_epoch.as_secs() as libc::time_t;
    // SAFETY: `localtime_r` writes only the `tm` it is given.
    let tm = unsafe {
        let mut tm = std::mem::zeroed::<libc::tm>();
        libc::localtime_r(&seconds, &mut tm);
        tm
    };
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03}",
        tm.tm_year + 1900,
        tm.tm_mon + 1,
        tm.tm_mday,
        tm.tm_hour,
        tm.tm_min,
        tm.tm_sec,
        since_epoch.subsec_millis()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record_one(name: &str, stderr: &str) {
        record(format!("git {name}"), Instant::now(), stderr.as_bytes());
    }

    fn commands(log: &GitLog, from: u64) -> Vec<String> {
        log.since(from).entries.into_iter().map(|entry| entry.command).collect()
    }

    #[test]
    fn only_a_scope_records() {
        let log = GitLog::default();
        record_one("outside", "");
        log.scope(|| record_one("status", ""));
        record_one("after", "");
        assert_eq!(commands(&log, 0), ["git status"]);
        assert_eq!(log.since(0).next, 1);
        assert_eq!(commands(&log, 1), Vec::<String>::new());
    }

    #[test]
    fn a_failure_keeps_its_error_output() {
        let log = GitLog::default();
        log.scope(|| record_one("commit", "lint failed\n"));
        let text = log.since(0).entries[0].text();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 2, "{text}");
        assert!(lines[0].ends_with(" [info] > git commit [0ms]"), "{text}");
        assert!(lines[1].ends_with(" [info] lint failed"), "{text}");
        // `2026-11-24 10:00:00.123`
        assert_eq!(lines[0].find(" [info]"), Some(23), "{text}");
    }

    #[test]
    fn the_oldest_entries_go_beyond_the_limit() {
        let log = GitLog::default();
        log.scope(|| {
            for index in 0..MAX_ENTRIES + 2 {
                record_one(&index.to_string(), "");
            }
        });
        let since = log.since(0);
        assert_eq!(since.first, 2);
        assert_eq!(since.entries.len(), MAX_ENTRIES);
        assert_eq!(since.entries[0].command, "git 2");
        assert_eq!(since.next, MAX_ENTRIES as u64 + 2);
    }

    #[test]
    fn a_scoped_future_records_across_awaits() {
        let log = GitLog::default();
        let future = log.scoped(async {
            record_one("one", "");
            futures_lite::future::yield_now().await;
            record_one("two", "");
        });
        futures_lite::future::block_on(future);
        assert_eq!(commands(&log, 0), ["git one", "git two"]);
    }

    #[test]
    fn listeners_hear_of_new_entries() {
        let log = GitLog::default();
        let news = log.subscribe();
        log.scope(|| {
            record_one("a", "");
            record_one("b", "");
        });
        assert!(news.try_recv().is_ok());
        assert!(news.try_recv().is_err(), "one wake for any number");
        drop(news);
        log.scope(|| record_one("c", ""));
        assert!(log.0.lock().unwrap().listeners.is_empty());
    }
}
