## Context

- Whit 的界面文字都是 Rust 源码里的字符串字面量。写的时候是照用户本机 VS Code 的中文界面抄的，有的照 1.85 中文语言包的旧译文改写，有的凭感觉翻译（如「确定要放弃 'a.rs' 中的更改吗?」「签出已分离…」「打开文件(HEAD)」）。
- 用户的 VS Code 是 1.117，中文语言包却停在 1.85（2024-02）。这套组合下 git 扩展 429 条提示里有 169 条、VS Code 本体约一半文字显示英文。用户已决定以「1.117 + 能装上的最新中文包」为准。
- 能装在 1.117 上的最新中文包是 `MS-CEINTL.vscode-language-pack-zh-hans` 1.110.2026050117：市场上 1.110 之后直接是 1.118，1.118 包要求 `vscode ^1.118.1`。按它算，git 扩展的提示只有 2 条、菜单命令 0 条、本体 127 个键没有译文。
- VS Code 显示一段文字的规则（已核对）：
  - 本体：`out/nls.keys.json` 给出每条文字的模块和键，`out/nls.messages.json` 是英文；语言包 `translations/main.i18n.json` 的 `contents[模块][键]` 有译文就用译文，否则用英文。
  - git 扩展的菜单命令：`extensions/git/package.nls.json` 的键，查语言包 `vscode.git.i18n.json` 的 `package`。
  - git 扩展的提示：`dist/main.js` 里 `l10n.t("英文")` 的英文原文本身就是键，查同一文件的 `bundle`。键不同（哪怕只差大小写，如 `Restore file` 与 `Restore File`）就显示英文。
  - 有的英文直接写死在源码里，没走 `l10n.t`，永远是英文。例如 `git.cleanAll` 混合情况的正文最后两行，以及设置页标题后的 ` - Modified`。
- 第一轮自动核对（scratchpad 里的原型脚本）：Whit 215 条中文字面量，126 条逐字一致，其余是改写过的、拼接的，或 Whit 自有的文字。其中规格里引用到的差异已逐条查准，见第 4 条。

## Goals / Non-Goals

**Goals:**

- 每条与 VS Code 有对应的界面文字，都能说出它对应 VS Code 的哪个键，并且由脚本验证逐字相同。
- 已实现部分的偏差一次改完，规格同步。
- 后续 parity 提案里按 1.85 语言包定的文案按新基准改正。
- 以后每份提案实施时都用同一个脚本核对，不再靠人眼对照。

**Non-Goals:**

- 不做运行时的多语言机制，界面只有简体中文一种。
- 不核对图标、颜色、尺寸，只核对文字。
- 不处理 VS Code 本身的翻译质量问题：语言包的译文有错字或怪异写法（如「以用户…重试。」），也照用，这是「逐字相同」的代价，已与用户的原则一致。

## Decisions

### 1. 基准：1.117 + 中文包 1.110.2026050117，版本写死在脚本里

**信号**：用户的 VS Code 装上最新中文包后实际显示的文字。这由两样东西唯一决定：VS Code 本身的版本（决定英文原文和键）和语言包版本（决定译文）。两者都写死在脚本里：VS Code 读 `/Applications/Visual Studio Code.app`，并检查它的 `package.json` 版本是 1.117.x，不是就报错停止；语言包从市场下载固定版本的 VSIX，缓存到 `target/vscode-strings/`。

- **备选 A**：读用户本机 `~/.vscode/extensions` 里装的语言包。否决：那是 1.85，正是要摆脱的基准；而且换一台机器结果就不同。
- **备选 B**：用 1.118 包补 1.110 包缺的键。否决：1.118 包装不到 1.117 上，用户的 VS Code 不会显示那些译文；实测 1.118 包反而缺 557 个本体键（模块改名），比 1.110 包缺得多。
- 升级 VS Code 时，同时改脚本里的两个版本号，重跑脚本，按报告改文字。

### 2. 对照表：每条字面量记下它在 VS Code 里的来源

新增 `scripts/vscode_strings.json`，键是 Whit 源码里的字面量（原样，含 `{}`、`{name}` 等格式占位符），值是来源，四种之一：

- `{"core": "<模块>#<键>"}`：VS Code 本体，如 `vs/workbench/contrib/files/electron-browser/fileActions.contribution#revealInMac`。
- `{"git": "<package.nls 键>"}`：git 扩展的菜单命令，如 `command.revealFileInOS.mac`。
- `{"git_message": "<英文原文>"}`：git 扩展 `l10n.t` 的提示。
- `{"hardcoded": "<说明>"}`：VS Code 源码里写死的英文，字面量本身就是英文；说明写在 VS Code 的哪一处。
- `{"whit": "<说明>"}`：Whit 自有的文字，VS Code 没有对应。说明写在哪里显示、为什么没有对应。

