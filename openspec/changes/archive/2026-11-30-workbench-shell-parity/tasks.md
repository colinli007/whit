## 顺序说明

- 资源管理器部分已拆到 `explorer-parity`。归档顺序：`editor-tabs-parity` → 本提案 → `explorer-parity`。
- 第 7 组（恢复文件夹状态）依赖 `scm-vscode-parity`（已归档）：diff 标签不随刷新关闭、打开仓库不自动打开第一个文件。
- 每组最后一项是检查点。

## 1. 菜单栏（design 第 1 条）

- [x] 1.1 新建 `src/app_menus.rs`，`app_menus(cx) -> Vec<Menu>` 按 `workbench-layout`「菜单栏」生成应用、文件、编辑、选择、查看、转到、窗口七个菜单（「文件」含 `editor-tabs-parity` 的「全部保存」，「转到 → 切换编辑器」放它的下一个/上一个编辑器）；在 `lib.rs` 新增 action `Hide`、`HideOthers`、`ShowAll`、`BringAllToFront`（全局）和 `Minimize`、`Zoom`、`ToggleSideBar`（窗口内）；编辑菜单用 `MenuItem::os_action` 绑 gpui-base 的 `input::{Undo, Redo, Cut, Copy, Paste, SelectAll}`；「文件」去掉「刷新」「在终端中打开」；删掉 ⌘R 的绑定，现有测试里按 `cmd-r` 刷新的改为 `dispatch(Refresh)`。验证：界面测试用 `cx.update(|cx| cx.get_menus())` 断言七个菜单的名称、每个菜单的条目名称、分隔线位置、快捷键与规格一致；界面测试「没有刷新快捷键」通过
- [x] 1.2 只对特定状态有意义的 action（`CloseFolder`、`ToggleSideBar`、`FocusSideBar`、`Save`、`CloseActiveTab` 等）在 `Workbench::render` 里按状态有条件地注册。先写一个测试确认 gpui 的派发顺序：元素监听处理后，同名的全局监听不再执行。验证：界面测试断言未打开仓库时 `cx.is_action_available(&CloseFolder)` 为假、打开后为真；派发顺序测试通过
- [x] 1.3 在 `RecentFolders` 变化、窗口变为活动、侧栏显示或隐藏三个时刻重设菜单，「主侧边栏」按当前窗口的侧栏状态带勾。验证：界面测试切换侧栏后从 `get_menus` 读到勾选状态变化；打开新仓库后「打开最近的文件」子菜单第一项变为该仓库
- [x] 1.4 实现 `BringAllToFront`：按 `cx.window_stack()` 从后往前逐个激活，最后再激活原来最前的窗口；`Minimize`、`Zoom` 调用窗口方法（后改为交给 AppKit，见 design「窗口菜单交给 AppKit」）；`Hide` 等调用 `cx.hide()` 等。验证：界面测试断言 `Minimize` 后测试窗口进入最小化状态（测试平台记录）；`BringAllToFront` 后最前的窗口不变
- [x] 1.5 检查点：`cargo test`、`cargo clippy -- -D warnings` 通过；`cargo run --release` 后逐个打开七个菜单，与 VS Code 1.117 的同名菜单对照顺序和中文名；在 ⌘O 对话框里按 ⇧⌘G 后按 ⌘V，确认能粘贴（不能粘贴时按 design 风险一节更正 proposal）

## 2. 应用生命周期与关闭窗口（design 第 2、7 条）

