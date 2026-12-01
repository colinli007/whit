## Context

动机见 proposal.md 的 Why，要求见各 `specs/` 增量。和实现相关的现状如下。

- **标签的数据**：`editor_group.rs` 的 `EditorGroup` 有三样东西：显示顺序 `tabs`、最多一个的 `preview`、最近使用顺序 `used`。其中 `pin()` 的意思是「不再是预览」，对应 VS Code 的 keep open，不是 VS Code 的 pin（固定）。本提案引入真正的固定标签，名字会撞。
- **打开**：`Workbench::open_tab(key, preview)`（`workbench.rs:971`）用同一个布尔量决定两件事：是否预览，以及是否把焦点给文件编辑器（`if !preview { buffer.focus }`）。调用方有资源管理器单击和双击（`explorer_panel.rs:325`、`:477`）、源代码管理单击和双击（`scm_panel.rs:731`）、「打开文件」、设置页。
- **标签栏**：`editor.rs` 的 `render_tab` 只处理左键单击（双击时 keep）、中键关闭、悬停显示关闭按钮。没有右键、拖动；文件标签的标签栏右侧没有任何按钮（`render_tab_bar` 里 `TabKey::File(_) => None`）。
- **关闭**：`close_active_tab` 在没有当前标签时什么都不做（`workbench.rs:1127`）。`request_close_tab` 对单个脏标签调 `confirm_unsaved`。
- **未保存询问**：`confirm_unsaved`（`workbench.rs:1187`）直接调 `window.prompt`，按钮是 `&str` 的「保存 / 不保存 / 取消」，文案带中文引号和全角问号，多文件时列出全部文件名。
- **确认框的底层**：gpui-pre-macos 的 `prompt`（`window.rs:1733`）按传入顺序 `addButtonWithTitle`，第一个是 NSAlert 的默认按钮（最右、Return）；`PromptButton::Cancel` 绑 Esc；另外把初始键盘焦点放到「最后一个非取消按钮」上。`scm-vscode-parity` 的 design 第 2 条会引入 `confirm` 封装，在末尾追加 `PromptButton::cancel("取消")`，仓库里所有确认框都改走它。
- **保存冲突**：`FileBuffer::save` 在磁盘戳不一致时返回 `SaveError::Conflict`；`report_save_error`（`workbench.rs:1085`）弹出只有「覆盖」按钮的通知。
- **diff 显示**：所有 diff 标签共用 `Repository.diff: Entity<DiffState>`，输入是 unified patch（必须有 `diff --git` 头，见 vendor 的 `diff/parser_tests.rs`）。`Diff` 只在有仓库时挂载，而 CLAUDE.md 要求它始终挂载，否则绘制阶段的 notify 被吞会偶发空白。
- **窗口标题**：只在 `show_repository` 设成文件夹名，`close_folder`、`show_open_error` 设回「Whit」；不跟标签走，也从不调 `set_window_edited`。gpui-pre 的 `Window` 有 `set_window_title`、`set_window_edited`、`set_document_path`；测试平台能读回标题（`Window::window_title`），但 `edited` 是 `pub(crate)`，测试读不到。
- **快捷键**：全部在 `lib.rs` 的 `init` 里，以全局上下文绑定。gpui 支持 `"cmd-k cmd-w"` 这样的和弦。
- **快速选择框**：`quick_input.rs` 的 `pick()` 用 gpui-component 的 `CommandState`，输入框总是显示，高亮总是从第一行开始，不处理修饰键。
- **设置**：`settings.rs` 的 `Values`、`Category { Appearance, Git }`、`SETTINGS` 表；`defaults_are_vs_code_s` 单测断言每项默认值都等于 VS Code。`Workbench` 已经 `observe_global_in::<SettingsStore>`。
- **右键菜单组件**：gpui-component 的 `PopupMenuItem` 同时有 `.action(...)`（用来查找并显示快捷键）和 `.on_click(...)`。两者都设时，点击只走 `on_click`（`menu/popup_menu.rs:902`）。

## Goals / Non-Goals

**Goals:**

- 每个行为只认一个信号。打开时，「预览与否」由手势意图加设置决定，「焦点去哪」只由手势决定。「固定」是 `EditorGroup` 里的一个计数。窗口标题和已编辑圆点是当前状态的函数，不在各个事件点上补丁式地更新。
- 所有确认框的按钮顺序在唯一的 `confirm` 封装里处理，不在调用点各自排列。
- 标签的结构规则（固定区域、移动、关闭、重新打开）都写成 `EditorGroup` 上的纯函数，用单测覆盖；界面只负责把手势翻译成这些调用。

**Non-Goals:**

- 不做通用的命令注册或 `when` 表达式系统。右键菜单和「更多操作...」菜单按 VS Code 的分组手写，与 `scm-vscode-parity` 的右键菜单写法一致。
- 不改 gpui（它没有 vendor）。gpui 的确认框初始焦点和测试平台的 `edited` 不可读，作为已知限制记录在 Risks。

## Decisions

### 1. 打开：手势意图和设置分开，焦点只由手势决定