比较前两边都做同样的规整：`{0}`、`{name}`、`{}` 都视为同一个占位符；去掉 macOS 菜单上不显示的助记符（`&&`、`(&&F)`）。其余字符（空格、全角半角标点、`...` 与 `…`）一律逐字比较。

**拼接的文字按 VS Code 的拼法拆开**：VS Code 把一条提示拼成几段时（如 `git.cleanAll` 混合情况的 `${n} ${o}${a}` 加写死的英文结尾），Whit 的代码也拆成同样的几段字面量，每段各自进表。这样每段都有唯一来源，拼法和 VS Code 一样，不需要在表里描述模板。

- **备选**：在 Rust 代码里给每个字面量加注释写来源，脚本读注释。否决：注释和字面量隔着行，重构时容易脱节；集中的表一眼能看出覆盖情况，也方便升级 VS Code 时整体重查。
- **备选**：运行时按键从内嵌的译文表里取字（像 VS Code 自己的 `nls`）。否决：要内嵌几 MB 的译文和一套查表机制，换来的只是几百条固定文字；字面量加离线核对已经能保证逐字相同。

### 3. 核对脚本 `scripts/vscode_strings.py`

写法与 `scripts/file_icons.py` 一致：Python 3 标准库，从 `/Applications/Visual Studio Code.app` 读 VS Code，结果打印到终端。

- **收集**：扫描 `src/**/*.rs` 里的字符串字面量，跳过 `src/workbench/tests/`、`tests.rs` 和 `#[cfg(test)] mod tests` 之后的部分、整行注释。收集含中文的字面量，以及对照表里出现过的英文字面量。
- **报告三类问题**，有任何一类就以非零状态退出：
  1. 源码里有含中文的字面量，表里没有（新加的文字没登记）。
  2. 表里的来源算出的显示文字与字面量规整后不同，打印「Whit 写的」「VS Code 显示的」「英文原文」。
  3. 表里的键在源码里已经找不到（文字删了，表没删）。
- **找不到来源时的提示**：对第 1 类，用 `difflib` 在 VS Code 的所有显示文字、以及新旧两个语言包的译文里找最接近的几条，打印对应的键，方便登记。scratchpad 原型已经验证这条路能找出大多数改写过的文字。
- **性能**：一次运行要读约 1.9 万条本体文字和 2 MB 的 git 扩展源码，在几秒内完成，不进 `cargo test`（依赖本机装的 VS Code 和网络下载），作为每份 parity 提案的检查点手动运行，与 `file_icons.py` 相同。

### 4. 本次要改的文字

规格里引用到、已逐条查准的（来源见各行）：

| Whit 现在 | VS Code 显示 | 来源 |
|---|---|---|
| 确定要放弃 '{}' 中的更改吗? | 是否确实要放弃“{0}”中的更改? | git `Are you sure you want to discard changes in '{0}'?` |
| 确定要放弃 {} 个文件中的所有更改吗? + 说明 | 是否确实要放弃 {0} 个文件中的全部更改?\n\n此操作不可撤消!\n如果继续操作，你当前的工作集将永久丢失。（整段是正文，没有说明） | git 同名多行提示 |
| 确定要恢复 '{}' 吗? / 确定要恢复所有 {} 个文件吗? | 是否确实要还原“{0}”? / 是否确定要还原全部 {0} 个文件? | git `Are you sure you want to restore …` |
| 恢复文件 / 恢复所有 {} 个文件 | 还原文件 / 还原所有 {0} 文件 | git `Restore File`、`Restore All {0} Files` |
| 确定要删除以下未跟踪的文件吗: '{}'? | 是否确实要删除以下未跟踪的文件： '{0}'？{1} | git，`{1}` 在移到废纸篓时为空 |
| 确定要删除这 {} 个未跟踪的文件吗? | 是否确实要删除 {0} 个未跟踪的文件? {1} | 同上（问号后的空格是译文原样） |
| 你可以从废纸篓中恢复此文件。/ 这些文件。 | 您可以从回收站还原此文件。/ 这些文件。 | git `You can restore this file from the Trash.` |
| 移到废纸篓 | 移动到回收站 | git `Move to Trash` |
| 放弃所有 {} 个已跟踪的文件 | 放弃所有 {0} 个跟踪的文件 | git `Discard All {0} Tracked Files` |
| 混合情况的正文 | `{未跟踪的问句} {说明}` + git `\n\nAre you sure you want to discard changes in '{0}'?`（或 `… ALL changes in {0} files?`，其译文丢了开头的空行，照样）+ 写死的英文 `\n\nThis is IRREVERSIBLE!\nYour current working set will be FOREVER LOST if you proceed.` | `git.cleanAll` |
| 没有暂存的更改，是否暂存全部更改并直接提交？ | 没有可提交的暂存更改。\n\n是否要暂存所有更改并直接提交? | git |
| 提交并推送 / 提交并同步 | 提交和推送 / 提交和同步（VS Code 带图标 `{0}`，Whit 的菜单不带图标，只取文字部分） | git `{0} Commit & Push`、`{0} Commit & Sync` |
| 打开文件(HEAD) | 打开文件 (HEAD) | git `command.openHEADFile` |
| 在访达中显示（源代码管理右键菜单） | 在查找器中显示 | git `command.revealFileInOS.mac` |
| 签出已分离… | 签出已分离...（VS Code 前面带图标 `{0}`） | git `{0} Checkout detached...` |
| 此文件是二进制文件或使用了不支持的文本编码，所以无法在编辑器中显示。 | 此文件是二进制文件或使用了不受支持的文本编码，所以无法在文本编辑器中显示。 | 本体 `binaryEditor#binaryError` |
| 活动栏位置的说明和四个选项的说明 | 控制活动栏相对于主边栏和辅助侧栏的位置。/ 在主侧栏的一侧和辅助侧栏的顶部显示活动栏。/ 在主边栏和辅助边栏上方显示活动栏。/ 在主侧栏和辅助侧栏的底部显示活动栏。/ 在主边栏和辅助边栏中隐藏活动栏。 | 本体 `workbench.contribution#activityBarLocation` 等 |

