## Why

对照本机 VS Code 1.117（`workbench.desktop.main.js`/`.css` 里的 explorer 视图、`WorkbenchObjectTree` 的键盘处理、`explorer.compactFolders` 等默认设置）核对后，Whit 的资源管理器有几处每天都会碰到的差异：

- 方向键直接改变选中，打开的标签跟着变；VS Code 只移动焦点框，空格或单击才选中。
- 没有右键菜单，不能比较两个文件，也不能复制路径。
- 深层的单子文件夹（如 `src/main/java`）要一层层点开；不能直接打字跳到某个文件。
- 参考线、标题行按钮、定位当前文件的规则都和 VS Code 不同。

本提案原是 `workbench-shell-parity` 的资源管理器部分。两块几乎不共用代码，用户决定拆开，可以分开实现和归档。

## What Changes

- **资源管理器的键盘与焦点**
  - 焦点和选中分开：方向键只移动焦点框，选中背景留在原行；空格、⌘↓、单击才改变选中。
  - 新增：空格展开或折叠文件夹、Home/End、PageUp/PageDown、⌘↑ 折叠、⌘← 全部折叠、Esc 清除选择、⌃N/⌃P。
  - 打字跳转：直接输入文件名，焦点跳到匹配的行；停顿 0.8 秒后重新开始。
- **紧凑文件夹**（`explorer.compactFolders` 默认 `true`）：只有一个子文件夹的文件夹链合成一行，如 `src/main/java`；可以点击其中一段，←→ 在段之间移动。
- **资源管理器右键菜单**：在 Finder 中显示 ⌥⌘R、选择以进行比较、与已选项目进行比较、复制路径 ⌥⌘C、复制相对路径 ⌥⇧⌘C。比较结果在新的「比较标签」里用 diff 显示。
- **其它细节**
  - 标题行按钮：新增「刷新资源管理器」。按钮在鼠标位于整个区域内或焦点在区域内时显示，区域折叠时不显示。
  - 自动定位当前文件：不在可见范围时滚到中间。不再因 `.gitignore` 跳过定位，只跳过 `node_modules`、`bower_components`（`explorer.autoRevealExclude` 默认值）。
  - 缩进参考线：焦点或选中行所在层级的参考线常亮，其余层级在悬停时以较淡的颜色显示。

## 不做的事

- **资源管理器展开状态的恢复**（VS Code 的 `workbench.explorer.treeViewState`）：恢复窗口后只按「定位当前文件」展开当前文件所在的文件夹。
- **资源管理器多选**（⌘/⇧+点击），以及依赖它的「将已选项进行比较」。
- **新建、重命名、删除、剪切、复制、粘贴文件**：排在下一期（`openspec/config.yaml` 已写明）。
- **「在侧边打开」**（需要拆分编辑器）、「在集成终端中打开」（没有内置终端）、「打开方式…」、「在文件夹中查找…」。
- **把这些行为做成设置项**：`explorer.compactFolders`、`explorer.autoRevealExclude`、`workbench.list.typeNavigationMode`、`workbench.tree.renderIndentGuides` 等。本次只实现 VS Code 的默认值。
- 比较标签里 diff 的导航和视图状态：归 `diff-editor-parity`。

## 已定的取舍

- **资源管理器里的 Enter**：VS Code 在 mac 上把 Enter 绑给「重命名」，Whit 下一期才有重命名，本提案让 Enter 暂时不做任何事。这是在 Whit 能力范围内离 VS Code 最近的做法：先让 Enter 打开文件会养成 VS Code 里没有的习惯。
- **文案**：按 `ui-text` 的基准（VS Code 1.117 + 中文包 1.110.2026050117），「在 Finder 中显示」来自本体 `fileActions.contribution#revealInMac`。

## Capabilities

### New Capabilities

（无）

### Modified Capabilities

- `explorer`：
  - 「资源管理器的结构」：标题行按钮的显示条件，新增「刷新资源管理器」，参考线规则移到新要求。
  - 「按需加载」：读取文件夹时顺带读取单子文件夹链。
  - 「单击、双击与键盘」：焦点与选中分开，按键移到新要求「资源管理器的键盘操作」。
  - 「定位当前文件」：滚到中间，改按 `autoRevealExclude` 默认值排除。
  - 新增「资源管理器的键盘操作」「紧凑文件夹」「紧凑行中的当前段」「打字跳转」「缩进参考线」「资源管理器的右键菜单」「比较文件」「复制路径与 在 Finder 中显示」八条要求。
- `file-editor`：「多标签」：新增一种标签「比较标签」。

## Impact

- 代码：
  - `src/workbench/explorer.rs`、`explorer_panel.rs`：焦点与选中、紧凑文件夹、打字跳转、右键菜单、参考线、定位。
  - `src/workbench/editor_group.rs`（`TabKey::Compare`）、`src/workbench.rs`（比较标签）、`src/git/read.rs`（`git::compare`，执行 `git diff --no-index`）。
- 依赖：无新增依赖。比较用本机 `git diff --no-index`，与其它 diff 走同一个解析器。
- 与其它提案的关系：
  - 归档顺序：`editor-tabs-parity` → `workbench-shell-parity` → 本提案。`file-editor`「多标签」、`explorer`「单击、双击与键盘」的 MODIFIED 以 `editor-tabs-parity` 的版本为底稿（含解决保存冲突标签、固定标签、`workbench.editor.enablePreview`）。
  - `explorer`「活动栏与侧栏视图」留在 `workbench-shell-parity`。
- 测试：
  - `src/workbench/tests/explorer.rs` 新增和改写用例；焦点与选中分开后，「按 ↓ 后打开的标签变了」之类的旧断言要按新规格改写。
  - `tests/visual.rs` 补紧凑文件夹、参考线、右键菜单的截图场景。
