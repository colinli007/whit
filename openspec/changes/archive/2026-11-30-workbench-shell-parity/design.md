## Context

动机见 proposal.md 的 Why，要求见各 `specs/` 增量。和实现相关的现状如下。

- **菜单**：`lib.rs` 的 `init` 里一次性 `cx.set_menus`（约 110-134 行），只有三个菜单。gpui-pre 的菜单能力（`gpui-pre-0.3.12/src/platform/app_menu.rs`）：
  - `MenuItem::os_action` 只支持 `OsAction::{Cut, Copy, Paste, SelectAll, Undo, Redo}`，在 macOS 上分别映射到 `cut:`/`copy:`/`paste:`/`selectAll:` 选择子，撤消和恢复仍走 `handleGPUIMenuItem:`（`gpui-pre-macos-0.3.12/src/platform.rs:369-377`）。
  - `MenuItem::os_submenu(_, SystemMenuType::Services)` 生成「服务」菜单。
  - 隐藏、隐藏其他、全部显示、最小化、缩放各有现成调用：`App::hide`/`hide_other_apps`/`unhide_other_apps`（`app.rs:1646-1656`），`Window::minimize_window`/`zoom_window`。没有「全部置于顶层」（`arrangeInFront:`）。
  - 菜单名等于英文 `"Window"` 时才设为 `NSApp.windowsMenu`（`platform.rs:296`）。「窗口」菜单由 Whit 在 `set_menus` 之后自己设（见「实施中的调整」）。
  - 菜单项是否可用由 `cx.is_action_available` 决定（`app_menu.rs` 的 `on_validate_app_menu_command`），也就是当前窗口的派发链上有没有处理这个 action 的监听。
  - `set_menus` 可以反复调用；macOS 实现的 `menu_actions` 只追加不清空（`platform.rs:1140`）。
- **系统对话框里的 ⌘V**：gpui 给 app delegate 加 `cut:`/`copy:`/`paste:` 方法时注释写着「so that OS save panels have the correct key commands」（`platform.rs:98`）。原生面板的按键等价要靠主菜单里带这些选择子的菜单项。现在没有「编辑」菜单，打开文件夹对话框里的 ⌘V 多半无效（未实测，任务 1.5 实测）。
- **生命周期**：`main.rs` 的 `on_window_closed` 在没有窗口时 `cx.quit()`。`Workbench::open_window`（`workbench.rs:378`）每次 1280×800 居中，按 VS Code 的 `ensureNoOverlap` 错开 30 像素。gpui 的 `on_reopen` 只在没有可见窗口时回调（`platform.rs:1373 should_handle_reopen`）。`set_dock_menu` 可用。
- **窗口关闭**：关闭按钮走 `on_window_should_close`，有未保存修改时先询问，再 `remove_window`（`workbench.rs:466`）。⌘Q 走 `Workbench::quit`，依次询问每个窗口（`workbench.rs:415`）。
- **侧栏布局**：`render_repository` 用 `h_resizable("workbench-panels")`，侧栏面板 `.size(300).size_range(170..).fixed()`（`workbench.rs:1692-1708`）。状态由 `window.use_keyed_state` 按 id 存在窗口里，读不到宽度。`ResizablePanelGroup::with_state` 可以传入自己持有的 `Entity<ResizableState>`，`ResizableState::sizes()` 能读出当前宽度（`vendor/gpui-base/src/resizable/`）。
- **活动栏**：`activity_item` 的点击只调用 `show_side_view`（`activity_bar.rs:256`）。
- **终端**：`terminal::open(folder)` 执行 `open -a Ghostty <folder>`；⌘J 绑定 `OpenTerminal`，没有仓库时直接返回（`workbench.rs:1636`）。
- **欢迎页与最近列表**：`welcome.rs:49-86` 每行只能点名称；「更多...」把 `show_all_recent` 设为 true，原地展开。`RecentFolders` 是全局对象，写 `recent.json`（`recent.rs`）。
- **快速选择框**：`quick_input.rs` 的 `pick` 通过 oneshot 交回 `(行号, 输入的文字)`；条目没有按钮，确认时不带按键修饰。
- **持久化**：`json_file::data_file`/`read`/`write` 读写 `~/Library/Application Support/Whit/` 下的 JSON，写入先写临时文件再改名。
- **测试约束**（CLAUDE.md「测试里的坑」）：确定性调度器不接受其它 OS 线程唤醒；`dispatch_action` 延迟到本次 update 结束；测试平台的 `get_menus` 返回 `set_menus` 设下的菜单，可以直接断言菜单结构；计时器用 `cx.executor().advance_clock` 推进。

