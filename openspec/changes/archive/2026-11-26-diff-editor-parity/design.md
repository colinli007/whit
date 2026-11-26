## Context

动机见 proposal.md 的 Why，要求见各 `specs/` 增量。和实现相关的现状如下。

- **一个共用的 `DiffState`**：`Repository.diff` 是唯一的 `Entity<DiffState>`，所有 diff 标签轮流用它（`workbench.rs:117`）。`show_active_diff`（`workbench.rs:341`）只在 patch 文本变化时调用 `set_files`；`set_files`（vendor `diff/state.rs:639`）会清空展开、选区、光标、语法高亮结果，并把视口放回顶部。所以「切到别的 diff 再切回」和「同一文件内容变了」都会回到第 1 行。
- **`Diff` 必须始终挂载**（`editor.rs` 的 `render_editor` 注释，CLAUDE.md）：它在绘制阶段测量视口，在那时发出的 notify 会被 gpui 吞掉。按需挂载会偶发整片空白。
- **跳转**：`next_change` / `previous_change`（vendor `state.rs:879`）调用 `move_change`，以 `list.logical_scroll_top()`（视口顶行）为基准，用 `ListOffset { offset_in_item: 0 }` 把目标滚到顶部。
- **光标**：diff 没有 VS Code 那样的光标。最接近的是 `Caret`（`state.rs:207`）：鼠标在代码上按下的位置，只在打开了缩进参考线时才记录（`mod.rs:2020` 附近的 `when(code.guide_colors.is_some())`），用来画括号参考线。行号区的选择另有 `selection_anchor` / `selection_cursor`。
- **折叠**：Whit 现在用 `with_context_lines(None)`（`workbench.rs:778`），显示整个文件；组件的 `min_collapsed_lines` 默认 2、`expansion_lines` 默认 20。
- **显示方式**：固定 `DiffMode::Split`，标题栏的图标按钮直接改 `DiffState` 的 mode（`editor.rs` 的 `toggle_inline`），不写设置。
- **patch 来源**：`read.rs` 的 `DIFF_ARGS` 用 `--unified=1000000`，每个文件的 patch 包含两侧的全文。
- **焦点**：diff 标签成为当前标签时，焦点交给窗口本身（`focus_active_tab`），不进入 diff；改动行上的「打开文件」走 `open_tab(key, false)`，会让文件编辑器获得焦点。
- **设置**：`SettingsStore` 是全局，窗口在 `_settings_observation` 里观察它；写设置统一走 `user_settings.rs` 的 `write_setting`，它已经处理「文件有未保存修改」和「语法错误」两种拒绝。
- **在途改动**：`scm-vscode-parity` 让 diff 标签不再随操作关闭，并为离开分组的文件合成只有上下文行的 patch；`git-blame` 的提交标签也用这个共用的 `DiffState`。

## Goals / Non-Goals

**Goals:**

- 每个行为都找到 VS Code 用的那个信号，而不是在现有结构上加判断：
  - 视图状态跟着「标签」走，不跟着「patch 文本」走。
  - 跳转的基准是光标，不是视口。
  - 自动内联看 diff 自己的宽度，不看窗口宽度。
- 一个 `DiffState` 继续始终挂载，不引入第二个。
- 设置只有一个来源：`settings.json`。标题栏开关和设置页写的是同一个键。

**Non-Goals:**

- 不把 diff 组件改成可编辑，也不做按块还原。
- 不做多文件 diff 编辑器（VS Code 的 `multiDiffEditor`）。`git-blame` 的提交标签继续一次放多个文件，本次只保证它也能用按标签的视图状态。
- 不改折叠条的外观。

## Decisions

### 1. 视图状态：一个 `DiffState`，按 `TabKey` 存取视图状态

**信号**：VS Code 的视图状态属于「编辑器输入」。`TextDiffEditor` 每个编辑器组只有一个 `DiffEditorWidget`，换输入时先 `saveViewState()` 存进按资源键索引的 memento，再对新输入 `restoreViewState`；没有存档时才 `revealFirstDiff()`。证据（`workbench.desktop.main.js`）：

- `setInput` 中：`x4(t?.viewState)||(u=this.restoreTextDiffEditorViewState(e,t,o,s));…!p&&!u&&s.revealFirstDiff()`。
- 基类 `a0` 的 `tracksDisposedEditorViewState(){return!1}`，只有文本文件编辑器 `j6` 覆盖为 `!0`。输入被关闭销毁时，`updateEditorViewState` 走 `clearEditorViewState`。所以关掉的 diff 标签重开，会再跳到第一处改动。
- `workbench.editor.restoreViewState` 只在 `t?.newInGroup` 时生效。Whit 只有一个编辑器组，同一个 diff 不会同时在两个组里，所以这个设置对 diff 没有作用，不做。

