#!/usr/bin/env python3
"""Checks that every UI string in Whit reads exactly as VS Code shows it.

The reference is VS Code 1.117 with the newest official Chinese language pack
that installs on it (MS-CEINTL.vscode-language-pack-zh-hans 1.110.2026050117;
the 1.118 packs need VS Code ^1.118.1). VS Code shows a string as:

- its own strings: the pack's `contents[module][key]` of `main.i18n.json`, the
  module and key coming from `out/nls.keys.json`; English when missing;
- the git extension's commands: `package.nls.json` keys, translated by the
  pack's `package` section of `vscode.git.i18n.json`;
- the git extension's messages: the English text of each `l10n.t(...)` call
  is itself the key into that file's `bundle` section; English when missing;
- the Markdown extension's commands: as the git extension's, from
  `vscode.markdown-language-features.i18n.json`.

`scripts/vscode_strings.json` records where each Whit literal comes from:

    {"core": "<module>#<key>"}          VS Code's own string
    {"git": "<package.nls key>"}        a git extension command title
    {"git_message": "<English>"}        a git extension message
    {"markdown": "<package.nls key>"}   a Markdown extension command title
    {"hardcoded": "<where>"}            English VS Code writes without l10n
    {"whit": "<why>"}                   Whit's own text, no VS Code counterpart

with optional adjustments, each for a way Whit puts VS Code's text on screen:

    "args": ["Whit"]                    fills `{0}`, `{1}`... as VS Code does
                                        (the product name in 「关于 {0}」)
    "without": "{0} " or [...]          drops parts Whit draws apart: the
                                        codicon in front of a quick pick
                                        entry, or the `{0} (`…`)` around a
                                        tab title suffix
    "part": true                        the literal is one piece of VS
                                        Code's text, such as the first
                                        sentence of a setting description
                                        shown above its variable list

Needs VS Code 1.117 in /Applications; downloads the language pack once into
target/vscode-strings/. Run it after changing any UI text:

    python3 scripts/vscode_strings.py
"""
import difflib
import gzip
import io
import json
import re
import sys
import urllib.request
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TABLE = ROOT / "scripts/vscode_strings.json"
VSCODE_APP = Path("/Applications/Visual Studio Code.app/Contents/Resources/app")
VSCODE_VERSION = "1.117."
PACK_VERSION = "1.110.2026050117"
PACK_URL = (
    "https://marketplace.visualstudio.com/_apis/public/gallery/publishers/"
    f"MS-CEINTL/vsextensions/vscode-language-pack-zh-hans/{PACK_VERSION}/vspackage"
)
CACHE = ROOT / "target/vscode-strings"
GIT_MESSAGE = re.compile(r"""l10n\.t\((["'`])((?:\\.|(?!\1).)*)\1""", re.S)
CJK = re.compile(r"[　-〿一-鿿＀-￯]")


def normalize(text):
    """What the comparison ignores: which placeholder syntax a string uses,
    and the menu mnemonics macOS never shows."""
    text = text.replace("{{", "\0").replace("}}", "\1")
    text = re.sub(r"\{[^{}]*\}", "{}", text)
    text = re.sub(r"\(&&\w\)", "", text).replace("&&", "")
    return text.replace("\0", "{").replace("\1", "}")


# ---------------------------------------------------------------- VS Code


def check_vscode():
    version = json.loads((VSCODE_APP / "package.json").read_text())["version"]
    if not version.startswith(VSCODE_VERSION):
        sys.exit(f"VS Code {version} found; the reference is {VSCODE_VERSION}x. "
                 "Update VSCODE_VERSION and PACK_VERSION together.")


def language_pack():
    """The pack's translations directory, downloaded once."""
    directory = CACHE / PACK_VERSION
    marker = directory / "extension/translations/main.i18n.json"
    if marker.exists():
        return marker.parent
    try:
        with urllib.request.urlopen(PACK_URL, timeout=60) as response:
            data = response.read()
    except OSError as error:
        sys.exit(f"Downloading the language pack failed ({error}). Download\n  {PACK_URL}\n"
                 f"and unzip it into {directory}.")
    if data[:2] == b"\x1f\x8b":
        data = gzip.decompress(data)
    with zipfile.ZipFile(io.BytesIO(data)) as vsix:
        for name in vsix.namelist():
            if name.startswith("extension/translations/") or name == "extension/package.json":
                vsix.extract(name, directory)
    return marker.parent