## Goals / Non-Goals

**Goals:**

- 每个行为都从 VS Code 用的同一个信号推出。例如菜单的勾选来自「当前窗口的侧栏是否可见」，不在每个改动点各自刷新菜单；会话在「状态马上会被别处读到」的时刻落盘，不在每次改动时写。
- 「打开文件夹」只有一条路径：解析出仓库根目录 → 查找已打开它的窗口 → 询问保存 → 替换。菜单、欢迎页、快速选择框、命令行都走它。

**Non-Goals:**

- 不做通用的命令或菜单注册系统。菜单和右键菜单按 VS Code 的结构手写，与现有「…」菜单写法一致。
- 不改 gpui-pre。
- 不重写快速选择框。只给它加两样东西：条目按钮、确认时的按键修饰。

## Decisions

### 1. 菜单由一个函数生成，在三个信号上重设

新建 `src/app_menus.rs`，`pub fn app_menus(cx: &App) -> Vec<Menu>` 按 VS Code 的顺序生成全部菜单（见 `workbench-layout` 的「菜单栏」）。它读两样状态：`RecentFolders`（「打开最近的文件」子菜单），当前窗口侧栏是否可见（「主侧边栏」的勾）。重设的时机就是这两样状态变化的时刻：

- `RecentFolders` 变化：在 `init` 里 `cx.observe_global::<RecentFolders>` 重设。
- 当前窗口变化：`Workbench` 已有的 `observe_window_activation`，窗口变为活动时重设。
- 侧栏显示或隐藏：`toggle_side_bar` 里重设。

各系统角色的对应：

| VS Code（Electron role） | Whit |
|---|---|
| `hide` / `hideOthers` / `unhide` | 全局 action `Hide`/`HideOthers`/`ShowAll` → `cx.hide()` 等 |
| `services` | `MenuItem::os_submenu("服务", SystemMenuType::Services)` |
| 撤消、恢复、剪切、复制、粘贴、全选 | `MenuItem::os_action(名称, gpui-base 的 input::{Undo, Redo, Cut, Copy, Paste, SelectAll}, OsAction::…)` |
| `minimize` / `zoom` | AppKit 的 `performMiniaturize:` / `performZoom:`；⌘M 由 gpui 的按键绑定先接到，`Minimize` → `window.minimize_window()` |
| `front` | AppKit 的 `arrangeInFront:`（见「实施中的调整」） |

- **可用状态**：不手写 `disabled`，靠 gpui 的 `is_action_available`。只对某些状态有意义的 action（`CloseFolder`、`ToggleSideBar`、`FocusSideBar`、保存等），在 `Workbench::render` 里用 `.when(self.repository.is_some(), |el| el.on_action(...))` 有条件地注册。没有监听就自动显示为不可用，快捷键也自动失效。这是 gpui 的惯用法，Zed 的工作区也按状态注册 action。
- **编辑菜单用组件库的 action**：文件编辑器和提交信息框都是 gpui-base 的 `Input`，菜单派发 `input::Paste` 正好落到有焦点的输入框。焦点在 diff 或文件树上时，没有监听，菜单项显示为不可用，这与 VS Code 在非编辑器焦点下的表现一致。系统对话框是另一个 NSWindow，`paste:` 沿响应链先到对话框里的文本框，不经过 gpui。
- **Zed 的做法**：`crates/zed/src/zed/app_menus.rs` 的 `app_menus()` 同样用一个函数生成全部菜单，应用菜单里用 `os_submenu` 放「Services」，编辑菜单用 `os_action` 绑编辑器的 action（实现时核对）。这里只参考结构，菜单内容按 VS Code 重写。
- **去掉 ⌘R**：VS Code 的 git 扩展只给按行暂存的三个命令绑了快捷键（`package.json` 的 `keybindings`，已核对），`git.refresh` 没有快捷键，⌘R 在 VS Code 里不做任何事。`lib.rs` 删掉 `KeyBinding::new("cmd-r", Refresh, None)`；`Refresh` action 保留给源代码管理标题栏的按钮。现有界面测试里按 `cmd-r` 触发刷新的，改为 `dispatch(Refresh)`。
- **备选**：静态菜单里放一个不带勾的「切换主侧栏可见性」。否决：VS Code 菜单里显示的是带勾的「主侧边栏」，勾的状态本来就是这个菜单项要反馈的信息。