- [x] 2.1 `main.rs` 去掉「最后一个窗口关闭就退出」；注册 `cx.on_reopen` 开欢迎页窗口、`cx.set_dock_menu` 放「新建窗口」。把这两段放进库里的 `install_app_handlers(cx)`，供测试调用。验证：界面测试关闭唯一的窗口后 `cx.windows()` 为空且没有调用 quit（测试平台的 `on_quit` 未触发）；直接调用 reopen 处理函数后出现一个欢迎页窗口
- [x] 2.2 `NewWindow`、`OpenFolder`、`OpenRecentFolder`、`ClearRecent`、`About` 注册全局监听：没有窗口时 `OpenFolder` 弹对话框后在新窗口打开。验证：界面测试在没有窗口时派发 `OpenFolder`，用 `simulate_new_path_selection` 选中夹具仓库，断言出现显示该仓库的窗口
- [x] 2.3 新增 `Workbench::close_window` 和 action `CloseWindow`（⇧⌘W，「文件 → 关闭窗口」）：询问保存 → 会话快照（第 6 组之前先留空实现）→ `remove_window`；关闭按钮的放行路径也调用它。验证：界面测试「关闭窗口时询问保存」「关闭最后一个窗口」通过
- [x] 2.4 改写 `src/workbench/tests/windows.rs` 和其它断言「关闭最后一个窗口退出」的测试，每处在注释里写明对应的新规格场景。验证：`cargo test --lib workbench::tests::windows` 通过
- [x] 2.5 检查点：`cargo test`、`cargo clippy -- -D warnings` 通过；`cargo run --release` 后按 ⇧⌘W 关闭窗口，应用仍在 Dock 中运行，点击 Dock 图标出现欢迎页窗口，Dock 右键菜单有「新建窗口」（改为自动核对：`cargo test --features visual-tests --test native_shell` 在真实 AppKit 上关掉最后一个窗口、按 Dock 的方式调用 delegate、读回 Dock 菜单；点 Dock 后打开的是欢迎页由界面测试「最后一个窗口关闭后 Dock 打开新窗口」断言）

## 3. 已打开的文件夹与关闭文件夹（design 第 6 条）

- [x] 3.1 实现 `Workbench::window_showing(root, cx)`；`open_folder`、`open_recent` 在解析出根目录后先查它：别的窗口已打开就激活那个窗口并返回，当前窗口已打开就直接返回；给这两个函数加 `force_new_window` 参数。验证：界面测试「已在别的窗口打开」「目标已在另一个窗口打开」「打开当前窗口的仓库」通过，后者断言没有弹出保存询问
- [x] 3.2 为「关闭文件夹」绑定 ⌘K F（`cmd-k f`）。验证：界面测试「用快捷键关闭文件夹」通过；未打开仓库时按 ⌘K F 不报错、窗口不变
- [x] 3.3 删除现行规格里「同一文件夹允许在多个窗口打开」对应的测试或改写为新行为。验证：`cargo test --lib workbench::tests` 通过，没有用 `#[ignore]` 跳过测试
- [x] 3.4 检查点：`cargo test`、`cargo clippy -- -D warnings` 通过

## 4. 侧栏的显示与隐藏、焦点快捷键（design 第 8 条）

- [x] 4.1 `Workbench` 新增窗口级的 `side_bar_layout: Entity<ResizableState>`，面板组改用 `with_state`；`Repository` 新增 `side_bar_visible`；隐藏时只渲染活动栏和编辑区。验证：界面测试「隐藏侧栏」「再次显示」通过，断言隐藏前后 `side_bar_layout.read(cx).sizes()[0]` 不变
- [x] 4.2 实现 `ToggleSideBar`（⌘B）、`FocusSideBar`（⌘0）、`FocusEditor`（⌘1）；隐藏侧栏时调用 `focus_active_tab`；⇧⌘E、⌃⇧G 在侧栏隐藏时先显示侧栏。验证：界面测试「用快捷键切换视图时显示侧栏」「⌘0 聚焦资源管理器」「⌘1 回到编辑器」通过
- [x] 4.3 活动栏点击改为 `activity_clicked(view)`：`default` 位置下点击当前视图隐藏侧栏，其它情况显示并切换；侧栏隐藏时 `default` 活动栏不画当前视图标记。验证：`src/workbench/tests/activity_bar.rs` 新增「点击当前视图的图标收起侧栏」「侧栏隐藏时点击另一个图标」「顶部活动栏点击当前图标」三个用例并通过
- [x] 4.4 `tests/visual.rs` 新增截图场景「侧栏隐藏」：活动栏在、编辑区紧贴活动栏。验证：`cargo test --features visual-tests --test visual` 通过，截图写到 `target/visual-shots/`，人工对照 VS Code 隐藏侧栏后的样子
- [x] 4.5 检查点：`cargo test`、`cargo clippy -- -D warnings` 通过

## 5. 外部终端 ⇧⌘C（design 第 9 条）