Whit 里对应的信号就是 `TabKey`：「换了一个标签」和「同一个标签的内容变了」是两件事，现在都靠「patch 文本是否相等」来判断，分不开。

**做法**：

- **vendor**：给 `DiffState` 加两个入口。
  - `view_state(&self) -> DiffViewState`：保存当前的视图状态。
  - `show(files, DiffView)`：`DiffView` 有 `Fresh` 和 `Restore(DiffViewState)` 两种。`set_files` 保留为 `show(files, Fresh)` 的简写，组件自己的测试不受影响。
- **`DiffViewState` 的内容**：
  - 视口锚点：视口顶部那一行的源码位置（文件、侧、行号）加行内像素偏移，不存列表的行下标。行下标随折叠和显示方式变化，源码位置不变。现有的 `rebuild_at_anchor` 已经是这个思路。
  - 横向滚动位置。
  - 两侧光标（见第 3 条）、行号区的选择、展开过的折叠区。折叠区存成右侧行号的区间，而不是 pair 下标，这样内容变了也能对上。
  - 收起的文件。
  - 生成状态时的 `DiffFile` 和已经算好的语法高亮结果（都是 `Arc`，克隆便宜）。
- **Whit**：
  - `Editors` 增加 `diff_views: HashMap<TabKey, DiffViewState>`。放在 `Editors` 而不是 `Repository`，因为它和 `buffers` 一样是「某个标签持有的东西」：`tab_gone` 里删除，和关闭、预览替换走同一条路径。
  - `Repository.shown_patch` 换成 `shown: Option<(TabKey, Arc<str>)>`。
  - `show_active_diff` 的分支：

| 情况 | 动作 |
|---|---|
| 当前标签不是 diff | 不动，`Diff` 保持原样挂载 |
| 同一个标签，patch 相同 | 不动 |
| 同一个标签，patch 变了 | `show(新文件, Restore(view_state()))`，即原地更新（第 2 条） |
| 换了标签 | 先把旧标签的 `view_state()` 存进表；新标签在表里有就 `Restore`，没有就 `Fresh` 并跳到第一处改动 |

  - 提交标签（`git-blame`）走同一张表；它的 `Fresh` 按自己的规格 `scroll_to_file`，而不是跳到第一处改动。

**性能**：现在换标签的主要开销是 `set_files` 之后，后台对整份文件重新做语法高亮和词级对比（`ensure_presentation`）。`Restore` 时，如果文件和保存时相同（`DiffFile` 内部 `Arc` 指针相同，或 patch 文本相同），直接复用保存的高亮结果。这样换标签只剩 `rebuild` 的 O(行数) 投影。内存开销是每个打开着的 diff 标签一份高亮结果，上限是打开的标签数；标签关闭即释放。

**备选**：

- **每个标签一个 `DiffState`**。这是 Zed 的做法：每个标签是独立的 `Editor` 实体，`Item::deactivated` / `navigate` 保存和恢复滚动锚点（`crates/workspace/src/pane.rs`、`crates/editor/src/items.rs`，实现时核对）。否决：换标签等于挂载一个从没测量过视口的 `Diff`，正好落进「绘制阶段的 notify 被吞」那个坑；而让所有 `Diff` 都挂着，又要每帧布局 N 个。VS Code 自己也是「一个 widget 换输入加存取视图状态」。
- **继续用 patch 文本相等作判断，再加「上次显示的是哪个标签」的 flag**。否决：这就是在共用路径上加特判，而且仍然分不清「换标签」和「内容变了」该怎么恢复。

### 2. 内容变化时：按源码行映射锚点

**信号**：VS Code 的编辑器在模型内容变化时，保持视口顶部的那一行不动（`ViewModel` 跟踪视口起始行；外部修改通过计算出的编辑应用到模型，装饰和视口随内容移动。实现细节未逐行核实）。Zed 的滚动位置本来就是「文本锚点 + 偏移」（`crates/editor/src/scroll.rs` 的 `ScrollAnchor`），编辑后锚点随文本移动。两者的共同点是：位置记在「哪一行代码」上，而不是像素或行号上。

