## 1. 前置：依赖的提案、确认框与共用的 diff 状态（design 第 5、6 条）

- [x] 1.1 确认 `scm-vscode-parity` 已实现并归档：`confirm` 封装、`TabKey::Revision`、离开分组的 diff 标签用的「只有上下文行」补丁合成函数都已存在；`openspec/specs/file-editor` 的「多标签」和 `worktree-diff` 的「点击文件打开 diff」已是它的版本。如果 `git-blame`、`diff-editor-parity`、`settings-editor-parity` 中有先归档的，按它们的结果重写本提案中对应的 MODIFIED 块。验证：`openspec validate editor-tabs-parity` 通过，`openspec show editor-tabs-parity --json --deltas-only` 中每个 MODIFIED 块都包含现行规格的全部场景名
- [x] 1.2 在 `confirm` 里实现 Electron `Pm` 的 macOS 规则：非取消按钮多于一个时，把「取消」插到下标 1，返回值映射回逻辑下标。验证：单测覆盖 1、2、3 个非取消按钮时传给 `window.prompt` 的顺序和返回值映射；界面测试「未保存询问」断言测试平台收到的按钮依次为「保存」「取消」「不保存」，选「不保存」后标签关闭
- [x] 1.3 `confirm_unsaved` 改走 `confirm`，文案改为「是否要保存对 a.rs 的更改?」「是否要保存对下列 N 个文件的更改?」，文件列表最多 10 个，再加「...M 个其他文件未显示」一行。验证：`unsaved.rs` 现有测试全部通过；新增「对话框的文案与按钮」「超过 10 个文件」两个测试
- [x] 1.4 把共用的 `DiffState` 和 `shown_patch` 从 `Repository` 移到 `Editors`；编辑区始终挂载 `Diff`，欢迎页、文件和设置页都作为上层覆盖。验证：`cargo test` 全部通过（diff 相关测试不改断言）；`cargo test --features visual-tests --test visual` 的现有截图与改动前一致
- [x] 1.5 检查点：`cargo test`、`cargo clippy -- -D warnings` 通过

## 2. 预览设置与打开手势（design 第 1、13 条）

- [x] 2.1 `settings.rs` 新增 `Values.enable_preview`（默认 `false`）、`Category::EditorManagement`（工作台 > 编辑管理，排在外观和 Git 之间）和 `workbench.editor.enablePreview` 条目（标题 `("", "Enable Preview")`，说明取语言包原文）；`defaults_are_vs_code_s` 改名并单独写出这一项例外。验证：`settings` 单测通过，并覆盖写入 `true` 后保留键、写回 `false` 后删除键
- [x] 2.2 设置页：类别为空的标题不渲染「: 」；目录出现「编辑管理」。验证：`settings_editor.rs` 新增「编辑管理目录项」和「列表内容」两个测试（列表依次是外观、编辑管理、Git），Enable Preview 未勾选、没有已修改标记
- [x] 2.3 `open_tab` 改为接收 `OpenAs::{Peek, Open}`。预览只在 `Peek && enable_preview` 时产生，焦点只在 `Open` 时交给标签。所有调用方（资源管理器单击、双击、空格、⌘↓，源代码管理单击、双击，「打开文件」，设置页）按手势传值。`EditorGroup::pin` 改名为 `keep`。验证：界面测试「默认不预览」「点击打开」「关闭预览时连续单击」「单击文件」（焦点仍在列表）通过
- [x] 2.4 在 `SettingsStore` 的观察回调里，值为 `false` 且有预览标签时对它 `keep`。验证：界面测试「关掉设置时转为普通标签」通过
- [x] 2.5 依赖单击预览的现有测试（`tabs.rs` 的 `a_click_previews_and_a_double_click_keeps`、`editing_a_preview_keeps_it` 等，以及资源管理器、源代码管理中断言斜体的测试）先用 `write_settings` 把设置写成 `true`，并在注释里写明对应的规格场景。验证：`cargo test` 全部通过，没有用 `#[ignore]` 跳过的测试
- [x] 2.6 检查点：`cargo test`、`cargo clippy -- -D warnings` 通过；`cargo run --release -- <仓库>` 单击资源管理器中的两个文件，得到两个正常字体的标签

