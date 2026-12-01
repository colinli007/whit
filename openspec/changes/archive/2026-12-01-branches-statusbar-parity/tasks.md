## 0. 前置条件

- [x] 0.1 确认 `scm-vscode-parity` 已归档：`openspec/specs/source-control/spec.md` 里有「应用中所有确认框的「取消」按钮 SHALL 响应 Esc 键」，代码里有 `confirm` 封装和只读的 git 版本标签。验证：`openspec list` 不再列出 `scm-vscode-parity`；`grep -n "fn confirm" src/workbench*.rs src/workbench/*.rs` 有结果

## 1. 基础：图标、依赖、git 错误的两份输出（design 第 7、11 条）

- [x] 1.1 从 `/Applications/Visual Studio Code.app/Contents/Resources/app/node_modules/@vscode/codicons/src/icons` 原样拷 `git-branch-changes.svg`、`git-branch-staged-changes.svg`、`git-branch-conflicts.svg`、`git-commit.svg` 到 `assets/codicons/icons`；`Codicon` 新增这四项和 `Loading`。验证：`cargo test codicons` 通过（每个 `Codicon` 都能加载到 SVG）
- [x] 1.2 在 `Cargo.toml` 加直接依赖 `regex = "1.13.1"`，附注释说明用途（快速选择框的通配符匹配）。验证：`cargo check` 通过，`Cargo.lock` 里 `regex` 仍只有 1.13.1 一个版本
- [x] 1.3 `GitError::CommandFailed` 改为 `{ command, stdout, stderr, code: Option<FailureCode> }`，`finish` 两份输出都保留并按 stderr 判定 `AuthenticationFailed`、`BranchAlreadyExists`、`InvalidBranchName`、`NoUserNameConfigured`、`PromptsDisabled`；`push`、`publish` 另判 `PushRejected`；删除 `needs_authentication`；`would_overwrite`、`delete_branch` 改读新字段。验证：`git` 模块单测用 stderr 样例覆盖每个 `FailureCode`，并在夹具仓库实测「推送被拒」（用 `clone_of` 先推一个提交）和「删除远程分支失败不判为推送被拒」
- [x] 1.4 新增 `GitError::StashConflict`，`stash_pop` 冲突时返回它；`pull` 改走 `stopping_on_conflict`，冲突时返回 `Conflict`。验证：`git` 模块单测在夹具仓库制造储藏弹出冲突和拉取冲突，分别断言两种错误
- [x] 1.5 检查点：`cargo test`、`cargo clippy -- -D warnings` 通过

## 2. 快照：分组信号、标记、远程（design 第 1、2、3 条）

- [x] 2.1 删除 `BranchStatus::dirty`，`Snapshot` 在构建 `files` 时算出 `has_changes`、`has_staged`。验证：`read.rs` 单测覆盖四种情况：只有未跟踪文件、只有暂存、两者都有、只有冲突文件（两者都为 `false`）
- [x] 2.2 `Head::Detached` 改为 `{ commit, tag: Option<String> }`；分离时执行 `for-each-ref --points-at HEAD --count=1 --format=%(refname:lstrip=2) refs/tags`，结果并入 `key`；现有所有 `match` 按「标记 HEAD 也是分离」处理。验证：`read.rs` 单测覆盖轻量标记、附注标记、两个标记取字母序第一个、存在同名分支时仍得到 `v1`，以及新建标记后 `key` 改变
- [x] 2.3 `BranchStatus` 新增 `has_remotes`：有上游时为 `true`，没有上游时执行 `git remote`，结果并入 `key`。验证：`read.rs` 单测覆盖没有远程、有远程没上游、有上游三种情况；在没有上游的仓库里添加远程后 `key` 改变
- [x] 2.4 `commit_placeholder` 改为使用分支项的名字（分支名、标记名或 8 位哈希）。验证：界面测试「签出标记」「没有标记的分离提交」断言输入框占位文字
- [x] 2.5 检查点：`cargo test`、`cargo clippy -- -D warnings` 通过

