## Context

动机见 proposal.md 的 Why，要求见各 `specs/` 增量。和实现相关的现状如下。

- **列表的选中**：`scm_panel.rs` 的 `render_file_row` 里，`selected` 由 `self.active_diff()` 推出，就是当前 diff 标签对应的行。列表没有自己的选中状态，只有 `scm_hovered_row` 记录悬停行；键盘没有处理。
- **行内按钮**：`file_actions` / `group_actions` 各自把单个文件或整组的路径传给 `stage` / `unstage` / `discard`（`workbench.rs:1338` 起）。
- **标签**：`TabKey` 有 `File(Arc<Path>)`、`Diff { group, path }`、`Settings` 三种（`editor_group.rs:17`）。diff 标签共用一个 `DiffState`，内容来自快照里 `ChangedFile.patch`。
- **刷新后关标签**：`apply_snapshot`（`workbench.rs:905-931`）把文件已不在原分组的 diff 标签关掉。标签关空了，或者是首次快照，就以预览打开第一个文件。
- **放弃**：`git::discard`（`write.rs:89`）对未跟踪文件调用 `fs::remove_file`。确认框在 `Workbench::discard` 里。
- **确认框**：所有 `window.prompt` 调用都把「取消」写成 `&str`。gpui 的 `From<&str> for PromptButton` 只有小写为 `"cancel"` 时才生成 `PromptButton::Cancel`（gpui-pre `platform.rs:3002`），而 macOS 实现只给 Cancel 按钮绑 Esc（gpui-pre-macos `window.rs:1771`），所以现在所有确认框按 Esc 都没反应。
- **提交**：`Workbench::commit` 是同步的一串 `if`，信息为空直接报错，询问智能提交用 `window.prompt` 加 `spawn_in`。`git::commit` 通过 `--file -` 从 stdin 传信息；修改提交信息为空时用 `--no-edit`。
- **多步流程**：分支操作已有 `start_flow` + `ask`（`branches.rs:813`）这种「async 函数按顺序 await 回答」的写法。
- **持久化**：`recent.rs` 的 `RecentFolders` 是全局对象，用 `json_file::data_file` 存进 `~/Library/Application Support/Whit/`。
- **测试约束**：gpui 测试调度器是确定性的，其它 OS 线程唤醒它会 panic，所以文件监听在单测里是直接喂批次（见 CLAUDE.md「测试里的坑」）。

## Goals / Non-Goals

**Goals:**

- 每个行为都从 VS Code 的同一个信号推出，不靠前后状态 diff 去猜。例如列表选区是用户的状态，不再从当前标签反推；diff 标签的内容由「标签本身是哪一组的哪个文件」决定，不由「文件还在不在快照里」决定。
- 提交信息编辑器交给 git 自己的编辑器协议（`GIT_EDITOR`），模板、钩子、修改提交时的上次信息都由 git 决定，Whit 不重新实现一遍。
- 同一个「打开什么」的规则只写一处，单击、双击、Enter、「打开更改」、autoReveal 反查都用它。

**Non-Goals:**

- 不做通用的命令或菜单注册系统。右键菜单直接按 VS Code `package.json` 的结构手写，与现有的「…」菜单写法一致。
- 不改 diff 组件本身。打开时的定位和每个标签各自的视图状态放到 `diff-editor-parity` 里做。

## Decisions

### 1. 废纸篓用 `NSFileManager.trashItemAtURL`

在 `write.rs` 新增 `trash(path)`，通过 `objc2-foundation` 调用 `NSFileManager::defaultManager().trashItemAtURL_resultingItemURL_error`。`discard` 对未跟踪文件逐个调用它，任何一个失败就返回 `GitError::Io`，界面照常报「放弃更改失败」。

- **Zed 的做法**：`crates/fs/src/fs.rs` 的 `RealFs::trash_file` 在 macOS 上用 `NSWorkspace recycleURLs:completionHandler:`。这个调用是异步的，传 `nil` 回调，拿不到失败结果。规格要求失败时报错，并且不能悄悄改成永久删除，所以改用同步、带 `NSError` 的 `NSFileManager`。只参考做法，不复制代码。
- **备选**：`trash` crate 在 macOS 默认也走 `NSFileManager`，但会多带一层依赖。`objc2-foundation 0.3.2` 已经被 gpui 带进 `Cargo.lock`，直接依赖它、只开 `NSFileManager`/`NSURL`/`NSString`/`NSError` 这几个 feature，不新增编译单元。
- 调用发生在 `run_operation` 的后台闭包里。`defaultManager` 可以跨线程使用。

### 2. 所有确认框都通过一个 `confirm` 封装