`open_tab(key, preview: bool, window, cx)` 改为 `open_tab(key, OpenAs, window, cx)`：

- `OpenAs::Peek`：单击、空格。意图是临时看一眼，焦点留在列表。
- `OpenAs::Open`：双击、⌘↓、「打开文件」。意图是打开来用，焦点交给标签内容。

是否得到预览标签，只在 `open_tab` 这一处算：`as == Peek && settings.enable_preview`。这对应 VS Code `editorGroupView.doOpenEditor` 里的 `pinned = … || (!enablePreview && !transient) || options.pinned`：调用方只表达意图，设置在打开的那一刻统一生效。

- **设置变成 `false`**：在已有的 `SettingsStore` 观察回调里，如果当前值是 `false` 且有预览标签，就对它调 `keep`。这是幂等的检查，不比较新旧值；对应 VS Code `onDidChangeEditorPartOptions` 里「关掉预览时 pin 掉现有的预览编辑器」。
- **改名**：`EditorGroup::pin` 改名为 `keep`（VS Code 的「保持打开状态」），把 `pin` / `stick` 留给固定标签，避免同一个词有两种意思。
- **备选**：在每个调用点读设置再传 `preview`。否决，因为会在 6 处重复同一个判定，而且以后新增入口容易漏掉。

### 2. 固定标签：`EditorGroup` 里的一个计数

决定做。理由：右键菜单、⌘K ⇧Enter、⌘W 和中键的保护、各个批量关闭命令都引用它，不做的话这几处都要写「Whit 没有固定」的例外。它的结构很小，只是一个计数加四条规则，全部能用纯单测覆盖；界面上只多一个图钉按钮和一条分隔线颜色。

`EditorGroup` 增加 `sticky: usize`，不变式是 `tabs[..sticky]` 都是固定标签，预览标签永远不在其中。规则照 VS Code `editorGroupModel` 的 `stick` / `unstick` / `moveEditor`：

- `stick(key)`：先 `keep`，再移到 `tabs[sticky]`，`sticky += 1`。
- `unstick(key)`：移到 `tabs[sticky - 1]`，然后 `sticky -= 1`。
- `move_to(key, index)`（`index` 是从原位置取出后的插入下标）：固定标签移到 `index >= sticky` 时 `sticky -= 1`；普通标签移到 `index < sticky` 时 `sticky += 1`。这与 VS Code `moveEditor` 中 `t > this.sticky` / `t <= this.sticky` 的判定相同，只是那里的 `sticky` 是最后一个固定标签的下标，比这里的计数小 1。移动同时 `keep`（VS Code `doMoveEditorInsideGroup` 里移动后 `pin`）。
- `open` 插入位置改为 `max(active + 1, sticky)`；`close` 关到固定标签时 `sticky -= 1`。
- **Zed 的做法**：`crates/workspace/src/pane.rs` 的 `pinned_tab_count` 也是一个计数加「固定区在前」的不变式（GPL，只参考结构，代码重写；实现时核对）。
- 固定状态不跨重启保存。重启后恢复标签归 `workbench-shell-parity`，它保存标签时需要带上 `sticky`。

### 3. 标签右键菜单：菜单项由 `TabKey` 和组状态推出

- **目标**：每个标签用 gpui-component 的 `context_menu`。菜单在构建时闭包捕获被右键的 `TabKey`。每个菜单项同时设 `.action(CloseOtherTabs)`（只用来显示快捷键）和 `.on_click(move |…| workbench.close_others(target))`（真正执行，作用于右键的标签）。快捷键和菜单共用同一个 `Workbench` 方法，快捷键的目标是当前标签。这对应 VS Code 用 `getActionsContext` 把 `{groupId, editorIndex}` 传给同一个命令。
- **备选 A**：右键时把目标记进视图状态，菜单项派发无参数的 action。否决，因为菜单不选任何项就关闭时，状态会残留，下一次按 ⌥⌘T 会作用在错误的标签上。
- **备选 B**：action 带参数（`CloseOtherTabs { tab }`）。否决，因为 gpui 按 action 值匹配快捷键，带参数的 action 查不到 ⌥⌘T，菜单上不会显示快捷键。
- **哪些项、是否可用**：写成纯函数 `tab_menu(key, &EditorGroup, enable_preview) -> Vec<Vec<TabMenuItem>>`，单测断言条目、分组和可用状态，界面只负责渲染。分组和顺序取自 `workbench.desktop.main.js` 的 `appendMenuItem(D.EditorTitleContext, …)`：
  - `1_close` 组：关闭 10、关闭其他 20（`groupEditorsCount != 1`）、关闭右侧 30（`!activeEditorIsLastInGroup`）、关闭已保存 40、全部关闭 50。
  - `1_cutcopypaste` 组：复制路径、复制相对路径（`when: IsFileSystemResource`）。
  - `2_files` 组：在 Finder 中显示 order 0（`scheme == file`）、在资源管理器视图中显示 order 1（`IsFileSystemResource`）。
  - `3_preview` 组：保持打开状态 10（`config.workbench.editor.enablePreview`，`!activeEditorIsNotPreview`）、固定 / 取消固定 20（`activeEditorIsPinned`）。
  - 组按 `group.localeCompare` 排序，所以 `1_cutcopypaste` 排在 `1_close` 后、`2_files` 前。同组同 order 时按标题的 `localeCompare` 排序。这里标题是 `localize` 出来的中文字符串，结果依赖系统 locale（未核实）；「复制路径」和「复制相对路径」在 zh-CN 排序和英文原标题排序下都是前者在前，Whit 固定为这个顺序。
