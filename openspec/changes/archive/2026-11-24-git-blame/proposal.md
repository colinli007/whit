## Why

用 Claude / Codex 改代码时，经常需要知道某一行是谁、在哪次提交里、为什么改的。现在 Whit 里只能切到终端跑 `git blame`。VS Code 1.117 的 git 扩展自带 blame：光标所在行行尾有一段灰字，状态栏有一项，悬停能看到提交详情，还能一键打开那次提交的全部改动。Whit 已经能编辑文件，这是查看改动时最常用的一项能力，所以这次补上。

## What Changes

- **行尾 blame 灰字**（VS Code 的 `git.blame.editorDecoration`）
  - 文件标签里，每个光标所在行的行尾向右空 50 像素，显示 `${subject}, ${authorName} (${authorDateAgo})`，颜色是 `editorInlayHint.foreground`。
  - 有未暂存或未保存改动的行显示「尚未提交」，只有已暂存改动的行显示「尚未提交(暂存)」。
  - **与 VS Code 不同**：Whit 默认打开（VS Code 默认关闭）。
- **状态栏 blame 项**（`git.blame.statusBarItem`，默认打开）
  - 位于状态栏右侧、「行 x，列 y」左边，显示 `提交图标 ${authorName} (${authorDateAgo})`。
  - 点击打开那次提交；悬停显示和灰字相同的详情卡片。
- **blame 详情卡片**
  - 内容：作者、相对时间和完整时间、共同创作者、完整提交信息、改动统计（已更改 N 个文件、插入、删除）。
  - 按钮：「打开提交」（短哈希）、「复制提交哈希」、「打开设置」（打开设置页并搜索 `git.blame`）。
- **提交标签**（VS Code 的 `git.viewCommit`）
  - 编辑区新增第四种标签，标题 `<短哈希> - <提交标题>`。
  - 用多文件 diff 显示这次提交相对第一个父提交的全部改动，并滚动到发起时所在的文件。
  - 之后的「源代码管理图形」（scm-graph）点提交时也打开这个标签。
- **新增 6 个设置**，设置页同时新增字符串输入框控件：
  - `git.blame.editorDecoration.enabled`
  - `git.blame.editorDecoration.template`
  - `git.blame.editorDecoration.disableHover`
  - `git.blame.statusBarItem.enabled`
  - `git.blame.statusBarItem.template`
  - `git.blame.ignoreWhitespace`
- **组件库**：给 vendor 的 gpui-base 编辑器加「行尾渲染回调」（在每行文字之后画调用方给的元素）和读取全部光标的接口。同步新增 `patches/` 里的补丁文件。

## 不做的事

- 头像，以及托管服务提供的「在 GitHub 上打开」等按钮、提交信息里的 issue 链接。
- 提交信息里 `:emoji:` 短代码替换成表情。
- 「切换 Git Blame 编辑器效果 / 状态栏项」命令。Whit 没有命令面板，开关都在设置页里。
- 鼠标悬停任意一行就显示 blame。和 VS Code 一样，只跟随光标。
- diff 标签、只读 git 版本标签里的 blame；整个文件逐行的 blame 视图。
- `git.commitShortHashLength` 设置。短哈希固定 7 位。
- 文件历史、行历史、上一个 / 下一个提交（以后的 file-history）；源代码管理图形（下一个 change scm-graph）。
- 提交标签里的「全部折叠 / 展开」，以及打开某个文件在该提交时的版本。

## Capabilities

### New Capabilities

- `git-blame`：编辑器里逐行的 blame 信息。包括数据从哪来、什么时候显示、未提交行的规则、行尾灰字、状态栏项、详情卡片。
- `commit-diff`：查看一个提交的全部改动。包括提交标签的打开方式、标题、内容、去重和滚动到指定文件。

### Modified Capabilities

- `file-editor`：「多标签」「标签的外观」新增提交标签这一种。
- `workbench-layout`：「编辑区」新增提交标签的按钮、面包屑和内容；「状态栏」新增 blame 项。
- `settings`：「设置项」新增 6 个 blame 设置，并注明 `git.blame.editorDecoration.enabled` 的默认值与 VS Code 不同。
- `settings-editor`：「设置项的显示」新增字符串输入框控件和 6 个设置项。

## Impact

- 代码：
  - `src/git/`：新增 `blame.rs`（解析 `git blame --incremental`、读取 HEAD / 暂存区版本、提交详情、提交 patch），在 `mod.rs` 里构造命令。
  - `src/workbench/` 新增 blame 控制器（缓存、行号映射、触发时机）和详情卡片。
  - 改动的文件：
    - `file_buffer.rs`：把光标和内容变化通知给 blame。
    - `editor.rs`、`editor_group.rs`：提交标签。
    - `status_bar.rs`：blame 项。
    - `settings.rs`、`settings_editor.rs`：新设置和字符串控件。
- 组件库：
  - `vendor/gpui-base` 的编辑器加行尾渲染回调和 `cursor_offsets()`。
  - 新增 `patches/gpui-base-line-end-renderer.patch`，并更新 README 的补丁说明。
- 依赖：不新增。行号映射用已有的 `similar`。
- 与在途改动 `scm-vscode-parity` 的关系：两者都给 `TabKey` 加标签种类（它加只读 git 版本标签）。先合入的一方定下写法，另一方照着改。
- 测试：
  - git 层单测：blame 解析、行号映射、模板格式化。
  - 无头界面测试：状态栏文字、编辑器上的附注、打开提交标签。
  - `tests/visual.rs`：新增行尾灰字、详情卡片、提交标签的截图场景。
