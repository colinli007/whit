//! Two texts as a patch the diff reads, for the tabs that compare what git
//! does not know: a save conflict and a replace preview.
use std::time::Duration;

use crate::git;

/// Past this a comparison of large files settles for coarser blocks, as a
/// reload does.
const COMPARE_TIMEOUT: Duration = Duration::from_millis(500);

/// The patch from `left` to `right`, two versions of the file `name`: every
/// line in one file's hunks, as git's are read with all their context, and
/// lines only, unchanged both sides when they are the same.
pub(super) fn text_patch(name: &str, left: &str, right: &str) -> String {
    if left == right {
        return git::unchanged_patch(name, left.as_bytes());
    }
    let diff = similar::TextDiff::configure()
        .timeout(COMPARE_TIMEOUT)
        .diff_lines(left, right);
    let context = left.lines().count().max(right.lines().count());
    let body = diff
        .unified_diff()
        .context_radius(context)
        .header(&format!("a/{name}"), &format!("b/{name}"))
        .to_string();
    format!("diff --git a/{name} b/{name}\n{body}")
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;
    use gpui_kit::component::diff::{DiffFile, DiffFileStatus};

    use super::*;

    fn parsed(patch: &str) -> DiffFile {
        let mut files = DiffFile::parse(patch).expect("a patch the diff reads");
        assert_eq!(files.len(), 1);
        files.remove(0)
    }

    #[test]
    fn a_difference_shows_with_every_line() {
        let left = "one\ntwo\nx\nfour\nfive\nsix\nseven\neight\n";
        let right = "one\ntwo\ny\nfour\nfive\nsix\nseven\neight\n";
        let patch = text_patch("a.rs", left, right);
        assert!(patch.starts_with("diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n"));
        let file = parsed(&patch);
        assert_eq!(file.status(), DiffFileStatus::Modified);
        assert_eq!((file.additions(), file.deletions()), (1, 1));
        // One hunk from the first line to the last, nothing left out.
        assert!(patch.contains("@@ -1,8 +1,8 @@"), "{patch}");
    }

    #[test]
    fn the_same_text_shows_unchanged() {
        let patch = text_patch("a.rs", "one\ntwo\n", "one\ntwo\n");
        let file = parsed(&patch);
        assert_eq!((file.additions(), file.deletions()), (0, 0));
        assert!(patch.contains("@@ -1,2 +1,2 @@\n one\n two\n"), "{patch}");
    }

    #[test]
    fn a_last_line_without_a_line_break() {
        let patch = text_patch("a.rs", "one\ntwo", "one\nthree");
        assert!(patch.contains("\\ No newline at end of file"), "{patch}");
        let file = parsed(&patch);
        assert_eq!((file.additions(), file.deletions()), (1, 1));
    }
}
