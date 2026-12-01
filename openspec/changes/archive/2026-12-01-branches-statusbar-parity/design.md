## Context

动机见 proposal.md 的 Why，要求见各 `specs/` 增量。和实现相关的现状如下。

- **状态栏**：`status_bar.rs` 的分支项用 `BranchStatus::dirty` 决定加不加 `*`，图标固定为 `GitBranch`，只有 `aria_label`、没有 tooltip。同步项在分离时隐藏，没有上游时显示「发布分支」文字，点击都调用 `Workbench::sync`。`busy`（任何操作）时两项都不可点，`is_syncing`（`Operation::is_remote`，含 Fetch、DeleteRemoteBranch）时同步图标转动，动画 1 秒一圈、连续转。
- **快照**：`read.rs` 的 `parse_status` 把 porcelain 里任何 `1`/`2`/`u`/`?` 条目都算进 `dirty`，与面板的三个分组口径不同。分离时 `Head::Detached` 只存 8 位哈希，不找标记。快照不知道有没有远程。
- **操作模型**：`Repository.operation: Option<RunningOperation>`，同一时间一个。`start_operation` 忙碌时返回 `None`；`branch_context` 忙碌时也返回 `None`，所以忙碌时所有分支流程直接被拒绝。
- **失败**：`run_operation` 和 `branches.rs` 的 `finish` 都调 `report_failure`，推一个常驻错误通知，标题「X失败」，正文是 `GitError` 的 `Display`（整段 stderr）。`GitError::CommandFailed` 只存一份输出：stderr 为空时存 stdout。冲突由 `stopping_on_conflict` 根据「还有未合并路径」判断，`pull` 没走这条路径。
- **快速选择框**：`quick_input.rs` 用 vendor 的 `CommandState` 画列表，`filterable(false)`，过滤和分组自己做；匹配是 `find_ignoring_case`（一段连续子串）。vendor `state.rs` 里行的 `on_hover` 调 `select`，即悬停移动高亮，这是上游 gpui-component 的行为，不是 Whit 的补丁。`InputBox::accept` 遇到 `Validation::Error` 直接返回。
- **依赖的上一份提案**：`scm-vscode-parity` 引入 `confirm`（所有确认框统一追加 `PromptButton::cancel("取消")`）和只读的 git 版本标签（复用文件编辑器，`Input` 设为只读）。本提案的模态错误框和两种只读输出标签都建立在这两样之上。

## Goals / Non-Goals

**Goals:**

- 每个显示都从 VS Code 用的同一个信号推出：后缀和图标看面板的三个分组，不看 porcelain 的笼统「有改动」；转圈看「同步类操作在跑」，不看「在联网」；可不可点看「签出 / 提交 / 同步在跑」，不看「有任何操作」。
- 失败提示只有一个出口，从 `GitError` 用一个纯函数推出文案和按钮，可单测。
- Git 日志的记录点只有一处：命令结束的地方。

**Non-Goals:**

- 不做通用的输出面板或日志框架；「Git」标签就是一个只读编辑器标签。
- 不改操作模型的「同一时间一个」：排队只发生在流程的最后一步，不引入并行写操作。
- 不引入 VS Code 的完整 `compareAnything`；只实现快速选择框排序用到的那几步。

## Decisions

### 1. 后缀和图标：信号是面板的三个分组，不是 `dirty`

VS Code `headLabel` 和 `getIcon` 读的是 `workingTreeGroup + untrackedGroup`、`indexGroup` 的条目数，以及 `mergeInProgress || rebaseCommit`（`extensions/git/dist/main.js`，`get headLabel()`、`Dv.getIcon()`）。Whit 对应的是快照里「更改」「暂存的更改」两组，以及 `Snapshot::in_progress`。

