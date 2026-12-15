# workbench-layout Specification Delta

## MODIFIED Requirements

### Requirement: 状态栏

状态栏 SHALL 位于窗口底部，左侧显示分支（分支图标 + 分支名）与同步入口（见 `source-control` 的「分支与同步状态」）。当前标签是文件标签且没有显示 Markdown 预览时，右侧 SHALL 显示光标位置 `行 <行号>，列 <列号>`（见 `file-editor` 的「文件编辑」），以及它左边的 blame 项（规则见 `git-blame` 的「状态栏 blame 项」）。未打开仓库时，状态栏 SHALL 不显示分支、同步信息、光标位置和 blame 项。

#### Scenario: 状态栏内容

- **WHEN** 打开位于 `test` 分支、有未提交改动、落后上游 6 个提交的仓库
- **THEN** 状态栏左侧显示 `test*` 和 `6↓ 0↑`

#### Scenario: 光标位置

- **WHEN** 当前标签是文件标签，光标在第 3 行第 1 列
- **THEN** 状态栏右侧显示 `行 3，列 1`；切换到 diff 标签后不再显示

#### Scenario: blame 项的位置

- **WHEN** 当前标签是仓库内已跟踪的 `a.rs`，光标已移到第 16 行
- **THEN** 状态栏右侧从左到右依次是 blame 项（提交图标和 `李飞 (4 天前)`）和 `行 16，列 1`

#### Scenario: 显示 Markdown 预览

- **WHEN** 当前标签是已跟踪的 `a.md`，状态栏右侧显示着 blame 项和 `行 16，列 1`，用户打开它的预览
- **THEN** 右侧的 blame 项和光标位置都消失，左侧的分支与同步入口不变

### Requirement: 恢复文件夹的工作状态

每个文件夹 SHALL 记住它最后一次打开时的工作状态，并在之后任何一次打开它时（启动恢复、菜单、欢迎页、命令行）恢复：打开的标签及其顺序、当前标签、哪个标签是预览标签、哪些标签是固定标签（见 `file-editor` 的「固定标签」）、哪些文件标签显示着 Markdown 预览（见 `markdown-preview`）、侧栏视图、侧栏是否隐藏。磁盘上已不存在的文件，其文件标签 SHALL 不恢复。恢复时窗口里已有的标签（如设置标签）保留，恢复的标签排在其后，重复的不再新开。只记住最近打开列表中的文件夹。未保存的修改 MUST NOT 被恢复。

#### Scenario: 重启后恢复标签

- **WHEN** 仓库 A 打开着 `a.rs`、预览中的 `b.rs` 和 `c.rs (工作树)` 三个标签，当前是 `a.rs`，侧栏是资源管理器；用户退出后重新启动
- **THEN** 窗口显示 A，标签依次为 `a.rs`、斜体的 `b.rs`、`c.rs (工作树)`，当前是 `a.rs`，侧栏是资源管理器

#### Scenario: 从欢迎页再次打开

- **WHEN** 用户在仓库 A 中隐藏了侧栏并打开了 `a.rs`，关闭文件夹后从「最近」列表再次打开 A
- **THEN** 侧栏是隐藏的，`a.rs` 标签恢复

#### Scenario: 文件已被删除

- **WHEN** 上次打开着 `a.rs` 和 `old.rs`，`old.rs` 已在磁盘上删除，用户再次打开该仓库
- **THEN** 只恢复 `a.rs` 标签

#### Scenario: 恢复 Markdown 预览

- **WHEN** 仓库 A 打开着显示预览的 `a.md` 和显示源码的 `b.md`，用户退出后重新启动
- **THEN** `a.md` 仍显示预览，从文档开头开始；`b.md` 显示源码