新建 `workbench/confirm.rs`：`confirm(window, …, answers)` 把最后一个按钮做成 `PromptButton::Cancel`（对应 VS Code 的 `cancelId`），返回 `Option<usize>`：取消或按 Esc 时为 `None`；`branches.rs` 里给 async 流程用的 `ask` 也挪到这里，改为调用 `confirm`。取消按钮不总叫「取消」（「关于」只有一个「好」，最近列表的是「保留」），所以由调用方写在末尾，而不是自动追加。仓库里现有的 8 处 `window.prompt` 全部改用它。根因是「取消」没有被当成 Cancel 按钮，所以在唯一的入口修。不在每个调用点各自改，也不去改 gpui 的 `From<&str>`。

未保存确认框的按钮顺序不在本次范围，归 `editor-tabs-parity`。但它同样走这个封装，Esc 的问题在这里一并修好。

### 3. 打开规则：`open_target(&ChangedFile) -> OpenTarget`

在 `workbench.rs` 写一个纯函数，对应 VS Code git 扩展的 `getLeftResource` / `getRightResource` / `getTitle`：

| 分组与状态 | 打开的标签 |
|---|---|
| Changes 的 M / R，Staged 的 M / R | `TabKey::Diff { group, path }` |
| Changes 的 U | `TabKey::File(abs)`，后缀「未跟踪」 |
| Staged 的 A | `TabKey::Revision { path, rev: Index }`，后缀「索引」 |
| 任一分组的 D | `TabKey::Revision { path, rev: Head }`，后缀「已删除」 |
| Merge | `TabKey::File(abs)`，后缀「工作树」 |

autoReveal 用的反查（标签 → 改动列表里的行）写成同一个模块（`workbench/scm_open.rs`）里的 `row_of`。它不由上表反推，而是照 VS Code `onDidActiveEditorChange` 的做法：取标签所显示的磁盘文件，从最后一组往前（更改 → 暂存的更改 → 合并更改）找同一路径的行。所以文件标签和「更改」组的 diff 标签能找到行；「暂存的更改」组的 diff 标签和 git 版本标签显示的是 `git:` URI，找不到行，列表选区保持不变。

- **新增 `TabKey::Revision { path, rev: Rev }`**，`Rev` 取 `Head` / `Index`。内容用已有的 `git::objects`（`git cat-file --batch`，只读命令的公共参数照旧）按 `HEAD:<path>` 或 `:<path>` 读；对象不存在时按空内容显示，与 VS Code 的 git 文件系统一致。显示在 `workbench/revision.rs` 的 `RevisionView`：文本用编辑器组件加 `Editor::readonly(true)`，语法高亮照用；图片按「图片预览」显示。内容在打开时读一次，刷新时如果标签还开着就重读一次，与 diff 标签相同。
- **文件标签的后缀**：`EditorGroup` 增加 `suffixes: HashMap<TabKey, &'static str>`，只在从源代码管理**新建**文件标签时写入，标签关闭时删除。这对应 VS Code 打开编辑器时传入的 `label`（`vscode.open` 的第三个参数，即 `preferredName`）：编辑器已经存在时，VS Code 直接激活它，不改标题。
- **备选**：给 `TabKey::File` 加一个标签字段。否决的理由是：同一文件从资源管理器打开和从源代码管理打开会变成两个 `TabKey`，破坏「同一文件只有一个文件标签」的规则。

### 4. diff 标签不关：标签的内容只由「它是哪一组的哪个文件」决定

删掉 `apply_snapshot` 里关闭 stale 标签和补开第一个文件的逻辑，首次快照也不再自动打开文件。

文件已不在原分组时，这个 diff 标签的两侧在定义上仍然是「该分组的左侧与右侧」：Changes 是暂存区对工作区，Staged 是 HEAD 对暂存区。此时两侧相同，内容就是右侧的那份文本。

- **读取时机**：放在同一次刷新的后台任务里。`refresh` 把当前打开、但快照里找不到的 diff 标签列表传给读取函数，读取函数读出这些标签右侧的文本（Changes 读工作区文件，Staged 读 `git cat-file blob :<path>`），再合成一个「全部是上下文行」的 unified patch（`@@ -1,N +1,N @@`，每行前缀一个空格），由 `git::unchanged` 解析成 `ChangedFile`，放进 `Repository.unchanged: HashMap<TabKey, ChangedFile>`。`diff_of` 在快照里找不到时，从这张表里取。快照没变（`Ok(None)`）时，按刷新前已离开分组的那些标签重读。非文本内容合成 git 的 `Binary files … differ`。
- **性能**：额外的读取次数等于「打开着、且文件已离开分组的 diff 标签数」，与仓库大小无关；文件内容本来就要显示，没有多读。它和快照在同一个任务里替换，所以「只采用最新一次刷新」的规则自然也覆盖它，不会出现快照是新的、内容是旧的。
- **备选 A**：继续显示旧 patch。否决，因为内容是错的，那些改动已经不在这一组了。
- **备选 B**：为这个标签单独跑一次 `git diff`。否决，因为两侧相同时 `git diff` 什么都不输出，最后还得自己读右侧文本。
- `show_active_diff` 现有的「patch 相同就不重新 `set_files`」照常生效：暂存前后 patch 文本不同，会重新 `set_files` 一次，这是内容真的变了。