- 删除 `BranchStatus::dirty`。`Snapshot` 在构建 `files` 时顺手算出 `has_changes`、`has_staged` 两个布尔值，渲染时不再扫列表。
- 名字、后缀、图标写成 `status_bar.rs` 里的纯函数 `branch_item(&Snapshot, Option<&RunningOperation>) -> BranchItem { icon, label, tooltip, enabled }`，同步项同理 `sync_item(...)`。界面测试之外，这两个函数各有单测覆盖规格里的每个场景。
- **备选**：把 porcelain 的 XY 拆成「工作区有改动 / 暂存区有改动」。否决：冲突文件、未跟踪文件的归属要再判断一遍，迟早和面板分组不一致；VS Code 本来就读分组。
- **变基判断的差异**：VS Code 的 `rebaseCommit` 要求 `rebase-merge`/`rebase-apply` 存在且能读到 `REBASE_HEAD`；Whit 的 `InProgress::Rebase` 只看目录。两者只在变基停在 `edit`/`break` 这类非冲突步骤时不同，此时 Whit 也显示 `!` 和「(正在变基)」。接受这个差异，不为它多读一个文件。

### 2. 分离头指针：`Head::Detached { commit, tag }`

VS Code `getHEADRef` 在没有分支名时，用 `getRefs({pattern:"refs/tags"})` 找第一个 `commit` 与 HEAD 相同的标记（附注标记取解引用后的提交），找到就把名字设为标记名、类型设为 Tag。`for-each-ref` 默认按引用名排序，所以是字母序第一个。

- `read.rs` 只在 porcelain 报 `(detached)` 时多跑一条只读命令：`git for-each-ref --points-at HEAD --count=1 --format=%(refname:lstrip=2) refs/tags`。`--points-at` 会解引用附注标记（本机 git 2.50 实测）；用 `lstrip=2` 而不是 `refname:short`，因为后者在同名分支存在时会输出 `tags/v1`。
- 结果并入快照的 `key`：新建或删除标记不改变 `git status` 的输出，不并入就不会刷新。
- 用 `Head::Detached { commit: String, tag: Option<String> }`，不新增 `Head::Tag`。第一性原理：HEAD 指向标记时，除了名字和图标，所有行为（推送、发布、「…」菜单、分支流程的 `branch: None`）都和分离头指针一样，信号是「HEAD 不在分支上」。新增变体会让现有每个 `match` 都多一支相同的分支。VS Code 把它做成独立类型，副作用是同步项把标记当成可发布的分支、点了会推送标记。用户决定这一处不照抄，按分离头指针处理，见 proposal「已定的取舍」。
- `commit_placeholder` 改为接收分支项的名字（分支名、标记名或 8 位哈希），对应 VS Code 的 `headShortName`。
- **性能**：额外的进程只在分离状态下出现，每次刷新一个，耗时与引用数成正比（`for-each-ref` 读 packed-refs）。不分离时零开销。

### 3. 有没有远程：只在没有上游时问

同步项在没有远程时隐藏（VS Code `Rv.command`：`!hasRemotes && remoteSourcePublishers.length === 0` 时返回 `undefined`）。

- `BranchStatus` 新增 `has_remotes: bool`。有上游时直接为 `true`：Whit 只把 `<远程>/<分支>` 形式的上游当上游（`parse_status` 读的 `branch.upstream`）。没有上游时跑一次 `git remote`，有输出即为 `true`，并入 `key`。
- **性能**：VS Code 每次状态刷新都读远程列表。Whit 只在「没有上游」时多一个进程，这也是唯一需要这个答案的情况。
- **备选**：直接解析 `.git/config`。否决：要处理 `include`、链接工作树的公共目录，不如交给 git。

### 4. 操作分类和签出目标

VS Code 的状态栏只认三种运行中的操作（`Dv.onDidChangeOperations`、`Rv.onDidChangeOperations`）：`Checkout`/`CheckoutTracking`、`Commit`、`Sync`/`Push`/`Pull`。发布走 `pushTo`，算 `Push`。提交框下方的操作按钮用同一组（`isSyncInProgress` 也是 `Sync || Push || Pull`）。

