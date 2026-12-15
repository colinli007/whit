//! The file patterns of 「包含的文件」 and 「排除的文件」, turned into the folders to
//! walk and the globs `rg` gets with `-g`: VS Code's `parseSearchPaths`
//! (`queryBuilder.ts`) and `getRgArgs` (`ripgrepTextSearchEngine.ts`).
use std::path::{Component, Path, PathBuf};

use ignore::overrides::{Override, OverrideBuilder};

use super::SearchQuery;

/// The defaults of VS Code's `files.exclude` and `search.exclude`.
const DEFAULT_EXCLUDES: &[&str] = &[
    "**/.git",
    "**/.svn",
    "**/.hg",
    "**/.DS_Store",
    "**/Thumbs.db",
    "**/node_modules",
    "**/bower_components",
    "**/*.code-search",
];

#[cfg(test)]
pub fn default_excludes() -> &'static [&'static str] {
    DEFAULT_EXCLUDES
}

/// One folder to search.
pub struct Scope {
    pub root: PathBuf,
    /// The patterns as `rg` would get them, default excludes included.
    pub walk: Override,
    /// The user's own patterns only. A file open in an editor is held to these
    /// alone, as in VS Code (`pathIncludedInQuery`): having it open says more
    /// than an ignore file does.
    pub open_files: Override,
}

/// A pattern that names a place: an absolute, `~/`, `./` or `../` path.
struct SearchPath {
    folder: PathBuf,
    pattern: Option<String>,
}

#[derive(Default)]
struct Patterns {
    /// Globs that match at any depth.
    anywhere: Vec<String>,
    paths: Vec<SearchPath>,
}

pub fn scopes(query: &SearchQuery, root: &Path) -> Result<Vec<Scope>, String> {
    let include = parse(&query.include, root);
    let exclude = parse(&query.exclude, root);

    // Places named by the include patterns replace the folder itself; several
    // patterns in one place make one scope.
    let mut folders: Vec<(PathBuf, Vec<String>)> = Vec::new();
    for SearchPath { folder, pattern } in include.paths {
        let ix = folders.iter().position(|(f, _)| *f == folder).unwrap_or_else(|| {
            folders.push((folder, Vec::new()));
            folders.len() - 1
        });
        folders[ix].1.extend(pattern);
    }
    if folders.is_empty() {
        folders.push((root.to_path_buf(), Vec::new()));
    }
    if folders.iter().all(|(folder, _)| !folder.exists()) {
        return Err(format!("找不到搜索路径: {}", folders[0].0.display()));
    }

    let mut scopes = Vec::new();
    'folders: for (folder, mut includes) in folders {
        let mut excludes = exclude.anywhere.clone();
        for path in &exclude.paths {
            let Some(inside) = within(&path.folder, &folder) else { continue };
            match (inside.as_str(), &path.pattern) {
                ("", None) => continue 'folders,
                ("", Some(pattern)) => excludes.push(pattern.clone()),
                (inside, None) => {
                    excludes.push(inside.to_owned());
                    excludes.push(format!("{inside}/**"));
                }
                (inside, Some(pattern)) => excludes.push(format!("{inside}/{pattern}")),
            }
        }
        includes.extend(include.anywhere.iter().cloned());
        let defaults = DEFAULT_EXCLUDES.iter().map(|glob| glob.to_string());
        let open_files = globs(&folder, &includes, &excludes)?;
        if query.use_excludes {
            excludes.extend(defaults);
        }
        scopes.push(Scope { walk: globs(&folder, &includes, &excludes)?, open_files, root: folder });
    }
    Ok(scopes)
}

/// `path` relative to `folder` when it is inside, with `/` between its parts.
fn within(path: &Path, folder: &Path) -> Option<String> {
    Some(path.strip_prefix(folder).ok()?.to_string_lossy().into_owned())
}

fn parse(patterns: &str, root: &Path) -> Patterns {
    let mut parsed = Patterns::default();
    for pattern in split(patterns, ',') {
        let pattern = pattern.trim();
        if pattern.is_empty() {
            continue;
        }
        let pattern = match (pattern.strip_prefix('~'), dirs::home_dir()) {
            (Some(rest), Some(home)) if rest.is_empty() || rest.starts_with('/') => {
                format!("{}{rest}", home.display())
            }
            _ => pattern.to_owned(),
        };
        let named = pattern.starts_with('/')
            || [".", ".."].contains(&pattern.as_str())
            || pattern.starts_with("./")
            || pattern.starts_with("../");
        if named {
            parsed.paths.extend(search_path(&pattern, root));
            continue;
        }
        // `.ts` means `*.ts`.
        let pattern = pattern.trim_end_matches('/');
        let pattern = match pattern.starts_with('.') {
            true => format!("*{pattern}"),
            false => pattern.to_owned(),
        };
        for glob in [format!("**/{pattern}/**"), format!("**/{pattern}")] {
            parsed.anywhere.push(glob.replace("**/**", "**"));
        }
    }
    parsed
}

