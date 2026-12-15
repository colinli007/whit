use std::{
    collections::BTreeMap,
    fs,
    path::Path,
    sync::{Mutex, atomic::AtomicBool},
};

use super::*;

fn query(pattern: &str) -> SearchQuery {
    SearchQuery { pattern: pattern.into(), ..Default::default() }
}

fn regex(pattern: &str) -> SearchQuery {
    SearchQuery { regex: true, ..query(pattern) }
}

fn compile(query: SearchQuery) -> CompiledQuery {
    CompiledQuery::new(query).unwrap_or_else(|error| panic!("{error}"))
}

/// The matched texts.
fn find(query: SearchQuery, text: &str) -> Vec<String> {
    let matches = compile(query).search_text(text);
    matches.iter().map(|found| found.matched_text().to_owned()).collect()
}

fn folder(files: &[(&str, &str)]) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    for (path, text) in files {
        let path = dir.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    dir
}

fn run_with(
    query: SearchQuery,
    root: &Path,
    open: &[OpenFile],
) -> (BTreeMap<String, usize>, bool) {
    let files = Mutex::new(BTreeMap::new());
    let never = AtomicBool::new(false);
    let limited = compile(query).run(root, open, &never, &|file| {
        let path = file.path.strip_prefix(root).unwrap_or(&file.path).display().to_string();
        files.lock().unwrap().insert(path, file.matches.len());
    });
    (files.into_inner().unwrap(), limited.unwrap())
}

fn files(query: SearchQuery, root: &Path) -> Vec<String> {
    run_with(query, root, &[]).0.into_keys().collect()
}

#[test]
fn case_and_whole_words() {
    assert_eq!(find(query("foo"), "Foo foo"), ["Foo", "foo"]);
    let exact = SearchQuery { case_sensitive: true, ..query("foo") };
    assert_eq!(find(exact, "Foo foo"), ["foo"]);
    let word = |pattern| SearchQuery { whole_word: true, ..query(pattern) };
    assert_eq!(find(word("cat"), "cat category"), ["cat"]);
    assert_eq!(find(word("你的"), "交给你的当前工作区"), ["你的"]);
    assert_eq!(find(query("a.b(*"), "a.b(* axb("), ["a.b(*"]);
}

#[test]
fn regular_expressions() {
    assert_eq!(find(regex(r"fn \w+_args"), "fn parse_args()"), ["fn parse_args"]);
    assert_eq!(find(regex("foo(?!bar)"), "foobaz foobar"), ["foo"]);
    assert_eq!(find(regex(r"(\w)\1"), "book"), ["oo"]);
    assert_eq!(find(regex("^a$"), "a\r\nb\r\na"), ["a", "a"]);
    assert_eq!(find(regex(r"\u4f60"), "你好"), ["你"]);
    let error = |pattern| CompiledQuery::new(regex(pattern)).err().unwrap();
    assert_eq!(error("foo("), "unclosed group");
    assert!(error("(?<=a+)b").contains("lookbehind"), "{}", error("(?<=a+)b"));
}

#[test]
fn matches_across_lines() {
    let found = compile(query("foo\nbar")).search_text("x\n  foo\r\nbar baz\r\n");
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].range.start, Position { line: 1, column: 2 });
    assert_eq!(found[0].range.end, Position { line: 2, column: 3 });
    assert_eq!(&*found[0].text, "  foo\r\nbar baz");
    assert_eq!(find(regex(r"foo\nbar"), "foo\r\nbar foo\nbar"), ["foo\r\nbar", "foo\nbar"]);
}

#[test]
fn places_and_shared_lines() {
    let found = compile(query("foo")).search_text("a\r\n你foo(foo)\r\nfoo");
    let places: Vec<_> =
        found.iter().map(|found| (found.range.start.line, found.range.start.column)).collect();
    assert_eq!(places, [(1, 3), (1, 7), (2, 0)]);
    assert!(Arc::ptr_eq(&found[0].text, &found[1].text));
    assert_eq!(&*found[0].text, "你foo(foo)");
    assert_eq!(&*found[2].text, "foo");
}

#[test]
fn long_lines_keep_what_is_around_each_match() {
    let text = format!("{}foo{}", "你".repeat(5_000), "x".repeat(5_000));
    let found = compile(query("foo")).search_text(&text);
    assert_eq!(found[0].range.start.column, 15_000);
    assert_eq!(found[0].matched_text(), "foo");
    assert!(found[0].text.len() <= 1_250, "{}", found[0].text.len());

    // Thousands of matches on one line take no longer than as many lines.
    let text = "foo,".repeat(15_000);
    let found = compile(query("foo")).search_text(&text);
    assert_eq!(found.len(), 15_000);
    assert_eq!(found[14_999].range.start.column, 14_999 * 4);
}