- `Operation::is_remote` 改为 `Operation::is_sync`：`Sync | Pull | Push | Publish`。`Repository::is_syncing` 随之改义，状态栏和 `scm_panel.rs` 的操作按钮共用它，所以「同步更改」「发布分支」按钮在抓取时也不再转动（规格「提交信息下方的操作按钮」已同步改）。
- 新增 `Operation::locks_status_bar`：`Checkout | Commit`，或 `is_sync`。分支项和同步项只在它为真时不可点。`ContinueRebase` 不算提交（VS Code 状态栏不看 `RebaseContinue`）。
- `RunningOperation` 新增 `target: Option<SharedString>`。`branches.rs` 启动签出时填入 `CheckoutTarget::label()`：`Name` 为名字，`Track` 为远程分支名，`Detached` 为提交前 7 位（VS Code `Ms()` 截取 `commitShortHashLength`，默认 7）。这就是 VS Code `Checkout(refLabel)` 里的 `refLabel`。
- **取舍**：「储藏并签出」「迁移更改」「强制签出」在 Whit 里是一个 `Checkout` 操作（储藏、签出、弹出在同一个闭包里），所以整个过程都显示签出中；VS Code 里只有中间那一步是 `Checkout`。接受：用户看到的仍是「正在签出」，差别只在储藏的那几百毫秒。

### 5. 忙碌时不拒绝，排队

第一性原理：状态栏项不可点，是对「签出 / 提交 / 同步正在改 HEAD 或远程」的反馈；其它操作在跑时，用户打开签出列表、挑分支不会和它冲突，冲突的只是最后那一步写操作。所以拒绝应该发生在入口的可点状态上，排队发生在写操作开始时。

- `branch_context` 不再因忙碌返回 `None`。会改仓库的入口（「…」菜单、提交按钮、⌘Enter）已经各自按 `is_busy` 禁用，行为不变。
- `Repository` 新增 `idle_waiters: Vec<oneshot::Sender<()>>`。`start_operation` 完成回调里清空 `operation` 的那一处，同时唤醒所有等待者。`branches.rs` 的 `run` 改为：在同一个 `update_in` 里检查忙碌，空闲就启动，忙碌就登记一个等待者，然后 `await`，醒来再试。只有一个能抢到，没抢到的继续等，所以「同一时间一个」不变。
- **Zed 的做法**：`crates/project/src/git_store.rs` 的 `Repository::send_job` 把 git 任务交给一个按顺序执行的 worker，而不是拒绝（实现时核对）。这里只取「排队而不是拒绝」的思路，用 Whit 现有的单操作模型实现，不复制代码。
- **备选**：保持拒绝，只把状态栏的可点条件改掉。否决：那样点了能打开列表，确认后却什么都不发生，比现在更糟。

### 6. 状态栏的渲染

- tooltip 照 VS Code SCM 状态栏项的拼法（`workbench.desktop.main.js` 的 `_updateStatusBar`：`` `${basename(rootUri)} (${provider.label})${tooltip ? ` - ${tooltip}` : ""}` ``，git 的 `provider.label` 是不翻译的 `Git`），`ariaLabel` 用同一个字符串。用项目里现有的 `.tooltip(...)` 写法（如 `scm_panel.rs`）。
- 不可点的项（VS Code 里 `command` 为空，元素带 `.disabled`，CSS `a.disabled{cursor:default}`，悬停规则都带 `:not(.disabled)`）不加 `hover`、`cursor_pointer`、`on_click`。
- 没有上游时同步项的点击直接调用 `publish`，不经过 `sync` → `push`：`scm-vscode-parity` 让「推送」在没有上游时先询问，而 VS Code 的状态栏同步项绑定的是 `git.publish`。
- 转动：VS Code CSS `.codicon-sync.codicon-modifier-spin, .codicon-loading.codicon-modifier-spin { animation: codicon-spin 1.5s steps(30) infinite }`。gpui 的 `Animation::new(1500ms).repeat()`，在动画回调里把 `delta` 量化为 `floor(delta * 30) / 30` 再转。同步项和签出时的 `loading` 共用一个函数。Zed 用同样的 `with_animation` + `Transformation::rotate(percentage(delta))` 画转动图标（如 `crates/activity_indicator/src/activity_indicator.rs`，实现时核对）。
- **性能**：状态栏每帧只读快照里预先算好的布尔值和字符串，没有扫描。tooltip 文本在 `branch_item` 里拼一次。