- [x] 5.1 `OpenTerminal` 改绑 `cmd-shift-c`，删除 `cmd-j`；`terminal::open` 改为接收 `Option<&Path>`；目录按「仓库根目录 → 当前文件标签的文件夹 → 不指定」取；监听不再要求有仓库。验证：`terminal` 模块单测断言三种情况拼出的 `open` 参数；界面测试「按 ⌘J 打开终端」（⌘J 无效果）「欢迎页按 ⌘J」通过（终端调用在测试里用注入的打开函数记录参数，不真正启动 Ghostty）
- [x] 5.2 更新 `openspec/config.yaml` 的 `context`：「只提供 ⌘J 用外部 Ghostty 打开仓库目录」改为「只提供 ⇧⌘C 用外部 Ghostty 打开终端」；更新 `README.md`、`README.zh-CN.md` 中 ⌘J 的说明和「多窗口」一段（关闭最后一个窗口不退出、恢复上次窗口）。验证：`grep -rn "⌘J" openspec/config.yaml README*.md` 没有结果
- [x] 5.3 检查点：`cargo test`、`cargo clippy -- -D warnings` 通过；`cargo run --release` 后按 ⇧⌘C，Ghostty 在仓库根目录打开；按 ⌘J 没有反应

## 6. 会话：存储、落盘与启动恢复（design 第 3、4 条）

- [x] 6.1 新增 `src/session.rs`：`SessionStore` 全局对象，`windows.json`、`workspaces.json` 的结构和读写（写法同 `recent.rs`，经 `json_file`），带 `version`；写 `workspaces.json` 时只保留最近列表里的文件夹。验证：单测覆盖往返读写、文件损坏时按空处理、不认识的标签种类被跳过、不在最近列表中的文件夹被裁掉
- [x] 6.2 实现 `Workbench::session_snapshot`，并在四个时刻写入：窗口失去焦点、`close_window`、离开文件夹（替换或关闭文件夹）、`quit` 通过全部询问之后（按 `window_stack` 收集全部窗口）。最后一个窗口关闭时记为 `last_closed`。验证：界面测试在每个时刻之后读 `SessionStore` 的内容，断言窗口、标签、预览标记、侧栏状态、侧栏宽度正确
- [x] 6.3 把启动逻辑放进库里的 `restore_or_open(cli_folder, cx)`：有参数只开参数；否则恢复 `windows`，为空取 `last_closed`，过滤已不存在的文件夹；按从后到前的顺序打开；位置按显示器 uuid 和相交检查恢复，不满足就居中；全屏恢复为普通窗口；`main.rs` 只调用它。验证：界面测试「恢复两个窗口」「关掉全部窗口后退出」「带参数启动」「文件夹已被删除」通过（测试平台的 `simulate_display_added` 构造显示器）
- [x] 6.4 检查点：`cargo test`、`cargo clippy -- -D warnings` 通过；`cargo run --release` 打开两个仓库窗口并挪动位置，⌘Q 后重新运行，两个窗口回到原处，前后顺序不变

## 7. 恢复文件夹的工作状态（design 第 5 条，依赖 scm-vscode-parity）

- [x] 7.1 `open_folder` 的后台任务一并读出这个根目录的 `SavedWorkspace`，并过滤掉已不存在的文件；`show_repository` 恢复标签（追加在已有标签之后、去重、预览标记、当前标签）、侧栏视图和侧栏可见性；侧栏面板的初始宽度取 `side_bar_width`。验证：界面测试「重启后恢复标签」「从欢迎页再次打开」「文件已被删除」「宽度在重启后保留」通过
- [x] 7.2 确认恢复的 diff 标签在第一次快照后不被关闭、不额外打开文件。验证：界面测试恢复一个文件已离开原分组的 diff 标签，快照到达后标签仍在且标签数量不变
- [x] 7.3 检查点：`cargo test`、`cargo clippy -- -D warnings` 通过；`cargo run --release` 在仓库里打开几个标签、隐藏侧栏、切到资源管理器，⌘Q 后重新运行，全部恢复

## 8. 欢迎页与「打开最近的文件」（design 第 10 条）