## 3. 操作分类、签出目标与排队（design 第 4、5 条）

- [x] 3.1 `Operation::is_remote` 改为 `is_sync`（`Sync | Pull | Push | Publish`），新增 `locks_status_bar`（`Checkout | Commit` 或 `is_sync`）；`scm_panel.rs` 的「同步更改」「发布分支」按钮跟随新的 `is_syncing`。验证：界面测试「抓取进行中」用现有的慢速 `uploadpack` 夹具，断言抓取期间操作按钮的图标不转动（不 park，见 CLAUDE.md）
- [x] 3.2 `RunningOperation` 新增 `target`；`CheckoutTarget::label()` 给出本地分支名、远程分支名或提交前 7 位，`checkout_target` 启动签出时填入。验证：`branches.rs` 单测覆盖三种 `CheckoutTarget` 的 `label()`
- [x] 3.3 `branch_context` 不再因忙碌返回 `None`；`Repository` 新增 `idle_waiters`，操作结束时唤醒；`branches.rs` 的 `run` 忙碌时等待后重试。验证：改写 `branch_actions_wait_while_a_change_runs`：抓取期间点击分支项，签出列表照常打开，选 `dev` 后在抓取结束前 HEAD 不变、结束后变为 `dev`；再加一个测试：两个排队的流程先后执行、不并行
- [x] 3.4 检查点：`cargo test`、`cargo clippy -- -D warnings` 通过

## 4. 状态栏（design 第 6、11 条）

- [x] 4.1 在 `status_bar.rs` 写纯函数 `branch_item` 和 `sync_item`，输出图标、文字、tooltip、是否可点击。验证：单测逐条覆盖 `source-control` 增量里「分支与同步状态」「状态栏同步项」「状态栏的提示文字」「操作进行中的状态栏」「分离头指针与标记」的全部场景（含仓库文件夹名前缀、`(正在变基)`、签出时的目标名）
- [x] 4.2 按 4.1 的结果渲染：图标与文字、`.tooltip(...)` 与相同的 `aria_label`、不可点击时不加悬停背景和点击；没有上游时点击调用 `publish`；转动动画 1.5 秒一圈、量化为 30 步，同步与签出共用。验证：界面测试「新建的分支只显示图标」「还没有提交」「没有远程」「签出进行中」「发布进行中」通过；改写 `branches.rs` 测试里断言 `status-sync` 标签为 `0↓ 0↑`、`发布分支` 的地方，改为断言新的 tooltip 文本
- [x] 4.3 同步确认框改用 `confirm`，警告级，文案「此操作将从“<上游>”中拉取并向其推送提交。」。验证：界面测试「确认后同步」读取测试平台上弹出的 prompt，断言级别和文案；「不再显示」断言 `settings.json` 写入 `"git.confirmSync": false`
- [x] 4.4 `tests/visual.rs` 新增截图场景「状态栏」：依次为有更改和暂存（`main*+`）、合并冲突（`main!`）、分离在标记上、没有上游（只有云上传图标）、悬停分支项显示 tooltip。验证：`cargo test --features visual-tests --test visual` 通过，截图写到 `target/visual-shots/`，人工对照 VS Code 1.117 的状态栏
- [x] 4.5 检查点：`cargo test`、`cargo clippy -- -D warnings` 通过；`cargo run --release -- <有远程的仓库>` 能看到 `main*+` 和对应图标，悬停显示「<文件夹名> (Git) - …」

## 5. Git 日志与命令输出（design 第 8 条）