### 7. 失败提示：一个纯函数决定文案和按钮

VS Code 的所有命令都经过 `CommandCenter.createCommand` 的 `catch`（`extensions/git/dist/main.js`）：默认模态错误框；按钮 `Open Git Log`，有 `stderr` 时加 `Show Command Output`；按 `gitErrorCode` 换文案；`Conflict`、`StashConflict` 清空按钮、改非模态警告、只留 `Show Changes`。默认文案：取 `stderr || stdout || message`，去掉第一个行首 `error: ` 和 husky 行，去掉空行，有 `stdout` 时取最后一行，否则取第一行。

- **`GitError` 的改动**：
  - `CommandFailed { command, stdout, stderr, code: Option<FailureCode> }`，`finish` 两份输出都保留，不再「stderr 为空就存 stdout」。现有按 stderr 判断的地方（`would_overwrite`、`delete_branch`）改为读新字段。
  - `FailureCode` 在 `finish` 里按 stderr 判定，对应 VS Code 的 `ND()`：`AuthenticationFailed`（`/Authentication failed/i`）、`BranchAlreadyExists`、`InvalidBranchName`（`is not a valid branch name`）、`NoUserNameConfigured`（`Please tell me who you are`，VS Code 在 `pull` 里用同一句；`commit` 里它改为检查 `git config`，Whit 统一用 git 自己的这句话，结果相同）、`PromptsDisabled`（`terminal prompts disabled`，Whit 特有，见下）。
  - `PushRejected` 只由 `push`、`publish` 判定（`^error: failed to push some refs to` 多行匹配），和 VS Code 只在 `Repository.push` 里判定一致。删除远程分支也是 `git push`，但不判定，VS Code 同样不判定。
  - 新增 `StashConflict`：`stash_pop` 走 `stopping_on_conflict` 后返回它，与 `Conflict` 区分。`pull` 改走 `stopping_on_conflict`，冲突返回 `Conflict`（VS Code `pull` 识别 stdout 的 `CONFLICT (`，Whit 继续用「还有未合并路径」这个更准的信号）。
  - 删除 `GitError::needs_authentication`，由 `FailureCode` 取代。
- **`failure_notice(&GitError) -> FailureNotice`**：纯函数，返回 `{ style: Modal | Warning, message, buttons: Vec<FailureButton> }`，`FailureButton` 取 `OpenGitLog`、`ShowCommandOutput`、`LearnMore`、`ShowChanges`。`report_failure` 只负责展示：模态用 `scm-vscode-parity` 的 `confirm`（`PromptLevel::Critical`），按回答执行按钮；非模态用带按钮的 `Notification::warning`，写法同 `user_settings.rs` 的 `refuse_dirty`。单测直接覆盖文案提取规则和每个 `FailureCode`。
- **为什么认证失败要分两种**：Whit 关掉了 git 的交互提示（`GIT_TERMINAL_PROMPT=0`），git 想问用户名时会以 `terminal prompts disabled` 失败。这是 Whit 自己造成的，VS Code 有 askpass、遇不到，所以保留 Whit 的「需要认证，请在终端中完成 git 认证配置后重试。」。远程拒绝了已有凭据时，git 输出 `Authentication failed for '<url>'`，这和 VS Code 遇到的一样，用它的文案。`Permission denied (publickey)`、`Host key verification failed` 不再特判，走默认的「Git: 」加第一行，和 VS Code 相同。
- **重命名的两个提示**在 `rename_branch_flow` 里先于 `report_failure` 处理，对应 VS Code `renameBranch` 自己的 `catch`。`BranchAlreadyExists` 照 VS Code 区分大小写（`/A branch named '.+' already exists/`）。git 2.50 输出小写的 `fatal: a branch named 'x' already exists`，匹配不上，于是和 VS Code 1.117 一样走通用的模态错误框；用户的原则是与 VS Code 完全一样，所以不去「修正」这个匹配。
- `Operation::label` 不再出现在提示里（VS Code 的提示不带操作名），只留给日志。`scm-vscode-parity` 的「提交信息为空」仍走它自己的信息通知，不经过这里。
- **备选**：保留通知，只改文案。否决：VS Code 是模态框，完整输出改由「显示命令输出」查看，两者都要。