- [x] 8.1 `quick_input.rs`：`PickItem` 增加 `buttons`（图标、提示、是否常显、点击回调，可要求移除本行而不关闭选择框）；`Picked` 增加确认时的按键修饰；⌘Enter、⌥Enter 能确认。先和 `branches-statusbar-parity` 对一下是否也改这个文件。验证：`src/workbench/tests/quick_input.rs` 新增用例覆盖按钮移除行后选择框仍打开、⌘Enter 返回带 ⌘ 的修饰
- [x] 8.2 实现 `OpenRecent`（⌃R）：「文件夹」分组、占位文字、第一项是当前窗口的文件夹时高亮第二项、三种按钮（删除、在其它窗口打开、在当前窗口打开），按 ⌘ 确认在新窗口打开；补 `window`、`window-active` codicon 到 `assets/codicons/icons` 和 `codicons.rs`。验证：界面测试「用 ⌃R 打开」「在选择框中移除」「按 ⌘ 确认」通过
- [x] 8.3 欢迎页：每行完整路径提示、悬停或焦点在行内时显示的移除按钮（不显示时占位）、⌘/⌃+点击开新窗口；「更多...」派发 `OpenRecent`，删除 `show_all_recent`。验证：界面测试「从欢迎页移除」「在新窗口中打开」「完整路径提示」「展开更多」通过
- [x] 8.4 「打开最近的文件」子菜单：「重新打开已关闭的编辑器」、前 10 项（完整路径）、「更多...」、「清除最近打开的…」（确认框文案按规格）；`RecentFolders` 新增 `clear`。验证：`recent.rs` 单测覆盖 `clear` 后文件为空列表；界面测试「从菜单打开最近的文件夹」「清除最近打开」通过
- [x] 8.5 最近项目打不开时照 VS Code：路径不存在就从最近列表移除，弹出「路径不存在 / 此计算机上不存在路径“<~路径>”。/ 确定」；路径还在但不是 git 仓库时按「无法查看时的提示」在欢迎页说明原因、不移除；删掉现在的「是否从最近打开的列表中移除？」询问及其文字。验证：界面测试「路径已不存在」「已不是 git 仓库」通过
- [x] 8.6 `tests/visual.rs` 新增截图场景「欢迎页悬停最近项」：显示移除按钮。验证：`cargo test --features visual-tests --test visual` 通过，人工对照 VS Code 欢迎页
- [x] 8.7 检查点：`cargo test`、`cargo clippy -- -D warnings` 通过

## 9. 集成检查

- [x] 9.1 `cargo test`、`cargo test --features visual-tests --test visual`、`cargo clippy --all-targets -- -D warnings` 全部通过；`openspec validate workbench-shell-parity` 通过；`--strict` 只剩「活动栏与侧栏视图」等原文就超过 500 字的描述过长警告（按 OpenSpec 规则不拆）
- [x] 9.2 用 `cargo run --release -- <真实仓库>` 走一遍：⌘B 隐藏侧栏后 ⌘Q 重启并恢复；在另一个窗口打开同一仓库时切回原窗口；关掉全部窗口后点 Dock；⌃R 删除一项；⇧⌘C 打开终端。逐项与 VS Code 1.117 对照（改为自动核对：重启恢复、切回原窗口、⌃R 删除、⇧⌘C 的参数由界面测试断言，窗口尺寸和 Dock 由 `tests/native_shell.rs` 在真实 AppKit 上核对；与 VS Code 对照是用 System Events 只读导出正在运行的 VS Code 1.117 菜单，比结构和快捷键。没有真的启动 Ghostty，只确认它的 Info.plist 声明接收文件夹）
- [x] 9.3 `python3 scripts/vscode_strings.py` 无报告：本提案新增或改动的界面文字都已在 `scripts/vscode_strings.json` 登记来源，与 VS Code 中文版逐字相同（`ui-text`）

## Workflow follow-up

- 实施完成后执行 `/opsx:archive workbench-shell-parity`，把增量规格合并进 `openspec/specs/`。归档前确认 `editor-tabs-parity` 已归档。
- `editor-tabs-parity` 实现「没有标签时 ⌘W 关窗口」时，走本提案 design 第 7 条的 `close_window`，不另写关闭路径。
