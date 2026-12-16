# Proposal

## Why

用户点开 Markdown 文件多半是为了阅读，现在每次都先看到源码，要再点一次「打开预览」。

## What Changes

- 新打开一个 Markdown 文件时，默认直接显示预览。
- 设置页面「扩展 › Markdown」新增一项 `Markdown: Default View`（`markdown.defaultView`）：`preview`（默认，显示预览）或 `source`（显示源码）。改动对之后打开的文件生效，已经打开的标签保持原样。
- 打开时指定了位置的（搜索结果、从 diff 带位置「打开文件」、`#L10` 链接）仍然显示源码。
- 从源代码管理打开有冲突的 Markdown 文件时显示源码，方便处理冲突标记。

## 不做的事

- **`workbench.editorAssociations`**：VS Code 用它把 `*.md` 关联到预览编辑器，是「glob → 编辑器」的表格，能关联任意文件类型。Whit 只有这一处需要选择，不引入通用机制。
- **改设置时切换已打开的标签**：与 VS Code 的编辑器关联一样，只影响之后的打开。
- **按文件记住上次的显示方式**：关闭后再打开（包括 ⇧⌘T）按设置显示。重新打开文件夹时仍按标签各自的状态恢复。
- diff 标签和 git 版本标签不受影响，仍显示源码。

## 已定的取舍

- **默认值是 `preview`**（用户 2026-12-16 定）。VS Code 默认打开源码，这是有意的不同。
- **用 Whit 自有的设置名**：VS Code 没有二选一的对应设置。放在 `markdown.` 前缀下，与 VS Code 的 Markdown 设置同组。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `markdown-preview`：新增「默认显示方式」。
- `settings`：「设置项」多 `markdown.defaultView`，并写明它是 Whit 自有的设置。
- `settings-editor`：目录多「扩展 › Markdown」，列表多一项。
- `workbench-layout`：「恢复文件夹的工作状态」写明恢复不受默认显示方式影响。

## Impact

- 代码：`src/settings.rs`、`src/workbench.rs`、`src/workbench/markdown_tabs.rs`、`src/workbench/session.rs`、`src/workbench/save_failure.rs`。
- `scripts/vscode_strings.json` 登记新文字；README 两份同步。
- 不加依赖，不改 vendor。
