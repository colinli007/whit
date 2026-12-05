# Whit

English | [简体中文](README.zh-CN.md)

A git client for reviewing and committing changes, with the layout and interactions of VS Code's Source Control view (VS Code 1.117). The UI and code colors are VS Code's Monokai Dimmed, code is set in Fira Code 14px (with ligatures; falls back to the system monospace font when it is not installed), and file icons come from vscode-icons (see "File icons" below). The UI text is in Simplified Chinese, matching VS Code with the Chinese language pack; the names below are those of VS Code in English.

- **Welcome page**: shown when no folder is open; "Recent" lists recently opened repositories (up to 50 are kept, 10 shown by default).
- **Multiple windows**: ⇧⌘N or File → New Window opens another window; each window opens its own repository and they share the "Recent" list. Opening a repository that another window already shows brings that window forward. Closing the last window keeps Whit running (click the Dock icon for a new one); ⌘Q asks each window with unsaved edits in turn, and the next launch restores the windows, their tabs and side bars.
- **Source Control sidebar**: commit message (⌘Enter commits). The action button below the input changes with the repository state as in VS Code: with changes it is "Commit" with a dropdown (Commit / Commit (Amend) / Commit & Push / Commit & Sync); without changes it is "Sync Changes N↓ M↑" or "Publish Branch"; when a merge or rebase stops on conflicts it is "Continue". Files are grouped into "Merge Changes", "Staged Changes" and "Changes"; hovering a file row offers Open, Stage, Unstage and Discard Changes.
- **Editor**: clicking a file shows its full side-by-side diff (unchanged lines are not folded). Long lines are clipped within each column and both columns scroll horizontally together. Switch between side-by-side and inline, and jump to the previous / next change. Indent guides and bracket pair guides are drawn as in VS Code (click in the code to highlight the current indent block and bracket pair), and the overview ruler on the right shows changes (deletions in the left lane, additions in the right; the gray slider is the visible range and can be clicked, dragged and scrolled).
- **Status bar**: branch name (with `*` when there are changes), click for "Checkout to"; `↓ ↑` incoming / outgoing commit counts, click to sync; "Publish Branch" when the branch has no upstream; no sync entry on a detached HEAD. On the right, the cursor's blame and its line and column.
- **Git blame** (as VS Code's git extension, with the line-end text on by default): in a file git tracks, each line with a cursor ends with `subject, author (when)` 50px past its text; lines changed and not committed say "Not Committed Yet" (staged or not) once the cursor moves. The status bar shows `author (when)` for the main cursor and opens the commit when clicked. Hovering either shows the commit: author and date, co-authors, the whole message, files changed with insertions and deletions, and links to open the commit, copy its hash and open the blame settings. A file is blamed once as HEAD has it and the editor's lines are mapped onto HEAD's with an in-process line diff, so moving the cursor and typing run no git; blames (20 files) and commit details (100) are cached until HEAD moves.
- **Commit tab**: a commit's changes against its first parent, every file under its header (as VS Code's `git.viewCommit` multi-diff editor), scrolled to the file it was opened from.
- **"…" menu** (structured like VS Code's): Pull, Push, Checkout to..., Fetch, and the "Commit", "Changes", "Pull, Push" and "Branch" submenus.
- **Branches**: a VS Code-style Quick Pick (centered at the top of the window, type to filter). Check out branches / remote branches / tags (a remote branch gets a local tracking branch); when local changes block a checkout, choose Stash & Checkout / Migrate Changes / Force Checkout. Create a branch, create one from a chosen ref, check out detached; rename and delete local / remote branches; merge and rebase, click "Continue" once conflicts are resolved and staged, or abort the merge / rebase; publish a branch (choosing the remote when there are several).
- **⇧⌘C Open New External Terminal**: opens a new Ghostty window or tab in the repository root, or with no repository in the active file's folder; requires Ghostty.
- **Settings** (⌘, or Whit → Preferences → Settings, also with no folder open): VS Code's Settings editor in a tab, with search (including `@modified`), the "User" scope and a `{}` button that opens `settings.json`. It lists only the settings Whit has: `workbench.activityBar.location` (`default`, `top`, `bottom`, `hidden`; ⇧⌘E and ⌃⇧G switch views without the activity bar), `git.confirmSync`, `git.enableSmartCommit`, `git.suggestSmartCommit` and the six `git.blame.*` settings (`git.blame.editorDecoration.enabled` defaults to `true`, where VS Code's is `false`).