### 5. 列表选区是独立状态

`Repository` 新增 `scm_selection: ScmSelection { rows: BTreeSet<RowKey>, anchor: Option<RowKey>, focus: Option<RowKey> }`，其中 `RowKey = (ChangeGroup, SharedString)`。

- **单击 / ⌘单击 / ⇧单击 / 键盘**：都只改这个状态。⇧ 选区按当前可见行的顺序（`Repository::files()` 的展示顺序，跳过折叠的分组），从 `anchor` 取到目标行。
- **行内按钮与右键菜单的目标**：`targets(clicked: RowKey) -> Vec<ChangedFile>`。`clicked` 在选区里时，取选区里与它同组的文件；不在时只取它自己。这对应 VS Code 命令收到的 `...resourceStates`。右键不在选区里的行时，先把选区设为该行。
- **autoReveal**：所有改变当前标签的路径都经过 `show_active_tab`。但刷新也会调用它，所以 `Repository.revealed_tab` 记下上一次跟随的标签，只有当前标签真的变了才用 `row_of(active)` 选中对应的行（必要时展开它的分组），并滚进视野；否则每次刷新都会冲掉用户手动选的多行。这就是 VS Code `scm.autoReveal` 用的信号：`onDidActiveEditorChange`。
- **按行滚动**：列表改为「分组标题和文件行都是滚动容器的直接子元素」（`Repository::scm_rows` 给出它们的顺序，渲染和键盘共用），`ScrollHandle::scroll_to_item(行号)` 就能把某一行滚进视野。分组标题也是可以聚焦、选中的行，← 跳到标题、在标题上折叠都靠它。
- **刷新**：快照替换后，从选区里去掉已经不存在的行。
- **键盘**：沿用资源管理器的写法（`explorer_panel.rs:439` 的 `explorer_key_down`），在列表的焦点元素上用 `on_key_down` 处理。
- **备选**：继续从当前标签推出选中。否决，因为多选、键盘移动后不打开、⇧ 范围选择都需要一个和标签无关的状态。

### 6. 提交写成一个按顺序 await 的流程

`commit` 改成 `start_flow` 里的 async 函数，顺序对应 VS Code 的 `smartCommit`：

1. 变基进行中：直接转到 `continue_in_progress`。VS Code 的 `Repository.commit` 在 `rebaseCommit` 存在时跑 `RebaseContinue`，`rebaseContinue` 用 `GIT_EDITOR=true`，忽略输入框的内容。Whit 的 `git::rebase_continue` 已经是这样。
2. 未保存的文件：取 `buffers` 里 `is_dirty` 且路径在仓库根目录下的文件，用 `confirm` 询问；选「保存所有和提交更改」就逐个保存，复用现有的保存逻辑。
3. 智能提交：沿用现有的「是 / 始终 / 从不」逻辑。
4. 没有可提交的内容：用带「创建空提交」按钮的通知。点击后以 `allow_empty` 重新进入第 5 步。
5. 有信息时执行 `git::commit(root, &str, CommitOptions { amend, allow_empty })`，信息经 stdin 传给 `--file -`；信息为空时执行 `git::commit_in_editor(root, 编辑器环境变量, options)`，交给第 7 节的编辑器。分成两个函数而不是一个 `Option<&str>` 参数，是为了不可能出现「信息为空却没带编辑器环境」、让 git 去调用户 vim 的情况。全部暂存和「保存后重新暂存」放在同一个后台闭包里、提交之前执行。

流程写在 `workbench/commit.rs`。保存询问照 VS Code：暂存区不为空时只问已暂存的未保存文件；选「保存所有和提交更改」后，已暂存的那些在提交前重新 `git add`；暂存区为空时，保存后重读一次状态，再判断是否有可提交的更改。

失败的分类：在 `GitError` 里加 `EmptyCommitMessage`，按 stderr 的 `Aborting commit due to empty commit message` 识别（`LC_ALL=C` 保证是英文）。遇到这种错误时，弹信息通知「由于提交消息为空，已取消提交操作。」，不走 `report_failure`。这与 VS Code 的 `X.EmptyCommitMessage` 相同。

