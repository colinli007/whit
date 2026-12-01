## Why

对照本机 VS Code 1.117 的编辑区（`workbench.desktop.main.js` 里的 `EditorTitleContext` 菜单、`editorActions` 与 `editorCommands` 的快捷键、`textFileSaveErrorHandler`、`abstractFileDialogService.doShowSaveConfirm`，以及主进程 `main.js` 的对话框按钮排序）逐项核对后，Whit 的标签栏只做了「打开、切换、关闭」三件事，和 VS Code 差得最多的是这些：

- 标签上没有右键菜单，「关闭其他」「关闭右侧标签页」「复制路径」「在 Finder 中显示」都没有入口。
- 只有 ⌘W 一个标签快捷键。⌥⌘←/→、⌃Tab、⇧⌘T、⌘K ⌘W、⌥⌘S 都不起作用。
- 单击文件总是打开斜体的预览标签。用户自己的 VS Code 关掉了预览（`workbench.editor.enablePreview: false`），Whit 没有这个开关。
- 未保存确认框的按钮顺序和文案与 VS Code 不同；保存冲突只能覆盖，不能先比较。
- 窗口标题只有仓库名，不随标签变化；有未保存修改时，红色关闭按钮上没有圆点。没有标签时 ⌘W 什么也不做，VS Code 会关闭窗口。

用户已决定把编辑区的这些交互全部改成 VS Code 的行为，本提案是系列中的第三份，负责标签栏与编辑区的通用操作。

## What Changes

- **新增设置 `workbench.editor.enablePreview`**
  - Whit 默认 `false`，**有意偏离** VS Code 的出厂默认 `true`，取用户本人 VS Code 的配置。
  - 为 `false` 时，所有「以预览方式打开」（单击资源管理器或源代码管理中的文件）都得到普通标签。为 `true` 时行为与现在相同。
  - 从 `true` 改为 `false` 时，现有的预览标签立即转为普通标签。
  - 设置页在「工作台 > 编辑管理」下列出它（**BREAKING**：单击文件的默认结果从预览标签变为普通标签）。
  - 打开文件时键盘焦点去哪里，只由手势决定，与是否预览无关：单击留在原列表，双击进入编辑器。
- **固定标签**（VS Code 的「固定 / 取消固定」，⌘K ⇧Enter）
  - 固定的标签排在最左，关闭按钮换成图钉按钮（点击取消固定）。
  - ⌘W 和鼠标中键不关闭固定标签。各种批量关闭都跳过固定标签。
- **标签右键菜单**，条目、分组、顺序、可用条件照 VS Code 的 `EditorTitleContext`：
  - 关闭、关闭其他、关闭右侧标签页、关闭已保存、全部关闭；
  - 复制路径、复制相对路径；
  - 在 Finder 中显示、在资源管理器视图中显示；
  - 保持打开状态（仅在开启预览时显示）、固定 / 取消固定。