只在代码里、规格没有引用的差异，由脚本逐条报告后修正。原型已经发现的有：快速选择框提示「{}(按 "Enter" …)」少了一个空格（本体 `quickInput#inputModeEntryDescription`），「筛选设置」应为「筛选器设置」（`settingsEditor2#filterInput`），「更多操作…」应为「更多操作...」，「提交信息」应为「提交消息」，「此操作不可撤销」应为「此操作不可撤消」。修正时若发现规格里还有引用，同步补 MODIFIED。

不在本次改的文字：

- 「上一处更改」「下一处更改」「切换为内联视图」等 diff 标题栏按钮：`diff-editor-parity` 整体重做这些按钮，文字随它改。
- 菜单栏（「关于 Whit」「打开文件夹…」等）：`workbench-shell-parity` 整体重做菜单。
- git 失败、冲突提示：`branches-statusbar-parity` 重做失败提示。
- 图片预览的「以源文本形式重新打开」等：属于工作区里另一个会话未提交的图片预览改动，本次只在对照表里登记来源（或标为 Whit 自有），文字由那份工作的负责方确认后再改。

### 5. 后续提案的连带修改

这份提案排在 `diff-editor-parity` 之前归档。后续提案的 MODIFIED 块是以主规格为底稿写的，凡是本次改了的要求，它们的块里也要换成新文字；它们按 1.85 语言包定成英文的文案，也要按新基准重查：

- `editor-tabs-parity`、`explorer-parity`：「Reveal in Finder」→「在 Finder 中显示」（本体 `fileActions.contribution#revealInMac`）；「Configure Editors」→「配置编辑器」（`editor.contribution#configureEditors`）；保存失败通知的「Revert」→「还原」（`textFileSaveErrorHandler#revert`）；「以用户…重试。」等其它几条新包里不变。`editor-tabs-parity` 对 `source-control`「右键菜单」的修改（「在查找器中显示」）并入本提案，从那份删掉。
- `settings-editor-parity`：「Copy Setting as URL」→「将设置复制为 URL」（`settingsTree#copySettingAsURLLabel`）；` - Modified` 后缀在源码里写死，仍是英文。
- 各提案「已定的取舍」里「语言包没有翻译、显示英文」的理由一并改写。

这些是规划文档的修改，在本提案确认后用 openspec-update-change 写入，并重跑归档链模拟。

## Risks / Trade-offs

- [VS Code 自己的译文不通顺，Whit 照抄后也不通顺（如「以用户…重试。」「是否确实要删除 2 个未跟踪的文件? 」末尾的空格）] → 这是用户「完全一样」原则的直接结果，在 Non-Goals 写明，不在 Whit 侧修。
- [对照表登记错了来源，脚本仍然报「一致」] → 来源选错时显示文字通常也不同，脚本会报第 2 类；剩下的风险在于同一译文出现在多个键下。登记时以 VS Code 源码里这个位置实际调用的键为准，design 第 2 条的「拼接按 VS Code 拆开」让每段都能在源码里找到对应的 `l10n.t` 或 `localize`。
- [市场下架旧版本语言包，脚本下载失败] → 下载失败时提示手动放置 VSIX 的路径；`target/` 里的缓存在成功下载一次后一直可用。
- [以后 VS Code 升级、语言包换版本，文字大面积变化] → 脚本能一次列出全部差异；升级本身是一次有意的决定，按报告改即可。
- [用户的 VS Code 仍停在 1.85 包，看到的和 Whit 不一样] → 已告知用户，更新语言包后两边一致。