### 7. 提交信息编辑器：Whit 自己做 `GIT_EDITOR`

VS Code 的做法（`extensions/git` 的 `GitEditor`，MIT）：设置 `GIT_EDITOR` 为一个脚本，脚本通过 IPC 请求 VS Code 打开文件，标签关闭后再返回。Zed 的 `crates/askpass/src/askpass.rs` 用同一种模式做 SSH 口令：建一个临时 Unix socket，把当前可执行文件加一个参数当作 git 调用的辅助程序（GPL，只参考结构，代码重写）。Whit 照这个结构来做：

- **辅助程序**：启动窗口之前检查参数（见下面的「辅助程序入口」）。第一个参数是 `--git-editor` 时，不打开窗口，只做这几件事：读取环境变量 `WHIT_GIT_EDITOR_SOCKET`，连上去，发送 git 传来的文件路径（按 cwd 转成绝对路径），等一行回复。回复 `ok` 时以 0 退出；连接断开则以 1 退出，此时 git 会报编辑器失败并放弃提交。
- **主程序一侧**：提交前，在 `tempfile::TempDir` 里建一个 `UnixListener`，`GIT_EDITOR` 设为 `'<current_exe 的路径>' --git-editor`（按 shell 规则加引号，因为 `.app` 路径可能有空格）。监听线程收到请求后，把 `(path, reply)` 经 `async_channel` 交给窗口（与 `watcher.rs` 把批次交给窗口的方式相同），窗口以普通标签打开 `TabKey::File(path)`，并记下 `pending_commit_editor`。这个标签被关闭时（任何关闭路径都经过 `Editors::close`），回复 `ok`；窗口或仓库关闭时直接丢弃 reply，连接随之断开，git 放弃提交。
- **优先级**：`GIT_EDITOR` 环境变量高于用户的 `core.editor`。VS Code 也是这样覆盖的。
- **等待方式**：用编辑器写信息时，git 等的是用户，可能等好几分钟。所以 `commit_in_editor` 用 `async-process`（经 smol 已在依赖树里）await git 退出，不占后台线程池的线程，与 Zed 用异步进程跑 git 相同（`crates/git/src/repository.rs` 的 `GitBinary::run`）。操作入口相应多了 `start_awaited_operation` / `run_awaited_operation`，接收 future；原有的 `start_operation` / `run_operation` 只是把同步闭包包成 future 再交给它们。
- **辅助程序入口**：`git_editor::exit_if_run_by_git()`。所有会打开窗口的可执行文件都先调用它：`main.rs`，以及截图测试的 `main`。因为 git 运行的是发起提交的那个可执行文件。
- **测试**：
  - 单测：监听线程会唤醒确定性调度器，所以单测直接调用 `open_commit_editor` 喂请求，验证「打开标签、关闭标签后回复」。单测里的编辑器环境是 `GIT_EDITOR=true`（`cfg(test)` 版的 `commit_editor_environment`），因为单测可执行文件当不了辅助程序。这个编辑器原样保留 git 准备的文件：新提交因信息为空被取消，修改提交保留上次的信息，正好覆盖这两条场景。
  - 截图测试 `commit_message_in_the_editor` 跑完整条真实链路：点「提交」→ git 以截图测试的可执行文件为编辑器 → 辅助程序经 socket 请求 → 窗口打开 `COMMIT_EDITMSG` 标签 → 输入、⌘S、⌘W → 提交成功。git 是被 await 的，模拟调度器的主线程不会被它阻塞；场景里调用 `allow_parking`，让 git 进程退出和监听线程的请求可以从其它线程唤醒窗口。
  - 「辅助程序 ↔ socket ↔ git」这一段另有 `tests/git_editor.rs` 集成测试：用 `env!("CARGO_BIN_EXE_whit")` 当编辑器，对夹具仓库真实执行 `git commit`。
- **备选**：Whit 自己生成 `COMMIT_EDITMSG` 再 `git commit -F`。否决，因为要重新实现 `commit.template`、`prepare-commit-msg`、修改提交时的上次信息、注释字符等 git 规则，这正是「在共用路径上加判定」的那种征兆。

### 8. 变基时预填信息

把 `Snapshot.merge_message` 改名为 `in_progress_message`：合并时是 git 准备的合并信息，变基时用 `git log -1 --format=%B REBASE_HEAD` 读出被变基提交的信息。`apply_snapshot` 在「进行中的操作」变化的那一刻预填一次，合并和变基共用这一处，不分别判断。VS Code 的 `getRebaseCommit` 读的也是 `REBASE_HEAD`。