- **哪个标签对应哪个文件**：`fn disk_file(&TabKey) -> Option<(Arc<Path>, Scheme)>`。文件标签、「更改」「合并更改」的 diff 标签、解决保存冲突标签对应 `Scheme::File`；「暂存的更改」diff 标签、git 版本标签对应 `Scheme::Git`；设置标签、`git-blame` 的提交标签没有。依据：VS Code 右键菜单的资源是 `EditorResourceAccessor.getOriginalUri(editor, PRIMARY)`，diff 取右侧；git 扩展用 `registerFileSystemProvider("git", …)` 注册了 `git:` 文件系统（`extensions/git/dist/main.js`），所以 `IsFileSystemResource` 为真、`scheme == file` 为假；`revealInExplorer` 只在 `isInsideWorkspace` 时选中（`git:` URI 不算，所以只切换视图）。这几条是读代码推出的，没有实机核实。
- **复制路径**：VS Code 的 `getUriLabel(uri, { relative, noPrefix: true })`，`noPrefix` 让 `formatUri` 跳过 `tildify`，所以复制的完整路径不以 `~` 开头。用 `cx.write_to_clipboard`。「在 Finder 中显示」用 `cx.reveal_path`。「在资源管理器视图中显示」复用 `scm-vscode-parity` 的定位逻辑。
- **文案**：按 `ui-text` 的基准（VS Code 1.117 + 中文包 1.110.2026050117），由 `scripts/vscode_strings.py` 核对。标签右键菜单的「在 Finder 中显示」来自本体 `fileActions.contribution#revealInMac`；源代码管理右键菜单的同一个动作来自 git 扩展，是「在查找器中显示」，由 `vscode-strings-parity` 改正。

### 4. 批量关闭：一个按顺序 await 的流程，两种询问方式

`close_tabs(targets: Vec<TabKey>, ask: Ask, window, cx)` 写成 `start_flow` 里的 async 函数（`branches.rs:80` 的写法），步骤如下：

1. 从 `targets` 里去掉固定标签。
2. 询问未保存的文件。
   - `Ask::EachInTurn`：用于关闭其他、关闭右侧、全部关闭。按 `used` 的倒序（最近使用的在前）取脏标签，逐个先 `activate`，再 `confirm` 单文件对话框。「保存」失败或「取消」都结束流程，返回不关闭任何标签。
   - `Ask::AllAtOnce`：用于 ⌘K ⌘W。先激活第一个脏标签，再用一个多文件对话框。
3. 一次性关闭剩下的目标。

这对应 VS Code 的 `editorGroupView.closeEditors → handleCloseConfirmation`（逐个、先 `doOpenEditor` 再 `showSaveConfirm([name])`，任一次 veto 就整体不关）和 `closeAllEditors` 动作的基类（收集所有脏编辑器，`revealEditorsToConfirm` 后一次 `showSaveConfirm(names)`）。「关闭其他」对目标标签 `keep`，「关闭右侧」对当前标签 `keep`，与 VS Code 的两个处理函数相同。

- **Zed 的做法**：`crates/workspace/src/pane.rs` 的 `close_items` 带 `SaveIntent`，也是先逐个确认再关闭（GPL，只参考流程，重写；实现时核对）。
- 关闭的标签都记入重新打开栈（第 9 条），被预览替换的除外。

### 5. 确认框：按钮顺序在 `confirm` 封装里统一处理

在 `scm-vscode-parity` 引入的 `confirm(level, message, detail, buttons)` 里实现 Electron 主进程 `Pm`（`out/main.js` 的 `massageMessageBoxOptions`）的 macOS 分支：取消按钮原本在末尾；只要非取消按钮多于一个，就把 `PromptButton::cancel("取消")` 插到下标 1，而不是追加在末尾。返回值映射回逻辑下标，调用方不感知显示顺序。

- **为什么放在封装里**：VS Code 对所有对话框都在同一个地方重排（主进程的 `Pm`，git 扩展的模态框也经过这里）。最精确的信号就是「这是一个确认框」，所以只在唯一的入口改一次，所有确认框（包括 `scm-vscode-parity` 的放弃更改、`branches` 的签出冲突）一起生效。`workbench-layout` 新增的「确认框的按钮排列」写的就是这条规则。
- **备选**：只在未保存询问里手工写成「保存 / 取消 / 不保存」。否决，因为其它三个及以上按钮的确认框会继续和 VS Code 不一致，而且以后每加一个确认框都要记得手排。
- **未保存询问的文案**：取自 `abstractFileDialogService` 的 `saveChangesMessage`（「是否要保存对 {0} 的更改?」）、`saveChangesMessages`（「是否要保存对下列 {0} 个文件的更改?」）、`saveChangesDetail`；按钮取 `save`、`saveAll`、`dontSave`。macOS 上助记符被 `xd()` 去掉（`label.replace(/\(&&\w\)|&&/g, "")`）。文件列表用 `WC()` 的规则：最多 `cSt = 10` 个，再加 `moreFile` / `moreFiles` 一行，然后空一行。