**做法**：`show(new, Restore(state))` 发现文件内容不同时，对锚点所在那一侧，把旧文本和新文本做一次行级 diff，得到旧行号到新行号的映射。锚点行被删除时，取它之后最近的一行。光标、行号区选择、折叠区间用同一个映射。

**文本选择随内容移动**：VS Code 的选区是模型上的位置，外部修改作为编辑应用到模型后，选区两端各自随字符移动（Monaco `TextModel` 应用编辑时调整光标状态）。Whit 的文本选择存的是哪一侧、哪一行、行内字节偏移。映射分两步：
- 端点所在行在行 diff 里没变：行号按映射换算，行内偏移不变。
- 端点所在行落在被替换的块里：对这个块的旧文本和新文本再做一次字符级 diff（`similar` 的 `from_chars`，只在这个块上做，开销与块大小成正比），把端点的字符位置按字符 diff 换算；端点所在的字符被删除时，移到删除处。
- 两端换算后重合，选择变成空，相当于只剩光标。实现时对照 Monaco 在端点恰好落在编辑边界上时的规则（`TrackedRangeStickiness`），在组件单测里写明。
- 备选：端点所在行变了就清除选择。否决：用户的 VS Code 在这种情况下保留选区，Whit 要一样。

- 行 diff 用 vendor 已经依赖的 `similar`（`vendor/gpui-component/Cargo.toml` 的 `similar = "2.7"`），设超时，写法同 `file_buffer.rs` 重新加载文件时的行映射。
- 先比较这一侧的文本是否相同：暂存时「更改」组 diff 的右侧（工作区）没变，映射就是恒等，不做 diff。
- **性能**：只有当前标签在内容变化时立刻映射一次；不在当前的标签等切回时再映射。开销是一个文件一侧的行 diff，与仓库大小无关。

**备选**：

- 保持像素滚动位置。否决：上方插入几行，看到的代码就整体下移。
- 只按行号恢复。否决：规格要求插入删除后仍是同一行代码。

### 3. 光标：两侧各一个，跳转只看右侧

**信号**：VS Code 的 diff 编辑器是两个代码编辑器，各有光标。`goToDiff` 只读右侧：`let o=this._editors.modified.getPosition().lineNumber`，然后：

- next：`getLineCount()===o?n=t[0]:n=t.find(s=>s.lineRangeMapping.modified.startLineNumber>o)??t[0]`。
- previous：`cu(t,r=>r.lineRangeMapping.modified.startLineNumber<o)??t[t.length-1]`。
- `_goTo(e)`：`this._editors.modified.setPosition(new ye(e.lineRangeMapping.modified.startLineNumber,1))`，再 `revealRangeInCenter(…modified.toExclusiveRange())`。
- `revealFirstDiff()`：等 diff 算完，`this._goTo(t[0])`。

**做法（vendor）**：

- 把现有的 `Caret` 扩成 `cursors: [Option<Caret>; 2]`（左、右各一个），另记最后按下的是哪一侧。
  - 括号参考线照旧跟着最后按下的那一侧。
  - 跳转只用右侧的光标。
  - 鼠标按下时记录光标，不再只在打开参考线时才记录。
  - 行号区选择结束时，把选择结束处所在那一侧的光标移过去。
- **改动块**：从 `DiffFile` 的 pairs 按源码算出，不从显示行算。每块记右侧起始行；只有删除的块，取删除位置之后的右侧行号，文件末尾取「最后一行 + 1」。这就是 VS Code 的 `modified.startLineNumber`，与折叠、显示方式无关。多文件时按文件顺序排列（只有提交标签会这样）。
- `go_to_change(forward)` 照上面的规则选块，然后把右侧光标设到块的起始行第 1 列，再居中。
- **居中**照 VS Code 的 `_computeScrollTopToRevealRange`（代码已核对）：
  - 块的高度超过视口时：`if(h-p>l){…b=p}`，块顶对齐视口顶部。
  - 否则：`let S=(p+h)/2;b=Math.max(0,S-l/2)`，块的中点放到视口中点。
  - gpui 的 `ListState::scroll_to` 只能定位到「某行 + 行内偏移」。做法是从块的第一行往上累加行高，直到累计到 `(视口高 - 块高) / 2`，得到顶行和偏移。代码行用已知的 `row_height`；折叠条、hunk 头这类行，已测量的用实测高度，没测量的用同一个行高提示。只遍历一屏的行，O(视口行数)。
