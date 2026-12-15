# Third-party notices

Whit is licensed under the MIT license (see `LICENSE`). It includes or
adapts the following works, which keep their own licenses.

## gpui-component

`vendor/gpui-component` is a copy of [gpui-component](https://github.com/longbridge/gpui-kit)
0.9.1, Copyright 2024 - 2026 Longbridge, licensed under the Apache License 2.0
(`vendor/gpui-component/LICENSE-APACHE`). Whit modifies it: each changed file
says so at its top, and `patches/` holds every change against the release.

## gpui-base

`vendor/gpui-base` is a copy of gpui-base 0.9.1 from the same repository,
Copyright 2024 - 2026 Longbridge, licensed under the Apache License 2.0
(`vendor/gpui-base/LICENSE-APACHE`). Whit modifies it in the same way: each
changed file says so at its top, and `patches/` holds every change.

## Visual Studio Code

Parts of Whit follow the source of [Visual Studio Code](https://github.com/microsoft/vscode)
1.117, under the MIT license below:

- the indentation and bracket pair guides (`vendor/gpui-component/src/diff/guides.rs`),
  ported from `guidesTextModelPart.ts` and `indentGuides.ts`;
- the diff overview ruler (`vendor/gpui-component/src/diff/overview.rs`), from
  `overviewRulerFeature.ts`, `overviewZoneManager.ts` and `scrollbarState.ts`;
- the settings page's search (`src/settings_search.rs`), ported from
  `LocalSearchProvider` and `SettingMatches` in `preferencesSearch.ts`, the
  result ordering of `settingsTreeModels.ts` and `matchesWords` in `filters.ts`;
- the quick pick's matching and ordering (`src/workbench/quick_input/filter.rs`),
  ported from `matchesFuzzy` and `matchesCamelCase` in `filters.ts` and from
  `compareEntries` and `compareAnything` (`quickInputTree.ts`, `comparers.ts`);
- searching and replacing across files (`src/search/`, `src/workbench/search_*.rs`),
  following `ripgrepTextSearchEngine.ts`, `queryBuilder.ts`, `replace.ts` and
  the search view of `contrib/search`;
- the Monokai Dimmed colors (`assets/themes/monokai-dimmed.json`) and the default
  colors in `src/theme.rs`, from `extensions/theme-monokai-dimmed` and VS Code's
  color registry.

```
MIT License

Copyright (c) 2015 - present Microsoft Corporation

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## tree-sitter-javascript

`vendor/gpui-component/src/highlighter/languages/javascript/highlights-jsx.scm`
is adapted from `queries/highlights-jsx.scm` of
[tree-sitter-javascript](https://github.com/tree-sitter/tree-sitter-javascript) 0.23.1,
Copyright (c) 2014 Max Brunsfeld, under the MIT license: the same terms as the
license above, with that copyright line.

## vscode-icons

The file icons in `assets/file-icons/icons` come from
[vscode-icons](https://github.com/vscode-icons/vscode-icons), Copyright (c) 2016
Roberto Huertas. The icons are licensed under
[CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/) and are used
unmodified. The extension's code, from whose icon theme `assets/file-icons/theme.json`
is derived, is under the MIT license (`assets/file-icons/LICENSE-vscode-icons.txt`).
Branded icons remain under their owners' copyright and trademarks.

## Codicons

The icons in `assets/codicons/icons` come from
[Codicons](https://github.com/microsoft/vscode-codicons) 0.0.46-24, VS Code's icon
font, Copyright (c) Microsoft Corporation. The icons are licensed under
[CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) (`assets/codicons/LICENSE-codicons.txt`)
and are used unmodified.

## ripgrep

Searching across files uses the libraries [ripgrep](https://github.com/BurntSushi/ripgrep)
is made of (`ignore`, `grep-searcher`, `grep-matcher`, `grep-regex`, `grep-pcre2`,
with `pcre2` and `pcre2-sys`), Copyright (c) 2015 Andrew Gallant, under the MIT
license: the same terms as the license above, with that copyright line.

## PCRE2

The executable contains [PCRE2](https://github.com/PCRE2Project/pcre2) 10.46, linked
statically through `pcre2-sys`. Original API code Copyright (c) 1997-2012 University
of Cambridge, new API code Copyright (c) 2016-2024 University of Cambridge; its
just-in-time compiler, sljit, Copyright Zoltan Herczeg (hzmester@freemail.hu), under
the first two of these conditions and the same disclaimer:

```
Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are met:

    * Redistributions of source code must retain the above copyright notice,
      this list of conditions and the following disclaimer.

    * Redistributions in binary form must reproduce the above copyright
      notice, this list of conditions and the following disclaimer in the
      documentation and/or other materials provided with the distribution.

    * Neither the name of the University of Cambridge nor the names of its
      contributors may be used to endorse or promote products derived from
      this software without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS"
AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE
IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE
ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT OWNER OR CONTRIBUTORS BE
LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR
CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF
SUBSTITUTE GOODS OR SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS
INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN
CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE)
ARISING IN ANY WAY OUT OF THE USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE
POSSIBILITY OF SUCH DAMAGE.
```