### 6. 保存冲突的「比较」：新的标签种类，补丁由 `similar` 现算

- **标签**：新增 `TabKey::SaveConflict(Arc<Path>)`，内容在 diff 组件里显示。标题照 `saveConflictDiffLabel` 拼成「a.rs (在文件中) ↔ a.rs (在 Whit 中) - 解决保存冲突」，产品名用 `APP_NAME`。
- **补丁**：在后台读磁盘文本，取编辑器文本，用 `similar::TextDiff::configure().timeout(500ms).diff_lines(disk, editor)` 生成 unified diff。上下文取整个文件（与 `read.rs` 的 `--unified=1000000` 一致，由组件自己折叠），再补上 `diff --git a/<name> b/<name>` 头。两边相同时，生成「只有上下文行」的补丁，复用 `scm-vscode-parity` design 第 4 条为离开分组的 diff 标签写的同一个合成函数。
- **什么时候算**：这个标签显示的是「磁盘内容 vs 编辑器内容」。它显示期间，编辑器内容不会变：它是只读的，而 Whit 只有一个编辑器组，同一时刻看不到文件标签。所以只有两个时刻需要重算：标签变成当前标签时，以及它是当前标签期间该文件在磁盘上变了（仓库内走 `files_changed`，仓库外走 `OutsideWatcher`，都已经会通知对应的 buffer）。结果按 `(编辑器版本, 磁盘戳)` 缓存；两者都没变时不重新 `set_files`，切回来时滚动位置不丢。
- **性能**：瓶颈是大文件的行级 diff（O(ND)）和文本复制。diff 放在后台，并用与 `RELOAD_DIFF_TIMEOUT` 相同的 500ms 截止，超时后 `similar` 退化为更粗的块。编辑器文本的复制与保存时相同，只在上面两个时刻发生一次，不在每次按键时发生。
- **两个按钮**：「使用所做的更改并覆盖文件内容」调 `save_file(path, overwrite: true)`；「放弃所做的更改并恢复到文件内容」调新的 `FileBuffer::revert`（不看脏状态重新 `load`，`saved_version` 随之更新）。两者成功后都 `open_tab(File(path), Open)` 并关闭冲突标签。这对应 VS Code `fileActions.contribution` 里 `acceptLocalChanges` / `revertLocalChanges` 的处理函数：先 save 或 revert，再 `openEditor({resource})`，最后 `closeEditor(diff)`。
- **通知**：错误通知用 `Notification::id1::<SaveConflictNotice>(path)`。点「比较」时推送同 id 的 Info 通知，替换掉错误通知（VS Code 的 `ResolveSaveConflictAction` 会关掉原通知、再弹出 `userGuide`）。保存或恢复成功时 `remove_notification1`，对应 `onFileSavedOrReverted`。
- **`DiffState` 上移到 `Editors`**：冲突标签可能属于仓库外的文件（`settings.json`），而且没有打开仓库时也会出现，所以共用的 `DiffState` 和 `shown_patch` 从 `Repository` 移到窗口级的 `Editors`。`Diff` 改为在编辑区始终挂载，欢迎页也和文件、设置页一样作为上层覆盖，满足 CLAUDE.md「`Diff` 必须始终挂载」。diff 标签的补丁仍然来自 `Repository` 的快照；`diff-editor-parity` 按 `TabKey` 保存的视图状态不受影响。
- **备选**：冲突标签只在有仓库时可用。否决，因为仓库外的文件正好是最容易在别处被改的（`settings.json`），而且 VS Code 没有这个限制。

### 7. 窗口标题与已编辑圆点：从状态推出，变化时才推给系统

在 `Workbench::render` 里计算 `WindowChrome { title, edited }`：

- `title`：照 VS Code macOS 默认值（`Ze&&Br` 分支：`${activeEditorShort}${separator}${rootName}${separator}${profileName}`，`separator` 为 `" — "`）。Whit 没有 profile，所以拼当前标签标题（复用 `tab_label` 的 `title`，不含状态字母和目录）和仓库文件夹名；空的部分省略；全空时用 `APP_NAME`（VS Code 是 `productService.nameLong`）。
- `edited`：本窗口任一文件标签 `is_dirty`，对应 VS Code `updateDocumentEdited` 用的 `workingCopyService.hasDirty`。

`Workbench` 记住上一次推出去的 `WindowChrome`，不同时才调 `set_window_title` / `set_window_edited`。

