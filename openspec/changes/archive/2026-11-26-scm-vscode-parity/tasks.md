## 1. 基础：确认框与依赖（design 第 1、2 条）

- [x] 1.1 新建 `workbench/confirm.rs` 的 `confirm`（`branches.rs` 的 `ask` 挪进来改调它）：最后一个按钮做成 `PromptButton::Cancel`，取消或 Esc 时返回 `None`；仓库里现有的 `window.prompt` 调用全部改用它。验证：`grep -n "window.prompt" src` 只剩 `confirm` 内部一处；现有的放弃、智能提交、同步、未保存询问测试全部通过
- [x] 1.2 新增界面测试：放弃更改的确认框里，模拟按 Esc（测试平台选择 Cancel 按钮）后文件不变。验证：`cargo test --lib workbench::tests` 通过
- [x] 1.3 在 `Cargo.toml` 加直接依赖 `objc2-foundation = { version = "0.3.2", features = [...] }`，只开 `NSFileManager`、`NSURL`、`NSString`、`NSError`，附注释说明用途。验证：`cargo check` 通过，`Cargo.lock` 中没有新增 `objc2-foundation` 的版本
- [x] 1.4 检查点：`cargo test`、`cargo clippy -- -D warnings` 通过

## 2. 放弃更改：废纸篓与四种确认框（design 第 1 条）

- [x] 2.1 在 `src/git/write.rs` 实现 `trash(path)`（`NSFileManager.trashItemAtURL`），`discard` 对未跟踪文件改用它，失败时返回 `GitError::Io`。验证：`git` 模块单测覆盖两点：未跟踪文件放弃后不在原位置、出现在 `~/.Trash`（测试结束后清理）；路径不存在时返回错误、不 panic
- [x] 2.2 `Workbench::discard` 按规格的四种情况（已跟踪、全部已删除、全部未跟踪、混合）生成文案和按钮；混合时「放弃 N 个已跟踪的文件」只放弃已跟踪的部分。验证：界面测试逐一覆盖四种情况的标题和按钮文字，并覆盖混合时选第一个按钮后未跟踪文件仍在
- [x] 2.3 检查点：`cargo test`、`cargo clippy -- -D warnings` 通过

## 3. 打开规则、git 版本标签、标签不再自动关闭（design 第 3、4 条）

- [x] 3.1 在 `editor_group.rs` 新增 `TabKey::Revision { path, rev }` 和 `suffixes` 表；`tab_label` 按规格输出「(未跟踪)」「(索引)」「(已删除)」「(工作树)」「(HEAD)」。验证：`editor_group` 单测覆盖后缀只在新建时写入、关闭后清除，以及同一文件再次打开时标题不变
- [x] 3.2 读取 HEAD 或暂存区版本复用已有的 `git::objects`（`cat-file --batch`，单测 `reads_head_and_index_versions_by_name` 已覆盖）。git 版本标签用只读的编辑器组件显示，带语法高亮。验证：`git` 模块单测读出 HEAD 和 `:path` 的内容；界面测试确认在 `(已删除)` 标签里输入不改变内容、不出现未保存圆点
- [x] 3.3 实现 `open_target` 和 `row_of`；单击、双击、「打开文件」按钮都改走 `open_target`。验证：界面测试覆盖 M、R、U、Staged A、D、Merge 六种情况各自打开的标签种类和标题
- [x] 3.4 删除 `apply_snapshot` 里关闭 stale 标签和自动打开第一个文件的逻辑；刷新时为「打开着但已离开分组」的 diff 标签读出右侧内容，合成只有上下文行的 patch，存入 `Repository.unchanged`。先确认 diff parser 接受只有上下文行的 hunk（`read.rs` 的 `a_file_that_left_its_group_shows_without_changes` 用公开接口断言解析成功、没有增删行；行号解析与 vendor 已有的上下文行测试同一路径，parser 无需改动）。验证：该测试通过；界面测试「暂存后当前文件换组」「换组时保留其它标签」「提交后标签保留」「打开仓库不自动打开文件」通过
- [x] 3.5 改写依赖旧行为的现有测试（断言暂存后标签关闭、打开仓库自动打开第一个文件的那些），每处改动在测试注释里写明对应的新规格场景。验证：`cargo test` 全部通过，没有用 `#[ignore]` 跳过任何测试
- [x] 3.6 检查点：`cargo test`、`cargo clippy -- -D warnings` 通过；`cargo run --release -- <有改动的仓库>` 启动后编辑区显示「在左侧选择一个文件」

