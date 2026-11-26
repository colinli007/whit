## Why

Whit 的界面文字是照用户本机 VS Code 抄的，那台 VS Code 是 1.117，中文语言包却停在 1.85，不少文字其实显示英文。Whit 一部分照旧译文改写，一部分自己翻译，和 VS Code 中文版并不逐字相同。例如放弃更改时 VS Code 问「是否确实要放弃“a.rs”中的更改?」，Whit 问「确定要放弃 'a.rs' 中的更改吗?」。用户的原则是交互与 VS Code 完全一样，并已决定文字以「VS Code 1.117 + 能装在 1.117 上的最新官方中文语言包」为准。后面还有 6 份 parity 提案要写大量界面文字，需要先定下基准和核对手段。

## What Changes

- **定下文字基准**：VS Code 1.117 装上 `MS-CEINTL.vscode-language-pack-zh-hans` 1.110.2026050117（能装在 1.117 上的最新版）后显示的文字。语言包没有译文的、VS Code 源码里写死的英文，照样显示英文。
- **核对脚本 `scripts/vscode_strings.py` 和对照表 `scripts/vscode_strings.json`**：对照表给 Whit 源码里每条界面文字登记它在 VS Code 里的来源（本体的模块和键、git 扩展的命令键或英文原文、写死的英文，或「Whit 自有」）；脚本算出 VS Code 实际显示的文字并逐字比较，报告未登记、不一致、已失效的条目。每份 parity 提案实施时都把它作为检查点。
- **修正已实现部分的文字**，包括：
  - 放弃更改的四种确认框整体照 VS Code 重写，包括混合情况那两行写死的英文。
  - 智能提交的询问。
  - 提交按钮下拉菜单的「提交和推送」「提交和同步」。
  - 「打开文件 (HEAD)」「在查找器中显示」「签出已分离...」。
  - 二进制文件的提示。
  - 活动栏位置的设置说明。
  - 脚本报告的其它差异。
- **后续提案按新基准改文案**：此前按 1.85 语言包定成英文的「Reveal in Finder」「Configure Editors」「Copy Setting as URL」「Revert」改为「在 Finder 中显示」「配置编辑器」「将设置复制为 URL」「还原」；`editor-tabs-parity` 里对源代码管理右键菜单的修改并入本提案。
- `CLAUDE.md` 的「界面文字」规则和常用命令写明这个基准和脚本。

## 不做的事

- 运行时的多语言切换，或从语言包动态取字。界面只有简体中文一种，文字仍是源码里的字面量。
- 修正 VS Code 自己译文的错字、怪异写法或多余空格（如「以用户…重试。」）：照抄。
- diff 标题栏按钮、菜单栏、git 失败与冲突提示的文字：分别由 `diff-editor-parity`、`workbench-shell-parity`、`branches-statusbar-parity` 重做时一并按新基准写，本次不先改。
- 工作区里另一个会话未提交的图片预览、多窗口改动中的文字：只在对照表里登记来源，文字由那份工作确认后再改。
- 把脚本放进 `cargo test`：它依赖本机的 VS Code 和网络下载，只作为手动检查点。
- 图标、颜色、尺寸的核对。

## Capabilities

### New Capabilities

- `ui-text`：界面文字以 VS Code 中文版为准的规则，以及 VS Code 没有对应时 Whit 自有文字的写法。

### Modified Capabilities

- `source-control`：「放弃更改」「放弃更改的确认框」的文案；「提交」的智能提交询问；「提交按钮的下拉菜单」的菜单项；「右键菜单」的「打开文件 (HEAD)」「在查找器中显示」；「右键菜单条目的行为」的「打开文件 (HEAD)」。
- `branches`：「签出到」「签出已分离」的「签出已分离...」和相对时间「现在」；「合并」的冲突提示。
- `file-editor`：「多标签」的「打开设置 (json)」；「标签的外观」「从源代码管理打开文件」的「打开文件 (HEAD)」；「无法编辑的文件」的提示文字。
- `settings-editor`：「页面结构」的「打开设置 (json)」；「设置项的显示」里活动栏位置的说明。
- `git-blame`：「blame 信息的来源」的「现在」；「详情卡片的按钮」的「打开“设置”」。
- `open-repository`：「选择文件夹的入口」「无法查看时的提示」「最近打开的项目」的「打开文件夹...」「打开...」「更多...」。
- `workbench-layout`：「编辑区」的「打开设置 (json)」「上一个更改」「下一个更改」。
- `worktree-diff`：「图片的改动」的「上一个更改」「下一个更改」。

## Impact

- 代码：
  - `src/workbench/discard.rs`（确认框全部重写，混合情况按 VS Code 的拼法拆成几段）。
  - `commit.rs`、`scm_panel.rs`、`scm_actions.rs`、`branches.rs`、`editor.rs`、`quick_input.rs`、`settings_editor.rs`、`src/settings.rs`，以及脚本报告到的其它文件。
  - 改动只涉及字符串。
- 测试：断言旧文字的界面测试同步改写（`src/workbench/tests/discard.rs`、`commit.rs`、`context_menu.rs`、`branches.rs` 等）；截图测试照常通过。
- 新文件：`scripts/vscode_strings.py`、`scripts/vscode_strings.json`。脚本把语言包缓存到 `target/vscode-strings/`，不进仓库。
- 规划文档：`diff-editor-parity`、`editor-tabs-parity`、`workbench-shell-parity`、`explorer-parity`、`branches-statusbar-parity`、`settings-editor-parity` 中引用到本次改动文字的地方，以及按 1.85 语言包定下的英文文案。
- 归档顺序：本提案排在 `diff-editor-parity` 之前。
- 文档：`CLAUDE.md`（界面文字的基准、常用命令加脚本）。