### 2. 应用生命周期：没有窗口时照常运行

- `main.rs` 去掉 `on_window_closed` 里的 `cx.quit()`。
- `cx.on_reopen(|cx| Workbench::open_window(None, cx))`：gpui 只在没有可见窗口时回调，对应 VS Code `app.on("activate", (e, hasVisibleWindows) => !hasVisibleWindows && openEmptyWindow())`（`main.js`）。
- `cx.set_dock_menu(vec![MenuItem::action("新建窗口", NewWindow)])`，对应 VS Code `menubar.ts` 的 `app.dock.setMenu`。
- **没有窗口时的菜单**：`NewWindow`、`OpenFolder`、`OpenRecentFolder(path)`、`ClearRecent`、`About` 都注册为全局 `cx.on_action`。有窗口时，`Workbench` 根元素上的同名监听先处理并停止传播；没有窗口时只剩全局监听，它弹对话框或直接 `open_window(Some(folder))`。这对应 VS Code `menubar.ts` 的 `fallbackMenuHandlers`。gpui「元素监听处理后不再交给全局监听」的派发顺序，实现时先写测试核对（任务 1.2）。
- **Zed 的做法**：`crates/zed/src/main.rs` 用 `app.on_reopen` 在没有窗口时开新工作区（实现时核对），这里重写同样的逻辑。

### 3. 会话：两份文件，在「离开」的时刻落盘

新增 `src/session.rs`，全局对象 `SessionStore`，写法同 `RecentFolders`：所有窗口都通过它读写，避免窗口之间互相覆盖。

- **`windows.json`**：VS Code 主进程的 `windowsState`（`windowsStateHandler.ts`）。
  - `windows: Vec<SavedWindow>`：上次退出时打开的窗口，按从后到前的顺序。`SavedWindow { folder: Option<PathBuf>, bounds: SavedBounds, display: Option<Uuid>, tabs: Vec<SavedTab> }`，其中 `tabs` 只在没有文件夹的窗口里用。
  - `last_closed: Option<SavedWindow>`：最后关闭的那个窗口，对应 VS Code 的 `lastClosedState`。
  - `side_bar_width: f32`：VS Code 的 `sideBar.size` 存在 profile 范围（`StorageScope.PROFILE`，全局一个值）。
- **`workspaces.json`**：VS Code 每个工作区的存储（`workspaceStorage`）。按仓库根目录存 `SavedWorkspace { tabs: Vec<SavedTab>, active: Option<usize>, side_view, side_bar_visible }`。
  - `side_bar_visible` 对应 VS Code 的 `sideBar.hidden`（`StorageScope.WORKSPACE`），`side_view` 对应 `workbench.sidebar.activeviewletid`（也是工作区范围）。
  - 写入时只保留 `RecentFolders` 里的文件夹，文件大小有上限（最多 50 项）。
- **`SavedTab`**：`File { path, preview }`、`Diff { group, path, preview }`、`Compare { left, right }`、`Settings`；`scm-vscode-parity` 的 `Revision` 标签实现后再加一种。读到不认识的种类就跳过，文件带 `version`。
- **落盘时机**：只在状态马上可能被别处读到的时刻写：
  - 窗口失去焦点：VS Code 在 `browser-window-blur` 时 `saveWindowsState`；
  - 窗口关闭；
  - 离开文件夹（关闭文件夹、替换为另一个仓库）：这个文件夹的状态下次打开时要用；
  - 退出：`quit` 在所有询问都通过后、`cx.quit()` 之前，按 `window_stack` 的顺序收集全部窗口，一次写入。