## 4. 改动列表的选区与键盘（design 第 5 条）

- [x] 4.1 在 `Repository` 加 `ScmSelection`；单击、⌘单击、⇧单击改选区；渲染时选中背景和焦点框按选区画；刷新后剔除已经不存在的行。验证：界面测试覆盖三种点击方式得到的选区，以及暂存后选区里不再有该行
- [x] 4.2 行内按钮改为作用于 `targets(clicked)`。验证：界面测试「多选后暂存」「选区外的按钮只作用于本行」通过
- [x] 4.3 列表焦点上的 `on_key_down`：↑↓、⇧↑↓、Enter、←、→、⌘A，写法同 `explorer_key_down`。验证：界面测试「键盘浏览」通过，并覆盖 ← 折叠分组、→ 展开分组、⌘A 全选
- [x] 4.4 在 `show_active_tab` 里按 `row_of` 同步选区并滚动到可见范围。验证：界面测试「当前标签带动选中」通过；在文件标签与 diff 标签之间切换时，选区跟随变化
- [x] 4.5 检查点：`cargo test`、`cargo clippy -- -D warnings` 通过

## 5. 右键菜单与相关命令（design 第 10 条）

- [x] 5.1 文件行和分组标题加 `context_menu`，条目、分组和顺序按规格；右键选区外的行时先改选区。验证：界面测试分别检查「更改」「暂存的更改」「合并更改」三组的文件行和分组标题弹出的菜单条目和顺序
- [x] 5.2 实现「打开文件(HEAD)」（文件在 HEAD 中不存在时弹警告）、「在访达中显示」（`cx.reveal_path`）、「在资源管理器视图中显示」。验证：界面测试覆盖打开 `(HEAD)` 标签、未跟踪文件弹出警告、切到资源管理器后选中该文件
- [x] 5.3 在 `write.rs` 实现 `ignore(root, paths)`，接入「添加到 .gitignore」。验证：`git` 模块单测覆盖三种情况：文件末尾没有换行时先补换行、已有 `.gitignore`、`.gitignore` 不存在；界面测试确认刷新后文件从「更改」组消失
- [x] 5.4 暂存 Merge 组文件前，在后台检查冲突标记，有标记时用 `confirm` 询问。验证：界面测试「暂存仍有冲突标记的文件」「冲突已解决的文件」通过
- [x] 5.5 检查点：`cargo test`、`cargo clippy -- -D warnings` 通过

## 6. 提交流程（design 第 6、8 条）

- [x] 6.1 `git::commit` 改为接收 `CommitOptions { amend, allow_empty }`，并新增 await git 的 `git::commit_in_editor`（见 design 第 7 节「等待方式」）；`GitError` 增加 `EmptyCommitMessage`，按 stderr 识别。验证：`git` 模块单测覆盖空提交、修改提交，以及空信息被 git 取消时返回 `EmptyCommitMessage`
- [x] 6.2 `Workbench::commit` 改写成 `start_flow` 里按顺序 await 的流程：变基中转为继续变基 → 未保存文件询问 → 智能提交 → 没有改动时提供「创建空提交」 → 执行提交。验证：界面测试覆盖「保存后提交」「不保存直接提交」「创建空提交」「没有暂存时提交」，以及变基中按 ⌘Enter 后变基继续进行
- [x] 6.3 `Snapshot.merge_message` 改名为 `in_progress_message`，变基时读 `REBASE_HEAD` 的信息，变基停下时预填输入框一次。验证：`read.rs` 单测在夹具仓库制造变基冲突后读出原提交的信息；界面测试「变基停在冲突上」通过，且已有输入时不被覆盖
- [x] 6.4 检查点：`cargo test`、`cargo clippy -- -D warnings` 通过

## 7. 提交信息编辑器：GIT_EDITOR（design 第 7 条）

