# Design

## Context

动机见 proposal.md，要求见 `specs/explorer/spec.md`。与实现相关的现状：

- `Explorer`（`src/workbench/explorer.rs`）保存读过的文件夹、展开状态和行列表，`rebuild` 从这些状态重新生成全部行。焦点行、选中行按路径保存，`target()` 给出命令作用的路径（合并行为当前段）。
- `read_dir` 会去掉 `.git`、`.DS_Store` 等条目，所以 `children` 不是文件夹的完整内容。
- `read_folders(folders, AfterRead::Reveal(path))` 已经能「后台读取，再选中并滚动到某一行」。
- `notices::with_buttons` 提供带按钮的通知；搜索框的错误提示（`search_panel.rs` 的 `search-error`）已有对应 VS Code `.monaco-inputbox-message` 的尺寸和颜色。
- 右键菜单 `explorer_menu` 从焦点行取目标，空白处没有菜单。

VS Code 1.117 的出处（`workbench.desktop.main.js` 里压缩后的名字）：新建流程 `ybo`，校验 `Ibo` 和 `W1`，输入框 `renderInputBox`（资源管理器渲染器 `TQ`），滚出取消和双击空白处在 `RW.createTree`，排序 `compare` 的 `default` 分支。

## Goals / Non-Goals

**Goals:**

- 「正在新建」只有一份状态，它存在就有输入行，清掉就没有，不靠前后状态对比去猜。
- 下一期的重命名能复用输入框、校验和提示。

**Non-Goals:**

- 不提前为重命名、删除做抽象，只把新建单独放一个文件。
- 不做通用的文件操作撤销。

## Decisions

### 1. 输入行由 `Explorer` 生成，输入框实体放在 `Repository`

- `Explorer` 增加 `new_entry: Option<NewEntry { folder, is_dir }>`。`push_rows` 走到 `folder` 时插入一行：文件夹插在最前，文件插在第一个文件之前。这等于 VS Code 用空名称参与排序的结果。`Row` 增加 `is_new`，这一行不进 `index`，因此不会成为焦点行、选中行或打字跳转的目标。
- 合并链的判定增加一条：`folder` 等于链上某一段时，链在这一段断开。对应 VS Code 的 `isIncompressible`（`instanceof NewExplorerItem`）和「多了一个子条目」。取消后重新 `rebuild`，自然恢复合并。
- 输入框实体、订阅、当前问题放在 `Repository.creating: Option<Creating>`。切换仓库时随 `Repository` 一起释放。两处状态只在 `start_creating` 和 `finish_creating` 里一起设置和清除。
- 没有选择把占位条目塞进 `children`：文件监听会随时用磁盘内容覆盖 `children`，占位条目会丢，要靠额外判断补回来。
- Zed 的做法：`crates/project_panel/src/project_panel.rs` 用 `edit_state` 加一个 `filename_editor`，在生成可见条目时插入占位条目（实现时核对字段名）。这里参考这个结构，重写。

### 2. 是否已存在，直接问磁盘

- 要回答的是「这个名称在磁盘上能不能用」，最精确的信号是磁盘本身。名称中没有斜杠时，对 `<目标文件夹>/<名称>` 做一次 `symlink_metadata`。
- 没有选择查 `children`：它缺少被隐藏的 `.git` 等条目，也可能比磁盘旧，还得自己处理大小写。文件系统会按自己的规则比较大小写。
- 名称中有斜杠时与 VS Code 一样不在输入时检查，交给创建时处理。
- 性能：每次输入最多一次 `lstat`，与文件夹大小无关，在界面线程执行。

### 3. 校验是纯函数，返回带级别的问题

`validate(name, exists) -> Option<Problem { severity, message }>`，顺序与 `Ibo` 一致，`exists` 由调用方传入，便于单测。Enter 和失焦都调用它，只看有没有错误级别的问题。

消息里的 `**名称**` 按 VS Code 的 `formatContent` 画成粗体：按 `**` 切成三段，用 `StyledText` 加粗中间一段，不引入 Markdown 渲染。名称超过 255 个字符时截断并加 `...`。

### 4. 确认、取消的四个信号

| 信号 | 来源 | 结果 |
|---|---|---|
| Enter | `InputEvent::PressEnter` | 有错误则显示错误并停留，否则创建 |
| Esc | 行上 `capture_action` 接 `Escape`（写法同 `settings_editor.rs`） | 取消 |
| 失焦 | `InputEvent::Blur` | 没有错误则创建，否则取消 |
| 滚出可见范围 | 文件树的滚轮事件之后，比较输入行的下标和 `explorer_scroll` 的可见范围 | 取消 |

