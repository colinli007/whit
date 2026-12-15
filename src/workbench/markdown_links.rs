//! Where a link of a Markdown document leads, and the anchors of its headings
//! (`markdown-preview`「预览中的链接」「标题锚点」「预览中的图片」). All of it is
//! worked out from text alone.
use std::{
    collections::HashMap,
    path::{Component, Path, PathBuf},
    sync::LazyLock,
};

use gpui_kit::SharedString;
use percent_encoding::percent_decode_str;
use regex::Regex;

/// The extensions VS Code registers for its `markdown` language.
const EXTENSIONS: &[&str] = &[
    "md", "mkd", "mkdn", "mdwn", "mdown", "markdown", "markdn", "mdtxt", "mdtext", "litcoffee", "ron", "ronn",
    "workbook",
];

/// Whether VS Code opens `path` as Markdown.
pub(crate) fn is_markdown(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| EXTENSIONS.iter().any(|known| known.eq_ignore_ascii_case(extension)))
}

/// What a click on a link does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum LinkTarget {
    /// The system's program for it: a web page or a mail address.
    External(SharedString),
    /// A heading of the same document.
    Heading(String),
    /// Another Markdown file, shown rendered.
    Markdown { path: PathBuf, heading: Option<String> },
    /// Any other file or folder, at a 1-based line.
    File { path: PathBuf, line: Option<usize> },
}

/// Where a document is, which its relative links start from.
#[derive(Clone, Debug)]
pub(crate) struct LinkBase {
    /// The document's folder.
    pub directory: PathBuf,
    /// The open folder, where a link starting with `/` starts.
    pub root: Option<PathBuf>,
}

impl LinkBase {
    /// The target of `link`; `None` for a link that does nothing. Documents
    /// are not trusted: beyond web pages and mail, no scheme is followed, so a
    /// link never runs a program or opens a file outside a tab.
    pub(crate) fn resolve(&self, link: &str) -> Option<LinkTarget> {
        if let Some(scheme) = scheme(link) {
            let allowed = ["http", "https", "mailto"].iter().any(|known| known.eq_ignore_ascii_case(scheme));
            return allowed.then(|| LinkTarget::External(link.to_owned().into()));
        }
        let (path, fragment) = match link.split_once('#') {
            Some((path, fragment)) => (path, Some(decode(fragment))),
            None => (link, None),
        };
        if path.is_empty() {
            return fragment.map(LinkTarget::Heading);
        }
        let path = self.path(path)?;
        Some(if is_markdown(&path) {
            LinkTarget::Markdown { path, heading: fragment }
        } else {
            let line = fragment.as_deref().and_then(line_number);
            LinkTarget::File { path, line }
        })
    }

    /// The file on disk an image's address means; `None` when it is elsewhere.
    pub(crate) fn image(&self, address: &str) -> Option<PathBuf> {
        if scheme(address).is_some() {
            return None;
        }
        self.path(address.split('#').next()?)
    }

    fn path(&self, path: &str) -> Option<PathBuf> {
        // `//host/path` takes the page's scheme: the network again.
        if path.starts_with("//") {
            return None;
        }
        let path = decode(path.split('?').next()?);
        if path.is_empty() {
            return None;
        }
        let from = match (path.strip_prefix('/'), &self.root) {
            (Some(_), Some(root)) => root,
            _ => &self.directory,
        };
        Some(normalized(&from.join(path.trim_start_matches('/'))))
    }
}

/// The scheme of an absolute address.
fn scheme(link: &str) -> Option<&str> {
    let (scheme, _) = link.split_once(':')?;
    let mut characters = scheme.chars();
    (characters.next()?.is_ascii_alphabetic()
        && characters.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.')))
    .then_some(scheme)
}

fn decode(text: &str) -> String {
    percent_decode_str(text).decode_utf8().map_or_else(|_| text.to_owned(), |text| text.into_owned())
}

/// `10` of `L10`, and of `L10-L20` or `L10,5` as VS Code reads them.
fn line_number(fragment: &str) -> Option<usize> {
    let digits = fragment.strip_prefix('L')?;
    let end = digits.find(|c: char| !c.is_ascii_digit()).unwrap_or(digits.len());
    digits[..end].parse().ok().filter(|line| *line > 0)
}

/// `path` without `.` and `..`, resolved by name as a URL's are.
fn normalized(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            component => normalized.push(component),
        }
    }
    normalized
}

/// The anchor of a heading reading `text`, VS Code's `githubSlugifier`:
/// trimmed, in lower case, without punctuation, its spaces as `-`.
fn slug(text: &str) -> String {
    // Letters, marks, numbers and connectors stay, as in `github-slugger`.
    static PUNCTUATION: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"[^\p{Alphabetic}\p{M}\p{Nd}\p{Nl}\p{Pc}\s-]").expect("the pattern is valid")
    });
    let lower = text.trim().to_lowercase();
    PUNCTUATION
        .replace_all(&lower, "")
        .chars()
        .map(|c| if c.is_whitespace() { '-' } else { c })
        .collect()
}