- `has_changes()` 供按钮禁用。
- 删除现有的 `next_change` / `previous_change` / `move_change`，因为它们以视口为基准，留着就是两套语义。vendor 里依赖它们的测试改写。
- **Zed 的出处**：`crates/editor/src/editor.rs` 的 `go_to_next_hunk` / `go_to_prev_hunk`，以最新选区的头为基准，到头回绕（实现时核对）。只参考做法，重写。

**Whit**：

- `lib.rs` 新增 `GoToNextChange`（`alt-f5`）和 `GoToPreviousChange`（`alt-shift-f5`）两个 action，不设 key context。VS Code 的条件是 `textCompareEditorVisible`（`m9e=new Y("textCompareEditorVisible",…)`，注册处 `primary:575` / `primary:1599`，即 Alt+F5 / Shift+Alt+F5），与焦点无关。
- `Workbench` 根元素上处理：当前标签是 diff 且有改动时，调用 `go_to_change`。
- 按钮的提示带快捷键，写法同「提交 (⌘Enter)」。VS Code 的 `getTooltip()` 调用 `appendKeybinding(e,this._commandAction.id,…)`。

**备选**：保留视口基准，只改成居中。否决：规格的「以光标为基准」场景就是 VS Code 的行为，视口基准是问题本身。

### 4. 第一次显示：`Fresh` 之后跳到第一处改动

`Fresh` 由 Whit 在 `show` 之后调用 `go_to_change` 的「第一处」版本完成，与 VS Code 的 `revealFirstDiff` 共用 `_goTo` 一样，共用第 3 条的跳转和居中。没有改动时什么也不做，停在开头。

时机：`Diff` 始终挂载，视口高度在前几帧就已测量。窗口第一次显示时视口可能还是 0，这时把「待居中的块」记在 `DiffState` 上，由下一次测得视口时执行（见风险）。

### 5. 打开文件：读当前标签的位置，再按来源决定焦点

**信号**：git 扩展的 `openFile`（`extensions/git/dist/main.js`）：

- `let r=e instanceof je` 判断是否来自 SCM 资源；来自 SCM 时 `preserveFocus:r` 为真。
- `let o=d.window.activeTextEditor,a=o?.visibleRanges,s=o?.document.uri,c=o?.selection`。
- 打开后，若 `s.path===l.path`（只比路径，不比 scheme），就设 `u.selection=c` 并 `revealRange(h)`。`h` 取 `visibleRanges[0]`；有多个可见区间时，取与选区相交的那个。
- diff 编辑器里，`activeTextEditor` 是有文字焦点的那一侧，都没有焦点时取右侧：`_getActiveEditorFromEditorPart(){…Cc(i)&&(i=i.getModifiedEditor())…}`。

**做法**：

- **vendor**：`DiffState::reveal_position() -> Option<RevealPosition>`。内容依次是：
  - 右侧的字符选区（来自 `TextSelection`，换算成行列）；
  - 或右侧的行号区选择（整行）；
  - 或右侧光标。
  - 外加右侧的第一可见行。
  - 折叠时可能有多个可见区间，照 VS Code 取与选区相交的那段。
- **git 版本标签**（`scm-vscode-parity` 的只读编辑器）从编辑器状态读同样的信息。
- `open_changed_file(path, from: OpenFrom)`，`OpenFrom::ScmRow | TitleBar`。只有 `TitleBar` 让文件编辑器获得焦点。
- **设置位置**：文件可能还在加载（`Content::Loading`），所以把 `RevealPosition` 交给 `FileBuffer` 暂存，内容就绪后应用。应用时用 gpui-base `InputState` 已有的 `set_selected_range`（不抢焦点）和 `set_scroll_offset`（按行高算出第一可见行）。不用 `set_cursor_position`，因为它会调用 `focus`（`gpui-base/src/input/base/state.rs:1791`），破坏 `preserveFocus`。
- **左侧有焦点的情况**：Whit 的 diff 不接收键盘焦点，点标题栏按钮时也没有「左侧有文字焦点」这回事。所以一律取右侧，与 VS Code 在「没有文字焦点」时的行为一致。左侧光标对应的那条路径不复刻（未核实点击标题栏按钮后 VS Code 是否仍保留左侧的文字焦点）。
- **Zed 的出处**：`crates/editor/src/editor.rs` 的 `open_excerpts`，从多缓冲区打开单个文件时沿用选区并保持滚动位置（实现时核对）。只参考做法，重写。