- **为什么在 render 里**：标题依赖当前标签、标签标题、打开的文件夹，圆点依赖所有 buffer 的脏状态。这些输入一变都会 `cx.notify`，所以 render 是它们共同的、已经存在的汇合点。按事件推（打开、激活、关闭、改名、编辑、保存、刷新、换仓库）要在七八处各补一次，漏一处就不同步，这正是要避免的补丁式写法。代价是每次 render 遍历一次标签（几十个），平台调用只在值变化时发生。
- **Zed 的做法**：`crates/workspace/src/workspace.rs` 的 `update_window_title` / `update_window_edited` 是由事件驱动的（GPL，只参考结构；实现时核对）。这里选择从状态推出，理由同上。
- 删掉 `show_repository`、`close_folder`、`show_open_error` 里的 `set_window_title`。
- **测试**：标题用 `Window::window_title()` 断言。`edited` 在测试平台上读不到，改为断言 `Workbench` 记住的 `WindowChrome.edited`。

### 8. 不设窗口的代理图标

VS Code 在 macOS 上会 `setRepresentedFilename(当前文件)`。用户的 VS Code 用自绘标题栏（`window.customTitleBarVisibility: windowed`），标题栏上看不到代理图标。Whit 用系统标题栏，调用 `set_document_path` 会在标题前多出一个文件图标，反而与用户看到的 VS Code 不同，所以不调用。

### 9. 没有标签时 ⌘W：用 key context 区分，与 VS Code 的 `when` 相同

`Workbench` 的根元素在没有任何标签时，额外带上 key context `EditorEmpty`。`lib.rs` 增加 `KeyBinding::new("cmd-w", CloseWindow, Some("EditorEmpty"))`；gpui 在上下文匹配时优先用更具体的绑定，否则 ⌘W 仍然是 `CloseActiveTab`。`CloseWindow` 的处理与窗口关闭按钮共用一个函数：先询问未保存修改（此时没有标签，所以没有要问的），再 `remove_window`。

- 信号是「编辑区没有标签」，对应 VS Code 的 `!editorIsOpen && !multipleEditorGroups`（Whit 只有一个组，后半恒真）。
- **备选**：在 `close_active_tab` 里判断没有标签就关窗口。否决，因为这是在共用路径上加特判；用上下文绑定时，两个命令各管各的，与 VS Code 的结构一样。
- `CloseWindow` action 和 `workbench-shell-parity` 的 ⇧⌘W 是同一个，哪个提案先实现就由哪个定义。

### 10. 拖动：gpui 的 drag / drop，竖线位置记在视图里

- 每个标签 `.on_drag(DraggedTab { key }, …)`。拖动预览是一个只画图标和标题的小视图。
- `.on_drag_move::<DraggedTab>`：用 `event.bounds` 的中线和指针 x 判断左右半边（VS Code `getTabDragOverLocation`：`clientX - left <= width / 2` 为左），写入 `Editors.drop_target: Option<(usize, Side)>`。只在值变化时 `notify`。拖动是逐帧事件，这样每帧只有 O(1) 的比较。
- 竖线只在 `drop_target.is_some() && cx.has_active_drag()` 时画，所以拖到别处松手时不会残留。
- `.on_drop::<DraggedTab>`：算出目标下标（右半边 +1，自己在目标左边时 −1，与 VS Code `onDrop` 的 `p < n && n--` 相同），调 `EditorGroup::move_to`，然后激活它。标签栏最后一个标签右侧的空白处也接受 drop，移到末尾。
- ⌘K ⇧⌘← / → 调同一个 `move_to(active, ix ∓ 1)`。
- **Zed 的做法**：`crates/workspace/src/pane.rs` 的 `DraggedTab` 和 `handle_tab_drop`（GPL，重写；实现时核对）。Zed 是给整个目标标签加高亮；这里按 VS Code 只画一侧的 1 像素竖线。

### 11. ⌃Tab：快速选择框的「快速导航」模式

`pick()` 增加选项 `PickOptions { quick_navigate: bool, initial: Highlight }`：

- `quick_navigate` 时不渲染输入框（VS Code `hideInput = !!quickNavigate`），初始高亮第二行（`itemActivation` 默认 `SECOND`）。
- 在选择框根元素上 `on_modifiers_changed`：⌃ 松开时确认当前高亮项。
- 在选择框的 key context 里绑定 `ctrl-tab` / `ctrl-shift-tab` 移动高亮，对应 VS Code 的 `quickOpenNavigateNextInEditorPicker` / `PreviousInEditorPicker`（`mac: 258 / 1282`，`when: inEditorsPicker`）。全局的 `ctrl-tab` 打开选择框。
- 列表来自 `EditorGroup::used` 的倒序（VS Code `ZD.doGetEditors` 用 `getEditors(MOST_RECENTLY_ACTIVE)`）。「显示打开的编辑器」用同一个列表，但 `quick_navigate: false`，显示输入框，高亮第一行。
- **Zed 的做法**：`crates/tab_switcher/src/tab_switcher.rs` 同样在修饰键松开时确认（GPL，重写；实现时核对）。
- **测试**：用 `window.dispatch_event(PlatformInput::ModifiersChanged(…))` 模拟松开 ⌃。

### 12. 重新打开已关闭的标签

