## Why

对照本机 VS Code 1.117 的 diff 编辑器（`workbench.desktop.main.js` 里的 `DiffEditorWidget`、`TextDiffEditor`、`compareEditor.*` 命令，以及 git 扩展的 `openFile`）逐项核对后，Whit 的 diff 标签有几处每次看改动都会碰到的差异：

- 打开 diff 后停在第 1 行。VS Code 跳到第一处改动并居中。
- 所有 diff 标签共用一个视图。切到别的标签再切回，或者后台刷新让文件内容变了，滚动、展开和选区都回到初始状态。VS Code 每个标签各自记住，内容变了也原地更新。
- 「打开文件」总是从第 1 行开始。VS Code 带上 diff 里的光标和可见区域。
- 上一个 / 下一个更改以视口顶行为基准，把目标滚到顶部，也没有快捷键。VS Code 以光标为基准、把目标居中，绑定 ⌥F5 / ⇧⌥F5。
- 标题栏按钮、窄窗口自动改内联、空白差异和折叠未更改区域的开关，都和 VS Code 不一样。

用户已决定把这些全部改成 VS Code 的行为，这是 7 份对齐提案中的第 2 份。

## What Changes

- **打开时的位置**
  - diff 标签第一次显示时（新打开、预览被替换、关闭后重开），跳到第一处改动，光标放在那里，改动块在视口中居中。
  - 没有改动的 diff（例如暂存后两侧相同）停在顶部。
- **每个 diff 标签各自的视图状态**
  - 每个 diff 标签记住滚动位置、光标、展开的折叠区和选中的行。切回时恢复。
  - 标签关闭后丢弃这些状态，与 VS Code 相同（diff 编辑器不保留已关闭编辑器的视图状态）。
  - 当前标签的内容变化时（后台刷新、暂存、切换空白设置），diff 原地更新：视口顶部那一行保持在顶部，光标和选中的文字跟着代码移动，不回到开头。
- **上一个更改 / 下一个更改**
  - 新增快捷键：⌥F5（下一个）、⇧⌥F5（上一个）。当前标签是 diff 时，无论焦点在哪里都生效。
  - 以右侧（修改后）的光标行为基准。目标改动块居中显示，光标移到块的第一行。到头后回绕。
  - diff 没有改动时，两个按钮禁用。
  - 按钮文字是 VS Code 的「上一个更改」「下一个更改」（`vscode-strings-parity` 已改正），提示里带快捷键。
- **打开文件**
  - 从 diff 标签打开文件时，文件标签里的光标、选区和第一可见行与 diff 右侧相同。
  - 从改动行的按钮或右键菜单打开时，焦点留在改动列表；从标题栏打开时，焦点进入文件。
- **标题栏**（**BREAKING**，改现行规格）
  - 按 VS Code 的顺序：打开文件、上一个更改、下一个更改、显示前导/尾随空格差异、切换折叠未更改的区域、「…」。
  - 后两个开关按钮在打开状态时带高亮背景。
  - 去掉现在的「切换并排/内联视图」图标按钮。「内联视图」改为「…」菜单里的勾选项；编辑区窄于 900 像素时，菜单里另有「空间受限时使用内联视图」。
  - 「…」菜单还有 VS Code 的 `2_git` 组：「更改」组的 diff 上是「暂存更改」，「暂存的更改」组的 diff 上是「取消暂存更改」，作用于整个文件。
- **窄宽度自动内联**：diff 宽度不超过 900 像素时自动改为内联，变宽后恢复并排。
- **前导/尾随空白**：打开「忽略」后，只差行首或行尾空白的行算作未改动，两侧各自显示自己的原文。
- **未改动区域**（规格改为与现有代码、VS Code 一致）
  - 默认显示整个文件。
  - 打开「折叠未更改的区域」后才折叠：改动上下各留 3 行，至少 3 行才折叠，每次展开 20 行。
- **四个新设置**，写入 `settings.json` 并出现在设置页「文本编辑器 > 差异编辑器」下：
  - `diffEditor.renderSideBySide`：默认 `true`。
  - `diffEditor.useInlineViewWhenSpaceIsLimited`：默认 `true`。
  - `diffEditor.hideUnchangedRegions.enabled`：默认 `false`。
  - `diffEditor.ignoreTrimWhitespace`：默认 `false`。**与 VS Code 不同**：VS Code 出厂默认是 `true`，这里取用户本人 VS Code 的配置，也是 Whit 现在的行为。
  - 标题栏和「…」菜单里的开关就是改这些设置，与 VS Code 一样。

## 不做的事

- 「…」菜单里 diff 以外的部分：关闭全部、关闭已保存、保持编辑器打开等，以及文件标签上的「…」。这些在 `editor-tabs-parity` 里做。本次只放 VS Code `1_diff` 组的两项。
- 「…」菜单 `2_git` 组里按选中范围的三项：暂存所选范围、取消暂存所选范围、还原所选范围（按行暂存不做）。整个文件的「暂存更改」「取消暂存更改」要做。
- 「显示移动的代码块」（`diffEditor.experimental.showMoves`）。git 不提供移动检测。
- 「交换左右两侧」。VS Code 在 git diff 上也不显示（左侧只读）。
- 可访问差异查看器（F7 / ⇧F7），diff 里的还原箭头和装订线菜单（`renderMarginRevertIcon`、`renderGutterMenu`）。
- 数值设置：`diffEditor.renderSideBySideInlineBreakpoint`（固定 900）、`diffEditor.hideUnchangedRegions.contextLineCount` / `minimumLineCount` / `revealLineCount`（固定 3 / 3 / 20）。设置页没有数字输入框，本次固定为 VS Code 的默认值。
- 拖动调整左右两栏比例，diff 自动换行（`diffEditor.wordWrap`），`diffEditor.diffAlgorithm`、`maxComputationTime`、`maxFileSize`。
- 折叠条的外观，以及折叠区里显示的符号大纲。折叠条保持现在的样子。
- 菜单栏里的「转到 → 下一个更改」等菜单项，归 `workbench-shell-parity`。
- 普通文件编辑器里的 ⌥F5（VS Code 用它跳到行内改动标记）。Whit 的文件编辑器没有行内改动标记。
- 视图状态跨重启保存（属于 `workbench-shell-parity` 的恢复窗口），以及文件标签的视图状态。
- 关闭后重新打开的 diff 标签恢复上次位置。VS Code 也不恢复，而是跳到第一处改动。