- 都进入 `finish_creating(confirm)`，它先取走 `creating` 再做事。之后因输入框移除而来的失焦事件找不到状态，不会重复创建。这对应 VS Code 用 `once` 包住的回调。
- 可见范围不能用 `uniform_list` 回调收到的下标区间判断：列表测量行高时也会用第 0 行调用它。
- VS Code 确认或取消后总是聚焦文件树，失焦引起的也一样，照做；随后新文件的标签再把焦点拿走。
- 窗口失去激活时，VS Code 按失焦处理。gpui 此时也会发 `Blur`（窗口不激活时焦点路径为空），界面测试 `leaving_the_window_makes_a_named_entry` 覆盖。
- 点在不接收焦点的地方（如区域标题）时 gpui 不会移走焦点，网页里却会失焦，所以输入框另外监听 `on_mouse_down_out`，与失焦同样处理。

### 5. 创建

- 在后台执行：文件先 `create_dir_all(父文件夹)`，再以 `create_new(true)` 打开；文件夹用 `create_dir_all`。`create_new` 由系统保证不覆盖已有文件，不存在先检查再创建的空档。
- 成功后调用 `read_folders`，重读目标文件夹到新条目之间的每一层，`AfterRead::Reveal` 负责展开和选中。文件再用 `open_tab(…, OpenAs::Open)` 打开。不等文件监听；监听稍后到来的批次会重读同样的文件夹，结果相同，git 状态的颜色由它触发刷新。
- 失败时弹 `Notification::error` 和「重试」按钮，重试直接用同一组参数再执行创建。
- 错误文字：文件已存在用 `fileService#fileExists`，写文件失败用 `err.write`，中间路径是文件用 `mkdirExistsError`，其它显示系统给出的原因。

### 6. 空白处

- 文件树容器处理空白处的单击、双击和右键。行的 `on_click` 停止冒泡，行的右键菜单组件本身也停止冒泡，因此容器收到的就是空白处的事件。容器获得焦点后，gpui 会把空格和 Enter 当成一次「键盘点击」，所以只处理鼠标点击。
- `explorer_menu` 改为从「目标」生成：有焦点行取焦点行，没有则取根目录（`is_dir = true`，路径为空）。右键时文件树容器在捕获阶段先清除焦点行，指针下有行时行的捕获处理再把焦点设回它；结果与 VS Code 列表 `onContextMenu` 的 `setFocus(指针下的行或空)` 一致，菜单生成时读到的就是正确的目标。
- 根目录的「在文件夹中查找...」等命令接受空的相对路径；「复制相对路径」得到空文本，与 VS Code 相同。
- 列表末尾的 22 像素空白用 `uniform_list` 的下内边距，对应 VS Code 的 `paddingBottom: ITEM_HEIGHT`。`explorer_page` 的翻页计算要一起核对。

### 7. 样式

- 输入框高 20 像素、内边距 0，外框 22 像素、4 像素圆角，一直延伸到文件树右边缘，焦点边框 `focusBorder`；图标 16 像素，与名称的间距同普通行。
- 提示：字号 12、行高 17、内边距 4.8 像素、上移 1 像素。用浮层画，不占行高。警告色用 VS Code 暗色默认值：边框 `#B89500`，背景 `#352A05`。
- 其它行不变淡。VS Code 的样式表里有输入时把其它行变为 30% 不透明度的规则，但选择器要求两层嵌套的 `.explorer-folders-view`，而 1.117 的代码只创建一层，规则不生效。
- 以上已用隔离的 VS Code 1.117 实例核对（`target/vsc/create.mjs`）：输入框 262×22、输入区 260×20、内边距 0、背景 `#3C3C3C`、4 像素圆角；提示与输入框同宽、上移 1 像素、直角，内边距 4.8、字号 12、行高 17，名称为粗体；其它行不透明度为 1；新文件夹的输入行带折叠箭头。

## Risks / Trade-offs

- [点击别处就会创建文件，用户可能没料到] → 与 VS Code 一致；名称为空时只取消。
- [点击编辑器使输入框失焦后，焦点回到文件树，要再点一次编辑器] → 已在 VS Code 实测：名称有错误（取消）时焦点确实回到文件树；名称合法时文件被创建并打开，焦点在编辑器。Whit 两种情况相同。
- [输入期间目标文件夹被外部删除] → 重读后目标文件夹不在树中，输入行消失；此时按取消处理，避免留下看不见的状态。
- [网络磁盘上每次输入的 `lstat` 可能变慢] → 只有一次调用；VS Code 查内存里的树，代价是可能过时。