`Editors.closed: Vec<ClosedTab { key, index, sticky }>`，上限 20（VS Code `MAX_RECENTLY_CLOSED_EDITORS`）。所有关闭路径都经过 `Editors::close`，在那里入栈；`Opened::Replaced`（预览被替换）走 `tab_gone`，不入栈（VS Code 跳过 `context === REPLACE`）。⇧⌘T 从栈顶弹出：已经打开的跳过；文件标签先在后台 `fs::metadata` 确认文件还在，不在就跳过、继续弹。打开时用 `Open`，插到原 `index`；若原来固定，就再 `stick`（VS Code `doReopenLastClosedEditor`：`pinned: true, sticky, index`）。`leave_repository` 时丢掉 diff、git 版本标签和根目录下文件标签的记录。

### 13. 快捷键与设置

- `lib.rs` 新增的 action：`NextTab`、`PreviousTab`、`OpenTabAt1…9`（或一个带下标的 action）、`LastTab`、`ShowRecentTabs`、`ShowOpenTabs`、`ReopenClosedTab`、`CloseOtherTabs`、`CloseSavedTabs`、`CloseAllTabsInGroup`、`CloseAllTabs`、`KeepTab`、`TogglePinTab`、`MoveTabLeft` / `Right`、`SaveAll`、`CopyPath`、`CopyRelativePath`、`RevealInFinder`、`CloseWindow`。
- 键名按 gpui 的写法。⇧⌘[ / ⇧⌘] 在 Zed 的 `assets/keymaps/default-macos.json` 里写作 `cmd-{` / `cmd-}`，实现时核对。
- 复制路径类快捷键要区分焦点是否在文本编辑器（VS Code 的 `editorFocus`），用 gpui-base 编辑器的 key context 名作谓词，名字实现时查 `vendor/gpui-base`。
- 菜单栏里的对应菜单项归 `workbench-shell-parity`。
- **设置**：`Values.enable_preview`，默认 `false`。新增 `Category::EditorManagement`（父级「工作台」，名称「编辑管理」），排在 `Appearance` 和 `Git` 之间。条目标题为 `("", "Enable Preview")`；类别为空时设置页不渲染「类别: 」，对应 VS Code `settingKeyToDisplayFormat` 里 `trimCategoryForGroup("workbench.editor", "workbench.editor")` 得到空字符串。`defaults_are_vs_code_s` 改名为 `defaults_match_vs_code_except_enable_preview`，在断言里单独写出这一项。
- 「更多操作...」里的「启用预览编辑器」调已有的 `write_setting`；「配置编辑器」打开设置页并把搜索框设为 `workbench.editor`。如果 `settings-editor-parity` 先实现了「用链接打开」，就复用它。

### 14. 「更多操作...」里 git 扩展的一组

git 扩展 `package.json` 的 `editor/title`（已核对）：`git.stage`，`group:"2_git@1"`，条件 `!isInDiffEditor && !isMergeEditor && resourceScheme == file && git.activeResourceHasUnstagedChanges`；`git.unstage`，`group:"2_git@2"`，条件里改为 `git.activeResourceHasStagedChanges`。两个上下文键由 git 扩展按当前编辑器的文件是否在工作区组（含未跟踪）或索引组里设置。Whit 直接查 `Repository` 的快照：文件在「更改」组里显示「暂存更改」，在「暂存的更改」组里显示「取消暂存更改」，都在就两项都显示。执行走 `scm-vscode-parity` 的 `stage_changes` / `unstage`，与行内按钮同一条路。VS Code 按组名排序，`2_git` 排在 `3_open` 之前，所以这一组在文件标签的菜单最前面；diff 标签上 `1_diff` 更靠前。

### 15. 保存失败：按原因分三类，按钮照 `textFileSaveErrorHandler`

**信号**：VS Code `textFileSaveErrorHandler.onSaveError` 按 `fileOperationResult` 分支（`workbench.desktop.main.js` 已核对）：
- `FILE_WRITE_LOCKED`（5，文件没有写权限位）：消息 `d(11218)`，主按钮「覆盖」（`workbench.files.action.unlock`，带 `writeUnlock` 重存）。如果这次已经是带 `unlock` 的保存，消息 `d(11220)`，主按钮「以超级用户身份覆盖...」（`d(11215)`，`writeElevated`）。
- `FILE_PERMISSION_DENIED`（6）：消息 `d(11217)`，主按钮 `d(11225)`，中文语言包里是「以用户…重试。」（原文 `Retry as Sudo...` 的错误翻译，照用）。
- 其它：消息 `d(11211)`「未能保存“{0}”: {1}」，主按钮「重试」。
- 三种都追加「另存为...」（`Wzt`，`d(11384)`）和「还原」（`d(11222)`）。