- [x] 7.1 `main.rs` 增加 `--git-editor <file>` 模式：不打开窗口，经 `WHIT_GIT_EDITOR_SOCKET` 请求并等待回复，回复 `ok` 时以 0 退出，连接断开时以 1 退出。编辑器监听端（建 socket、拼带引号的 `GIT_EDITOR`、监听线程转交给 channel）写在库里。验证：新增集成测试 `tests/git_editor.rs`，以 `CARGO_BIN_EXE_whit` 为编辑器对夹具仓库执行 `git commit`，测试一侧往文件里写入「fix: typo」并回复，断言提交信息正确；断开连接时断言 git 放弃提交
- [x] 7.2 窗口一侧：收到请求后以普通标签打开 `COMMIT_EDITMSG` 并记下等待中的回复；这个标签被关闭时回复，仓库或窗口关闭时丢弃回复；提交信息为空（包括修改提交）时走这条路径。验证：界面测试直接往 channel 里喂请求，覆盖三点：打开的标签、关闭标签后收到回复、关闭文件夹时回复被丢弃
- [x] 7.3 被 git 以空信息取消时，弹信息通知「由于提交消息为空，已取消提交操作。」，不显示失败。验证：界面测试「不写信息就关闭」通过（使用 7.2 的注入方式加上 6.1 的错误分类）
- [x] 7.4 检查点：`cargo test`（含 `tests/git_editor.rs`）、`cargo clippy --all-targets -- -D warnings` 通过；截图测试 `commit_message_in_the_editor` 用真实的监听线程和辅助程序走完「输入框为空时提交 → 打开 `COMMIT_EDITMSG` → 写好信息、保存、关闭 → 提交成功」（截图 50），覆盖 `commit_editor_environment` 里连接监听线程与窗口的胶水代码

## 8. 输入框、持久状态与「…」菜单（design 第 9、10 条）

- [x] 8.1 新增全局 `ScmState`（`scm.json`，写法同 `recent.rs`），保存每个仓库的提交历史（最多 100 条）和 `confirm_branch_publish`。验证：单测覆盖四点：追加历史、重复项移到末尾、超过 100 条时截断、文件损坏时按空状态处理
- [x] 8.2 在 `CommitMessage` 上下文绑定 Esc、↑、↓，判断选中和光标位置后，交给处理函数或还给默认行为。验证：界面测试「Esc 清空」「翻看提交过的信息」通过；光标不在首行行首时按 ↑ 只移动光标；有选中文本时按 Esc 不清空
- [x] 8.3 按规格改 `more_menu`：「推送」标题固定；「中止变基」常驻、不在变基中时不可用；去掉「中止合并」；「更改」子菜单只在写操作进行中不可用。没有上游时推送先询问发布，支持「确定，且不再询问」。验证：界面测试「菜单结构」「没有上游时的推送」「中止变基不在变基中」「没有上游时推送」通过；选「确定，且不再询问」后，再次推送不再询问
- [x] 8.4 检查点：`cargo test`、`cargo clippy -- -D warnings` 通过

## 9. 视觉细节：删除线、进度条、禁用输入框

- [x] 9.1 状态 D 的文件名加删除线；侧栏顶部在写操作进行中显示 2px 的不确定进度条，颜色取 `progressBar.background`（从 VS Code 的 CSS 和 Monokai Dimmed 主题中查出数值，补进 `theme.rs`）；提交进行中禁用输入框。验证：界面测试「操作进行中」「提交中的输入框」通过（不 park，见 CLAUDE.md）；`tests/visual.rs` 新增截图场景「已删除文件 + 进度条」，截图写到 `target/visual-shots/` 并人工对照 VS Code
- [x] 9.2 检查点：`cargo test --features visual-tests --test visual` 通过

## 10. 集成检查

- [x] 10.1 `cargo test`、`cargo test --features visual-tests --test visual`、`cargo clippy --all-targets -- -D warnings` 全部通过；`openspec validate scm-vscode-parity` 通过；`--strict` 只剩「多标签」「标签的外观」「「…」更多操作菜单」三条描述过长的警告（这三条是在现行要求原文上修改的，按 OpenSpec 规则不拆）
- [x] 10.2 端到端场景都有自动测试，对真实 git 仓库运行：多选暂存（`selection::a_button_acts_on_the_selection`）、放弃未跟踪文件后在用户的废纸篓里按名字找到（`discard::untracked_files_move_to_the_trash`）、暂存和提交后 diff 标签保留（`tabs::staging_keeps_every_tab`、`committing_keeps_the_tab`）、空信息提交打开编辑器（截图场景 `commit_message_in_the_editor`）、变基冲突后按 ⌘Enter 继续变基（`commit::a_stopped_rebase_goes_on_from_the_commit_field`）。行为与 VS Code 1.117 的对照依据是实现时查阅的 VS Code 源码，写在 design 里

## Workflow follow-up

- 实施完成后执行 `/opsx:archive scm-vscode-parity`，把增量规格合并进 `openspec/specs/`。
- 归档后接着为 `diff-editor-parity` 生成提案。