/// Which of the headings, by their texts in order, `anchor` names. A heading
/// whose anchor is taken gets `-1`, the next `-2`.
pub(crate) fn find_heading<'a>(headings: impl Iterator<Item = &'a str>, anchor: &str) -> Option<usize> {
    let anchor = anchor.to_lowercase();
    let mut taken: HashMap<String, usize> = HashMap::new();
    headings.enumerate().find_map(|(ix, heading)| {
        let slug = slug(heading);
        let count = taken.entry(slug.clone()).and_modify(|count| *count += 1).or_insert(0);
        let unique = match *count {
            0 => slug,
            count => format!("{slug}-{count}"),
        };
        (unique == anchor).then_some(ix)
    })
}

#[cfg(test)]
mod tests {
    use core::prelude::v1::test;

    use super::*;

    #[test]
    fn markdown_files_are_known_by_vs_codes_extensions() {
        for extension in EXTENSIONS {
            assert!(is_markdown(Path::new(&format!("/a/b.{extension}"))), "{extension}");
            assert!(is_markdown(Path::new(&format!("/a/b.{}", extension.to_uppercase()))), "{extension}");
        }
        for name in ["/a/main.ts", "/a/md", "/a/.md", "/a/b.mdx", "/a.md/b"] {
            assert!(!is_markdown(Path::new(name)), "{name}");
        }
    }

    fn base() -> LinkBase {
        LinkBase { directory: "/repo/docs".into(), root: Some("/repo".into()) }
    }

    fn markdown(path: &str, heading: Option<&str>) -> Option<LinkTarget> {
        Some(LinkTarget::Markdown { path: path.into(), heading: heading.map(str::to_owned) })
    }

    fn file(path: &str, line: Option<usize>) -> Option<LinkTarget> {
        Some(LinkTarget::File { path: path.into(), line })
    }

    #[test]
    fn paths_start_at_the_document_or_the_open_folder() {
        let base = base();
        assert_eq!(base.resolve("a.md"), markdown("/repo/docs/a.md", None));
        assert_eq!(base.resolve("./后端对接文档.md#参数"), markdown("/repo/docs/后端对接文档.md", Some("参数")));
        assert_eq!(base.resolve("../src/main.ts#L10"), file("/repo/src/main.ts", Some(10)));
        assert_eq!(base.resolve("/README.md"), markdown("/repo/README.md", None));
        assert_eq!(base.resolve("../src"), file("/repo/src", None));
        // Percent encoding, of the path and of the anchor.
        assert_eq!(
            base.resolve("%E6%96%87%E6%A1%A3%20a.md#%E5%8F%82%E6%95%B0"),
            markdown("/repo/docs/文档 a.md", Some("参数"))
        );
        assert_eq!(base.resolve("a%ZZ.txt"), file("/repo/docs/a%ZZ.txt", None));
        // Without an open folder, from the document.
        let alone = LinkBase { root: None, ..base.clone() };
        assert_eq!(alone.resolve("/a.md"), markdown("/repo/docs/a.md", None));
        assert_eq!(base.resolve("#参数"), Some(LinkTarget::Heading("参数".into())));
    }

    #[test]
    fn only_web_pages_and_mail_leave_the_window() {
        let base = base();
        for link in ["https://example.com/a?b#c", "HTTP://example.com", "mailto:a@example.com"] {
            assert_eq!(base.resolve(link), Some(LinkTarget::External(link.to_owned().into())));
        }
        for link in ["javascript:alert(1)", "file:///etc/hosts", "vscode://a", "//example.com/a", "data:text/html,x", ""] {
            assert_eq!(base.resolve(link), None, "{link}");
        }
        // A colon further in is part of a name.
        assert_eq!(base.resolve("./a:b.txt"), file("/repo/docs/a:b.txt", None));
    }

    #[test]
    fn a_line_is_read_from_the_anchor_of_a_file() {
        let line = |link: &str| match base().resolve(link) {
            Some(LinkTarget::File { line, .. }) => line,
            other => panic!("{other:?}"),
        };
        assert_eq!(line("a.rs#L10-L20"), Some(10));
        assert_eq!(line("a.rs#L0"), None);
        assert_eq!(line("a.rs#main"), None);
        assert_eq!(line("a.rs"), None);
    }

    #[test]
    fn images_are_files_of_the_disk_only() {
        let base = base();
        assert_eq!(base.image("images/flow.png"), Some("/repo/docs/images/flow.png".into()));
        assert_eq!(base.image("/a%20b.png?raw=true"), Some("/repo/a b.png".into()));
        for address in ["https://img.shields.io/x.svg", "//host/a.png", "file:///a.png"] {
            assert_eq!(base.image(address), None, "{address}");
        }
    }

    #[test]
    fn anchors_are_the_headings_words() {
        let headings = ["接口", "2.1 唤起链接", "示例", "示例", "`code` & **More**: a_b-c", "示例"];
        let find = |anchor| find_heading(headings.iter().copied(), anchor);
        assert_eq!(find("21-唤起链接"), Some(1));
        assert_eq!(find("示例"), Some(2));
        assert_eq!(find("示例-1"), Some(3));
        assert_eq!(find("示例-2"), Some(5));
        assert_eq!(find("CODE--more-a_b-c"), Some(4));
        assert_eq!(find("不存在"), None);
        assert_eq!(find(""), None);
    }
}