- **快照函数**：`Workbench::session_snapshot(&self, window, cx) -> (SavedWindow, Option<(PathBuf, SavedWorkspace)>)` 从现有状态直接读出：
  - `window.window_bounds()`（`WindowBounds::{Windowed, Maximized, Fullscreen}`，带还原尺寸）、`window.display(cx)` 的 uuid；
  - 标签的顺序和 `is_preview`、当前标签；
  - `repository.side_view`、侧栏是否可见，以及 `ResizableState::sizes()[0]`。
- **性能**：一次写入是几 KB 的 JSON，触发频率是「每次切走窗口」量级，没有瓶颈，不需要节流。代价是崩溃时丢掉上次失焦之后的改动，这与 VS Code 的 `windowsState` 相同。
- **Zed 的做法**：`crates/workspace/src/persistence.rs` 把每个工作区存进 SQLite（窗口位置、显示器 UUID、面板、每个 pane 的条目），由 `Workspace::serialize_workspace` 在每次 pane 变化时节流调用（实现时核对）。否决的理由：要在每个改动标签的地方挂钩子，还要新增 SQLite 依赖。Whit 的状态只有几项，按「离开」落盘就够了。窗口位置加显示器 UUID 的组合，以及显示器不在时退回默认位置，参考了 Zed 的做法，代码重写。
- **备选**：每次改动都写，加 500 毫秒节流。否决：要在 `open_tab`、`close_tab`、`pin_tab`、`activate_tab`、`show_side_view`、拖动侧栏等处逐一挂钩，正是「在共用路径上加判定」的征兆。

### 4. 启动：先决定开哪些窗口，再逐个打开

`main.rs` 在 `init` 之后：

1. 有命令行参数：只开参数里的文件夹。这对应 VS Code `getPathsToOpen`：有 `cli._` 时只用参数；只有 `restoreWindows === "preserve"` 才把上次的窗口一并加入。
2. 没有参数：取 `windows`，为空时取 `last_closed`。用 `Path::is_dir` 过滤掉已不存在的文件夹；没有文件夹的欢迎页窗口照常恢复。这对应 VS Code `doGetPathsFromLastSession` 与 `resolveOpenable`。
3. 什么都没有：开一个欢迎页窗口。
4. 按从后到前的顺序 `open_window_with(folder, saved)`，最后打开的那个在最前，就是上次的活动窗口。

窗口位置：

- `SavedBounds` 存 `WindowBounds` 的种类和还原尺寸。最大化的照常最大化；全屏的按还原尺寸普通显示，因为 VS Code 的 `window.restoreFullscreen` 默认 `false`。
- 按 uuid 找到 `cx.displays()` 中的显示器，作为 `WindowOptions.display_id`。保存的矩形与该显示器（找不到就是任一显示器）的可见区域不相交时，丢弃它，走现有的居中加错开逻辑。这对应 VS Code `windowsStateHandler.ts` 的 `validateWindowState`。
- 恢复的窗口不再走「与已有窗口错开」，否则两个原本对齐的窗口会被推开。

### 5. 恢复文件夹状态：在打开文件夹的后台任务里准备好

`open_folder` 已有一个后台任务解析仓库根目录。在同一个任务里读出 `SessionStore` 中这个根目录的 `SavedWorkspace`，并用 `fs::metadata` 过滤掉已不存在的文件标签，把结果和根目录一起交回主线程。主线程上不做文件 IO。

`show_repository(root, saved)` 在建好 `Repository` 之后：

- 按 `tabs` 的顺序把还没打开的标签追加到已有标签之后：设置标签和仓库外文件按路径去重，`preview` 的那个以预览方式打开；
- 激活 `active`；
- 设置 `side_view` 和侧栏是否可见。

窗口里原有的标签保留（现行规格已经让设置标签和仓库外文件跨仓库保留），恢复的排在后面。