#[test]
fn searched_files() {
    let dir = folder(&[
        (".gitignore", "target/\n"),
        ("target/a.txt", "foo"),
        ("node_modules/x/index.js", "foo"),
        (".github/workflows/ci.yml", "foo"),
        ("bin.dat", "foo\0foo"),
        ("src/a.rs", "foo"),
    ]);
    assert_eq!(files(query("foo"), dir.path()), [".github/workflows/ci.yml", "src/a.rs"]);
    let everything = SearchQuery { use_excludes: false, ..query("foo") };
    assert_eq!(
        files(everything, dir.path()),
        [".github/workflows/ci.yml", "node_modules/x/index.js", "src/a.rs", "target/a.txt"]
    );
}

#[test]
fn ignore_files_above_the_folder_do_not_count() {
    let dir = folder(&[(".gitignore", "*.rs\n"), ("repo/a.rs", "foo")]);
    assert_eq!(files(query("foo"), &dir.path().join("repo")), ["a.rs"]);
}

#[test]
fn file_patterns() {
    let dir = folder(&[
        ("a.rs", "foo"),
        ("Cargo.toml", "foo"),
        ("README.md", "foo"),
        ("docs/guide.txt", "foo"),
        ("src/b.rs", "foo"),
        ("crates/x/src/c.rs", "foo"),
        ("crates/x/docs/d.ts", "foo"),
    ]);
    let include = |pattern: &str| {
        files(SearchQuery { include: pattern.into(), ..query("foo") }, dir.path())
    };
    let exclude = |pattern: &str| {
        files(SearchQuery { exclude: pattern.into(), ..query("foo") }, dir.path())
    };
    assert_eq!(include("*.rs"), ["a.rs", "crates/x/src/c.rs", "src/b.rs"]);
    assert_eq!(include("src"), ["crates/x/src/c.rs", "src/b.rs"]);
    assert_eq!(include("SRC/"), ["crates/x/src/c.rs", "src/b.rs"]);
    assert_eq!(include("./src"), ["src/b.rs"]);
    assert_eq!(include("./crates/x/src/*.rs"), ["crates/x/src/c.rs"]);
    assert_eq!(include(".ts"), ["crates/x/docs/d.ts"]);
    assert_eq!(
        include("*.rs, *.{toml,md}"),
        ["Cargo.toml", "README.md", "a.rs", "crates/x/src/c.rs", "src/b.rs"]
    );
    assert_eq!(
        exclude("docs"),
        ["Cargo.toml", "README.md", "a.rs", "crates/x/src/c.rs", "src/b.rs"]
    );
    assert_eq!(
        exclude("./crates, *.md"),
        ["Cargo.toml", "a.rs", "docs/guide.txt", "src/b.rs"]
    );
    let inside = dir.path().join("crates");
    let outside = SearchQuery { include: "../docs".into(), ..query("foo") };
    assert!(files(outside, &inside)[0].ends_with("docs/guide.txt"));
    let missing = compile(SearchQuery { include: "/no/such".into(), ..query("foo") });
    let error = missing.run(dir.path(), &[], &AtomicBool::new(false), &|_| {});
    assert_eq!(error.unwrap_err(), "找不到搜索路径: /no/such");
}

#[test]
fn open_files() {
    let dir = folder(&[("a.rs", "foo"), ("b.rs", "foo"), ("c.md", "foo")]);
    let open = |name: &str, text: Option<&str>| OpenFile {
        path: dir.path().join(name).into(),
        text: text.map(Into::into),
    };
    let open = [open("a.rs", Some("foo foo")), open("c.md", None)];
    let (found, _) = run_with(query("foo"), dir.path(), &open);
    assert_eq!(found, [("a.rs", 2), ("b.rs", 1), ("c.md", 1)].map(|(p, n)| (p.into(), n)).into());

    let only = SearchQuery { open_editors_only: true, ..query("foo") };
    let (found, _) = run_with(only.clone(), dir.path(), &open);
    assert_eq!(found, [("a.rs", 2), ("c.md", 1)].map(|(p, n)| (p.into(), n)).into());
    let only = SearchQuery { include: "*.rs".into(), ..only };
    let (found, _) = run_with(only, dir.path(), &open);
    assert_eq!(found, [("a.rs".to_owned(), 2)].into());
}