### 8. Git 日志与命令输出

VS Code 的 git 日志是一个 `LogOutputChannel("Git")`，`Git._exec` 每条命令结束时写 `> git <args> [<ms>ms]`，有 stderr 再写 stderr（`extensions/git/dist/main.js`）。「Show Command Output」打开虚拟文档 `git-output:/git-error-<时间戳>`，内容为 `> git <args>` 加 stderr。Whit 没有底部面板，「Git」日志用编辑区里的只读标签，这是 Whit 里唯一能放「可滚动、可选中复制的长文本」的地方；命令输出在 VS Code 里本来就是编辑器标签，直接对应。

- **记录点**：`git/mod.rs` 的 `output` 和 `finish`。所有命令都从这里过，`commit` 走 stdin 的那条路径也调用 `finish`。记录内容：开始时间、参数、耗时、stderr。
- **作用域：每窗口一份**。VS Code 每个窗口一个扩展宿主，日志各自独立；Whit 一个进程可以开多个窗口（`tests/windows.rs`）。git 函数不带窗口参数，所以用线程局部的作用域：`git::log::scope(&log, || work(&root))`。Workbench 把所有后台 git 工作（刷新、写操作、读引用、读远程）都经由一个 `spawn_git` 辅助函数启动，由它套上作用域。这些闭包都是同步的、跑在同一个后台线程上，作用域正好覆盖其中每条命令。git 模块自己的单测不设作用域，什么也不记。
  - **被 await 的工作**：`scm-vscode-parity` 实施时新增了 `run_awaited_operation`，信息为空时的提交用 `git::commit_in_editor` await git（git 在等用户写信息）。线程局部作用域只罩住同步闭包，跨 `await` 会丢，所以 `spawn_git` 对 future 用一个包装：每次 `poll` 前设上本窗口的作用域、`poll` 后还原。`commit_in_editor` 结束时经 `committed` → `finish` 记录，开始时间在构造命令时取。
  - **备选**：全局日志。否决：多个窗口的命令混在一起。给每个 git 函数加日志参数。否决：要改全部签名，而作用域已经是「这次后台任务属于哪个窗口」的精确信号。
- **数据结构与上限**：`Arc<Mutex<GitLog>>`，内部 `VecDeque<Entry>` 加递增序号，最多 10000 条。瓶颈在于文件监听驱动的刷新每批跑 4 到 6 条命令，开一整天会有几万条；VS Code 的输出由日志文件承载、按会话滚动。10000 条约 1 到 2 MB 文本。
- **显示**：`TabKey::GitLog`（每窗口一个）用 `scm-vscode-parity` 的只读编辑器显示。标签开着时，`spawn_git` 在任务回到前台后比较序号，只把新条目追加到末尾，超出上限时在同一次编辑里删掉开头的行；用 gpui-base 补丁已有的 `apply_edits`，不重建全文（全文重建是 O(日志大小)，每次刷新都做会卡）。标签没开时什么都不做。
- **「…」菜单的「显示 GIT 输出」**：git 扩展 `package.json` 的 `scm/title` 里 `git.showOutput` 在 `3_footer` 组（已核对），中文取语言包的 `command.showOutput`「显示 GIT 输出」。点击与失败框的「打开 GIT 日志」走同一个函数：打开或切到 `TabKey::GitLog`。VS Code 里它打开的是输出面板的 Git 频道，Whit 没有输出面板（见 proposal「不做的事」），日志标签就是它在 Whit 里的位置。
- **命令输出**：`TabKey::CommandOutput(u64)`，`u64` 为打开时的毫秒时间戳（即标题 `git-error-<时间戳>`）。内容在打开时生成一次，存在 `Editors` 里，标签关闭即丢弃。
- **Zed 的做法**：`crates/language_tools/src/lsp_log.rs` 为每个语言服务器保存有上限的 `VecDeque` 日志（`MAX_STORED_LOG_ENTRIES`），打开的日志编辑器只追加新消息（实现时核对）。这里只参考「有上限的环形缓冲 + 只追加」的结构，代码重写。

