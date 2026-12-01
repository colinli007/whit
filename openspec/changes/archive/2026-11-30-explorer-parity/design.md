## Context

动机见 proposal.md 的 Why，要求见各 `specs/` 增量。本提案原是 `workbench-shell-parity` 的资源管理器部分，按用户决定拆出；和实现相关的现状如下。

- **资源管理器**：
  - `Explorer` 只有一个 `selected: Option<String>`（`explorer.rs:43`）。
  - `push_rows` 每个文件夹一行（`explorer.rs:107-125`）。
  - 键盘在 `explorer_key_down` 里按 `key` 字符串匹配，只处理 ↑↓←→、空格、⌘↓（`explorer_panel.rs:439-489`）。
  - 「全部折叠」按钮只在悬停区域标题时显示，区域折叠时也显示（`explorer_panel.rs:95-108`）。
  - 参考线只在悬停文件树时画、同一种颜色（`explorer_panel.rs:242-252`）。
  - 定位用 `ScrollStrategy::Nearest`，被忽略的路径不展开（`explorer_panel.rs:414-423`、`497`）。
  - 没有右键菜单。仓库里还没有任何 `context_menu` 的用法；`scm-vscode-parity` 会先引入 gpui-component 的 `ContextMenuExt`。
- **测试约束**（CLAUDE.md「测试里的坑」）：确定性调度器不接受其它 OS 线程唤醒；`dispatch_action` 延迟到本次 update 结束；测试平台的 `get_menus` 返回 `set_menus` 设下的菜单，可以直接断言菜单结构；计时器用 `cx.executor().advance_clock` 推进。

## Goals / Non-Goals

**Goals:**

- 资源管理器的焦点、选中、当前段是三份独立状态，键盘、鼠标、右键菜单、参考线、定位都从这三份状态读，不互相推断。
- 界面和交互与 VS Code 1.117 完全一样；文字按 `ui-text` 的基准，由 `scripts/vscode_strings.py` 核对。同一个英文在不同模块可能译法不同（如 `Copy Path`），按菜单项实际所在的模块登记。

**Non-Goals:**

- 不做通用的命令或菜单注册系统。右键菜单按 VS Code 的结构手写，与源代码管理的右键菜单写法一致。
- 不做文件的新建、重命名、删除（下一期）。

## Decisions

### 1. 资源管理器：焦点、选中、当前段三份状态

`Explorer` 的 `selected` 拆成三份：

- `focused: Option<String>`：焦点行，就是 VS Code tree 的 `getFocus()`；
- `selected: Option<String>`：选中行，就是 `getSelection()`。多选不做，所以是单个；
- `active_segment: Option<usize>`：焦点行是合并行时的当前段，默认最后一段，焦点换行时清空。

三者都以行的 `path` 为键；合并行的 `path` 是最后一段的路径。各种操作只改动各自对应的状态：

| 操作 | focused | selected |
|---|---|---|
| ↑↓、Home/End、PageUp/PageDown、⌃N/⌃P、←→（移动）、打字跳转 | 改 | 不变 |
| 单击、右键 | 改 | 改 |
| 空格（文件）、⌘↓（文件夹） | 不变 | 设为焦点行 |
| 定位当前文件 | 改 | 改 |
| Esc | 清空 | 清空 |

- **渲染**：`selected` 画选中背景：文件树有焦点时用 `list_focused_selection`（`#707070`），否则用主题的 `list_active`（Monokai Dimmed 的 `list.inactiveSelectionBackground` 是 `#4e4e4e`，实现时核对 `theme.rs` 里这个颜色的取值）。`focused` 只在文件树有焦点时画 `list.focusOutline` 边框。两者在同一行时都画。
- **按键表驱动**：`explorer_key_down` 改为先把 `Keystroke` 映射成一个 `ExplorerKey` 枚举（`FocusNext`、`FocusPrevious`、`FocusFirst`、`FocusLast`、`PageDown`、`PageUp`、`Expand`、`Collapse`、`CollapseAll`、`Toggle`、`Open`、`Clear`、`Type(char)`），再统一处理。合并行的段间移动在 `Expand`/`Collapse`/`FocusFirst`/`FocusLast` 里先查 `active_segment`，对应 VS Code 的 `explorerViewletCompressedFirstFocus`/`LastFocus` 条件。
- **PageUp/PageDown**：步长为「列表可见高度 / 22 像素」行。
- **Zed 的做法**：`crates/project_panel/src/project_panel.rs` 只有一个 `selection` 加多选用的 `marked_entries`，不区分焦点和选中。这里按 VS Code 的行为分开，数据结构自己设计。

### 2. 紧凑文件夹：读取时顺带读链，组行时合并