**做法**：
- `FileBuffer::save` 的错误分类：`EACCES`/`EPERM` 时，看文件自身的权限位：所有者没有写权限 → `WriteLocked`；否则 → `PermissionDenied`。其它 → `Other(原因)`。
- 「覆盖」：给文件加上所有者写权限（`set_permissions`），再按原路径写；保存选项记下 `unlocked`，失败时进入 `d(11220)` 那一支。
- 管理员写入：先把内容写到临时文件，再用 `osascript -e 'do shell script "cat <临时文件> > <目标>" with administrator privileges'` 写回原文件，系统弹出管理员授权框。VS Code 在 macOS 上用 `sudo-prompt`，同样借系统的授权框。路径用 shell 引号规则转义。
- 「另存为...」：gpui 的 `prompt_for_new_path`，以原文件所在目录为起点；写入新路径后，用新路径的文件标签替换原标签（原标签的修改视为已转移，不再询问），对应 VS Code `editorService.save(editor, {saveAs:true})` 用新编辑器替换旧的。
- 「还原」：调第 6 条新增的 `FileBuffer::revert`。
- 通知复用现有的通知组件，按钮的点击都在通知关闭前取当时的缓冲区状态，缓冲区已关闭时什么都不做。

**备选**：管理员写入用 `AuthorizationExecuteWithPrivileges`。否决：已弃用，且要链接 Security 框架；`osascript` 是系统自带、行为等同的授权框。

## Risks / Trade-offs

- **[五个在途提案改同一批文件和规格]**：`scm-vscode-parity`、`git-blame`、`diff-editor-parity`、`settings-editor-parity`、`workbench-shell-parity` 都改 `TabKey`、`editor.rs`、`workbench.rs`、`file-editor`、`settings*`、`workbench-layout`。→ 本提案依赖 `scm-vscode-parity` 先实现并归档；与其它提案冲突的 MODIFIED 块，后归档的一方以先归档的结果为底稿重写。tasks 的第一组先确认这一点。
- **[`DiffState` 上移与 `diff-editor-parity` 的按标签视图状态交叉]**：两者都动 `show_active_diff`。→ 视图状态按 `TabKey` 存，与实体放在哪一层无关。哪个先实现，另一个照着改。
- **[gpui 把未保存询问的初始键盘焦点放在「不保存」上]**：gpui-macos 的 `prompt` 把初始第一响应者设为最后一个非取消按钮。在新顺序下，这个按钮是「不保存」；Electron 不改初始焦点。只在打开「全键盘控制」时影响空格键。→ 不改 gpui，记为已知差异。Return 和 Esc 不受影响。
- **[⌃Tab 被系统或组件吃掉]**：→ Zed 默认就绑定 `ctrl-tab`，gpui 能收到。实现时先写界面测试确认。
- **[拖动后误触发 click]**：gpui 在拖动开始后不应再派发 click。→ 实现时用测试确认；如果会派发，在 `on_click` 里检查 `cx.has_active_drag()`。
- **[默认关闭预览让现有测试失败]**：`tabs.rs` 里 `a_click_previews_and_a_double_click_keeps`、`editing_a_preview_keeps_it` 等依赖单击得到预览。→ 这些测试先用 `write_settings` 把设置写成 `true`，再断言原行为。另外新增默认值下的对应测试。
- **[大文件的冲突比较]**：→ 后台计算加 500ms 截止，超时只影响 diff 的精细程度，不卡界面。
- **[固定状态重启后丢失]**：→ 恢复标签归 `workbench-shell-parity`；在它的提案里注明要保存 `sticky`。

## Migration Plan

- 没有数据迁移。`settings.json` 里没有 `workbench.editor.enablePreview` 的用户，升级后单击文件得到普通标签（BREAKING 的行为变化，是用户要的）。想要旧行为，在设置页勾选 Enable Preview，或在「更多操作...」里点「启用预览编辑器」。
- 回滚就是还原代码。写进 `settings.json` 的 `workbench.editor.enablePreview` 会被旧版本当作未知键保留，不影响旧版本。

## 实施时的调整

实施中发现设计或任务的前提与代码、VS Code 不符的地方，按下面处理：