### 9. 冲突提示的「显示更改」

按钮执行现有的 `ShowSourceControl` action（`activity_bar.rs` 已注册），等同 VS Code 的 `workbench.view.scm`。通知按 Whit 现有的警告通知规则自动隐藏；VS Code 里带按钮的警告也不常驻（`get sticky()` 只让带按钮的错误常驻，`PURGE_TIMEOUT` 警告为 12 秒）。

### 10. 快速选择框

- **悬停**（vendor）：VS Code 的 `QuickInputTree` 对 `onMouseOver` 只做两件事：延迟后显示条目的 hover 说明，以及更新分隔线的焦点样式；不调用 `setFocus`（`workbench.desktop.main.js`，`_registerHoverListeners`）。`CommandState` 新增 `hovered_index: Option<usize>`，`on_hover` 只改它；`item_row` 在悬停且未高亮时画 `list.hoverBackground`（Monokai Dimmed 为 `#444444`），高亮仍是 `quickInputList.focusBackground`（`#707070`）。单击先 `select` 再 `confirm`，对应 VS Code 点击时同时设焦点和选择，也让现有「`on_confirm` 时 `selected_index` 等于被确认项」的断言继续成立。`select` 上那段「悬停时不要滚动」的注释随之删除。这是对 gpui-component 的第十处改动，存为 `patches/gpui-component-command-hover.patch`，在 `language-for-path`、`unfold-icon` 之后应用；README 的补丁列表和应用顺序同步更新。`state.rs` 顶部已有修改声明，不用再动 `modification-notices` 补丁。Zed 的 `crates/picker/src/picker.rs` 也是悬停只改样式、不改 `selected_index`（实现时核对）。
- **匹配**：VS Code 的列表过滤调用 `matchesFuzzyIconAware(query, label)`，内部是 `matchesFuzzy(word, target, false)`：先用 `convertSimple2RegExpPattern` 把输入转成不区分大小写的正则（转义 `- \ { } + ? | ^ $ . , [ ] ( ) #` 和空白，`*` 换成 `.*`），能匹配就返回这一段；不能时依次试 `matchesPrefix`、`matchesCamelCase`、`matchesContiguousSubString`。前缀和连续子串已被正则覆盖，所以实际起作用的是「正则，否则驼峰」。
  - 正则用 `regex` crate（`Cargo.lock` 里已有 1.13.1，加为直接依赖不新增编译单元）。`QuickPick` 在 `query` 变化时编译一次并缓存，过滤每一行时复用，对应 VS Code 的 `fuzzyRegExpCache`。
  - 驼峰从 VS Code `src/vs/base/common/filters.ts` 的 `matchesCamelCase`（含 `isCamelCasePattern`、`analyzeCamelCaseWord`、`nextAnchor` 的判断）重写成 Rust，MIT 许可，照 `vendor/gpui-component/src/diff/guides.rs` 的做法在文件头注明出处，并写进 `THIRD-PARTY-NOTICES.md`。返回多段范围，`render_row` 的高亮改为接收多段。
  - **性能**：每次按键 O(条目数 × 名称长度)，与 VS Code 一样在前台同步完成。上千条引用时，一次正则扫描每条名称是微秒级；驼峰只在正则失败时才跑，且 VS Code 只看名称的前 60 个字符。
  - **备选**：Zed 的 `crates/fuzzy`（子序列打分）。否决：它会匹配 VS Code 不匹配的子序列，排序也不同，用户看到的结果会变。
- **排序**：`PickList` 新增 `sort: PickSort`，`Keep`（默认）或 `ByLabel`。VS Code 的 `createQuickPick` 默认 `sortByLabel = true`，git 扩展在签出（`_checkout`）和 `pickRef`（合并、变基、删除）里显式设为 `false`；「创建新分支依据...」和发布选远程用的是 `showQuickPick`，保持默认。`ByLabel` 且有输入时，`rows()` 输出扁平列表、不插分隔线，按 VS Code 的 `compareEntries`（`QJo`）和 `compareAnything` 的前几步（`C7o`：以输入开头的在前、同为开头时短的在前；再比以输入结尾）排序，最后一步用 `natord::compare_ignore_case`（与资源管理器同一个自然序，对应 VS Code 的 `numeric` 排序器；细节实现时核对）。
  - `start_point_list` 的 `HEAD` 留在 `actions`（始终显示）。VS Code 的 `HEAD` 条目（`Jv` 类）有 `get alwaysShow(){return!0}`，按匹配质量排序时不匹配就排在最后。（原写「没有 `alwaysShow`」有误，见「实施中的调整」。）