- **读取**：`read_folders` 的后台任务改为调用 `explorer::read_chain(root, folder)`：读 `folder`；如果结果恰好是一个文件夹，就继续读它，直到不满足为止，返回读到的每一层。这就是 VS Code `fileService.resolve(…, { resolveSingleChildDescendants: true })` 的判定（`h === 1 && isDirectory`）。成本是链的长度，每层一次 `read_dir`，与仓库大小无关。
- **组行**：`push_rows` 遇到文件夹条目时，沿「子条目已读、恰好一个、是文件夹」的链往下走，把整条链合成一个 `Row`：`segments: Vec<String>`（各段名称），`path` 取最后一段，`depth` 取链头的深度，`expanded` 取最后一段是否展开。被并入的只能是非根目录直接子条目的文件夹，对应 VS Code `isIncompressible`：`isRoot || !isDirectory || parent.isRoot`。根目录直接子条目只能做链头。
- **展开与折叠**：展开合并行时把链上每一段都加入 `expanded`，对应 VS Code 树的 `autoExpandSingleChildren: true`；折叠时只移除最后一段。链中间的文件夹仍在 `expanded` 里，所以文件监听照常重读它们（`shown_folders`）。中间文件夹多出子条目时，`rebuild` 自然拆开这条链，链头保持展开。
- **其它都取最后一段**：git 着色、状态圆点、展开箭头。VS Code `renderCompressedElements` 用 `elements[elements.length - 1]` 渲染。单子链上各段子树相同，颜色本来就一样。
- **段的点击**：每段是一个带 id 的子元素，`on_mouse_down` 设 `active_segment`，行本身的 `on_click` 照常展开或折叠。这对应 VS Code 在行容器上监听 `mousedown`、`setIndex(段号)`。右键菜单的目标：点在段上时取该段；点在行的其它位置时取最后一段，对应 VS Code `onContextMenu` 里的 `l.forEach(c => c.last())`。
- **下划线**：焦点行的 `active_segment` 段，以及鼠标悬停的段，名称加下划线。悬停用 gpui 的 `hover` 样式改 `text_decoration`，不改 display（CLAUDE.md：`group_hover` 不能切换 display）。
- **Zed 的做法**：`crates/project_panel/src/project_panel.rs` 的 `auto_fold_dirs` 把单子目录折叠成一行，用 `ancestors` / `current_ancestor_depth` 记录选中的是哪一段（实现时核对字段名）。这里参考「每行记一段下标」的结构，读取和组行按 VS Code 的规则重写。

### 3. 打字跳转

- **状态**：`Workbench` 上的 `type_navigation: Option<(String, Task<()>)>`。每次输入可打印字符（没有 ⌘⌃⌥；空格不算，空格是展开），把字符追加到词里，并把 `Task` 替换成一个 800 毫秒后清空词的计时器。替换 Task 就是取消上一个计时器，相当于 VS Code `Event.debounce(…, 800)`。
- **查找**：照 VS Code `TypeNavigationController.onInput`。新词的第一个字符从焦点行的下一行开始找，之后从焦点行开始找，绕回开头。匹配条件：
  - 名称以词开头（不区分大小写），对应 `matchesPrefix`；
  - 或词长至少 2，并作为连续片段出现在名称中（不区分大小写）。这是对 `fuzzyScore` 结果「只有一段且长度大于 1」的近似，实现时用 VS Code 的例子核对边界。
  合并行的名称是 `segments.join("/")`。
- **性能**：每次按键线性扫描可见行，O(行数)。可见行只包含展开的文件夹，一万行以内的字符串比较不到 1 毫秒。不建索引。
- **测试**：确定性调度器下用 `cx.executor().advance_clock(Duration::from_millis(800))` 推进计时器。

### 4. 缩进参考线

- `Row` 增加 `parent: Option<usize>`（父行的下标），在 `rebuild` 时填好。
- 渲染时先算出「当前层级」：对 `focused` 和 `selected` 各取一行，如果它是展开的文件夹，取它自己，否则取它的父行，得到最多两个行下标的集合。这就是 VS Code `_onDidChangeActiveNodes`：`collapsible && !collapsed ? node : parent`。
- 每一行第 `l` 层的参考线属于它在深度 `l` 的祖先行，沿 `parent` 往上找，O(深度)。祖先行在集合里时，用 `tree.indentGuidesStroke`（`#585858`）常亮；否则只在 `explorer_hovered` 时画，颜色为 `#585858` 的 40% 不透明度（`tree.inactiveIndentGuidesStroke = transparent(indentGuidesStroke, 0.4)`）。
- 颜色补进 `theme.rs` 的 `colors`：Monokai Dimmed 没有设这两个，取 VS Code 暗色默认值。
- **Zed 的做法**：Zed 的项目面板通过 `ui::IndentGuides` 画参考线，并标出活动参考线（`crates/project_panel/src/project_panel.rs` 的 `render_indent_guides`，实现时核对）。这里只参考「活动参考线单独着色」的思路，计算方式按 VS Code 重写。