The view refreshes when files change on disk, after every write operation, and with the refresh button in the Source Control title bar (like VS Code, there is no key for it).

## Notes on write operations

- Staging, committing, pulling and pushing call your local `git`, follow your git configuration, and run the repository's hooks (pre-commit and so on) and commit signing, exactly as in a terminal.
- Opening and browsing a repository never runs external programs from its configuration (fsmonitor, external diff and textconv are turned off for reads, blame included).
- Remote authentication uses only the credentials already set up on your machine (ssh-agent, Keychain, credential helpers). An operation that would need a password or passphrase fails with a message; set up authentication in a terminal and retry.
- Discarding an untracked file deletes it permanently, after a confirmation.
- "Force Checkout" throws away all uncommitted changes and deletes untracked files; deleting a branch that is not fully merged asks once more.
- The recent projects list is stored in `~/Library/Application Support/Whit/recent.json`.
- Settings are stored in `~/Library/Application Support/Whit/settings.json` under VS Code's setting names. It is read as VS Code reads its own (comments and trailing commas allowed), and a change edits only its own key, keeping everything else in the file as written; a value set back to its default is removed. Edits made to the file elsewhere apply within a second; while it does not parse, the last settings that did stay in effect.

## Download

Download the `.dmg` from [Releases](https://github.com/colinli007/whit/releases/latest): `aarch64` for Apple silicon, `x64` for Intel. Requires macOS 12 or later and `git`.

Open the `.dmg` and drag Whit into Applications. The app is not notarized by Apple, so the first launch is blocked with "Apple could not verify…". Either:

- click "Open Anyway" at the bottom of System Settings → Privacy & Security, or
- run `xattr -dr com.apple.quarantine /Applications/Whit.app` in a terminal, then open it as usual.

To release a new version, bump `version` in `Cargo.toml`, commit, and push a matching tag (for example `git tag v0.2.0 && git push origin v0.2.0`). GitHub Actions builds the `.dmg` for both architectures and attaches them to that tag's release.

## Performance

Idle memory after opening the same frontend project (1813 tracked files) with each app's out-of-the-box defaults and doing nothing else (Activity Monitor's "Memory", summed over the whole process tree, median of 12 samples):

| App | Memory | Processes |
|---|---|---|
| **Whit 0.1.0** | **79.4 MB** | 1 |
| Zed 1.28.1 | 171.9 MB | 2 |
| VS Code 1.117.0 | 583.3 MB | 9 |

See [docs/performance.md](docs/performance.md) for the setup, the method and a per-process breakdown; `scripts/memory_bench.sh` reproduces it.

## Building

- Rust (stable, edition 2024)
- On macOS, Xcode's Metal Toolchain (Xcode → Settings → Components), which gpui needs to compile its shaders
- `git` installed at runtime

## Running

```sh
cargo run --release -- <repository path>
```

Started without a path, it shows the welcome page; open a folder with "Open…", cmd-O or a recent project.

## Tests