- **输入框**：`InputBox::accept` 不再检查 `Validation::Error`，`Validation` 的注释同步改为「只显示，不拦回车」。VS Code 的 `promptForBranchName` 用 `createInputBox`，`onDidAccept(() => b(p.value))` 不看 `validationMessage`；会拦回车的是 `showInputBox` 的 `validateInput`，git 扩展这里没用。

### 11. 同步确认框与图标

- 同步确认框改用 `confirm`，`PromptLevel::Warning`，文案「此操作将从“{上游}”中拉取并向其推送提交。」（VS Code `_sync`：`showWarningMessage(..., {modal:true}, "OK", "OK, Don't Show Again")`，中文取自语言包 `vscode.git.i18n.json`）。
- 从 `@vscode/codicons`（VS Code 自带的 `node_modules/@vscode/codicons/src/icons`）原样拷 `git-branch-changes.svg`、`git-branch-staged-changes.svg`、`git-branch-conflicts.svg`、`git-commit.svg` 到 `assets/codicons/icons`，`Codicon` 新增对应四项和 `Loading`（`loading.svg` 已在，目前只经 `COMPONENT_ICONS` 给组件用）。

## Risks / Trade-offs

- [本地分支作为上游（`branch.<x>.remote = .`）时，`has_remotes` 被当成 `true`] → 这种配置极少；此时同步项照常显示，点击走 `git pull`/`git push`，与有远程时一致。
- [排队的写操作在用户确认后才开始，期间用户可能以为没反应] → 状态栏在抓取等操作期间不转圈、也不表示排队，与 VS Code 一样；侧栏顶部的进度条仍在，说明有操作在跑。
- [模态错误框会打断操作] → 这正是 VS Code 的行为；冲突、空提交信息这类预期中的停止都不是模态。
- [`CommandFailed` 字段变化影响所有按 stderr 判断的代码] → 编译器会指出每一处；任务里单列一步逐处改，并跑全部 `git` 模块单测。
- [日志作用域漏掉某个后台任务，日志缺命令] → 所有后台 git 工作统一经过 `spawn_git`；任务里加一个检查：`grep` 不到在 `spawn_git` 之外调用 `background_spawn` 跑 git 的地方。
- [vendor 新补丁与上游升级冲突] → 单独一个补丁文件，README 写明顺序；改动集中在 `on_hover`、`item_row`、`on_click` 三处。
- [照抄区分大小写的 `BranchAlreadyExists`，新版 git 上永远匹配不上] → 用户要求与 VS Code 完全一样，接受；测试用两种大小写的 stderr 分别断言两条路径。

## Migration Plan

没有数据迁移。日志只在内存里，不持久化。回滚就是还原代码和 vendor 补丁。

## Open Questions

- 模态错误框在 macOS 上用 `PromptLevel::Critical` 还是 `Warning` 的 NSAlert 样式更接近 VS Code（Electron 对 `type: "error"` 的映射）：实现时截图对照，只影响图标，不影响规格。
- 日志行开头的时间格式：照 VS Code 输出面板 Git 频道的实际显示（如 `2026-11-24 10:00:00.123 [info]`），实现时对照。

## 实施中的调整