### 5. 右键菜单、比较、复制路径

- **右键菜单**：每行 `context_menu(...)`（gpui-component 的 `ContextMenuExt`，与 `scm-vscode-parity` 的写法一致），菜单项按 `explorer` 的「资源管理器的右键菜单」。行上 `on_mouse_down(MouseButton::Right)` 先设 `focused`/`selected`/`active_segment`，再弹出菜单。菜单项的闭包直接带上目标的绝对路径，不依赖弹出菜单后焦点在哪里。
- **快捷键**：`CopyPath`、`CopyRelativePath`、`RevealInFinder` 是 action，目标由 `Workbench::path_target()` 决定：
  - 文件树有焦点：焦点行（合并行取当前段）；
  - 否则：当前标签对应的文件。
  绑定：
  - `alt-cmd-c`、`alt-shift-cmd-c`、`alt-cmd-r` 带上下文 `!Input`；
  - `cmd-k alt-cmd-c`、`cmd-k alt-shift-cmd-c` 带上下文 `Input`。
  这对应 VS Code 的 `when: !editorFocus` 和 `when: editorFocus` 两组键位。提交信息框也是 `Input`，VS Code 的提交输入框同样算编辑器焦点。
- **执行**：「在 Finder 中显示」用 `cx.reveal_path`；复制用 `cx.write_to_clipboard(ClipboardItem::new_string(…))`。相对路径用 `/` 分隔，对应 VS Code `explorer.copyRelativePathSeparator` 的默认值 `auto`，在 mac 上是 `/`。
- **比较**：
  - `Repository.compare_source: Option<String>` 记住「选择以进行比较」的文件，关闭文件夹时随 `Repository` 一起丢弃。
  - 新增 `TabKey::Compare { left: Arc<Path>, right: Arc<Path> }`。左右是有序的，所以「不重复打开」自然按有序对判断。
  - 内容：新增 `git::compare(root, left, right)`，执行 `git diff --no-index` 并带上与工作区 diff 相同的 `DIFF_ARGS`（全文上下文、固定 `a/` `b/` 前缀、不跑外部 diff 和 textconv）。git 用退出码 1 表示有差异，`run` 的 `success_codes` 取 `[0, 1]`。两个文件相同时 git 不输出 patch，复用 `scm-vscode-parity` 第 4 条「合成只有上下文行的 patch」的函数。结果存在 `Repository.compares: HashMap<TabKey, Arc<str>>`，由共用的 `DiffState` 显示；`show_active_diff` 按 `TabKey` 取 patch，找不到时取这张表。
  - 刷新：`files_changed` 里，打开着的比较标签的任一侧路径出现在这一批的 `effects.files` 中时，重新计算这个标签。计算在后台任务里，与快照刷新一样，用替换 Task 的方式只采用最新一次结果。
- **为什么用 git 而不用 `similar`**：diff 组件的输入是 git 格式的 unified patch，仓库里所有 diff 都由 git 生成、由同一个解析器读。用 `git diff --no-index` 生成，文件头、二进制文件判定（`Binary files … differ`）、全文上下文都与其它 diff 标签一致。用 `similar` 要自己拼出 git 的文件头，等于第二个生成同一种格式的地方。`similar` 作为备选：git 不可用时没有比较功能，但那时整个应用也打不开仓库。
- **Zed 的做法**：Zed 的项目面板有「Compare marked files」，打开 `crates/git_ui/src/file_diff_view.rs` 的视图（GPL，用 `buffer_diff` 算差异）。只参考交互：先标记，再比较。实现不参考。

### 6. 定位当前文件

- `select_in_explorer` 同时设 `focused` 和 `selected`，滚动改为 `scroll_to_item(ix, ScrollStrategy::Center)`。gpui 的非严格滚动在行已完全可见时不动，不可见时居中，对应 VS Code `getRelativeTop(n) === null && reveal(n, 0.5)`。差别是部分可见的行：gpui 会滚动，VS Code 是否滚动未核实。
- 排除规则：路径中任一段等于 `node_modules` 或 `bower_components` 时直接返回，不展开、不改焦点和选中。这对应 VS Code `shouldAutoRevealItem`：条目本身或任一祖先匹配 `explorer.autoRevealExclude` 时不定位。删除现在按 `snapshot.is_ignored` 跳过的分支。

## Risks / Trade-offs