/// The folder a path names and the glob under it. Whatever the pattern finds
/// can be a file or a folder, so it also stands for everything below.
fn search_path(pattern: &str, root: &Path) -> Vec<SearchPath> {
    let (path, glob) = match pattern.find(['*', '{', '}', '(', ')', '[', ']', '?']) {
        Some(special) => match pattern[..special].rfind('/') {
            Some(0) => ("/", Some(&pattern[1..])),
            Some(slash) => (&pattern[..slash], Some(&pattern[slash + 1..])),
            None => (pattern, None),
        },
        None => (pattern, None),
    };
    let glob = glob.map(|glob| glob.trim_end_matches('/')).filter(|glob| !glob.is_empty());
    let (folder, inside) = match path.strip_prefix('.') {
        // Inside the opened folder: search that folder, limited to the path.
        Some(rest) if rest.is_empty() || rest.starts_with('/') => {
            (root.to_path_buf(), Some(rest.trim_matches('/')).filter(|rest| !rest.is_empty()))
        }
        _ => (normalize(&root.join(path)), None),
    };
    let pattern = match (inside, glob) {
        (Some(inside), Some(glob)) => Some(format!("{inside}/{glob}")),
        (Some(one), None) | (None, Some(one)) => Some(one.to_owned()),
        (None, None) => None,
    };
    let below = pattern.as_ref().filter(|pattern| !pattern.ends_with("**"));
    let below = below.map(|pattern| SearchPath {
        folder: folder.clone(),
        pattern: Some(format!("{pattern}/**")),
    });
    [SearchPath { folder: folder.clone(), pattern }].into_iter().chain(below).collect()
}

/// Resolves `.` and `..` without asking the disk.
fn normalize(path: &Path) -> PathBuf {
    let mut normal = PathBuf::new();
    for part in path.components() {
        match part {
            Component::ParentDir => {
                normal.pop();
            }
            Component::CurDir => {}
            part => normal.push(part),
        }
    }
    normal
}

fn globs(root: &Path, includes: &[String], excludes: &[String]) -> Result<Override, String> {
    let mut globs = OverrideBuilder::new(root);
    // VS Code's `--glob-case-insensitive`, everywhere but on Linux.
    globs.case_insensitive(true).map_err(|error| error.to_string())?;
    let mut add = |glob: &str| globs.add(glob).map(|_| ()).map_err(|error| error.to_string());
    let anchored = |glob: &str| match glob.starts_with("**") || glob.starts_with('/') {
        true => glob.to_owned(),
        false => format!("/{glob}"),
    };
    let (deep, placed): (Vec<_>, Vec<_>) = includes.iter().partition(|g| g.starts_with("**"));
    if !placed.is_empty() {
        // Leave everything out, then let in each folder on the way, so the walk
        // never enters the others.
        add("!*")?;
        for glob in placed.into_iter().flat_map(|glob| expand_braces(glob)) {
            let parts = split(&glob, '/');
            for end in 1..=parts.len() {
                add(&anchored(&parts[..end].join("/")))?;
            }
        }
    }
    for glob in deep {
        add(glob)?;
    }
    for glob in excludes {
        add(&format!("!{}", anchored(glob)))?;
    }
    globs.build().map_err(|error| error.to_string())
}

/// Splits at `separator`, except inside `{}` and `[]`.
fn split(text: &str, separator: char) -> Vec<&str> {
    let (mut parts, mut start) = (Vec::new(), 0);
    let (mut braces, mut brackets) = (false, false);
    for (ix, c) in text.char_indices() {
        match c {
            '{' => braces = true,
            '}' => braces = false,
            '[' => brackets = true,
            ']' => brackets = false,
            c if c == separator && !braces && !brackets => {
                parts.push(&text[start..ix]);
                start = ix + c.len_utf8();
            }
            _ => {}
        }
    }
    if start < text.len() {
        parts.push(&text[start..]);
    }
    parts
}

/// `a{b,c}d` is `abd` and `acd`. Nested braces are left as they are.
fn expand_braces(glob: &str) -> Vec<String> {
    let Some(open) = glob.find('{') else { return vec![glob.to_owned()] };
    let Some(close) = glob[open..].find('}').map(|ix| open + ix) else {
        return vec![glob.to_owned()];
    };
    let options = &glob[open + 1..close];
    if options.contains('{') {
        return vec![glob.to_owned()];
    }
    let rest = expand_braces(&glob[close + 1..]);
    let options = options.split(',').flat_map(|option| {
        rest.iter().map(move |rest| format!("{}{option}{rest}", &glob[..open]))
    });
    options.collect()
}

/// A path's text as a pattern that matches only it.
pub fn escape_glob(path: &str) -> String {
    path.chars().fold(String::new(), |mut escaped, c| {
        match c {
            '?' | '*' | '[' | ']' => escaped.extend(['[', c, ']']),
            c => escaped.push(c),
        }
        escaped
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commas_split_outside_braces() {
        assert_eq!(split("*.rs, *.{toml,md}", ','), ["*.rs", " *.{toml,md}"]);
        assert_eq!(expand_braces("a{b,c}/{d,e}"), ["ab/d", "ab/e", "ac/d", "ac/e"]);
    }

    #[test]
    fn named_places() {
        let place = |pattern: &str| {
            let path = search_path(pattern, Path::new("/r/repo")).remove(0);
            (path.folder.display().to_string(), path.pattern)
        };
        let root = || "/r/repo".to_owned();
        assert_eq!(place("./src"), (root(), Some("src".into())));
        assert_eq!(place("./src/*.rs"), (root(), Some("src/*.rs".into())));
        assert_eq!(place("./*.rs"), (root(), Some("*.rs".into())));
        assert_eq!(place("./"), (root(), None));
        assert_eq!(place("."), (root(), None));
        assert_eq!(place("../other/*.rs"), ("/r/other".into(), Some("*.rs".into())));
        assert_eq!(place("/abs/dir"), ("/abs/dir".into(), None));
    }
}