## 3. 标签的结构规则（design 第 2、12 条）

- [x] 3.1 `EditorGroup` 增加 `sticky` 计数，以及 `stick`、`unstick`、`move_to`；`open` 的插入位置不进固定区域；`close` 维护计数。验证：`editor_group` 单测覆盖四个方面：固定后移到固定区末尾、取消固定后移到固定区之后、拖进或拖出固定区时计数的增减（照 VS Code `moveEditor` 的边界）、当前标签固定时新标签插在固定区之后
- [x] 3.2 `Editors` 增加重新打开栈（上限 20，记录 key、位置、是否固定）。`Editors::close` 入栈，被预览替换的不入栈，离开仓库时清掉属于它的记录。验证：单测覆盖四点：超过 20 个丢最早的、被替换的预览不入栈、已打开的项被跳过、离开仓库后不再有该仓库的 diff 记录
- [x] 3.3 检查点：`cargo test --lib workbench::editor_group`、`cargo clippy -- -D warnings` 通过

## 4. 固定标签与关闭规则（design 第 2、9 条）

- [x] 4.1 把 VS Code 的 `pinned`、`pinned-dirty` codicon 原样放进 `assets/codicons/icons`，在 `Codicon` 里加两项。固定标签的关闭按钮位置画图钉按钮（提示「取消固定」，点击 `unstick`；有未保存修改且鼠标不在上面时画 `pinned-dirty`）；最后一个固定标签在后面还有普通标签时，右分隔线用 `tab.lastPinnedBorder`（`#505050`，补进 `theme.rs` 的 `colors`）。验证：界面测试「固定后移到最左」「点击图钉取消固定」通过
- [x] 4.2 ⌘W 在当前标签固定时改为激活最近使用的非固定标签；中键不关闭固定标签；⌘K ⇧Enter 切换固定。验证：界面测试「固定标签上按 ⌘W」「中键点击固定标签」「右键关闭固定标签」通过
- [x] 4.3 根元素在没有标签时带 key context `EditorEmpty`；`lib.rs` 绑定 `cmd-w → CloseWindow`（上下文 `EditorEmpty`）。`CloseWindow` 与窗口关闭按钮共用处理函数。验证：界面测试「没有标签时按 ⌘W」「欢迎页上按 ⌘W」通过；有标签时 ⌘W 仍只关标签（现有 `cmd_s_saves_and_cmd_w_closes` 通过）
- [x] 4.4 检查点：`cargo test`、`cargo clippy -- -D warnings` 通过

## 5. 右键菜单、批量关闭与「更多操作...」（design 第 3、4 条）

- [x] 5.1 写纯函数 `tab_menu(key, &EditorGroup, enable_preview)` 和 `disk_file(&TabKey)`。验证：单测覆盖六种标签（文件、「更改」diff、「暂存的更改」diff、git 版本、解决保存冲突、设置）的条目、分组、可用状态，以及只有一个标签、目标在最后、开启预览时的变化
- [x] 5.2 标签上挂 `context_menu`：每项用 `.action(...)` 显示快捷键，用 `.on_click(...)` 作用于右键的标签；右键不切换当前标签。验证：界面测试「文件标签的菜单」「设置标签的菜单」「开启预览时」「右键菜单关闭」通过
- [x] 5.3 `close_tabs(targets, Ask)` 写成 `start_flow` 里的 async 流程，接入关闭其他、关闭右侧、关闭已保存、全部关闭（⌘K W）、关闭所有编辑器（⌘K ⌘W）。验证：界面测试「关闭右侧」「关闭已保存」「全部关闭保留固定标签」「关闭其他时逐个询问」「关闭所有编辑器一起询问」通过
- [x] 5.4 复制路径、复制相对路径、在 Finder 中显示、在资源管理器视图中显示，以及它们的快捷键（编辑器有焦点时用 ⌘K 和弦）。验证：界面测试「复制相对路径」「仓库外的文件」读剪贴板断言；在「暂存的更改」diff 标签上选「在资源管理器视图中显示」只切换视图
- [x] 5.5 所有标签的标签栏最右端加「更多操作...」按钮。菜单是：diff 标签自己的组（由 `diff-editor-parity` 提供，未实现时为空）、「显示打开的编辑器」、「全部关闭」「关闭已保存」、「启用预览编辑器」（勾选项）、「配置编辑器」。验证：界面测试「从菜单开启预览」通过；「配置编辑器」打开设置页且搜索框为 `workbench.editor`
- [x] 5.6 「更多操作...」的 `2_git` 组：文件标签对应的文件在「更改」组时显示「暂存更改」，在「暂存的更改」组时显示「取消暂存更改」（design 第 14 条）。验证：界面测试「文件标签的暂存」通过；文件没有改动时菜单没有这一组
- [x] 5.7 检查点：`cargo test`、`cargo clippy -- -D warnings` 通过

