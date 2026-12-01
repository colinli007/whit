## Why

对照本机 VS Code 1.117 的 git 扩展（`extensions/git/dist/main.js`）和工作台（`workbench.desktop.main.js`）逐项核对后，Whit 的状态栏、分支流程和快速选择框有十来处和 VS Code 不一致。其中几处每天都会看到，或者会误导：

- 状态栏分支名只有一个 `*`，暂存了、合并中、变基中都看不出来；图标永远是分支图标，签出时没有任何进度。
- git 操作失败时弹一个常驻的红色通知，正文是整段 stderr。VS Code 弹模态错误框，只给一行「Git: …」，并提供「打开 GIT 日志」「显示命令输出」。
- 快速选择框里鼠标停在哪一行，回车就确认哪一行，和键盘选的不一致。
- 状态栏在抓取（fetch）时也转圈、也不能点；在没有远程的仓库里照样显示可点的「发布分支」，点了才报错。

这一系列提案把 Whit 全部改成 VS Code 的行为，这是第 6 份，覆盖状态栏、分支流程、快速选择框和 git 失败提示。

## What Changes

- **状态栏分支项**
  - 名字后缀照 VS Code 的 `headLabel`：「更改」组有文件加 `*`，「暂存的更改」组有文件加 `+`，合并或变基进行中加 `!`；变基中再加 ` (正在变基)`。
  - 图标按状态切换：合并中 `git-branch-conflicts`，有暂存 `git-branch-staged-changes`，有更改 `git-branch-changes`，否则 `git-branch`；分离头指针时为 `git-commit`，HEAD 正好是某个标记时为 `tag`。
  - 悬停显示 tooltip，如「whit (Git) - main*+, 签出分支/标记...」。
- **分离头指针与标记**：HEAD 没有分支名时，查找指向同一提交的标记；找到就显示标记名，否则显示 8 位短哈希。提交信息输入框的占位文字随之变化。
- **签出、提交、同步进行中**
  - 签出时分支项的图标换成转动的 `loading`，名字立即换成目标 ref，tooltip 为「正在签出分支/标记...」。
  - 只有签出、提交、同步（含拉取、推送、发布）进行中，分支项和同步项才不可点。抓取、暂存等其它操作期间照常可点，确认后的写操作排在当前操作之后执行。
  - 同步项只在同步、拉取、推送、发布时转圈；抓取、删除远程分支时不转。提交框下方「同步更改」「发布分支」按钮用同一个信号。
- **状态栏同步项**
  - 没有上游时只显示云上传图标，「发布分支」只在 tooltip 里，点击直接发布、不再先问。
  - 有远程但处于分离头指针或还没有提交时，显示不可点的同步图标。
  - 仓库没有任何远程时不显示同步项。
  - tooltip 按方向显示，如「将 1 个提交推送到 origin/main」。
- **同步确认框**：改为警告级，文案「此操作将从“origin/main”中拉取并向其推送提交。」。
- **git 失败提示**（**BREAKING**，改现行规格的通知形式）
  - 默认弹模态错误框「Git: <git 输出中的一行>」，按钮「打开 GIT 日志」，有 git 输出时再加「显示命令输出」。
  - 推送被拒、认证失败、未配置用户名有专门文案。
  - 合并、拉取、变基出现冲突时，改为非模态警告「存在合并冲突。请先解决这些问题，然后再提交更改。」，带「显示更改」按钮；弹出储藏时冲突也一样，文案换成储藏的版本。
  - 「打开 GIT 日志」打开编辑区里一个只读的「Git」标签，记录本窗口执行过的每条 git 命令及其错误输出。「显示命令输出」打开一个只读标签，内容为这条命令和它的错误输出。
- **快速选择框**
  - 鼠标悬停只显示悬停背景，不移动高亮；回车确认键盘高亮的那一项，单击确认被点的那一项。
  - 过滤照 VS Code 的 `matchesFuzzy`：连续子串（不区分大小写，`*` 当通配符），匹配不上时再试驼峰匹配。
  - 「创建新分支依据...」和「发布到哪个远程」这两个选择框，输入文字后按匹配质量排序，不再分组。
  - 「创建新分支依据...」里的 `HEAD` 始终显示，输入文字后不匹配时排在最后。
- **分支名输入框**（**BREAKING**）：显示「分支“x”已存在」等错误时，按回车照样提交，由 git 报错。

## 不做的事

- 受保护分支的 `$(lock)` 图标和 `git.branchProtection` 设置。VS Code 默认不保护任何分支。
- `git.enableStatusBarSync`、`git.commitShortHashLength` 等设置。只实现 VS Code 的默认值。
- 只读远程（`isReadOnly`）时同步项只显示落后数。Whit 不区分只读远程。
- 没有远程时的「发布到 GitHub」等发布提供方。没有远程就不显示同步项。
- 凭据输入框（VS Code 的 askpass）。仍只用本机 git 已配置的凭据，见 `source-control` 的「远程认证」。
- 底部面板和「输出」视图。Git 日志用编辑区标签展示。
- 日志级别切换、日志写入文件、`git.commandsToLog`。
- 快速选择框的条目按钮、多选、`matchOnDescription` / `matchOnDetail`。
- 源代码管理面板本身（列表、右键菜单、提交流程、「…」菜单），在 `scm-vscode-parity` 里做。
- diff 编辑器，在 `diff-editor-parity` 里做。
- 标签栏、未保存确认框、窗口标题，在 `editor-tabs-parity` 里做。「Git」日志标签和命令输出标签的标签栏交互照现有规则。
- macOS 菜单、窗口、资源管理器、欢迎页最近列表（包括「更多...」用到的快速选择框），在 `workbench-shell-parity` 里做。本提案对快速选择框的改动会自动作用到那里。
- 设置页，在 `settings-editor-parity` 里做。