- `cargo test`: unit tests for git reads and writes, and headless UI tests that drive the whole window on gpui's test platform (clicks, keystrokes and confirmation dialogs are simulated; no window is shown).
- `cargo test --features visual-tests --test visual`: screenshot tests. They use the real macOS platform and Metal renderer with the window off screen at (-10000, -10000) and never focused; events are injected into the app and screenshots are read back from the renderer into `target/visual-shots/`. They never move the mouse or steal focus, and run while the screen is locked. Native confirmation dialogs are replaced with in-window ones (button ids `prompt-<label>`) so they can be captured and clicked. AppKit must run on the main thread, so this test target has its own `main` (`harness = false`); scenarios are registered in `main` in `tests/visual.rs`.
- `cargo test --features visual-tests --test native_shell`: what AppKit itself is handed, which both other platforms drop. It runs the real `NSApplication`, reads back the menu bar (titles, key equivalents, the selectors AppKit sends itself) and the Dock menu, calls the application delegate the way the Dock does on a click, and checks the window state written as the last window closes. Its one window is transparent and lets the pointer through; nothing is clicked or typed.

## File icons

The file icons in the sidebar rows, editor tabs and breadcrumbs come from [vscode-icons](https://github.com/vscode-icons/vscode-icons), live in `assets/file-icons/` and are embedded at compile time. Icons are picked by VS Code's rules: file name → longest extension → the file's language → default icon.

`assets/file-icons/` is generated by `python3 scripts/file_icons.py`, which reads VS Code and the installed vscode-icons extension from `/Applications`: the extension's icon theme, and the languages declared by VS Code's built-in extensions (which extensions and file names belong to which language). No other extensions or user settings are read, so the same versions of VS Code and vscode-icons produce the same result on any machine. Run it again after either updates. The icons are licensed under CC BY-SA 4.0 and the extension code under MIT (see `assets/file-icons/README.md`); brand icons remain the property of their owners.

## Bundled gpui-component patches

`vendor/gpui-component` is a copy of gpui-component 0.9.1 that replaces the upstream crate through `[patch.crates-io]` in `Cargo.toml`, licensed under Apache 2.0 (`vendor/gpui-component/LICENSE-APACHE`). There are thirteen changes:

- Without wrapping, the diff component splits the width evenly between the two columns, clips code within each column, and scrolls all rows of both columns with one shared horizontal offset (like VS Code's side-by-side diff); upstream sizes each column to its longest line, so long lines push the right column out of the window.
- New `Diff::change_colors` sets the backgrounds of added / removed lines and words directly (to match VS Code's `diffEditor.*` colors); upstream can only multiply theme colors by a fixed opacity.
- Syntax highlighting no longer emits the `local.*` captures of the locals query: upstream disabled only the injections section, and the locals captures override real highlight names such as `variable.parameter`, leaving parameters and the like uncolored in JS/TS/TSX/Ruby/Scala/Lua/Svelte.
- The command palette `Command` gains `search_icon(bool)` (on by default); the Quick Pick uses it to drop the magnifier in front of the search box, as in VS Code.
- TSX uses the full TypeScript highlight query plus JSX rules, and JavaScript gains the JSX rules too: upstream TSX used tree-sitter-typescript's `HIGHLIGHTS_QUERY` on its own, which is only the few dozen lines TypeScript adds on top of JavaScript (meant to be layered over the JS rules), so keywords, strings, function names, numbers and JSX tags in `.tsx` files went uncolored.
- Make the diff look like VS Code's:
  - `Diff::line_height_ratio` (line height = font size × ratio, rounded); the code font size is the theme's `mono_font.size` as is (as in the component's code editor), where upstream also multiplied it by rem/16. Line numbers use the theme's `editor.line_number` color.
  - `Diff::guides(DiffGuideColors)`: indent guides and bracket pair guides drawn with VS Code's algorithm (`src/diff/guides.rs`). Bracket pairs come from the syntax tree, so brackets in strings and comments do not count; the "cursor" is where the mouse was last pressed in the code.
  - `Diff::overview_ruler(true)`: VS Code's diff overview ruler (`src/diff/overview.rs`).
  - The theme's `highlight.syntax` accepts any capture name (such as `type.builtin`) and falls back by dropping suffixes one at a time (`type.builtin` → `type`); upstream accepted a fixed set of 41 names and fell back only to the first segment.
  - JS/TS/TSX highlight rules are split along VS Code's TextMate scopes: `new` / `typeof` and the like are `keyword.operator`; the ternary operator, the colon of type annotations and `...` are operators; built-in types such as `number` are `type.builtin`; the X in `new X()` is `constructor`; both braces of a template string's `${ }` are `punctuation.special`; JSX component tags are `tag.component`, angle brackets `tag.delimiter`, and `{ }` `punctuation.section.embedded`.
- Menus, button tooltips and notifications are drawn at VS Code 1.117's sizes: upstream uses rem-based presets, and the theme's font size of 13 makes rem 13px too, so the presets come out smaller than VS Code. Menus: 13px text, 24px rows, 6px radius, 26px horizontal padding, 4px vertical padding, 1px separators with 5px above and below (20% of the foreground color, i.e. VS Code's `menu.separatorBackground`), 160px minimum width, 8px outer radius. Tooltips: 12px text, 19px line height, 2px 8px padding, 5px radius; tooltips attached to elements (buttons and so on) follow VS Code's pointer hover: shown below by default, 1px from the trigger, 3px radius, with a small arrow pointing at the trigger (which keeps pointing at it when the window edge pushes the tooltip aside). Notifications: 13px text, 22px line height, 10px 5px padding, 18px icon, 4px radius (position and width are set by the app in `NotificationSettings`).
- `diff::detected_language` is public, so the file editor picks the same highlight language for a path as the diff does.
- The diff's unchanged-lines bar always shows the `chevrons-up-down` icon, which Whit draws as VS Code's `unfold` codicon (VS Code shows `$(unfold)` there whether or not part of the region is revealed); upstream showed `chevron-down` until part of it was revealed.
- The diff behaves like VS Code's diff editor (`src/diff/view_state.rs`):
  - `DiffState::view_state` and `show(files, DiffView::Restore(..))` set a diff's view state aside and give it back, as VS Code does for each editor input: scroll position, cursors, selected lines and text, revealed regions and collapsed files; given back with the same files, the prepared syntax is reused too. With changed files every position moves with its text, through a line diff of each side and, around a selection end in rewritten lines, a character diff, so the line at the top of the viewport stays at the top. `set_files` is `show(files, DiffView::Fresh)`.
  - Each side has a cursor, moved by a press in its code (always, not only with guides on) or the end of a line-number selection; the guides follow the side pressed last. `go_to_change(forward)` and `go_to_first_change` replace `next_change` / `previous_change`: VS Code's `goToDiff`, from the modified cursor's line rather than the viewport, wrapping, the change centered (taller ones top-aligned, `revealRangeInCenter`) and centered on the first paint with a height if asked before one. `has_changes` enables the buttons.
  - `effective_mode` is the mode shown: `set_inline_breakpoint` and `set_inline_when_narrow` show a side-by-side diff inline while it, ruler included, is no wider than the breakpoint (VS Code's `renderSideBySideInlineBreakpoint` and `useInlineViewWhenSpaceIsLimited`); `breakpoint_reached` tells when. The measuring paint asks for another frame, since a notify while drawing is dropped.
  - `DiffFile::parse_with_sources(patch, original, modified)`: the hunks and pairing of a patch made from altered copies, each line's text from its source, for comparing lines trimmed while each side shows its own text; `DiffFile::source` is public for making those copies.
  - `DiffState::reveal_position`: the modified side's selected text, selected lines or cursor, and its first line in view (that of the run of lines meeting the selection when regions are folded), as VS Code's `git.openFile` reads the diff to open the file there.
- `Kbd` shows every keystroke of a chord, apart by a space as VS Code's keybinding labels (`⌘K W`), in menus too; upstream showed the first one alone.
- In the command palette, the pointer only draws the theme's `list.hover` background on the row under it (`CommandState::hovered_index`); it no longer moves the highlight, so Enter confirms the row chosen with the keyboard and a click the row clicked, as in VS Code's quick pick. Upstream highlighted the row under the pointer.
- A notification can have several buttons: each `action()` adds one, in a row 10px below the message on the right, as VS Code's buttons container: each button 24px high with `padding: 4px 8px`, 12px text on 16px lines and `margin: 4px 5px`, the first primary and the others secondary. Whether it hides by itself is its own call, VS Code's `sticky` rule: an error with buttons stays until answered, any other notification hides as it would without them. Upstream took one button, beside the message, and kept any notification with it.

The first two are saved as `patches/gpui-component-split-scroll.patch`, the third as `patches/gpui-component-highlight-locals.patch`, the fourth as `patches/gpui-component-command-search-icon.patch`, the fifth as `patches/gpui-component-jsx-highlights.patch`, the sixth as `patches/gpui-component-vscode-editor.patch` (apply after the fifth), and the seventh as `patches/gpui-component-vscode-popups.patch`. Then apply `patches/gpui-component-modification-notices.patch`: as Apache 2.0 requires, it marks the top of every changed file as modified. The eighth change, `patches/gpui-component-language-for-path.patch`, the ninth, `patches/gpui-component-unfold-icon.patch`, the tenth, `patches/gpui-component-diff-view-state.patch`, the eleventh, `patches/gpui-component-kbd-chords.patch`, the twelfth, `patches/gpui-component-command-hover.patch`, and the thirteenth, `patches/gpui-component-notification-actions.patch`, go on last, in that order. To upgrade gpui-kit: copy the new gpui-component into `vendor/gpui-component`, run `patch -p1 < ../../patches/<patch file>` for each patch in order in that directory, merge conflicts by hand, then run `cargo test` and the component's own diff tests (`cargo test --lib diff::`; the component's unit tests reference icons and theme files from the upstream repository, so running them on their own needs the upstream directory layout).

`vendor/gpui-base` is a copy of gpui-base 0.9.1 (also Apache 2.0, `vendor/gpui-base/LICENSE-APACHE`), replaced the same way, with three changes. The first, `patches/gpui-base-undo-version.patch`, versions the editor's undo stack the way VS Code's `alternativeVersionId` does: every edit makes a new version and undo / redo return to the version of that step, so a file whose current version equals the one at its last save has no unsaved edits, even after editing and undoing. It adds `InputBaseState::version`, `break_undo_coalescing` (called on save, so that typing afterwards undoes back to the saved version) and `apply_edits` (one undo step that keeps the cursors on their text, for reloading a file changed on disk; the crate's own batch edit puts one cursor at each edit). The second, `patches/gpui-base-line-end-renderer.patch` (applied after the first), is for git blame: `set_line_end_renderer` draws an element the app returns right after the text of each visible, unfolded line (laid out like the fold placeholder, taking no room from the text and letting clicks through to it), and `cursor_offsets` returns the cursor of every selection. The third, `patches/gpui-base-diff-editor.patch` (applied last), is for the diff: `TextSelectionHandle::remap_content_keys` rewrites the keys of a selection one participant holds, so the diff's selected text moves with its text when the files change, and `InputBaseState::set_first_visible_line` scrolls a line to the top at the next layout without moving the cursor or taking the focus, for opening a file where the diff shows it. To upgrade, copy the new gpui-base into `vendor/gpui-base` and apply the three patches in order with `patch -p1` there. Its tests need the upstream layout: copy it to `<dir>/crates/base`, create an empty `<dir>/README.md`, and run `cargo test --features test-support --lib -- input::` in it.

## License

MIT, see `LICENSE`. Third-party works included or adapted (gpui-component, VS Code, tree-sitter-javascript, vscode-icons) keep their own licenses; see `THIRD-PARTY-NOTICES.md`.