## Capabilities

### New Capabilities

（无）

### Modified Capabilities

- `worktree-diff`：
  - 「左右对照展示」：左右对照只是默认，显示方式改由「并排与内联」决定。
  - 「未改动行的折叠与展开」：默认显示整个文件，打开设置后才按 VS Code 的参数折叠（规格改为与现有代码一致）。
  - 新增「并排与内联」「内容变化时原地更新」「diff 的打开位置与视图状态」「上一个更改与下一个更改」「前导与尾随空白」「diff 标签的标题栏按钮」「diff 标签的更多操作菜单」。
  - 「刷新」不改：`scm-vscode-parity` 版本里「内容有变化：显示新内容」与新增的「内容变化时原地更新」不冲突，后者只补充显示的位置。
- `file-editor`：
  - 新增「打开文件时的键盘焦点」「打开文件时带上位置」。「从源代码管理打开文件」本身不改。
- `workbench-layout`：
  - 「编辑区」：diff 标签的标题栏按钮改为 VS Code 的五个按钮加「更多操作...」。
- `settings`：
  - 「设置项」：指向新增的「diff 编辑器设置」，并说明默认值与 VS Code 不同的情况怎么取。
  - 新增「diff 编辑器设置」：四个 `diffEditor.*` 设置，注明 `diffEditor.ignoreTrimWhitespace` 的默认值与 VS Code 不同。
- `settings-editor`：
  - 「页面结构」：目录新增「文本编辑器 > 差异编辑器」，排在最前。
  - 「设置项的显示」：新增四个设置项。

## Impact

- **依赖 `scm-vscode-parity` 先归档**。本提案没有 MODIFIED 它改过的要求，但新增的要求建立在它引入的行为上：
  - diff 标签不再随操作关闭（「同一个标签、内容变了」才成立）。
  - 文件离开分组后，合成「只有上下文行」的 patch（没有改动的 diff）。
  - 改动列表的右键菜单、键盘焦点，以及 git 版本标签（「打开文件」的焦点和带位置规则都提到它们）。
- **与在途的 `git-blame` 有重叠**。两者都改了 `settings`「设置项」、`settings-editor`「设置项的显示」和 `workbench-layout`「编辑区」。后归档的一方，要以先归档的结果为底稿重写这三个 MODIFIED 块。`git-blame` 的提交标签也用共用的 `DiffState`，本提案按标签记视图状态的做法同样适用于它；提交标签第一次显示时仍按它自己的规格滚到发起的文件。
- **与 `settings-editor-parity` 的关系**：它要改设置页的目录和搜索。本提案在目录里加了一个分类，后做的一方以先归档的结果为底稿。
- 代码：
  - `src/workbench.rs`：`Repository` 按 `TabKey` 保存 diff 视图状态；`show_active_diff` 区分「换了标签」和「同一标签内容变了」；读取忽略空白的 patch；应用 diff 设置。
  - `src/workbench/editor.rs`：标题栏按钮、开关的高亮、「…」菜单；`open_changed_file` 带位置和焦点参数。
  - `src/workbench/scm_panel.rs`：行上的「打开文件」不抢焦点。
  - `src/git/read.rs`（或新文件）：用 `git diff --no-index` 生成忽略前导/尾随空白的 patch。
  - `src/settings.rs`、`src/workbench/settings_editor.rs`：四个设置和新的目录分类。
  - `src/lib.rs`：⌥F5 / ⇧⌥F5 的 action 和快捷键。
  - `src/codicons.rs`、`assets/codicons/icons`：新增 `map`、`whitespace`；去掉不再使用的 `split-horizontal`、`split-vertical`。
- 组件库：
  - `vendor/gpui-component/src/diff/`：视图状态的保存与恢复、以光标为基准的跳转和居中、内联断点、由两侧原文组装的 diff 文件。
  - 新增 `patches/gpui-component-diff-view-state.patch`，必要时更新 `patches/gpui-component-modification-notices.patch`，并在 README 的「Bundled gpui-component patches」里补一条。
- 测试：
  - `src/workbench/tests.rs` 的 `toggling_inline_keeps_the_file` 要改（按钮移进菜单，改为写设置）。`changes_to_other_files_leave_the_shown_diff_alone` 的最后一段断言要改，因为内容变化后选中的行不再清空。
  - 新增无头界面测试：打开位置、标签间切换、原地更新、跳转、打开文件带位置、设置开关。
  - vendor diff 组件单测：视图状态往返、跳转基准与回绕、居中计算、断点切换、两侧原文组装。
  - `tests/visual.rs` 新增截图：打开后居中、标题栏开关的高亮、窄窗口内联、折叠未更改区域。