- [x] 5.1 新增 `git::log`：`GitLog`（`VecDeque` 加序号，上限 10000 条）、线程局部的 `scope`，在 `output` 和 `finish` 里记录开始时间、参数、耗时、stderr。验证：`git` 模块单测覆盖作用域内记录、作用域外不记录、超过上限时丢弃最早的条目、失败命令带上 stderr
- [x] 5.2 Workbench 新增 `spawn_git`，刷新、写操作、读引用、读远程等所有后台 git 工作都经由它启动并套上本窗口的作用域；`start_awaited_operation` 的 future 用每次 poll 时设作用域的包装（design 第 8 条）。验证除下文外，界面测试：信息为空时提交（测试编辑器 `GIT_EDITOR=true`）后，日志里有这条 `git commit`。验证：`grep -n "background_spawn" src/workbench*.rs src/workbench/*.rs` 中跑 git 的调用都在 `spawn_git` 内；界面测试打开仓库后日志里有 `status` 命令；两个窗口的日志互不包含对方的命令
- [x] 5.3 新增 `TabKey::GitLog`（标题「Git」，每窗口一个）和 `TabKey::CommandOutput(u64)`（标题 `git-error-<时间戳>`），用只读编辑器显示；日志标签开着时，`spawn_git` 回到前台后用 `apply_edits` 只追加新条目、超限时删去开头。验证：界面测试「打开 GIT 日志」「显示命令输出」「日志随操作追加」通过，并断言在两种标签里打字不改变内容、不出现未保存圆点
- [x] 5.4 检查点：`cargo test`、`cargo clippy -- -D warnings` 通过

## 6. 失败提示与冲突提示（design 第 7、9 条）

- [x] 6.1 写纯函数 `failure_notice(&GitError) -> FailureNotice`。验证：单测覆盖文案提取的每条规则（只有 stderr 取第一行；同时有 stdout 取最后一行；只有 stdout；去掉第一个行首 `error: `；去掉 `> husky` 行和空行；非命令错误为「Git: <原因>」），以及每个 `FailureCode`、`Conflict`、`StashConflict` 的文案和按钮
- [x] 6.2 `report_failure` 改为展示 `FailureNotice`：模态用 `confirm`，按钮分别打开「Git」标签、打开命令输出标签、用浏览器打开 `https://aka.ms/vscode-setup-git`；非模态的冲突警告带「显示更改」，点击派发 `ShowSourceControl`。`run_operation`、`branches.rs` 的 `finish`、放弃更改的废纸篓失败都经由它。验证：界面测试「提交被钩子拒绝」读取 prompt 文案为「Git: lint failed」并选「显示命令输出」后出现命令输出标签；「推送被拒绝」「没有配置用户名时提交」断言文案和按钮
- [x] 6.3 冲突提示接入合并、变基、继续变基、拉取、同步和迁移更改。验证：改写 `merging_without_and_with_conflicts`：通知文案为新文案且带「显示更改」，侧栏在资源管理器时点击后切到源代码管理；新增「拉取产生冲突」「迁移时冲突」界面测试
- [x] 6.4 `rename_branch_flow` 先处理 `BranchAlreadyExists`（照 VS Code 区分大小写）、`InvalidBranchName`，弹非模态错误「已存在名为“x”的分支」「分支名称无效」。验证：界面测试「重命名为已存在的名字」通过（git 2.50 的小写报错走模态框）；单测给 `FailureCode` 喂大写的 `A branch named 'x' already exists` 得到 `BranchAlreadyExists`，小写的得不到
- [x] 6.5 「远程认证」：`PromptsDisabled` 显示「Git: 需要认证，请在终端中完成 git 认证配置后重试。」，`AuthenticationFailed` 显示 VS Code 文案。验证：`failure_notice` 单测覆盖两种 stderr；现有认证相关测试改为断言新文案
- [x] 6.6 检查点：`cargo test`、`cargo clippy -- -D warnings` 通过；`grep -rn "失败\"" src/workbench*.rs src/workbench/*.rs` 不再有「X失败」形式的通知标题

## 7. 快速选择框（design 第 10 条）