**备选**：在 Whit 里用 diff 的视口顶行代替 VS Code 的 `visibleRanges`。否决：折叠打开时视口顶部可能是折叠条，不对应任何行；由组件从显示行反查源码行才准确。

### 6. 标题栏与「更多操作...」

**顺序与图标**（`workbench.desktop.main.js`，已核对）：

- `U0({id:i0t,…icon:kYo},kS,10,void 0,de.hasChanges,…)`，其中 `kYo=Oe("diff-editor-previous-change",R.arrowUp,…)`。
- `U0({id:t0t,…icon:EYo},kS,11,…,de.hasChanges,…)`，其中 `EYo=…R.arrowDown`。
- 空白开关：`{id:qwi,title:d(4210),icon:TYo,…toggled:C.equals("config.diffEditor.ignoreTrimWhitespace",!1)},group:"navigation",…order:20`，其中 `TYo=Oe("diff-editor-toggle-whitespace",R.whitespace,…)`。
- 折叠开关：`diffEditor.toggleCollapseUnchangedRegions`，`icon:R.map,toggled:C.has("config.diffEditor.hideUnchangedRegions.enabled")`，`order:22,group:"navigation"`。
- `git.openFile` 在 git 扩展 `package.json` 的 `editor/title` 里，`group: "navigation"`，没有 order。`_compareMenuItems` 取 `e.order||0`，所以排在最前。
- codicon 名：`map:ue("map",60421)`、`whitespace:ue("whitespace",60285)`。SVG 从 `@vscode/codicons` 的 `src/icons/map.svg`、`whitespace.svg` 原样复制。「交换左右两侧」（order 15）的条件 `activeCompareEditorCanSwap` 要求左侧可写，git diff 左侧只读，所以不出现。

**中文**（语言包 1.85 版，均已查到）：「上一个更改」「下一个更改」「显示前导/尾随空格差异」「切换折叠未更改的区域」「内联视图」「空间受限时使用内联视图」「更多操作...」。

**高亮**：

- CSS：`.monaco-action-bar .actions-container.highlight-toggled .action-label.checked{background:var(--vscode-actionBar-toggledBackground)!important}`。编辑器标题的工具栏创建时传了 `highlightToggledItems:!0`。
- `actionBar.toggledBackground` 默认取 `inputOption.activeBackground`，即 `Zt(gd,.4)`，`gd` 是 `focusBorder`。Monokai Dimmed 的 `focusBorder` 是 `#3655b5`，所以高亮背景是 `#3655B566`，补进 `theme.rs` 的 `colors`。
- `scm_panel.rs` 的 `icon_button` 加一个 `toggled` 参数。

**「更多操作...」菜单**：

- `1_diff` 组两项：
  - 「内联视图」：`{command:{id:e0t,title:d(4211),toggled:C.equals("config.diffEditor.renderSideBySide",!1)},group:"1_diff",order:10}`。
  - 「空间受限时使用内联视图」：`toggled:C.has("config.diffEditor.useInlineViewWhenSpaceIsLimited")`，`order:11`，`when:de.diffEditorRenderSideBySideInlineBreakpointReached`。
- 同组 order 10 还有「显示移动的代码块」（`showMoves`），不做，见 proposal。
- `2_git` 组（git 扩展 `package.json` 的 `editor/title`，已核对）：
  - `git.stage`，`group:"2_git@1"`，条件 `isInDiffEditor && isInDiffRightEditor && !isEmbeddedDiffEditor && resourceScheme == file`：右侧是工作区文件，即「更改」组的 diff。
  - `git.unstage`，`group:"2_git@3"`，条件同上但 `resourceScheme == git`：右侧是索引，即「暂存的更改」组的 diff。
  - 中文取语言包的 `command.stage`「暂存更改」、`command.unstage`「取消暂存更改」。
  - 同组的 `git.stageSelectedRanges`、`unstageSelectedRanges`、`revertSelectedRanges` 是按行暂存，不做。
  - 执行：调 `scm-vscode-parity` 已有的 `stage_changes(files)` / `unstage`，传当前标签的那一个文件，与行内按钮走同一条路，含冲突标记的确认也就一致。标签不关闭，由 `scm-vscode-parity` 的视图状态规则保持。
- 按钮用已有的 `Codicon::Ellipsis`，菜单用 gpui-component 的勾选菜单项。
- `editor-tabs-parity` 会给所有标签加这个按钮和其它组（`3_open`、`5_close` 等）。VS Code 按组名排序，`1_diff` 在最前。先合入的一方建按钮，另一方往里加组。