- [比较二进制文件] → git 输出 `Binary files a/x and b/y differ`，解析器读不出 hunk。比较标签显示「二进制文件，不显示差异」，与 diff 标签读到二进制文件时的现有处理一致（实现时核对现有处理）。
- [打字跳转与空格展开冲突] → VS Code 的 `mightProducePrintableCharacter` 本来就不把空格算作可打印字符，空格始终是展开。
- [焦点与选中分开后，现有测试里「按 ↓ 后打开的标签变了」之类的断言会失败] → 任务里单列「改写旧测试」，逐个对照新规格。
- [资源管理器原来的选中和焦点合在一起，`reveal_active_file`、文件监听重读等多处读写 `selected`] → 改动集中在 `Explorer` 的三个字段和几个方法上，编译器会列出每一个读写点。

## Migration Plan

- 没有数据迁移。资源管理器的展开状态不恢复，与 `workbench-shell-parity` 的约定相同。
- 回滚就是还原代码。

## Open Questions

- `PageUp`/`PageDown` 在 VS Code 的 tree 里是按「可见行数」翻页，还是翻到当前页的首行或末行再继续翻（`focusPreviousPage` 的语义）？实现时对照 VS Code 的 `focusNextPage` 源码再定；不影响规格和任务划分。

## 实施中的调整

- **PageUp/PageDown（Open Question 已定）**：照 VS Code `focusNextPage`/`focusPreviousPage`：焦点不在可见范围的末行（首行）时先移到那一行，已经在时再翻一页、移到新一页的末行（首行）。可见范围从 `UniformListScrollHandle` 的 `base_handle` 偏移和高度算出（`Repository::explorer_page`）。
- **打字跳转没有焦点时**：照 VS Code `onInput` 的 `start = focus ?? 0`、新词 `+1`，从第 2 行开始找。
- **根目录的单子文件夹链**：读根目录时同样顺带读链（`resolveSingleChildDescendants` 对根也生效），根目录只有一个 `src` 时一打开就是 `src/main/java` 一行，链头仍只能是根目录的直接子条目。
- **展开后的自动展开**：`read_folders` 的第二个参数改为 `AfterRead`（`Show`/`Expand`/`Reveal`）；只有用户展开一个未读的文件夹时，读完后才把链上的单子文件夹一并展开（`autoExpandSingleChildren`），文件监听的重读不会自动展开。
- **右键与段**：行上用 `capture_any_mouse_down` 先设焦点、选中并把当前段复位为最后一段，段自己的 `on_mouse_down` 在随后的冒泡阶段改成被点的段；菜单在 `window.defer` 里构建，读的是两者之后的状态。右键已选中的行时也会把焦点移过去（VS Code 是否保留原焦点未核实）。
- **「在资源管理器视图中显示」不受 `autoRevealExclude` 限制**：VS Code 显式定位传 `force`，排除规则只作用于自动定位，所以 `node_modules` 只在 `reveal_active_file` 里排除。
- **比较标签**：`TabKey::Compare` 的左右路径用相对仓库根目录的 `SharedString`（与 diff 标签一致），不是设计里的 `Arc<Path>`；patch 存在 `Editors.compares`（与提交标签的 `commits` 同处，随 `tab_gone` 清理），不是 `Repository.compares`。显示时没有内容就在后台读，所以会话恢复的比较标签也能显示；会话新增 `SavedTabKind::Compare`。代码在 `workbench/compare.rs`。
- **比较标签同样应用 `diffEditor.ignoreTrimWhitespace`**：去空白比较的输入原本取自 diff 标签的 `ChangedFile`，实际只用到其中的 patch 和 `DiffFile`；改为 `Workbench::diff_source(key)` 按标签给出这两样（diff 标签取改动，比较标签取读到的内容），`trimmed_diff` 不再区分标签种类。比较标签读取时就在后台把 patch 解析成 `DiffFile`。
- **测试接缝**：
  - 测试平台的 `reveal_path` 是 `unimplemented!()`，没法「断言测试平台记录的参数」；改为 `tab_actions::show_in_finder`，测试下把路径记进全局 `RevealedInFinder`（源代码管理右键菜单的「在查找器中显示」也走它）。
  - `ElementSnapshot` 读不到样式：当前段用 `aria_selected` 标出，参考线颜色由 `Workbench::explorer_guides` 计算，测试直接断言它的结果。
- **快捷键**：`CopyPath`/`CopyRelativePath`/`RevealInFinder` 及键位在 `editor-tabs-parity` 里已注册（含输入框里的 `cmd-k r`），本提案只把目标改为 `path_target`：资源管理器有焦点且有焦点行时取焦点行（合并行取当前段），否则取当前标签。
- **检查点里的 `cargo run --release` 人工观察**：改为自动化——界面测试断言选中背景与焦点框分开、截图场景 `explorer_compact_folders`、`explorer_indent_guides`、`explorer_menu_and_compare`（`66`–`70` 号截图）。