- [x] 7.1 vendor：`CommandState` 新增 `hovered_index`，`on_hover` 只改它；`item_row` 悬停未高亮时画 `list.hoverBackground`；单击先 `select` 再 `confirm`。生成 `patches/gpui-component-command-hover.patch`，README「Bundled gpui-component patches」改为十处改动并写明应用顺序。验证：界面测试「悬停不移动高亮」「鼠标停在别处时按回车」通过；在一份干净的 gpui-component 0.9.1 副本上按 README 顺序应用全部补丁后，`diff -r` 与 `vendor/gpui-component` 一致
- [x] 7.2 `quick_input.rs`：`find_ignoring_case` 换成 `matches_fuzzy`（缓存的正则，失败时驼峰），驼峰部分从 VS Code `filters.ts` 重写并在文件头注明出处、写进 `THIRD-PARTY-NOTICES.md`；`render_row` 支持多段高亮。验证：单测覆盖 `MAIN`、`f*login`、`fl`（`featureLogin` 与 `feature-login`）、含正则特殊字符的输入（如 `a.b`、`c++`）、输入首尾空白；界面测试「过滤分支」「通配符」「驼峰匹配」通过
- [x] 7.3 `PickList` 新增 `sort: PickSort`；「选择一个 ref 以从中创建分支」和发布选远程用 `ByLabel`，其余保持 `Keep`；`start_point_list` 的 `HEAD` 保持始终显示（VS Code 的 `alwaysShow`，见 design「实施中的调整」）。验证：界面测试「起点列表按匹配质量排序」「HEAD 参与过滤」「签出列表保持分组」通过，`creating_a_branch_from_another_start_point` 仍通过
- [x] 7.4 `InputBox::accept` 不再拦 `Validation::Error`。验证：改写 `the_input_box_validates_as_it_is_typed`（错误时回车得到输入值）和 `creating_a_branch_asks_for_its_name`（输入 `dev` 回车后弹出「Git: fatal: a branch named 'dev' already exists」，仍在原分支）；新增界面测试「输入已存在的名字」
- [x] 7.5 `tests/visual.rs` 新增截图场景「快速选择框悬停」：高亮在第一项、鼠标停在第三项。验证：`cargo test --features visual-tests --test visual` 通过，截图里两行分别是高亮背景和悬停背景
- [x] 7.6 检查点：`cargo test`、`cargo clippy -- -D warnings` 通过

## 8. 集成检查

- [x] 8.1 `cargo test`、`cargo test --features visual-tests --test visual`、`cargo clippy --all-targets -- -D warnings` 全部通过；`openspec validate branches-statusbar-parity` 与 `--strict` 都通过。MODIFIED 的要求里，`source-control` 的「提交信息下方的操作按钮」沿用现行规格的编号列表写法，如果 `--strict` 对它报描述过长，按 OpenSpec 规则保留、不拆
- [x] 8.2 用 `cargo run --release -- <真实仓库>` 与 VS Code 1.117 打开同一仓库逐项对照：有更改 / 有暂存 / 合并冲突 / 变基中的分支项；签出时的转动图标和目标名；抓取时状态栏不转、可点；没有远程的仓库不显示同步项；推送被拒的模态框和「打开 GIT 日志」；合并冲突的「显示更改」；快速选择框悬停后回车；`f*login` 过滤。确认两边看到的一致
- [x] 8.3 `python3 scripts/vscode_strings.py` 无报告：本提案新增或改动的界面文字都已在 `scripts/vscode_strings.json` 登记来源，与 VS Code 中文版逐字相同（`ui-text`）

## Workflow follow-up

- 实施完成后执行 `/openspec-archive-change branches-statusbar-parity`，把增量规格合并进 `openspec/specs/`。
- 归档后按系列顺序继续其余提案；`workbench-shell-parity` 的「更多...」最近列表会直接用上本提案改过的快速选择框，它的测试要按新的悬停和过滤规则写。