**开关的写入**：VS Code 的开关直接改配置。`toggle.diff.ignoreTrimWhitespace` 调 `c.updateValue(p.uri,"diffEditor.ignoreTrimWhitespace",!g)`；折叠开关调 `t.updateValue("diffEditor.hideUnchangedRegions.enabled",o)`。Whit 统一走 `write_setting`，拒绝写入的通知也就自动一致。

**清理**：去掉 `toggle-inline` 按钮和 `toggle_inline`；`Codicon::SplitHorizontal` / `SplitVertical` 只有这里在用，一并删除枚举项和 SVG。

### 7. 设置：四个布尔设置，观察 `SettingsStore` 推给 `DiffState`

- **`settings.rs`**：
  - `Values` 加四个字段。`Category` 加 `DiffEditor`（父级「文本编辑器」，名称「差异编辑器」），排在 `Appearance` 之前，即 VS Code `settingsLayout` 的顺序（`{id:"editor",…children:[…{id:"editor/diffEditor",label:d(13571)…`）。
  - 设置项按键名排序：`hideUnchangedRegions.enabled`、`ignoreTrimWhitespace`、`renderSideBySide`、`useInlineViewWhenSpaceIsLimited`。实现时在 VS Code 设置页核对。
- **标题**：照 VS Code 的 `L8` / `zZo`（`settingKeyToDisplayFormat` / `trimCategoryForGroup`）推算。分类 id `editor/diffEditor` 会把类别里的 `diffEditor` 去掉，结果是：
  - `Hide Unchanged Regions: Enabled`；
  - 另外三项没有类别，只有名称：`Ignore Trim Whitespace`、`Render Side By Side`、`Use Inline View When Space Is Limited`。
  - 实现时在 VS Code 设置页核对。
- **说明**：取语言包原文，见 `settings-editor` 增量。
- **默认值**：`diffEditor.ignoreTrimWhitespace` 默认 `false`，因为用户本人 VS Code 的 `settings.json` 第 52 行是 `"diffEditor.ignoreTrimWhitespace": false`。其余三项，用户要么没设，要么设的值等于出厂默认（第 8 行 `"diffEditor.renderSideBySide": true`），所以取 VS Code 出厂默认（`fS={…renderSideBySide:!0,…ignoreTrimWhitespace:!0,…hideUnchangedRegions:{enabled:!1,contextLineCount:3,minimumLineCount:3,revealLineCount:20},…renderSideBySideInlineBreakpoint:900,useInlineViewWhenSpaceIsLimited:!0…}`）。
- **推给 `DiffState`**：窗口现在「渲染时读设置」，但 `DiffState` 是有状态的实体，不能每帧设置。所以在已有的 `_settings_observation` 回调里，以及建 `Repository` 时，调用一次 `apply_diff_settings`：
  - `set_mode(Split | Unified)`；
  - `set_inline_breakpoint(Some(900) | None)`；
  - 折叠：`set_context_lines(Some(3) | None)`。`min_collapsed_lines`、`expansion_lines` 在创建时固定为 3 和 20。
  - 空白设置变化：清掉第 9 条的缓存，重新显示当前标签。
  - 每个 setter 遇到相同的值都直接返回，所以其它设置变化时调用它没有代价。

### 8. 窄宽度自动内联：看 `Diff` 自己的宽度

**信号**：VS Code 的 `couldShowInlineViewBecauseOfSize=…renderSideBySide&&this._diffEditorWidth.read(o)<=…renderSideBySideInlineBreakpoint`，`renderSideBySide=…renderSideBySide&&!(…useInlineViewWhenSpaceIsLimited&&this.couldShowInlineViewBecauseOfSize.read(o)&&!screenReaderMode)`。比较的是 diff 编辑器自己的宽度，条件是 `<=`。

**做法（vendor）**：

- `DiffState` 区分设置的 `mode` 和实际显示的 `effective_mode()`。行的投影、`LayoutKey`、选区判断都改用实际值。
- `set_inline_breakpoint(Option<Pixels>)`。
- `breakpoint_reached()` 供菜单判断是否显示「空间受限时使用内联视图」。
- 宽度来自 `Diff` 里已有的 canvas prepaint 回调，它已经在 `record_paint` 时拿到 `bounds.size`。宽度跨过断点时，`rebuild_at_anchor`，然后调用 `window.request_animation_frame()` 请求下一帧，而不是在绘制阶段 `cx.notify()`，以免碰上 notify 被吞。gpui-pre 里这个 API 的确切名字实现时核对。
- **性能**：只在跨过断点的那一帧重建，拖动窗口时其余帧不做事。