## 已定的取舍

用户的原则是交互与 VS Code 完全一样。原先待确认的三项按此定下：

- **HEAD 正好是某个标记时的同步项**：VS Code 把标记名当作 HEAD 的名字，同步项显示可点的云上传图标，点了会执行 `git push -u origin <标记名>`，推送的是这个标记。这会做出错误的 git 操作，用户决定这一处例外，按分离头指针处理，显示不可点的同步图标。
- **重命名为已存在的分支名**：照 VS Code 1.117 的实际行为。它用区分大小写的 `/A branch named '.+' already exists/` 识别，本机 git 2.50 输出小写的 `fatal: a branch named 'x' already exists`，匹配不上，弹出模态框「Git: fatal: a branch named 'x' already exists」。Whit 用同样的匹配，结果相同。
- **「…」菜单的「显示 GIT 输出」**：加在「…」菜单最底部（git 扩展的 `3_footer` 组），打开本提案的「Git」日志标签。为此再修改一次 `source-control`「「…」更多操作菜单」。

## Capabilities

### New Capabilities

（无）

### Modified Capabilities

- `source-control`：
  - 「分支与同步状态」：分支项的后缀、图标、可点条件；同步项的显示条件和图标。
  - 「拉取、推送、同步与获取」：状态栏没有上游时显示云上传图标；拉取冲突改为冲突警告。
  - 「写操作的执行与反馈」：失败改为模态错误框；只有同步类操作让状态栏转圈。
  - 「放弃更改」：移到废纸篓失败时按新的失败提示报告。
  - 「远程认证」：认证失败的提示形式。
  - 「提交信息下方的操作按钮」：转圈的条件。
  - 「「…」更多操作菜单」：最底部新增「显示 GIT 输出」。
  - 新增「状态栏同步项」「状态栏的提示文字」「操作进行中的状态栏」「分离头指针与标记」「同步前确认」「git 操作失败的提示」「未配置提交者」「冲突提示」「Git 日志与命令输出」。
- `branches`：
  - 「创建新分支」：校验错误不再拦回车；新分支的同步项只显示图标。
  - 「签出已分离」：状态栏显示 8 位短哈希或标记名。
  - 「重命名分支」：重名、名称无效的提示。
  - 「工作区有改动时签出」：迁移更改时弹出储藏冲突的提示。
  - 「合并」：冲突警告的文案和「显示更改」按钮。
  - 「分支操作的执行与反馈」：失败提示形式；其它操作进行中也能打开签出列表。
- `quick-input`：
  - 「列表行的内容」：悬停不移动高亮。
  - 「过滤」：VS Code 的匹配规则和按匹配质量排序。
  - 「键盘与鼠标操作」：回车与单击各自确认的对象。
  - 「输入框模式」：校验错误不拦回车。

## Impact

- **依赖 `scm-vscode-parity` 先归档**。本提案 MODIFIED 的「拉取、推送、同步与获取」「写操作的执行与反馈」「放弃更改」以它的增量版本为底稿；实现上复用它的 `confirm` 封装（确认框统一追加 `PromptButton::cancel("取消")`）和它为 git 版本标签做的只读编辑器。
- 代码：
  - `src/workbench/status_bar.rs`：分支项、同步项的文字、图标、tooltip、可点条件、动画。
  - `src/workbench.rs`：`Operation` 的分类、`RunningOperation` 记录签出目标、等待当前操作结束、`report_failure` 改写、同步确认框、Git 日志的作用域、`commit_placeholder`。
  - `src/workbench/branches.rs`：冲突提示、重命名的错误、签出时登记目标 ref、`start_point_list` 的 `HEAD`。
  - `src/workbench/quick_input.rs`：匹配、排序、多段高亮、输入框接受回车。
  - `src/workbench/editor_group.rs`、`editor.rs`：「Git」日志标签和命令输出标签。
  - `src/git/mod.rs`：`CommandFailed` 同时保留 stdout 和 stderr，错误分类，记录每条命令。
  - `src/git/read.rs`：去掉 `BranchStatus::dirty`，分离时查找标记，没有上游时读取有没有远程。
  - `src/git/write.rs`、`src/git/branches.rs`：拉取冲突、储藏冲突的分类。
  - `vendor/gpui-component/src/command/state.rs`：悬停不改高亮，新增悬停背景；对应新增补丁文件 `patches/gpui-component-command-hover.patch`，并更新 README「Bundled gpui-component patches」。
  - `src/codicons.rs`、`assets/codicons/icons`：新增 `git-branch-changes`、`git-branch-staged-changes`、`git-branch-conflicts`、`git-commit`，并为已有的 `loading.svg` 加 `Codicon::Loading`。
- 依赖：把 `regex`（`Cargo.lock` 里已有 1.13.1）加为直接依赖，用于快速选择框的通配符匹配。
- 测试：`src/workbench/tests/branches.rs` 里断言状态栏 `aria-label`、「已存在的名字拒绝回车」「抓取时点分支名无效」的测试要改；`quick_input.rs` 的输入框校验测试要改；新增状态栏、失败提示、过滤与悬停的界面测试；`tests/visual.rs` 补状态栏各状态和悬停的截图场景。
- 与正在实施的 `git-blame` 提案有重叠：它在 `status_bar.rs` 加 blame 项，并把 `BranchStatus::has_commits` 改成了 `head_oid`（工作区里已能看到）。本提案改 `BranchStatus` 时以它改过的版本为准，「分支还没有提交」用 `has_commits()` 判断。