- **diff 标签的恢复依赖 `scm-vscode-parity` 第 4 条**：「diff 标签的内容只由它是哪一组的哪个文件决定，刷新时不关闭」，以及「打开仓库不自动打开第一个文件」。否则第一次快照会把文件已离开分组的标签关掉，还会多打开一个标签。任务按这个依赖排在它之后。
- 不恢复未保存内容。退出前照旧询问保存（热退出不做，见 proposal「不做的事」）。

### 6. 已打开的文件夹：按解析后的根目录查找窗口

在 `open_folder` / `open_recent` 解析出根目录之后、询问保存之前，调用 `Workbench::window_showing(root, cx) -> Option<WindowHandle<Root>>`，遍历 `cx.windows()` 比较 `repository.root`。写法同现在的 `quit`。

- 找到的是别的窗口：`activate_window()`，当前窗口什么都不做，也不询问保存。
- 找到的是当前窗口：什么都不做。这对应 VS Code `doOpen` 里 `mo(this.getWindows(), uri)` 找到窗口后只 `focus`，不重新加载。
- 都没找到：照现有流程替换。`force_new_window` 为真时改为 `Workbench::open_window(Some(root))`。

信号用「解析后的仓库根目录」，而不是用户选的文件夹：同一仓库的两个子目录会打开同一个根目录。这就是 Whit 规格里「一个窗口一个仓库」的单位，与 VS Code 用工作区 URI 比较是同一个概念。

### 7. 关闭窗口只有一个入口

新增 `Workbench::close_window(window, cx)`：询问保存 → `session_snapshot` 交给 `SessionStore::window_closed` → `window.remove_window()`。三个入口都走它：⇧⌘W、关闭按钮（`on_window_should_close` 在没有未保存修改、直接放行时也先快照），以及 `editor-tabs-parity` 的「没有标签时 ⌘W」。

`SessionStore::window_closed` 在 `cx.windows().len() == 1`（这是最后一个窗口）时，把快照记为 `last_closed`。

### 8. 侧栏隐藏：不渲染面板组，宽度状态由窗口持有

`Workbench` 新增 `side_bar_layout: Entity<ResizableState>`，属于窗口，而不是仓库。`h_resizable(...).with_state(&self.side_bar_layout)`，侧栏面板的初始 `.size()` 取 `windows.json` 的 `side_bar_width`。

- **隐藏时**：`render_repository` 只渲染活动栏（`default` 位置时）和编辑区，不渲染面板组。`ResizableState` 里的宽度原样保留；再显示时面板组用同一个 state 渲染，宽度还在。窗口在隐藏期间变了大小时，固定面板在 `adjust_to_container_size` 里保持宽度不变（gpui-base 已有测试 `fixed_panel_keeps_its_size_across_a_container_resize`）。
- **隐藏时的焦点**：调用 `focus_active_tab`。这对应 VS Code `setSideBarHidden(true)` 里的 `focusPanelOrEditor()`。
- **备选**：`resizable_panel().visible(false)`。否决：隐藏的面板在 gpui-base 里渲染成一个空 div，但它的宽度仍留在 `sizes` 里，编辑区面板会不会占满让出的宽度没有保证（未验证）。直接不渲染面板组，编辑区一定占满。
- **活动栏点击**：`activity_item` 的点击改为 `activity_clicked(view)`：
  - 活动栏位于 `default` 位置、侧栏可见且 `view` 就是当前视图：隐藏侧栏；
  - 其它情况：显示侧栏并切换到 `view`。
  这对应 VS Code `ViewContainerActivityAction.run` 里只在 `this.part === "workbench.parts.activitybar"` 时判断 `iconClickBehavior`。
- **⌘0**：显示侧栏，然后交给 ⇧⌘E / ⌃⇧G 已有的聚焦逻辑。VS Code 的 `focusSideBar` 是 `getActivePaneComposite(0)?.focus()`，与打开视图时的聚焦相同。
- **⌘1**：`focus_active_tab`，没有标签时聚焦根元素。

### 9. 外部终端