- **冲突提示的文案**：proposal 和增量规格原写「存在合并冲突。请在提交更改之前解决这些冲突。」，与中文语言包 1.110 不符。按 `ui-text` 的基准改为语言包译文「存在合并冲突。请先解决这些问题，然后再提交更改。」（储藏版本同理），三份文档已同步改。
- **模态错误框的级别**：用 `PromptLevel::Critical`。Electron 在 macOS 上把 `type: "error"` 映射为 `NSAlertStyleCritical`。测试平台不记录级别，所以 `confirm` 在测试构建里记下每个对话框的级别（`confirm::last_level`），供测试断言。
- **「Git」标签怎样跟随日志**：没有按第 8 条在 `spawn_git` 回到前台后比较序号。git 也在 `BlameStore`、`GitBlame`、`RevisionView` 等实体里运行，它们拿不到 Workbench。改为日志每记一条就通过 `async_channel`（容量 1）唤醒订阅者，标签开着时只有它自己的一个任务追加新条目，更新只在一处。
- **只读编辑器的追加**：`Editor` 元素渲染时把状态设为只读，而 `apply_edits` 和用户输入共用同一个可编辑检查，程序自己的追加也会被拒绝。`OutputView::catch_up` 在追加前后临时解除只读，没有改 vendor。
- **vendor 补丁的序号**：proposal 写的是「第十处」，实施时组件已有十一处改动，`gpui-component-command-hover.patch` 是第十二处，在 `kbd-chords` 之后打；README 中英文都已更新。已在干净的 0.9.1 上按顺序打全部补丁，与 `vendor` 一致。
- **行按钮**：悬停不再移动高亮后，快速选择框行尾的按钮（如最近文件夹的移除）改为在高亮或悬停时显示，对应 VS Code 的 `.focused, :hover`。为此 `CommandState` 公开了 `hovered_index`。
- **「读取引用失败」通知**：读取引用失败也走 `report_failure`（VS Code 的同一个 `catch`），删除了这个 Whit 自有的通知标题。
- **「…」菜单的「显示 GIT 输出」**：tasks 没有单列，随 5.3 一起实现（`ShowGitOutput` action）。
- **输出标签**：不显示面包屑，不写进会话，关闭文件夹时保留（它们属于窗口）。
- **状态栏的可测性**：分支项和同步项的文字放在单独的 `<id>-label` 元素里，测试读显示的文字，`aria-label` 是 tooltip。排队和进行中状态的测试用 `hold_operation` 起一个由测试放行的操作，不依赖慢速远程。
- **日志行格式**：`<本地时间 YYYY-MM-DD HH:MM:SS.mmm> [info] > git <参数> [<耗时>ms]`，错误输出另起一行，带同样的前缀，与 VS Code 日志频道每次 `log` 一行的格式相同。
- **与真实 VS Code 的自动对照（8.2）**：没有操作真实屏幕，而是另起一个 VS Code 1.117 实例：独立的 `--user-data-dir`/`--extensions-dir`，装中文语言包 1.110，`window.dialogStyle: custom`，开 `--remote-debugging-port`。用 Node 脚本经 Chrome DevTools Protocol 读 DOM、发键盘和鼠标事件。Whit 一侧用同一批仓库在测试平台里读出状态栏和快速选择框。对照结果：
  - 状态栏九种状态（有更改和暂存、领先落后、合并冲突、变基中、分离提交、标记、无上游、无远程、无提交）的文字、图标、tooltip、可否点击一致。只有已定的例外不同：无远程时 VS Code 有 GitHub 发布入口（「不做的事」），停在标记上时 VS Code 显示可点的发布图标（「已定的取舍」）。
  - 签出列表和起点列表在 `MAIN`、`f*login`、`fl`、`main`、`dev` 下的行、顺序、初始高亮、高亮片段一致。
  - VS Code 里悬停只加 `:hover` 背景、高亮不动，回车签出的是高亮项。
  - 推送被拒的错误框正文、按钮和排列，以及合并冲突的警告文案和「显示更改」按钮一致。
  - 抓取时状态栏不转动、仍可点击；签出时分支项立即显示目标名和转动的 `loading`，两项都不可点击，tooltip 一致。
- **对照发现的偏差**：VS Code 的 `HEAD` 起点条目有 `alwaysShow`，输入不匹配时仍显示在最后。design 第 10 条原写的「HEAD 参与过滤」不对。已改回始终显示，增量规格 quick-input 的场景改为「HEAD 始终显示」。