## 6. 切换、最近使用列表、重新打开与全部保存（design 第 11、12、13 条）

- [x] 6.1 注册 ⌥⌘→ / ⇧⌘]、⌥⌘← / ⇧⌘[、⌃1…⌃9、⌃0 / ⌘9（键名按 gpui 写法核对）。验证：界面测试「循环切换」「按位置切换」通过
- [x] 6.2 `pick()` 增加快速导航模式：不显示输入框、初始高亮第二行、⌃Tab / ⌃⇧Tab 移动、⌃ 松开时确认。⌃Tab 打开按最近使用排序的标签列表；「显示打开的编辑器」用同一列表，但显示输入框、高亮第一行。验证：界面测试「快速切回上一个标签」「按住 ⌃ 连按 Tab」通过（用 `ModifiersChanged` 事件模拟松开）；按 Esc 当前标签不变；预览标签在列表中为斜体
- [x] 6.3 ⇧⌘T 重新打开（文件是否还在用后台 `fs::metadata` 检查）。验证：界面测试「重新打开」「连续重新打开」通过；关闭后删除文件，再按 ⇧⌘T 时跳过它
- [x] 6.4 ⌥⌘S 全部保存；⌘K Enter 保持打开；⌘K ⇧⌘← / → 移动当前标签。验证：界面测试「保存多个文件」通过；⌘K ⇧⌘← 把第二个标签移到第一个
- [x] 6.5 检查点：`cargo test`、`cargo clippy -- -D warnings` 通过

## 7. 拖动标签（design 第 10 条）

- [x] 7.1 标签 `on_drag` / `on_drag_move` / `on_drop`，竖线位置记在 `Editors.drop_target`，只在有拖动进行时画；标签栏末尾的空白接受 drop；竖线颜色 `#FFFFFF`。验证：界面测试「拖到另一个标签右侧」「拖进固定区域」通过（用测试平台模拟鼠标按下、移动、松开）；拖动结束后单击没有被误触发
- [x] 7.2 检查点：`cargo test`、`cargo clippy -- -D warnings` 通过

## 8. 保存冲突的比较（design 第 6 条）

- [x] 8.1 `report_save_error` 的冲突通知改为 VS Code 原文和「比较」「覆盖」两个按钮，通知 id 按文件路径；保存或恢复成功后移除。验证：界面测试「覆盖外部修改」「放弃保存」通过（`tabs.rs` 的 `a_conflicting_save_offers_to_overwrite` 改断言新文案）
- [x] 8.2 新增 `TabKey::SaveConflict`：在后台用 `similar` 生成补丁（全文上下文，加 `diff --git` 头；两边相同时用只有上下文行的补丁），在标签激活时和它是当前标签期间磁盘变化时计算，按（编辑器版本，磁盘戳）缓存。标签栏放「使用所做的更改并覆盖文件内容」「放弃所做的更改并恢复到文件内容」两个按钮；`FileBuffer` 增加 `revert`。验证：单测覆盖补丁生成（有差异、无差异、末尾没有换行）；界面测试「先比较」「比较后覆盖」「比较后放弃」通过；仓库外的 `settings.json` 在没有打开仓库时也能比较
- [x] 8.3 检查点：`cargo test`、`cargo clippy -- -D warnings` 通过

## 8a. 保存失败（design 第 15 条）

- [x] 8a.1 `FileBuffer::save` 的错误分为 `WriteLocked`、`PermissionDenied`、`Other`，通知文字和按钮照规格「保存」。验证：单测用去掉写权限的文件得到 `WriteLocked`；界面测试「只读文件」断言通知文字和三个按钮
- [x] 8a.2 「覆盖」加写权限后重存，仍失败转「以超级用户身份覆盖...」；「重试」；「还原」。验证：界面测试点「覆盖」后文件写入、圆点消失；「放弃修改」场景通过
- [x] 8a.3 「另存为...」：`prompt_for_new_path` 后写新路径，用新文件的标签替换原标签。验证：界面测试用测试平台预设保存面板的返回路径，断言新文件内容和标签替换
- [x] 8a.4 管理员写入：临时文件 + `osascript … with administrator privileges`。验证：单测覆盖生成的 shell 命令对含空格和引号的路径的转义；授权框本身不进自动测试，命令拼接之外的部分由 8a.2 的界面测试覆盖到分支选择
- [x] 8a.5 检查点：`cargo test`、`cargo clippy -- -D warnings` 通过

## 9. 窗口标题（design 第 7、8 条）

- [x] 9.1 在 `render` 里算出 `WindowChrome { title, edited }`，变化时才调 `set_window_title` / `set_window_edited`；删掉 `show_repository`、`close_folder`、`show_open_error` 里的 `set_window_title`。验证：界面测试「打开文件后的标题」「没有标签」「欢迎页上打开设置」用 `window.window_title()` 断言；「未保存时的关闭按钮」断言 `WindowChrome.edited` 的变化
- [x] 9.2 检查点：`cargo test`、`cargo clippy -- -D warnings` 通过；`cargo run --release -- <仓库>` 编辑一个文件后，红色关闭按钮出现圆点，标题为「文件名 — 仓库名」

## 10. 截图与集成检查

- [x] 10.1 `tests/visual.rs` 新增截图场景：固定标签（图钉和分隔线）、标签右键菜单、拖动中的竖线、解决保存冲突标签、⌃Tab 列表。截图写到 `target/visual-shots/`，人工对照 VS Code 1.117。验证：`cargo test --features visual-tests --test visual` 通过
- [x] 10.2 `cargo test`、`cargo test --features visual-tests --test visual`、`cargo clippy --all-targets -- -D warnings` 全部通过；`openspec validate editor-tabs-parity` 通过；`--strict` 只剩四条描述过长的警告：`file-editor`「多标签」、`settings-editor`「页面结构」「设置项的显示」、`worktree-diff`「点击文件打开 diff」。这四条在现行要求或 `scm-vscode-parity` 的版本中就超过 500 字，按 OpenSpec 规则不拆
- [x] 10.3 用 `cargo run --release -- <真实仓库>` 走一遍：右键关闭其他（有一个未保存文件时逐个询问）、固定后按 ⌘W、⌃Tab 切回、⇧⌘T、拖动排序、终端改动文件后保存并点「比较」再「使用所做的更改」、关掉所有标签后按 ⌘W 关闭窗口。确认这些都与 VS Code 1.117 的行为一致
- [x] 10.4 `python3 scripts/vscode_strings.py` 无报告：本提案新增或改动的界面文字都已在 `scripts/vscode_strings.json` 登记来源，与 VS Code 中文版逐字相同（`ui-text`）

## Workflow follow-up

- 实施完成后执行 `/opsx:archive editor-tabs-parity`，把增量规格合并进 `openspec/specs/`。
- 通知 `workbench-shell-parity`：菜单栏加入本提案注册的 action（全部保存、重新打开已关闭的编辑器、切换编辑器等）；恢复标签时保存固定状态；`CloseWindow` 与 ⇧⌘W 共用。