- 绑定改为 `KeyBinding::new("cmd-shift-c", OpenTerminal, None)`，删掉 `cmd-j`。gpui-base 和 gpui-component 都没有绑定 `cmd-shift-c`（已检索）。
- `terminal::open(folder: Option<&Path>)`：没有目录时执行 `open -a Ghostty`。
- 目录的取法照 VS Code `openNativeConsole` 的顺序：工作区根目录 → 最近活动文件的文件夹 → 不指定。Whit 没有编辑器历史，「最近活动文件」用「当前标签是文件标签时它的文件」近似。
- `OpenTerminal` 的监听不再要求有仓库。

### 10. 欢迎页与「打开最近的文件」

- **欢迎页每行**：
  - 名称和路径各加 `tooltip(完整路径)`；
  - 行内右端放一个 `close` codicon 按钮，用 `on_hover` 记下悬停行（CLAUDE.md：不能用 `group_hover` 切换 display）。不悬停时把按钮透明度设为 0，但仍占位置，对应 VS Code 的 `visibility: hidden` 加 `padding-right: 24px`；
  - 名称的 `on_click` 读 `ClickEvent` 的修饰键，按住 ⌘ 或 ⌃ 时开新窗口。
- **「更多...」**：派发 `OpenRecent`。删掉 `show_all_recent`。
- **`OpenRecent`（⌃R）**：用现有 `pick` 流程，给快速选择框加两样东西：
  - `PickItem.buttons: Vec<PickButton { icon, tooltip, always_visible, on_click }>`。`on_click` 在原地执行，可以要求移除这一行，选择框保持打开。对应 VS Code `onDidTriggerItemButton` 里的 `removeItem()`。
  - 确认时把 `Keystroke.modifiers` 带进 `Picked.modifiers`：⌘ 为新窗口，⌥ 为同一窗口（本来就是默认）。
  按钮的种类照 VS Code `toQuickPick`：
  - 普通项：「从最近打开中删除」（`close` 图标，悬停时显示）；
  - 在其它窗口打开的项：常显的 `window` 图标；
  - 在当前窗口打开的项：常显的 `window-active` 图标。
  这些图标补进 `assets/codicons/icons`。
- **「打开最近的文件」子菜单**：在 `app_menus` 里从 `RecentFolders` 取前 10 个，每项是 `OpenRecentFolder { path }` action（带参数的 action，gpui 用 `#[derive(Action)]` 支持）。「清除最近打开的…」先确认，再调用 `RecentFolders::clear`，对应 VS Code `workspacesHistoryMainService.clearRecentlyOpened({ confirm: true })`。
- **Zed 的做法**：`crates/recent_projects/src/recent_projects.rs` 的选择框每项带删除按钮，`menu::SecondaryConfirm` 在新窗口打开（实现时核对）。这里只参考交互，实现基于 Whit 自己的 `quick_input`。

## Risks / Trade-offs

- [gpui 的窗口菜单只认英文 `"Window"`，「窗口」菜单没有窗口列表] → Whit 在 `set_menus` 之后自己设 `windowsMenu`（见「实施中的调整」）。
- [`set_menus` 每次重设都让 `menu_actions` 增长几十项] → 重设只发生在最近列表变化、切换窗口、切换侧栏时，一天几百次，内存增长可以忽略。如果之后发现问题，再在 vendor 层补一行清空。
- [系统对话框里的 ⌘V 仍然无效] → 任务 1.5 用真实应用手动验证一次（原生面板没法在截图测试里驱动）。如果仍无效，说明 `NSOpenPanel` 在进程外运行，与菜单无关，在 proposal 里如实更正，不再追。
- [两个 Whit 进程（例如命令行再启动一个）各自退出时都写 `windows.json`，后退出的覆盖先退出的] → 「命令行交给已运行的实例」不做，这个覆盖与 VS Code 多实例时的行为一样，接受。
- [恢复的 diff 标签对应的文件已不在原分组] → 依赖 `scm-vscode-parity` 第 4 条：标签保留，显示两侧相同的内容。
- [恢复的窗口位置在外接显示器上，而显示器已拔掉] → 第 4 条按 uuid 找显示器，再检查相交，不满足就居中。
- [⌘K 和弦与输入框的单键冲突] → gpui-base 的 `Input` 没有绑定 `cmd-k`（已检索）；和弦期间的第一个键由 gpui 挂起，等第二个键再决定。