#[test]
fn stops_at_the_limit_and_when_cancelled() {
    let dir = folder(&[("a.txt", &"e\n".repeat(50_000))]);
    let (found, limited) = run_with(query("e"), dir.path(), &[]);
    assert_eq!((found["a.txt"], limited), (MAX_RESULTS, true));

    let cancelled = AtomicBool::new(true);
    let compiled = compile(query("e"));
    let found = compiled.run(dir.path(), &[], &cancelled, &|file| panic!("{:?}", file.path));
    assert!(!found.unwrap());
}

/// Every match replaced, in a text of its own.
fn replace(query: SearchQuery, preserve_case: bool, replacement: &str, text: &str) -> String {
    let replacer = Replacer::new(replacement, &query, preserve_case);
    let compiled = compile(query);
    let edits: Vec<_> = compiled
        .search_text(text.trim_start_matches('\u{feff}'))
        .iter()
        .map(|found| (found.range.clone(), replacer.replacement(&compiled, found)))
        .collect();
    apply_to_bytes(text, &edits)
}

#[test]
fn replacement_text() {
    assert_eq!(replace(regex(r"(\w+)_args"), false, "$1Options", "parse_args"), "parseOptions");
    assert_eq!(replace(regex(r"get_(\w+)"), false, r"get\u$1", "get_name"), "getName");
    assert_eq!(replace(regex(r"(\w+)-(\w+)"), false, r"\U$2-\l\u$1", "foo-BAR"), "BAR-fOo");
    assert_eq!(replace(regex("b+"), false, "[$&|$0|$$|$7]", "abbc"), "a[bb|bb|$|$7]c");
    assert_eq!(replace(regex("a"), false, r"x\ty\\n", "a"), "x\ty\\n");
    assert_eq!(replace(query("a"), false, r"$1\n", "a"), r"$1\n");
    // The look-ahead still sees what follows the match.
    assert_eq!(replace(regex(r"(\w)(?=!)"), false, "<$1>", "ab!"), "a<b>!");
    assert_eq!(replace(query("foo"), false, "", "a foo b"), "a  b");
}

#[test]
fn preserving_case() {
    let keep = |replacement: &str, text: &str| {
        replace(query(&text.to_lowercase()), true, replacement, text)
    };
    assert_eq!(["foo", "Foo", "FOO"].map(|text| keep("bar", text)), ["bar", "Bar", "BAR"]);
    assert_eq!(keep("new-name", "Old-Text"), "New-Name");
    assert_eq!(keep("new_name", "OLD_text"), "NEW_name");
    assert_eq!(keep("BarBaz", "fooBar"), "barBaz");
}

#[test]
fn writing_replacements() {
    let bar = |text: &str| replace(query("foo"), false, "bar", text);
    assert_eq!(bar("foo x foo\r\ny\nfoo"), "bar x bar\r\ny\nbar");
    assert_eq!(bar("\u{feff}foo\r\n"), "\u{feff}bar\r\n");
    assert_eq!(replace(query("a\nb"), false, "c\nd", "a\r\nb\r\n"), "c\r\nd\r\n");

    // Places the file no longer has.
    let at = |line, column| Position { line, column };
    let edit = |from: Position, to: Position| vec![(from..to, "bar".to_owned())];
    assert_eq!(apply_to_bytes("a\nb\n", &edit(at(9, 0), at(9, 3))), "a\nb\nbar");
    assert_eq!(apply_to_bytes("a\r\nb", &edit(at(0, 4), at(0, 7))), "abar\r\nb");
    assert_eq!(apply_to_bytes("你好", &edit(at(0, 1), at(0, 4))), "bar好");
}