**备选**：在 Workbench 里用「窗口宽 - 侧栏宽 - 活动栏宽」推算。否决：这是间接推出来的，活动栏位置、将来的面板和拆分都会让它算错。元素自己的宽度才是最准的信号。

Zed 没有对应的自动切换（未核实），不引用。

### 9. 忽略前导/尾随空白：两侧去空白后交给 git 比较，再填回原文

**信号**：VS Code 的行比较。`editorWebWorkerMain.js` 的 advanced 算法用 `let u=e.map(v=>l(v.trim())),c=t.map(v=>l(v.trim()))` 给每行求哈希，`o=!n.ignoreTrimWhitespace` 只决定空白变化要不要再算作改动。所以忽略时，「两行相同」就是「trim 后相同」：只去行首行尾，行中间的空白照常比较。

**git 没有对应的选项**。在本机 git 2.50.1 上验证过：

- `-b`（`--ignore-space-change`）会把 `d e` → `d  e` 也当作相同，却把 `x` → `  x` 当作不同。
- `-w` 忽略所有空白。
- 两者输出的上下文行都取新文件的文本：例如 `-  b` / `+    b` 的那一行只输出成 ` ` 加 4 个空格的 `b`。这样左边会显示右边的缩进，与 VS Code「两侧各显示原文」不符。

**做法**：

1. 从已有的全文 patch（`--unified=1000000`）取出两侧全文。`DiffFile` 已经有 `source(side)`，不需要再读 git。
2. 把每行去掉首尾空白，写进 `TempDir` 里的两个临时文件，跑 `git diff --no-index`，参数沿用 `DIFF_ARGS`（不跑外部 diff 和 textconv，前缀固定）。在仓库目录下运行，`diff.algorithm` 等配置与普通 diff 一致，对齐方式也一致。
3. vendor 新增 `DiffFile::parse_with_sources(patch, original, modified)`：hunk 结构和行的配对取自 patch，每行的文字按行号从两侧原文取。上下文行因此两边各显示原文。
4. **只为正在显示的 diff 标签算**，且只在设置打开时算。结果缓存在 `Editors` 的 `trimmed: HashMap<TabKey, (Arc<str>, DiffFile)>`，键是原 patch 文本；原 patch 变了就重算。标签关闭时随 `tab_gone` 删除，设置关闭时整表清空。
5. 后台任务计算期间，这个标签继续显示原来的内容，算好后按第 2 条原地更新。VS Code 同样先 `await c?.waitForDiff()` 再 `setModel`。

- **性能**：每个「显示中的标签 × 内容变化」跑一次 `git diff --no-index`，与仓库大小和改动文件数无关；设置关闭（Whit 默认）时完全不走这条路径。
- **备选 A**：对仓库直接跑 `git diff -b`。否决，语义不同，上下文行也只取一侧，见上面的验证。
- **备选 B**：进程内用 `similar` 对去空白的行做 diff。否决：算法与 git 不同，打开忽略后连无关改动的对齐方式也可能变；也违反「diff 的输入是 git 的 patch」这条约定。
- **备选 C**：刷新时为所有改动文件都算一份。否决：每次刷新要多跑「改动文件数」个 git 进程。

### 10. 折叠参数照 VS Code

VS Code 的 `UnchangedRegion.fromDiffs`（已核对）：

- 文件开头或结尾的区域：`(h||g)&&p>=n+o`，只在一侧留 `n` 行上下文。
- 中间的区域：`p>=n*2+o`。
- 其中 `n=contextLineCount=3`，`o=minimumLineCount=3`。
- 点击折叠条上沿展开 `hideUnchangedRegionsRevealLineCount`（20）行：`showMoreAbove(this._options.hideUnchangedRegionsRevealLineCount.get(),…)`。

vendor 的 `visible_pairs` 以改动为中心开上下文窗口，`min_collapsed_lines` 是「最短的可折叠区域」，两者语义一致。因此 Whit 只需：

- 创建时设 `with_min_collapsed_lines(3)`（现为 2）、`with_expansion_lines(20)`；
- 打开设置时 `set_context_lines(Some(3))`。

