# Proposal

## Why

用户用 Claude/Codex CLI 写代码，改动里经常有 Markdown 文档。Whit 现在只能看源码，表格和长段落很难读，要看排版后的效果只能切回 VS Code。

## What Changes

- Markdown 文件的文件标签在标签栏右侧多一个「打开预览」按钮，⇧⌘V 同样可用。点击后**同一个标签**从源码变成排版后的预览，按钮变成「显示源」，点击回到源码。
- 资源管理器中 Markdown 文件的右键菜单、Markdown 标签的右键菜单都有「打开预览」，点击后打开该文件的标签并显示预览。
- 预览显示编辑器里的当前文字，包括未保存的修改；文件在磁盘上变化后自动更新。
- 切换时保持阅读位置；在预览里双击，回到源码中对应的那一行。
- 预览里的链接可以点：网页用浏览器打开，`#标题` 在页内跳转，指向其他 Markdown 文件的在它的标签里以预览打开，其他文件以普通方式打开。
- 相对路径的本地图片直接显示。
- 重新打开文件夹时，预览状态随标签一起恢复。
- 预览时状态栏不显示光标位置和 blame。

## 不做的事

- **侧边预览、同步滚动、锁定预览**（VS Code 的 `showPreviewToSide`、`toggleLock`）：需要拆分编辑区。
- **数学公式**：VS Code 内置 KaTeX，Whit 没有对应的排版引擎，公式按源文字显示。
- **Mermaid 等图表**：按代码块显示（VS Code 1.117 内置的预览也不画）。
- **网络图片**：不下载，只显示替代文字。Whit 没有配置 HTTP 客户端，也避免一打开仓库里的文档就自动访问外部地址。
- **`markdown.preview.*` 设置项**：固定用 VS Code 的默认值，设置页面不增加条目。
- **预览内查找（⌘F）**、「刷新预览」、预览安全设置。
- **diff 标签、git 版本标签的预览**。
- 预览打开期间，图片文件自身变化不自动刷新；重新进入预览时读取新内容。
- 用 ⇧⌘T 重新打开已关闭的标签时显示源码，不恢复预览状态。

## 已定的取舍

- **原地切换，不新开标签**（用户 2026-12-15 定）。VS Code 的按钮默认在侧边打开，⇧⌘V 新开「预览 xxx.md」标签；Whit 没有拆分编辑区，用户要的是把当前文件变成预览。SVG 的图片与源文本切换已经是这种方式。
- **文案**用 VS Code 中文版的「打开预览」（`markdown.showPreview`）和「显示源」（`markdown.showSource`）。
- **右键菜单里的「打开预览」首期就做**（用户 2026-12-15 定），位置照 VS Code 的 `explorer/context`（`navigation` 组）和 `editor/title/context`（`1_open` 组）。
- **⇧⌘V 只负责进入预览**，在预览中不起作用，与 VS Code 的 `when` 条件一致。
- **外观照 Markdown Preview Enhanced 的默认浅色页面**（用户 2026-12-15 看过实际效果后定）。这是用户 VS Code 里装的扩展，它接管了 ⇧⌘V，用户平时看到的就是它的白底页面。这是对「界面以 VS Code 为准」的一处明确例外，只限预览页面本身；按钮、菜单、快捷键、链接行为仍照 VS Code。扩展右上角的返回顶部、刷新、目录等按钮不做。
- **任务列表**（`- [ ]`）显示为只读复选框，与该扩展相同。

## Capabilities

### New Capabilities

- `markdown-preview`：在文件标签里把 Markdown 文件显示为排版后的预览，包括切换、内容来源、样式、阅读位置、链接、图片和键盘操作。

### Modified Capabilities

- `file-editor`：「文件编辑」中，文件标签显示预览时，状态栏不显示光标位置；「标签右键菜单」多一组「打开预览」。
- `explorer`：「资源管理器的右键菜单」第一组多「打开预览」。
- `workbench-layout`：「状态栏」同上；「恢复文件夹的工作状态」多记一项预览状态。
- `git-blame`：「适用范围」多一种不显示 blame 的情况。

## Impact

- 代码：
  - 新增 `src/workbench/markdown_preview.rs`（预览的状态、样式、链接、锚点）。
  - 改动 `src/workbench/file_buffer.rs`（文件标签显示源码还是预览）、`editor.rs`（按钮与渲染）、`explorer_panel.rs`、`tab_menu.rs`、`tab_actions.rs`（右键菜单）、`src/workbench.rs`（焦点、按位置打开、blame）、`session.rs`、`src/session.rs`、`src/lib.rs`（action 与 ⇧⌘V）、`src/theme.rs`（颜色）。
  - 改动 `vendor/gpui-base`：Markdown 视图按源文位置滚动和取位置，新增补丁 `patches/gpui-base-text-source-position.patch`。
  - 改动 `scripts/vscode_strings.py`：支持核对 `markdown-language-features` 扩展的译文。
- 依赖：不引入新的库；`percent-encoding` 已在依赖树里，改为直接依赖。
- 文档：README 中英文、`CLAUDE.md` 的架构一节。
- 与进行中的 `search-view` 都会改 `file_buffer.rs`、`workbench.rs`、`explorer_panel.rs`、`src/session.rs`，规格上都改 `explorer` 的「资源管理器的右键菜单」。本提案的这条规格以它改后的版本为底稿，**必须在 `search-view` 之后归档**，否则后归档的会盖掉先归档的。建议它完成后再实施；点击搜索结果也要按「跳转到某一行时回到源码」处理。