def extension_package(pack, name):
    """(English, shown) of each `package.nls.json` key of a built-in extension."""
    translated = json.loads((pack / f"extensions/vscode.{name}.i18n.json").read_text())["contents"]["package"]
    strings = {}
    for key, text in json.loads((VSCODE_APP / f"extensions/{name}/package.nls.json").read_text()).items():
        text = text if isinstance(text, str) else text.get("message", "")
        strings[key] = (text, translated.get(key, text))
    return strings


class VsCode:
    """What VS Code shows for each source."""

    def __init__(self, pack):
        english = json.loads((VSCODE_APP / "out/nls.messages.json").read_text())
        keys = [(module, key) for module, ks in json.loads((VSCODE_APP / "out/nls.keys.json").read_text()) for key in ks]
        core = json.loads((pack / "main.i18n.json").read_text())["contents"]
        self.core = {f"{m}#{k}": (english[i], core.get(m, {}).get(k, english[i])) for i, (m, k) in enumerate(keys)}
        self.git = extension_package(pack, "git")
        self.markdown = extension_package(pack, "markdown-language-features")
        git = json.loads((pack / "extensions/vscode.git.i18n.json").read_text())["contents"]
        self.git_source = (VSCODE_APP / "extensions/git/dist/main.js").read_text()
        self.git_messages = {}
        for quote, body in GIT_MESSAGE.findall(self.git_source):
            if quote != "`":
                body = body.replace("\\n", "\n").replace("\\'", "'").replace('\\"', '"')
            self.git_messages[body] = git["bundle"].get(body, body)
        self.workbench_source = (VSCODE_APP / "out/vs/workbench/workbench.desktop.main.js").read_text()

    def shows(self, source):
        """(English, shown) for a table entry, or an error message."""
        if "core" in source:
            hit = self.core.get(source["core"])
            return hit or f"no VS Code string {source['core']}"
        if "git" in source:
            hit = self.git.get(source["git"])
            return hit or f"no git command title {source['git']}"
        if "markdown" in source:
            hit = self.markdown.get(source["markdown"])
            return hit or f"no Markdown command title {source['markdown']}"
        if "git_message" in source:
            english = source["git_message"]
            if english not in self.git_messages:
                return f"no git message {english!r}"
            return english, self.git_messages[english]
        return None

    def hardcoded(self, text):
        return text in self.git_source or text in self.workbench_source

    def everything(self):
        """Every (source, English, shown), for suggestions."""
        for key, (english, shown) in self.core.items():
            yield {"core": key}, english, shown
        for key, (english, shown) in self.git.items():
            yield {"git": key}, english, shown
        for key, (english, shown) in self.markdown.items():
            yield {"markdown": key}, english, shown
        for english, shown in self.git_messages.items():
            yield {"git_message": english}, english, shown


# ---------------------------------------------------------------- Whit