- **标签栏「更多操作...」菜单**：每种标签的标签栏最右侧都有这个按钮，提供「显示打开的编辑器」「全部关闭」「关闭已保存」「启用预览编辑器」（勾选项，切换上面的设置）「配置编辑器」。文件在源代码管理的「更改」或「暂存的更改」组中时，文件标签的菜单最前面还有 git 扩展的「暂存更改」或「取消暂存更改」。diff 标签自己的两组由 `diff-editor-parity` 提供。
- **标签快捷键**（只注册 action 和快捷键，菜单栏归 `workbench-shell-parity`）
  - 切换：⌥⌘→ / ⇧⌘] 下一个，⌥⌘← / ⇧⌘[ 上一个，⌃1…⌃9 第 N 个，⌃0 / ⌘9 最后一个。
  - ⌃Tab：弹出按最近使用排序的标签列表，按住 ⌃ 连按 Tab 往下选，⌃⇧Tab 往上选，松开 ⌃ 打开所选的标签。
  - 关闭：⌥⌘T 关闭其他，⌘K U 关闭已保存，⌘K W 全部关闭，⌘K ⌘W 关闭所有编辑器（一次性询问所有未保存的文件）。
  - 其它：⇧⌘T 重新打开已关闭的标签（最多记 20 个），⌘K Enter 保持打开状态，⌘K ⇧⌘← / ⌘K ⇧⌘→ 左右移动当前标签，⌥⌘S 全部保存，⌥⌘C / ⇧⌥⌘C 复制路径 / 相对路径，⌥⌘R 在 Finder 中显示。
- **拖动标签排序**：拖到另一个标签的左半或右半时，在那一侧显示 1 像素竖线，松开后移到那里。被拖动的预览标签转为普通标签；拖进或拖出固定区域会固定或取消固定。
- **所有确认框的按钮按 VS Code 在 macOS 上的排列**：第一个按钮是默认按钮（横排时在最右），「取消」紧挨着它排第二，其余依次往后。未保存询问因此横排为「不保存 | 取消 | 保存」（从左到右）。这条规则放进 `scm-vscode-parity` 引入的 `confirm` 封装，所有确认框一起生效。
- **未保存询问的文案**改为 VS Code 原文：「是否要保存对 a.rs 的更改?」。多个文件时最多列出 10 个，其余显示「...N 个其他文件未显示」。批量关闭时，逐个切到每个未保存的标签并单独询问，任何一次「取消」都放弃整个关闭。
- **保存冲突**
  - 通知改为 VS Code 原文，按钮为「比较」「覆盖」。
  - 「比较」打开「解决保存冲突」标签：左侧是磁盘上的内容，右侧是编辑器中的内容。标签栏有「使用所做的更改并覆盖文件内容」和「放弃所做的更改并恢复到文件内容」两个按钮。
- **窗口标题**改为 VS Code 在 macOS 上的默认格式 `<当前标签标题> — <仓库文件夹名>`。窗口里有未保存的文件时，红色关闭按钮中间显示圆点。
- **没有任何标签时按 ⌘W 关闭窗口**，与窗口关闭按钮的效果相同。
- **保存失败的通知**照 VS Code 的 `textFileSaveErrorHandler`：文件只读时「覆盖」（先加写权限再保存，仍失败则「以超级用户身份覆盖...」），权限不足时「以用户…重试。」（中文语言包的原文），其它原因「重试」；三种都带「另存为...」和「还原」。

## 不做的事

- **拆分编辑器与编辑器组**：向右拆分、向下拆分、Split & Move、移动 / 复制到新窗口、最大化组、锁定组、关闭所有编辑器组（⌘K ⇧⌘W）。Whit 只有一个编辑器组。聚焦第 N 个组的 ⌘1…⌘8 归 `workbench-shell-parity`。
- **右键菜单里依赖 Whit 没有的能力的项**：Share 子菜单、「重新打开编辑器的方式…」（Whit 每种文件只有一种编辑器）、「Copy Breadcrumbs Path」（Whit 的面包屑没有符号层级）、聊天相关项、「比较所选项」（需要多选标签）。
- **标签多选**（⌘ / ⇧ 点击标签）及作用于多个标签的命令。
- **标签栏空白处的交互**：右键菜单（配置标签等）、双击新建无标题文件；从资源管理器或访达把文件拖进标签栏打开；把标签拖出窗口。
- **标签相关的其它设置**：`workbench.editor.enablePreviewFromQuickOpen`（Whit 没有「快速打开文件」入口，用户的值又等于 VS Code 默认值）、`showTabs`、`tabSizing`、`pinnedTabSizing`、`pinnedTabsOnSeparateRow`、`preventPinnedEditorClose`、`openPositioning`、`focusRecentEditorAfterClose`、`window.title` 等。本次只实现它们在 VS Code 中的默认行为。
- **⌃Tab 列表里每一项的关闭按钮**、「显示打开的编辑器」列表里的关闭按钮。
- **保存冲突**通知里的「配置」按钮（`files.saveConflictResolution` 设置）、提示通知里的「了解详细信息」和「不再显示」；「解决保存冲突」标签右侧不能编辑（Whit 的 diff 组件只读）。
- 和弦快捷键按下第一个键后，状态栏的「(⌘K) 已按下。正在等待按下第二个键...」提示。
- 窗口标题栏的文件代理图标（`setRepresentedFilename`）。理由见 design 第 8 条。
- **归其它提案的**：
  - 菜单栏里的「全部保存」「重新打开已关闭的编辑器」「切换编辑器」等菜单项、⇧⌘W、重启后恢复标签，归 `workbench-shell-parity`。本提案只注册 action 和快捷键。
  - diff 标签标题栏的按钮和「更多操作...」里 diff 的那一组，归 `diff-editor-parity`。
  - 设置页的目录、搜索、筛选，归 `settings-editor-parity`。本提案只往设置页加一项设置和一个目录项。
  - 源代码管理面板，归 `scm-vscode-parity`。

## Capabilities

### New Capabilities

（无）

### Modified Capabilities

- `file-editor`：
  - 「多标签」：新增第五种标签「解决保存冲突」；新标签不插进固定区域。
  - 「预览标签」：只在 `workbench.editor.enablePreview` 为 `true` 时产生预览标签；新增「保持打开状态」、拖动等转为普通标签的方式。
  - 「关闭标签」：新增右键菜单「关闭」和批量关闭两种方式，固定标签的例外指向新要求。
  - 「关闭前询问保存」：文案改为 VS Code 原文，按钮按「确认框的按钮排列」显示。
  - 「保存」：保存失败的通知照 VS Code，带「重试」「覆盖」「另存为...」「还原」等按钮。
  - 新增「多文件询问的列表」「没有标签时关闭窗口」「固定标签」「固定标签不被误关」「标签右键菜单」「批量关闭标签」「切换标签」「最近使用的标签列表」「重新打开已关闭的标签」「拖动标签」「更多操作菜单」「文件标签的暂存操作」「全部保存」「复制路径与显示位置」「保存失败的通知」。
- `file-watching`：
  - 「保存冲突」：VS Code 的文案和「比较」按钮。
  - 新增「解决保存冲突标签」。
- `worktree-diff`：「点击文件打开 diff」：单击是否得到预览标签取决于设置。
- `explorer`：「单击、双击与键盘」：同上，焦点规则不变。
- `settings`：
  - 「设置项」：新增 `workbench.editor.enablePreview`。
  - 新增「与 VS Code 不同的默认值」：写明它的默认值有意不同于 VS Code，比较默认值时以 Whit 的为准。
- `settings-editor`：
  - 「页面结构」：目录在「工作台」下新增「编辑管理」。
  - 「设置项的显示」：新增 Enable Preview。
- `workbench-layout`：新增「窗口标题」「确认框的按钮排列」。
- `source-control`「提交」、`branches`「签出到」：提交信息框的占位文字改为 VS Code 中文包的原文 `消息(⌘Enter 在“<分支>”提交)`（全角引号）。实施时修好文字核对脚本后才发现这一处不一致，见 design「实施时的调整」。

## Impact

- **依赖的在途提案**
  - 依赖 `scm-vscode-parity` 先归档。`file-editor`「多标签」和 `worktree-diff`「点击文件打开 diff」的 MODIFIED 块以它的增量为底稿；右键菜单和「在资源管理器视图中显示」复用它的 git 版本标签（`TabKey::Revision`）、定位逻辑和 `confirm` 封装。
  - 与 `git-blame` 重叠：它也改 `file-editor`「多标签」、`settings`「设置项」、`settings-editor`「设置项的显示」。后归档的一方以先归档的结果为底稿重写这几块。
  - 归档顺序是 `diff-editor-parity` → 本提案 → `settings-editor-parity`。`settings`「设置项」、`settings-editor`「页面结构」「设置项的显示」三块 MODIFIED 已以 `diff-editor-parity` 的版本为底稿（含「差异编辑器」分类和它的四个设置）；`settings-editor-parity` 再以本提案的版本为底稿。`diff-editor-parity` 改的 `workbench-layout`「编辑区」中「文件标签不显示按钮」一句，因本提案的「更多操作菜单」不再成立，由本提案的 ADDED 要求覆盖。
  - 以下规格的场景里「单击后出现斜体的预览标签」只在设置为 `true` 时成立，本提案不逐条改写，由 `file-editor`「预览标签」的总括条款覆盖：`workbench-layout`「编辑区」的「从「更改」组打开」、`scm-vscode-parity` 中 `source-control` 的键盘场景、`file-editor`「标签的外观」的「从源代码管理打开未跟踪文件」。
- **代码**
  - `src/workbench/editor_group.rs`：固定区域、移动、重新打开栈、把「keep」和「pin」分开命名。
  - `src/workbench/editor.rs`：右键菜单、拖动、图钉按钮、「更多操作...」按钮、「解决保存冲突」标签的按钮。
  - `src/workbench/file_buffer.rs`：保存失败按原因分类（只读、权限不足、其它）、加写权限后重写、以管理员授权写入、另存为、还原。
  - `src/workbench.rs`：`open_tab` 的手势参数、批量关闭、未保存询问、保存冲突、窗口标题、⌘W 关闭窗口；共用的 `DiffState` 从 `Repository` 上移到 `Editors`。
  - `src/workbench/quick_input.rs`：⌃Tab 的快速导航模式。
  - `src/workbench/file_buffer.rs`：放弃修改并从磁盘重读。
  - `src/lib.rs`：新 action 和快捷键。
  - `src/settings.rs`、`src/workbench/settings_editor.rs`：新设置和「编辑管理」分类。
  - `src/codicons.rs`、`assets/codicons/icons`：新增 `pinned`、`pinned-dirty`；`check`、`discard`、`ellipsis` 已有。
- **依赖**：不新增。比较用已有的 `similar`。
- **测试**：依赖预览标签的现有界面测试（`tabs.rs` 等）改为先把设置写成 `true`；`settings.rs` 的 `defaults_are_vs_code_s` 写明例外。新增右键菜单、固定、批量关闭、⌃Tab、拖动、保存冲突、窗口标题、确认框按钮顺序的界面测试，以及标签拖动和右键菜单的截图场景。