## Migration Plan

- 第一次运行新版本时，`windows.json` 和 `workspaces.json` 都不存在：开一个欢迎页窗口，侧栏宽度 300，与现在相同。
- `recent.json` 格式不变。新增的「从最近打开中删除」「清除」都只是调用 `RecentFolders` 现有的 `remove`，以及新增的 `clear`。
- 回滚就是还原代码。旧版本会忽略这两个新文件，但旧版本里关掉最后一个窗口会退出应用。

## 实施前的调整（2026-11-28 用户定）

- **最近项目打不开时照 VS Code**：路径不存在时直接从最近列表移除，弹出「路径不存在 / 此计算机上不存在路径“{0}”。/ 确定」（`windowsMainService` 解析失败时 `removeRecentlyOpened` 再提示）；路径还在但不是 git 仓库时，与「打开文件夹」一样在欢迎页说明原因，不移除。原规格的「询问是否从列表移除」是 Whit 自有的交互，去掉。
- **`editor-tabs-parity` 的菜单项**：「文件」加「全部保存 ⌥⌘S」（VS Code `4_save` 组：保存、另存为、全部保存，Whit 没有「另存为」命令）；「打开最近的文件」子菜单顶部加「重新打开已关闭的编辑器 ⇧⌘T」（`MenubarRecentMenu` 的 `1_editor`）；新增「转到」菜单，只放「切换编辑器 ▸ 下一个编辑器、上一个编辑器」（`MenubarSwitchEditorMenu` 的 `2_any`）。VS Code 这个子菜单的其它组（编辑器中的第一侧/第二侧、使用过的编辑器、组中的编辑器）以及「转到」菜单的其它项 Whit 没有对应命令，按「只列实现了的项」不放。

## 实施中的调整（2026-11-28）