### 9. 输入框的 Esc 与历史

- **Esc**：在 `CommitMessage` 上下文里绑定 `escape` → `ClearCommitMessage`。有选中文本时把选区收拢到光标处，否则清空。对应 VS Code `scm.clearInput` 的 `when`：`!hasNonEmptySelection`。
- **↑ / ↓**：绑定到 `ShowPreviousCommitMessage` / `ShowNextCommitMessage`。↑ 要求光标在 0 位置，↓ 要求在末尾，对应 `scmInputIsInFirstPosition` / `scmInputIsInLastPosition`。条件不成立时自己派发输入框的 `MoveUp` / `MoveDown`：实测 `cx.propagate()` 不会回落到输入框自己的绑定。另外照 Monaco 的行为，在第一行按 ↑ 派发 `MoveToStart`、在最后一行按 ↓ 派发 `MoveToEnd`（组件的 MoveUp 在第一行不动），显示上一条后光标放在开头、显示下一条后放在末尾（VS Code `setValue` 的 reason），这样才能连按 ↑↓ 翻看。
- **历史**：新增全局 `ScmState`（文件 `scm.json`，写法同 `recent.rs`），保存 `histories: HashMap<PathBuf, Vec<String>>`（每个仓库最多 100 条，提交成功时追加，重复的移到末尾）和 `confirm_branch_publish: bool`。翻看时的游标和「翻看前的草稿」放在 `Repository` 上，不持久化。VS Code 的历史存在工作区存储的 `scm.history`，上限 100（`new dB(r,100)`）；「不再询问发布」存在 git 扩展的 `globalState`，与 `settings.json` 无关，所以不进设置。

### 10. 其余几项

- **冲突标记检查**：暂存 Merge 组文件前，在后台读出文件内容，匹配 `^<{7}\s|^={7}$|^>{7}\s`（VS Code `stage` 用的正则），有匹配就用 `confirm` 询问。
- **添加到 .gitignore**：`write.rs` 新增 `ignore(root, paths)`。文件末尾没有换行时先补一个，再逐行追加相对路径。与 VS Code 的 `ignore` 相同。
- **在访达中显示**：`cx.reveal_path`。**在资源管理器视图中显示**：切换到资源管理器，复用现有的定位逻辑。
- **进度条**：`scm_panel` 顶部放一个 2px 高、`loading(true)` 的 gpui-component `Progress`，只在 `repository.is_busy()` 时渲染。颜色取主题的 `progressBar.background`，主题里没有时用 VS Code 暗色默认值，补进 `theme.rs` 的 `colors`。
- **提交中禁用输入框**：`Operation::Commit` 进行期间，把 `Textarea` 设为 disabled。
- **删除线**：状态 D 的文件名加 `line_through`。
- **「…」菜单**：按规格改 `more_menu` 的各个子菜单。`Push` 在没有上游时先询问发布；`confirm_branch_publish` 读写 `ScmState`。

## Risks / Trade-offs

- [diff 组件可能不接受「只有上下文行」的 hunk] → 第一组任务先写解析测试确认；如果不行，在 vendor 的 parser 里补上，并同步 `patches/`。
- [`current_exe` 在 `cargo test` 的单测进程里不是 Whit 本体] → 单测不走真实 IPC（见第 7 节）；集成测试用 `CARGO_BIN_EXE_whit`。
- [用户关闭 `COMMIT_EDITMSG` 时有未保存修改] → 走现有的「关闭前询问保存」。选「不保存」时，git 读到的是模板内容，去掉注释后为空，于是取消提交。这与 VS Code 相同。
- [提交等待编辑期间 `Operation::Commit` 一直占着，其它写操作都不可用] → 这是期望的行为，与 VS Code 一致。窗口关闭会断开连接，保证不会永远卡住。
- [`NSFileManager` 在不支持废纸篓的卷（某些网络盘）上返回错误] → 照常报错，文件保留；规格明确不退回永久删除。
- [去掉「自动打开第一个文件」和「关闭 stale 标签」会让现有测试大面积失败] → 任务里单列一组「改写旧测试」，逐个确认每个断言是否本来就该改。
- [列表有上千个文件时，⇧ 选区要按展示顺序取范围] → 范围计算是 O(行数)，只在点击时算一次；渲染时判断某行是否选中是 `BTreeSet` 查找，O(log n)。

## Migration Plan

没有数据迁移。`scm.json` 不存在时视为空历史、`confirm_branch_publish = true`。回滚就是还原代码；`scm.json` 会被旧版本忽略。