- **打开手势有三种，不是两种**（第 1 条）。`diff-editor-parity` 已定从改动行点「打开文件」时焦点留在列表，git 扩展 `openFile` 传的是 `preview: false, preserveFocus: true`。所以 `OpenAs` 有 `Peek`（可预览、焦点不动）、`Open`（普通标签、焦点进入）、`Background`（普通标签、焦点不动）三种。以 `Open` 打开时统一调用 `focus_active_tab`，双击 diff 也把焦点交给打开的标签（`worktree-diff` 增量的要求）。
- **Enable Preview 的说明**按 1.117 + 中文包的原文（`workbench.contribution#enablePreview`，「控制在编辑器打开时是否使用预览模式。…」）。增量表格里原来是旧版文案，已改正 `settings-editor` 增量。
- **图钉按钮的提示**是「取消固定编辑器」（`editorActions#unpinEditor`，标签上的 `UnpinEditorAction`）；「取消固定」是右键菜单项的文字。已改正 `file-editor`「固定标签」增量。
- **重新打开栈放在 `EditorGroup`**（第 12 条写的是 `Editors`）：在 `close` 里入栈，被预览替换的标签走 `open`，天然不入栈，整个栈能用纯单测覆盖。记录里还带上标签的后缀（如「HEAD」「已删除」），重新打开时标题不变。
- **「解决保存冲突」标签持有文件的缓冲区**：文件标签关掉后，修改仍在，「使用所做的更改」和「放弃所做的更改」照常可用（VS Code 的 diff 持有编辑器模型）。比较的缓存不按（编辑器版本，磁盘戳）作键：diff 当前显示的不是这个标签时（即刚激活），或它显示期间磁盘变了（`files_changed`、`outside_files_changed` 标记），才重新比较；结果补丁不变时 `show_in_diff` 不会重设内容。
- **通知的多个按钮**：组件的 `Notification::action` 只能放一个、且在文字右侧。改用 `content` 在文字下方放一行按钮，靠右，第一个是主按钮（VS Code 的 `notification-list-item-buttons-container`），保存冲突和保存失败共用（`workbench/notices.rs`），不改 vendor。
- **菜单里的和弦快捷键**：组件的 `Kbd` 只显示绑定的第一段，「关闭已保存」显示成「⌘K」。vendor 第十一处改动 `patches/gpui-component-kbd-chords.patch` 让它显示整串（`⌘K U`），README 已更新。
- **⌃⇧Tab** 也打开最近使用的标签列表，高亮最后一行，对应 VS Code 的 `quickOpenLeastRecentlyUsedEditorInGroup`（任务只写了列表里的 ⌃⇧Tab 上移）。
- **「显示打开的编辑器」** 的输入框是空的。VS Code 会预填 quick access 前缀 `edt active `，那是它多种 quick access 共用一个输入框的实现细节，Whit 没有别的 quick access，不照抄。
- **保存失败的分类**照 VS Code 的文件服务：文件 owner 没有写权限位时先报 `WriteLocked`（`stat.locked`），不去尝试写；「覆盖」加上写权限再写，加权限或写入仍被拒时报「文件为只读…覆盖为Sudo」。管理员写入用 `osascript … with administrator privileges`，先把内容写到临时文件再 `cat` 回原文件，保持 inode、权限和链接。
- **文字核对脚本的漏洞**：`vscode_strings.py` 把 `workbench.rs` 里的 `#[cfg(test)] mod tests;` 当成了测试模块的开头，这一行之后整个文件的界面文字从未被检查。已修正截断规则，暴露出 38 条未登记的文字；本提案自己的已全部登记，其余属于之前的提案（见任务 10.4）。
- **10.4 的 29 条旧文字**（用户 2026-11-27 定：在本提案里一起改完）：
  - 改成 VS Code 原文：提交框占位文字 `消息(⌘Enter 在“<分支>”提交)` 和没有分支名时的 `消息(⌘Enter 待提交)`（git 扩展 `Message ({0} to commit on "{1}")` / `Message ({0} to commit)`，原来是半角引号和「提交」）；同步确认 `此操作将从“<远程>/<分支>”中拉取并向其推送提交。`，警告级；分离头指针时推送 `请签出一个分支以推送到远程。`；「关于」对话框照 VS Code 为「版本: x」，按钮「复制」「确定」，「复制」把说明复制到剪贴板。为此给 `source-control`「提交」、`branches`「签出到」加了 MODIFIED 增量，并把 `branches-statusbar-parity` 增量里同样的占位文字改成全角引号。
  - 按来源登记：「签出」「合并」「变基」「继续变基」「中止合并」「打开」「确定」「确定，且不再询问」「确定，且不再显示」、发布分支的询问。
  - 登记为 Whit 自有并写明原因：失败通知标题「{}失败」及其中的「暂存」「取消暂存」「创建分支」「重命名分支」「删除远程分支」（`branches-statusbar-parity` 改为 VS Code 的失败模态框）；「无法打开终端」（外部 Ghostty）；认证失败的提示（VS Code 用 askpass）；最近文件夹打不开时的「无法打开 {}」「该文件夹已不存在」「是否从最近打开的列表中移除？」「移除」「保留」。
  - 最近文件夹这一条是交互差异，不只是文字：现行规格 `open-repository`「最近打开的项目」和待实施的 `workbench-shell-parity` 都写的是「提示原因并询问是否移除」，而 VS Code 打开不存在的路径时直接移出最近列表，再弹「路径不存在 / 此计算机上不存在路径“{0}”。/ 确定」。留给 `workbench-shell-parity` 决定。
- **`--strict` 的警告是五条**：任务 10.2 写的四条之外，`settings`「设置项」也超过 500 字，原因相同（设置表格本身），不拆。
- **10.3 的人工走查**改为自动化测试覆盖：右键「关闭其他」逐个询问、固定后按 ⌘W、⌃Tab 切回、⇧⌘T、拖动排序、保存冲突后「比较」再「使用所做的更改」、关掉所有标签后 ⌘W 关闭窗口，都有界面测试；固定标签、右键菜单、拖动竖线、⌃Tab 列表、保存冲突通知和比较标签有截图（`target/visual-shots/57`–`62`，真实 macOS 渲染），截图场景还在真实窗口上核对了标题。
- **截图场景 `explorer_tree`** 点开改动后，要等资源管理器在真实文件系统上逐级读完文件夹再断言定位，改用 `wait_until`。