- **没有窗口时的「关于」「清除最近打开的…」「更多...」**：gpui 没有不挂在窗口上的对话框和快速选择框（VS Code 的这两个对话框由主进程弹出）。这三项在没有窗口时先开一个欢迎页窗口，再在其中弹出（`Workbench::in_new_window`）。打开最近的文件夹在没有窗口时同样先开窗口再走 `open_recent`，路径不存在的提示弹在新窗口里。
- **⌃R 选择框里当前窗口那一项的按钮**：VS Code 给它常显的 `window-active` 图标，但点击处理只认「删除」和「已在窗口中打开」两种按钮，所以点它没有效果；规格原写「点击同样移除」，已按 VS Code 改正。
- **`Minimize` 的单测**：gpui 测试平台的 `minimize` 是 `unimplemented!()`，任务 1.4 里「断言进入最小化状态」做不到；单测只断言它在窗口里可用（`is_action_available`）。菜单里的最小化、缩放、全部置于顶层后来改由 AppKit 执行（见下面「窗口菜单交给 AppKit」），由 `tests/native_shell.rs` 核对。
- **按键修饰的读取**：确认时读 `window.modifiers()`。真实平台按下 ⌘ 会先发 `ModifiersChanged`；测试平台的按键不发，所以测试辅助函数 `key` 按键前用 `set_modifiers` 设好按住的键，等按键的效果跑完再松开。
- **恢复窗口时的文件检查**：`restore_or_open` 在启动时同步检查保存的文件夹和文件标签是否还在（几次 `stat`，发生在第一个窗口出现之前）；打开文件夹时恢复工作状态的检查放在后台任务里，与 design 第 5 条一致。
- **diff 标签的后缀**：仓库内「工作树」「未跟踪」「索引」「已删除」这类单边标签带后缀，`SavedTab` 多存一个 `suffix`，恢复时只认这四个已知值。
- **⇧⌘C 的测试**：`terminal::open` 在单测里换成记录参数的版本（线程局部，确定性调度器在测试线程上跑后台任务），不真正启动 Ghostty。
- **窗口尺寸按打开时的口径保存**：gpui 打开窗口用 `initWithContentRect`（给的是标题栏以下的内容区大小），`window_bounds()` 读回的却是含标题栏的整个窗口框。按读回的值保存，每次重启窗口会高出一个标题栏（28px）。现在窗口态保存的高度减去标题栏（`bounds()` 与 `viewport_size()` 之差）；全屏态读不到标题栏，按 gpui 给的回到全屏前的窗口框保存。测试平台两者相同测不出，由 `tests/native_shell.rs` 在真实 AppKit 上核对。
- **组合键在原生菜单里的写法**：原生菜单的快捷键只能是单个按键，VS Code 的 `withKeybinding` 对显示不了的组合键把它写在名称后面，所以菜单项是「关闭文件夹 [⌘K F]」。
- **真实 AppKit 的核对**：gpui 测试平台只记录菜单，截图测试平台把菜单、Dock 菜单和 Dock 点击都做成空实现。新增 `tests/native_shell.rs` 运行真实的 `NSApplication`：读回菜单栏（含快捷键，以及剪切、复制、粘贴、全选交给 AppKit 的 `cut:` `copy:` `paste:` `selectAll:`，打开面板里 ⇧⌘G 的路径框靠它们粘贴），读回 Dock 菜单，按 Dock 的方式调用 `applicationShouldHandleReopen:hasVisibleWindows:`，并检查 ⇧⌘W 关掉最后一个窗口后应用不退出、写下的 `last_closed`。窗口透明、不接收鼠标，不点击也不输入。
- **⌘O 是「打开...」**：对照 VS Code 的实际菜单发现，macOS 上 ⌘O 是 `workbench.action.files.openFileFolder`「打开…」，「打开文件夹…」没有快捷键。Whit 照改：「打开...」的对话框文件和文件夹都能选、能多选，按 VS Code `windowsMainService` 从对话框打开的规则，第一个文件夹在当前窗口打开、其余各开新窗口、文件在当前窗口的标签里打开；欢迎页的「打开...」同它。「打开文件夹...」保留，只能选一个文件夹。
- **窗口菜单交给 AppKit**：用户改为照 VS Code 列出窗口。`app_menus::refresh` 在 `set_menus` 之后，把「窗口」设为 `NSApp.windowsMenu`，并把最小化、缩放、全部置于顶层的 selector 换成 AppKit 的 `performMiniaturize:` `performZoom:` `arrangeInFront:`（VS Code 的 `role: minimize/zoom/front` 就是这三个）。AppKit 认出这些项后，才会补上全部最小化、全部缩放、填充、居中、移动与调整大小、全屏幕拼贴、从组中移除窗口、排在前面和窗口列表；selector 不换的话，它只补窗口列表。原来用 `window_stack` 逐个激活来模拟「全部置于顶层」的代码和缩放的 gpui 处理随之删掉；`Zoom`、`BringAllToFront` 只用来生成菜单项，`Minimize` 留着给 ⌘M 的按键绑定。测试平台没有 `NSApp`，这一步在那里什么也不做。
- **系统文字的语言**：打包的 Info.plist 原来只有 `CFBundleDevelopmentRegion = English`，AppKit 自己画的文字（「编辑」末尾的 AutoFill、Start Dictation…、Emoji & Symbols，「窗口」的排列项，打开面板的按钮）都是英文。VS Code 的 bundle 每种语言一个 `.lproj`（55 种），这些文字跟随 macOS 语言。Whit 在 `assets/Info.plist` 里用 `CFBundleLocalizations` 声明同样的 55 种，由 cargo-packager 的 `info-plist-path` 合并进去。`tests/native_shell.rs` 不在 bundle 里时，会带着这份 Info.plist 在临时 `.app` 里重新运行自己，在中文系统上断言这些项是中文。
- **AppKit 什么时候补窗口菜单**：它在菜单打开或被辅助功能读取时才补，直接读 `NSMenu` 读不到。原生测试让 System Events 读一次「窗口」菜单再核对；没有辅助功能权限时跳过这一段并打印说明。