def string_literals(text):
    """Every "..." literal in Rust source, unescaped, with its line, leaving
    out comments, char literals and lifetimes."""
    i, line, n = 0, 1, len(text)
    while i < n:
        c = text[i]
        if c == "\n":
            line += 1
        elif text.startswith("//", i):
            i = text.find("\n", i)
            if i < 0:
                return
            continue
        elif text.startswith("/*", i):
            end = text.find("*/", i)
            line += text.count("\n", i, end)
            i = end + 2
            continue
        elif c == "'":
            # A char literal: 'x', '\n', '\u{..}'; anything else is a lifetime.
            m = re.match(r"'(\\u\{[0-9a-fA-F]+\}|\\.|[^\\'])'", text[i:])
            if m:
                i += m.end()
                continue
        elif c == "r" and re.match(r'r#*"', text[i:]) and not (text[i - 1].isalnum() or text[i - 1] == "_"):
            hashes = re.match(r'r(#*)"', text[i:]).group(1)
            start = i + 2 + len(hashes)
            end = text.find('"' + hashes, start)
            yield line, text[start:end]
            line += text.count("\n", i, end)
            i = end + 1 + len(hashes)
            continue
        elif c == '"':
            start, i, out = line, i + 1, []
            while text[i] != '"':
                if text[i] == "\\":
                    escape = text[i + 1]
                    if escape == "\n":  # line continuation: drop the leading space
                        line += 1
                        i += 2
                        while text[i] in " \t\n":
                            line += text[i] == "\n"
                            i += 1
                        continue
                    out.append({"n": "\n", "t": "\t", "0": "\0", "r": "\r"}.get(escape, escape))
                    if escape == "u":
                        m = re.match(r"u\{([0-9a-fA-F]+)\}", text[i + 1:])
                        out[-1] = chr(int(m.group(1), 16))
                        i += 1 + m.end()
                        continue
                    i += 2
                    continue
                if text[i] == "\n":
                    line += 1
                out.append(text[i])
                i += 1
            yield start, "".join(out)
        i += 1


def whit_literals():
    """Literal -> places, for the app's code (tests left out)."""
    found = {}
    for path in sorted((ROOT / "src").rglob("*.rs")):
        relative = path.relative_to(ROOT).as_posix()
        if "/tests/" in relative or path.name == "tests.rs":
            continue
        text = path.read_text()
        cut = re.search(r"#\[cfg\(test\)\]\s*mod tests\s*\{", text)
        if cut:
            text = text[:cut.start()]
        for line, literal in string_literals(text):
            found.setdefault(literal, []).append(f"{relative}:{line}")
    return found


# ---------------------------------------------------------------- check


def suggestions(vscode, literal, limit=3):
    target = normalize(literal)
    shown = {}
    for source, english, text in vscode.everything():
        shown.setdefault(normalize(text), (source, english, text))
    close = difflib.get_close_matches(target, list(shown), n=limit, cutoff=0.6)
    return [shown[c] for c in close]


def main():
    check_vscode()
    vscode = VsCode(language_pack())
    table = json.loads(TABLE.read_text())
    literals = whit_literals()
    unregistered, wrong, stale = [], [], []

    for literal, places in literals.items():
        if CJK.search(literal) and literal not in table:
            unregistered.append((literal, places))
    for literal, source in table.items():
        if literal not in literals:
            stale.append(literal)
            continue
        if "hardcoded" in source:
            if not vscode.hardcoded(literal):
                wrong.append((literal, literals[literal], "not in VS Code's source", literal))
            continue
        if "whit" in source:
            continue
        result = vscode.shows(source)
        if isinstance(result, str):
            wrong.append((literal, literals[literal], result, ""))
            continue
        english, shown = result
        for index, argument in enumerate(source.get("args", [])):
            shown = shown.replace("{%d}" % index, argument)
        without = source.get("without", [])
        for piece in [without] if isinstance(without, str) else without:
            shown = shown.replace(piece, "", 1)
        same = (normalize(literal) in normalize(shown)) if source.get("part") else normalize(shown) == normalize(literal)
        if not same:
            wrong.append((literal, literals[literal], shown, english))

    for literal, places in unregistered:
        print(f"unregistered {literal!r}  {places[0]}")
        for source, english, shown in suggestions(vscode, literal):
            print(f"    maybe {json.dumps(source, ensure_ascii=False)}: {shown!r}")
    for literal, places, shown, english in wrong:
        print(f"differs      {literal!r}  {places[0]}")
        print(f"    VS Code shows {shown!r}" + (f"  (English {english!r})" if english else ""))
    for literal in stale:
        print(f"stale        {literal!r}: no longer in the source")
    total = len(unregistered) + len(wrong) + len(stale)
    print(f"{len(table)} registered; {len(unregistered)} unregistered, {len(wrong)} differ, {len(stale)} stale")
    sys.exit(1 if total else 0)


if __name__ == "__main__":
    main()