/// The same searches with VS Code's own `rg` and the arguments VS Code gives
/// it, file by file. Run on demand, with a bigger folder to compare the time:
/// `WHIT_SEARCH_FOLDER=… cargo test --release --lib same_as_rg -- --ignored --nocapture`
#[test]
#[ignore = "needs VS Code"]
fn same_as_rg() {
    const RG: &str = "/Applications/Visual Studio Code.app/Contents/Resources/app/\
                      node_modules/@vscode/ripgrep/bin/rg";
    let root = std::env::var("WHIT_SEARCH_FOLDER").unwrap_or(env!("CARGO_MANIFEST_DIR").into());
    let root = Path::new(&root);
    let include = |glob: &str| SearchQuery { include: glob.into(), ..query("pub fn") };
    let exclude = |glob: &str| SearchQuery { exclude: glob.into(), ..query("pub fn") };
    // Each with the arguments of `getRgArgs` that depend on it.
    let cases: Vec<(SearchQuery, Vec<&str>)> = vec![
        (query("searcher"), vec!["--fixed-strings", "searcher"]),
        (query("a.b("), vec!["--fixed-strings", "a.b("]),
        (
            SearchQuery { whole_word: true, ..query("git") },
            vec!["--regexp", r"\bgit\b"],
        ),
        (
            SearchQuery { case_sensitive: true, ..query("Self") },
            vec!["--case-sensitive", "--fixed-strings", "Self"],
        ),
        (regex(r"Self \{$"), vec!["--engine", "auto", "--regexp", r"Self \{$"]),
        (
            regex(r"Self \{$\n *\w+$"),
            vec!["--engine", "auto", "--multiline", "--regexp", r"Self \{$\r?\n *\w+$"],
        ),
        (
            regex(r"(?<!-> )Self \{$"),
            vec!["--engine", "auto", "--regexp", r"(?<!-> )Self \{$"],
        ),
        (
            regex(r"\}\n\nfn"),
            vec!["--engine", "auto", "--multiline", "--regexp", r"\}\r?\n\r?\nfn"],
        ),
        (
            regex(r"\W$"),
            vec!["--engine", "auto", "--multiline", "--regexp", r"\W$"],
        ),
        (
            regex(r"impl(?! Render) \w+"),
            vec!["--engine", "auto", "--regexp", r"impl(?! Render) \w+"],
        ),
        (
            query("{\n    let"),
            vec!["--engine", "auto", "--multiline", "--regexp", "\\{\\r?\\n    let"],
        ),
        (include("*.rs"), vec!["-g", "**/*.rs/**", "-g", "**/*.rs", "--fixed-strings", "pub fn"]),
        (
            include("./src/git"),
            vec![
                "-g", "!*", "-g", "/src", "-g", "/src/git", "-g", "/src/git/**",
                "--fixed-strings", "pub fn",
            ],
        ),
        (
            exclude("tests, *.md"),
            vec![
                "-g", "!**/tests/**", "-g", "!**/tests", "-g", "!**/*.md/**", "-g", "!**/*.md",
                "--fixed-strings", "pub fn",
            ],
        ),
    ];
    for (query, args) in cases {
        let mut rg = std::process::Command::new(RG);
        rg.current_dir(root).args(["--hidden", "--no-require-git", "--ignore-case"]);
        rg.args(["--glob-case-insensitive", "--ignore-file-case-insensitive"]);
        let (text, flags) = args.split_last().unwrap();
        let (text, flags) = match flags.last() {
            Some(&"--regexp") => (vec!["--regexp", text], &flags[..flags.len() - 1]),
            _ => (vec!["--", text], flags),
        };
        rg.args(flags);
        for glob in paths::default_excludes() {
            rg.arg("-g").arg(format!("!{glob}"));
        }
        rg.args(["--no-ignore-parent", "--follow", "--crlf", "--no-config", "--no-ignore-global"]);
        rg.arg("--json").args(text).arg(".");

        let started = std::time::Instant::now();
        let output = rg.output().unwrap();
        let rg_time = started.elapsed();
        let mut expected: BTreeMap<String, usize> = BTreeMap::new();
        for line in String::from_utf8_lossy(&output.stdout).lines() {
            let line: serde_json::Value = serde_json::from_str(line).unwrap();
            if line["type"] == "match" {
                let path = line["data"]["path"]["text"].as_str().unwrap();
                let matches = line["data"]["submatches"].as_array().unwrap().len();
                // VS Code shows the first character of a line matched empty.
                *expected.entry(path.trim_start_matches("./").into()).or_default() +=
                    matches.max(1);
            }
        }
        let started = std::time::Instant::now();
        let (found, limited) = run_with(query.clone(), root, &[]);
        let time = started.elapsed();
        let total: usize = expected.values().sum();
        println!("{:>7} {time:>10.1?} rg {rg_time:>10.1?}  {:?}", total, query.pattern);
        if !limited {
            for (path, count) in &found {
                assert_eq!(expected.get(path), Some(count), "{path} {query:?}");
            }
            assert_eq!(found.len(), expected.len(), "{query:?}");
        }
    }
}