先写单测核对阈值：开头 5 行未改动不折叠、6 行折叠前 3 行（`p>=n+o`，即 6）；两处改动之间 8 行不折叠、9 行折叠中间 3 行（`p>=n*2+o`，即 9）。

### 11. vendor 补丁

以上 vendor 改动（视图状态、两侧光标与跳转、内联断点、`parse_with_sources`）存为新补丁 `patches/gpui-component-diff-view-state.patch`，排在 `gpui-component-unfold-icon.patch` 之后。

- 如果改到了尚未带修改声明的文件（如 `document.rs`、`parser.rs`），同步更新 `patches/gpui-component-modification-notices.patch`。
- README（英文版和中文版）的「Bundled gpui-component patches」补第十条说明，并更新补丁的应用顺序。

## Risks / Trade-offs

- [窗口第一次显示时视口高度未知，第一处改动无法居中] → `DiffState` 记下「待居中的块」，在 canvas prepaint 首次测得视口时执行，然后请求下一帧。截图测试专门覆盖「启动后第一个 diff」。
- [在 prepaint 里改变显示方式要多画一帧] → 只在跨过断点时发生。改用 `request_animation_frame` 而不是 `notify`，避开已知的 notify 被吞。截图测试覆盖「把窗口从 1200 拖到 850」。
- [选区端点落在被替换块里时要多做一次字符级 diff] → 只对端点所在的那个块做，块通常只有几行；超时时端点移到块的开头。
- [`similar` 行 diff 在超大文件上耗时] → 带超时，超时后按「较粗的块」映射，与文件重新加载时的处理一致。只在当前标签、内容真的变化时运行。
- [忽略空白的计算是异步的，刚切换设置的一瞬间仍显示旧内容] → 与 VS Code 等待 diff 的行为相同；通常在几十毫秒内完成。测试里等后台任务结束后再断言。
- [视图状态表随打开的 diff 标签增长] → 每项主要是 `Arc` 共享的高亮结果，标签关闭即删。上限是打开的标签数。
- [与 `git-blame`、`editor-tabs-parity`、`settings-editor-parity` 改同一批文件] → proposal 的 Impact 已写明先后约定。实现时先确认哪些已合入，再以合入后的代码为底。
- [组件旧的 `next_change` 测试依赖视口基准] → 一并改写为光标基准，并在补丁说明里注明行为变化。

## Migration Plan

没有数据迁移。四个新设置不存在时取默认值；已有的 `settings.json` 不受影响。回滚就是还原代码和补丁；写进 `settings.json` 的 `diffEditor.*` 键会被旧版本当作不认识的键保留下来。

## 实施时的调整

实施中发现以下几处与上文不同，按实际做法记录：

- **文本选择存在 gpui-base 的窗口选区里**（第 2 条）：选区两端是 `(文件, 侧, 字节偏移)` 编码成的键，鼠标操作时解析一次，之后绘制和复制都只看键。映射的规则不变，换算后的键通过 gpui-base 新增的 `TextSelectionHandle::remap_content_keys` 写回。这一改动连同下面的 `set_first_visible_line` 存为 `patches/gpui-base-diff-editor.patch`。
- **内联断点拆成两个设置项**（第 7、8 条）：`set_inline_breakpoint(Some(900))` 固定设置，`useInlineViewWhenSpaceIsLimited` 单独由 `set_inline_when_narrow` 控制。原因是开关关掉时，宽度仍在断点内，菜单里「空间受限时使用内联视图」要继续出现，用户才能再打开；断点设为 `None` 会让这一项消失。
- **提交标签保留「切换并排/内联视图」**（第 6 条「清理」）：`SplitHorizontal`、`SplitVertical` 并非只有 diff 标签在用，提交标签的规格要求保留这个按钮，所以两个图标不删。这个按钮改为写 `diffEditor.renderSideBySide`，因为提交标签和 diff 标签共用一个 `DiffState`，直接改显示方式会和设置不一致。
- **打开文件的滚动位置**（第 5 条）：gpui-base 原有的滚动接口都要求已经排版。新增 `set_first_visible_line`，在下次排版时换算成滚动偏移，不移动光标、不抢焦点；文件还在读取时，位置由 `FileBuffer` 暂存，读完后应用。
- **`DiffFile::source` 改为公开**（第 9 条）：Whit 用它取得两侧原文，生成去空白的副本。
- **焦点留在改动列表**的做法：`open_tab` 照旧让文件获得焦点；来源是改动行时，打开后把焦点交还给改动列表。
