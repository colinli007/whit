# explorer Specification

## Purpose

按 VS Code 资源管理器的样式和交互，在侧栏以树形列出仓库里的文件和文件夹，并标出 git 状态，让用户可以浏览项目、打开任意文件查看或编辑。

## Requirements

### Requirement: 活动栏与侧栏视图

打开仓库后，窗口 SHALL 显示 VS Code 的活动栏，其中从上到下有「资源管理器」「搜索」和「源代码管理」三个图标。点击图标 SHALL 把侧栏切换到对应视图；侧栏隐藏时（见 `workbench-layout` 的「侧栏的显示与隐藏」）SHALL 先显示侧栏。活动栏位于 `default` 位置时，点击当前视图的图标 SHALL 隐藏侧栏，侧栏隐藏时点击它则重新显示（VS Code `workbench.activityBar.iconClickBehavior` 的默认值 `"toggle"`）；其它位置的图标在侧栏里，点击当前视图的图标不做任何事。「源代码管理」图标 SHALL 在有改动时显示改动文件总数的徽标。图标的悬停提示 SHALL 带快捷键：「资源管理器 (⇧⌘E)」「搜索 (⇧⌘F)」「源代码管理 (⌃⇧G)」。打开仓库后侧栏默认显示源代码管理，之后按 `workbench-layout` 的「恢复文件夹的工作状态」恢复。未打开仓库（欢迎页）时，SHALL 不显示活动栏。

活动栏的形态由设置 `workbench.activityBar.location` 决定，取值和外观与 VS Code 1.117 相同：

- **`default`**（默认）：
  - 位置：在侧栏左侧竖排，宽 48 像素，图标 24 像素。
  - 当前视图：图标高亮，并在左边缘显示一条 2 像素的竖线。侧栏隐藏时不标出当前视图。
  - 「管理」齿轮：在活动栏最底部，点击后弹出菜单，菜单中有「设置」（见 `settings-editor` 的「打开设置」）。
- **`top`**：
  - 位置：图标横排在侧栏的标题行（高 35 像素）里，图标 16 像素，取代原来的视图标题文字（「EXPLORER」「搜索」「SOURCE CONTROL」）。视图自己的标题栏按钮仍在标题行右侧。
  - 当前视图：图标高亮，下方有一条 1 像素的横线。
  - 不显示「管理」齿轮。
- **`bottom`**：
  - 位置：侧栏标题行照常显示视图标题；图标横排在侧栏底部单独的一行（高 35 像素），图标 16 像素。
  - 当前视图：图标高亮，上方有一条 1 像素的横线。
  - 不显示「管理」齿轮。
- **`hidden`**：
  - 不显示活动栏，侧栏标题行照常显示视图标题。
  - 只能用下面的快捷键或「查看」菜单切换视图。

无论活动栏在哪个位置，系统 SHALL 都提供以下两种方式切换侧栏视图，侧栏隐藏时先显示侧栏：

- 快捷键：⇧⌘E 切换到资源管理器并聚焦文件树，⇧⌘F 切换到搜索并聚焦搜索框（见 `search` 的「打开搜索视图」），⌃⇧G 切换到源代码管理并聚焦提交信息输入框。
- 菜单：「查看」菜单中的「资源管理器」「搜索」和「源代码管理」。

未打开仓库时，这两种方式不起作用。

#### Scenario: 切换到资源管理器

- **WHEN** 用户打开仓库后点击活动栏的「资源管理器」图标
- **THEN** 侧栏显示资源管理器，「资源管理器」图标高亮，「源代码管理」图标恢复为普通样式

#### Scenario: 改动数量徽标

- **WHEN** 仓库有 3 个改动文件，侧栏正在显示资源管理器
- **THEN** 「源代码管理」图标右下角显示徽标 `3`

#### Scenario: 欢迎页没有活动栏

- **WHEN** 未打开任何仓库
- **THEN** 窗口不显示活动栏

#### Scenario: 活动栏在顶部

- **WHEN** 设置 `workbench.activityBar.location` 为 `top`，侧栏显示源代码管理
- **THEN** 窗口左侧没有竖排的活动栏，侧栏标题行左侧是横排的三个图标，「源代码管理」图标下方有横线，标题行右侧仍是「提交」「刷新」「…」按钮，不显示「SOURCE CONTROL」文字

#### Scenario: 活动栏在底部

- **WHEN** 设置为 `bottom`
- **THEN** 侧栏标题行显示视图标题，三个图标横排在侧栏最底部

#### Scenario: 隐藏活动栏后用快捷键切换

- **WHEN** 设置为 `hidden`，侧栏显示源代码管理，用户按 ⇧⌘E
- **THEN** 侧栏切换到资源管理器，焦点在文件树上

#### Scenario: 管理齿轮

- **WHEN** 活动栏位置为 `default`，用户点击活动栏底部的齿轮
- **THEN** 弹出菜单，其中有「设置」；点击后打开设置页面

#### Scenario: 点击当前视图的图标收起侧栏

- **WHEN** 活动栏位置为 `default`，侧栏显示源代码管理，用户点击「源代码管理」图标
- **THEN** 侧栏隐藏；再点一次，侧栏重新显示源代码管理

#### Scenario: 侧栏隐藏时点击另一个图标

- **WHEN** 侧栏隐藏，之前显示的是源代码管理，用户点击「资源管理器」图标
- **THEN** 侧栏显示资源管理器

#### Scenario: 顶部活动栏点击当前图标

- **WHEN** 活动栏位置为 `top`，侧栏显示资源管理器，用户点击标题行里的「资源管理器」图标
- **THEN** 侧栏保持显示，没有变化

#### Scenario: 切换到搜索

- **WHEN** 侧栏显示源代码管理，用户点击活动栏的「搜索」图标
- **THEN** 侧栏显示搜索视图，「搜索」图标高亮，光标在搜索框中

### Requirement: 资源管理器的结构

资源管理器自上而下 SHALL 包含：标题行（文字「EXPLORER」），以及以仓库文件夹名（大写）为标题的可折叠区域。区域内以树形列出仓库根目录的内容。每行高 22 像素，依次显示：每层 8 像素的缩进，以及层级参考线（见「缩进参考线」）、文件夹的展开/折叠箭头、图标、名称。文件图标与源代码管理侧栏使用同一套图标。

区域标题右侧 SHALL 有两个按钮，依次为「刷新资源管理器」和「在资源管理器中折叠文件夹」。按钮 SHALL 在鼠标位于整个区域（标题和文件树）内、或键盘焦点在区域内时显示，区域折叠时不显示（VS Code `.pane:hover>.pane-header.expanded>.actions`）。「刷新资源管理器」SHALL 重新读取所有展开的文件夹；「在资源管理器中折叠文件夹」SHALL 折叠所有已展开的文件夹。

#### Scenario: 根目录内容

- **WHEN** 仓库根目录有 `src/`、`Cargo.toml`、`README.md`
- **THEN** 区域标题是仓库文件夹名的大写形式，下面依次是 `src`（带折叠箭头）、`Cargo.toml`、`README.md`

#### Scenario: 全部折叠

- **WHEN** `src` 和 `src/git` 都已展开，用户点击「在资源管理器中折叠文件夹」
- **THEN** 树中只剩根目录下的条目，所有文件夹都处于折叠状态

#### Scenario: 鼠标在文件树上时显示按钮

- **WHEN** 鼠标停在文件树的某一行上（不在区域标题上）
- **THEN** 区域标题右侧显示「刷新资源管理器」和「在资源管理器中折叠文件夹」按钮；鼠标移出侧栏且焦点不在资源管理器时，按钮消失

#### Scenario: 折叠的区域不显示按钮

- **WHEN** 区域已折叠，鼠标停在区域标题上
- **THEN** 标题右侧不显示按钮

#### Scenario: 刷新资源管理器

- **WHEN** `src` 已展开，文件监听漏掉了终端里新建的 `src/new.rs`，用户点击「刷新资源管理器」
- **THEN** `src/new.rs` 出现在树中，展开状态和选中行不变

### Requirement: 条目的排列与排除

每个文件夹内 SHALL 先列文件夹、再列文件，各自按名称的自然顺序排列（不区分大小写，名称中的数字按数值比较，如 `file2` 排在 `file10` 前面）。以 `.` 开头的隐藏文件 SHALL 照常显示。以下条目 SHALL 永不显示（VS Code `files.exclude` 的默认值）：`.git`、`.svn`、`.hg`、`CVS`、`.DS_Store`、`Thumbs.db`。被 `.gitignore` 等规则忽略的条目 SHALL 照常显示，但名称使用较暗的颜色（VS Code 的 `gitDecoration.ignoredResourceForeground`，`#8C8C8C`）。

#### Scenario: 自然排序

- **WHEN** 文件夹中有 `b.rs`、`A.rs`、`file10.txt`、`file2.txt` 和文件夹 `z/`
- **THEN** 显示顺序为 `z`、`A.rs`、`b.rs`、`file2.txt`、`file10.txt`

#### Scenario: 被忽略的目录

- **WHEN** `.gitignore` 中有 `target/`
- **THEN** 根目录下的 `target` 以较暗的颜色显示，可以展开，展开后其中的条目同样较暗

#### Scenario: .git 不显示

- **WHEN** 用户查看仓库根目录
- **THEN** 列表中没有 `.git`

### Requirement: 按需加载

资源管理器 SHALL 只在文件夹被展开时才读取它的直接子条目，不预先遍历整棵目录树。唯一的例外是单子文件夹链：读取一个文件夹时，如果它只有一个子条目且是文件夹，SHALL 顺带读取那个子文件夹，依此类推，直到遇到不止一个子条目或子条目不是文件夹为止（VS Code 的 `resolveSingleChildDescendants`），供「紧凑文件夹」使用。展开一个含大量条目的文件夹（如 `node_modules`）时，界面 SHALL 保持可操作，列表 SHALL 只渲染可见的行。文件夹无法读取时（例如没有权限），SHALL 将其显示为空。

#### Scenario: 展开大目录

- **WHEN** 用户展开一个包含 5000 个子条目的文件夹
- **THEN** 子条目出现，滚动列表时保持流畅，期间界面没有卡住

#### Scenario: 打开仓库不遍历全树

- **WHEN** 用户打开一个 `target/` 下有几十万个文件的仓库
- **THEN** 资源管理器立即显示根目录内容，打开过程不会因为 `target/` 变慢

#### Scenario: 顺带读取单子文件夹链

- **WHEN** `src` 下只有 `main`，`main` 下只有 `java`，`java` 下有 20 个文件，用户展开 `src`
- **THEN** 一次展开即可看到 `java` 下的 20 个文件，`java` 下的子文件夹不会被读取

### Requirement: git 状态着色

资源管理器中的文件 SHALL 按 git 状态给名称着色，并在行的右侧显示状态字母，颜色和字母与源代码管理侧栏一致（M 修改、A 新增、D 删除、U 未跟踪、! 冲突等）。同一文件既有暂存又有未暂存改动时，SHALL 按未暂存的状态显示。文件夹 SHALL 取其子树中优先级最高的状态着色（冲突 > 未跟踪 > 删除 > 修改 > 新增），并在右侧显示一个同色圆点而不是字母。git 状态变化后，着色 SHALL 随之更新。

#### Scenario: 修改的文件

- **WHEN** `src/main.rs` 已修改未暂存，`src` 已展开
- **THEN** `main.rs` 的名称为黄色，右侧显示黄色的 `M`；`src` 的名称为黄色，右侧有一个黄色圆点

#### Scenario: 文件夹取最高优先级

- **WHEN** `src/` 下一个文件已修改，另一个文件未跟踪
- **THEN** `src` 按未跟踪的颜色显示

### Requirement: 单击、双击与键盘

资源管理器 SHALL 区分焦点行和选中行（VS Code 的文件树不开启 `selectionNavigation`）。焦点行在文件树有键盘焦点时以 1 像素的 `list.focusOutline` 边框标出；选中行以选中背景标出，文件树有焦点时为 `list.activeSelectionBackground`，否则为 `list.inactiveSelectionBackground`。

在资源管理器中：
- 单击文件夹 SHALL 把它设为焦点行和选中行，并展开或折叠它。
- 单击文件 SHALL 把它设为焦点行和选中行，并以预览方式打开（见 `file-editor` 的「预览标签」）：`workbench.editor.enablePreview` 为 `true` 时得到预览标签，为 `false`（默认）时得到普通标签。两种情况下键盘焦点都留在资源管理器。
- 双击文件 SHALL 以普通标签打开它，并把键盘焦点移到编辑器。

资源管理器获得焦点时的按键见「资源管理器的键盘操作」。

#### Scenario: 单击文件

- **WHEN** 设置为默认值，用户单击 `README.md`
- **THEN** 编辑区出现标题为正常字体的 `README.md` 标签，`README.md` 行处于选中状态，键盘焦点仍在资源管理器

#### Scenario: 开启预览时单击文件

- **WHEN** `workbench.editor.enablePreview` 为 `true`，用户单击 `README.md`
- **THEN** 编辑区出现标题为斜体的 `README.md` 标签，键盘焦点仍在资源管理器

#### Scenario: 双击文件

- **WHEN** 用户双击 `Cargo.toml`
- **THEN** 编辑区出现标题为正常字体的 `Cargo.toml` 标签，光标在编辑器中闪烁，可以直接输入

#### Scenario: 键盘折叠

- **WHEN** 焦点行是已展开文件夹 `src` 中的 `main.rs`，用户按 ←
- **THEN** 焦点行移到 `src`；再按一次 ←，`src` 折叠

### Requirement: 定位当前文件

当前标签切换为某个文件标签或 diff 标签时，资源管理器 SHALL 展开该文件的所有上级文件夹，把该文件所在的行设为焦点行和选中行；该行不在可见范围内时，SHALL 把它滚动到列表的垂直中间，已经可见时不滚动（VS Code 的 `explorer.autoReveal` 与 `reveal(item, 0.5)`）。路径中任一段是 `node_modules` 或 `bower_components` 的文件 SHALL 不定位，也不改变焦点和选中（VS Code `explorer.autoRevealExclude` 的默认值）。被 `.gitignore` 忽略的文件 SHALL 照常定位。

#### Scenario: 从源代码管理打开后定位

- **WHEN** 用户在源代码管理中点击 `src/git/read.rs` 打开 diff，再切换到资源管理器
- **THEN** `src` 和 `src/git` 已展开，`read.rs` 处于选中状态且可见

#### Scenario: 滚动到中间

- **WHEN** 资源管理器有 200 行，当前只显示前 30 行，用户切换到第 150 行文件的标签
- **THEN** 该文件的行出现在资源管理器可见区域的中间附近

#### Scenario: 被忽略的文件照常定位

- **WHEN** `target/` 被 `.gitignore` 忽略且已折叠，用户打开 `target/debug/build.log` 的标签
- **THEN** `target` 和 `target/debug` 展开，`build.log` 被选中

#### Scenario: node_modules 不定位

- **WHEN** 用户打开 `node_modules/lodash/index.js` 的标签
- **THEN** 资源管理器不展开 `node_modules`，选中行保持不变

### Requirement: 资源管理器的键盘操作

资源管理器有焦点时，按键 SHALL 如下（与 VS Code 的 `list.*` 命令一致；合并行上的 ←、→、Home、End 另见「紧凑行中的当前段」）：
- 只移动焦点、不改变选中：↑ / ↓（及 ⌃P / ⌃N）、Home / End、PageUp / PageDown；→ 展开焦点文件夹，已展开时移到第一个子条目；← 或 ⌘↑ 折叠焦点文件夹，已折叠或是文件时移到父文件夹；⌘← 折叠全部文件夹。
- 空格：焦点是文件夹时展开或折叠它；是文件时把它设为选中行并以预览方式打开（规则同单击），焦点留在资源管理器。
- ⌘↓：焦点是文件时，以普通标签打开并聚焦编辑器；是文件夹时把它设为选中行并展开或折叠。
- Esc：清除选中行和焦点行。
- Enter：不做任何事（VS Code 在 macOS 上把 Enter 绑给「重命名」，Whit 尚未提供重命名）。

#### Scenario: 方向键不改变选中

- **WHEN** `README.md` 是选中行，文件树有焦点，用户按两次 ↓
- **THEN** 焦点框移到下面第二行，选中背景仍在 `README.md` 上，编辑区的标签不变

#### Scenario: 空格展开文件夹

- **WHEN** 焦点行是已折叠的 `src`，用户按空格
- **THEN** `src` 展开，选中行不变；再按空格，`src` 折叠

#### Scenario: 空格打开文件

- **WHEN** 焦点行是 `Cargo.toml`，用户按空格
- **THEN** `Cargo.toml` 成为选中行，以预览方式打开（默认设置下是普通标签），焦点仍在文件树

#### Scenario: Esc 清除选择

- **WHEN** `README.md` 是选中行和焦点行，用户按 Esc
- **THEN** 没有选中背景和焦点框；再按 ↓，焦点框出现在第一行

#### Scenario: Home 与 End

- **WHEN** 焦点在列表中间，用户按 End，再按 Home
- **THEN** 焦点框先移到最后一行并滚动到可见，再移到第一行

#### Scenario: 全部折叠的快捷键

- **WHEN** `src` 和 `src/git` 已展开，焦点在 `src/git/mod.rs`，用户按 ⌘←
- **THEN** 所有文件夹折叠

#### Scenario: Enter 不打开文件

- **WHEN** 焦点行是 `Cargo.toml`，用户按 Enter
- **THEN** 没有标签打开，焦点和选中不变

### Requirement: 紧凑文件夹

当一个文件夹只有一个子条目且该子条目是文件夹，而且这两层的内容都已读取时，资源管理器 SHALL 把它们合成一行（VS Code `explorer.compactFolders` 默认开启），可以连续合并多层，如 `src/main/java`。根目录的直接子条目不会并入根，文件不会被合并。合并行的各段以较淡的 `/` 分隔；行的图标、箭头、展开状态、git 着色和状态都取最后一段文件夹。展开合并行时，链上所有文件夹一并展开；折叠时折叠最后一段。链中某个文件夹多出子条目后，合并行 SHALL 拆开。

#### Scenario: 合并单子文件夹链

- **WHEN** `src` 下只有 `main`，`main` 下只有 `java`，用户展开 `src`
- **THEN** 原来的 `src` 行变为已展开的 `src/main/java` 一行，其下列出 `java` 的内容

#### Scenario: 再折叠

- **WHEN** `src/main/java` 已展开，用户单击它
- **THEN** 该行折叠，仍显示为 `src/main/java`

#### Scenario: 新增条目后拆开

- **WHEN** `src/main/java` 已展开，终端里在 `src` 下新建了 `test/`
- **THEN** 1 秒内 `src` 单独成行并保持展开，其下是 `main/java` 和 `test`

#### Scenario: 合并行的 git 颜色

- **WHEN** `src/main/java/App.java` 已修改
- **THEN** `src/main/java` 整行按修改的颜色显示，右侧是一个同色圆点

### Requirement: 紧凑行中的当前段

合并行 SHALL 记录一个「当前段」，默认是最后一段，右键菜单和键盘命令作用于当前段对应的文件夹。用鼠标按下某一段 SHALL 把它设为当前段，同时照常展开或折叠整行。合并行是焦点行时，当前段名称 SHALL 加下划线；鼠标悬停的段也加下划线。合并行是焦点行时：← 在当前段不是第一段时把当前段左移，否则按普通行处理；→ 在不是最后一段时右移，否则按普通行处理；Home、End 在当前段不是第一段、最后一段时分别移到第一段、最后一段，否则按普通行处理。焦点移到别的行后，当前段恢复为最后一段。

#### Scenario: 点击中间一段

- **WHEN** 用户在 `src/main/java` 行上点击 `main`，再右键选择「复制相对路径」
- **THEN** 剪贴板内容是 `src/main`

#### Scenario: 键盘在段间移动

- **WHEN** `src/main/java` 是焦点行，当前段是 `java`，用户按 ←
- **THEN** 下划线移到 `main`；再按两次 ←，第一次移到 `src`，第二次 `src/main/java` 折叠

### Requirement: 打字跳转

资源管理器有焦点时，直接输入可打印字符（不按 ⌘、⌃、⌥）SHALL 把焦点移到名称匹配的行（VS Code `workbench.list.typeNavigationMode` 的默认值 `"automatic"`）。连续输入的字符拼成一个词，停顿 800 毫秒后清空。新词的第一个字符从焦点行的下一行开始找，之后的字符从焦点行开始找，找到末尾后从头继续。匹配规则：名称以该词开头（不区分大小写），或该词作为一段至少 2 个字符的连续片段出现在名称中。合并行的名称是各段用 `/` 连起来。只移动焦点并滚动到可见，不改变选中，不高亮匹配的字符。

#### Scenario: 按前缀跳转

- **WHEN** 根目录有 `Cargo.toml`、`README.md`、`src`，焦点在 `src`，用户输入 `re`
- **THEN** 焦点框移到 `README.md`，选中行不变

#### Scenario: 停顿后重新开始

- **WHEN** 用户输入 `c` 跳到 `Cargo.toml`，停顿 1 秒后输入 `s`
- **THEN** 焦点移到下一个以 `s` 开头的行 `src`

### Requirement: 缩进参考线

资源管理器 SHALL 在每层缩进处画 1 像素的竖向参考线。「当前层级」的参考线 SHALL 一直显示，颜色为 `tree.indentGuidesStroke`（`#585858`）：焦点行和选中行若是已展开的文件夹，取它自己这一层，否则取它父文件夹的那一层。其余参考线只在鼠标位于文件树上时显示，颜色为 `tree.inactiveIndentGuidesStroke`（`#585858` 的 40% 不透明度）。

#### Scenario: 当前层级常亮

- **WHEN** `src` 已展开，选中行是 `src/main.rs`，鼠标不在文件树上
- **THEN** `src` 子条目左侧的那条参考线以 `#585858` 显示，其它参考线不显示

#### Scenario: 悬停时显示其余参考线

- **WHEN** `src` 和 `src/git` 已展开，选中行是 `src/git/mod.rs`，鼠标移到文件树上
- **THEN** `src/git` 那一层的参考线是 `#585858`，`src` 那一层的参考线以较淡的颜色显示

### Requirement: 资源管理器的右键菜单

在资源管理器的行上右键 SHALL 弹出菜单，作用于该行（合并行为当前段，见「紧凑行中的当前段」）。右键前该行不是选中行时，SHALL 先把它设为焦点行和选中行。菜单按 VS Code `explorer/context` 的分组和顺序：

- 第一组：Markdown 文件先列「打开预览」（⇧⌘V，见 `markdown-preview` 的「从右键菜单打开预览」）；然后是「在 Finder 中显示」（⌥⌘R）。
- 第二组（只对文件）：已有「选择以进行比较」的文件时，先列「与已选项目进行比较」；然后是「选择以进行比较」。
- 第三组（只对文件夹）：「在文件夹中查找...」（⌥⇧F，见 `search` 的「在文件夹中查找」）。
- 第四组：「复制路径」（⌥⌘C）、「复制相对路径」（⌥⇧⌘C）。

「在 Finder 中显示」SHALL 在访达中打开所在文件夹并选中该条目。「复制路径」复制绝对路径，「复制相对路径」复制相对仓库根目录、以 `/` 分隔的路径。

#### Scenario: 文件的右键菜单

- **WHEN** 还没有选择要比较的文件，用户在 `src/main.rs` 上右键
- **THEN** 菜单依次为「在 Finder 中显示」、分隔线、「选择以进行比较」、分隔线、「复制路径」「复制相对路径」，`main.rs` 成为选中行

#### Scenario: 文件夹的右键菜单

- **WHEN** 用户在 `src` 上右键
- **THEN** 菜单依次为「在 Finder 中显示」、分隔线、「在文件夹中查找...」、分隔线、「复制路径」「复制相对路径」，没有比较相关的项

#### Scenario: 复制相对路径

- **WHEN** 用户在 `src/git/read.rs` 上右键选择「复制相对路径」
- **THEN** 剪贴板内容是 `src/git/read.rs`

#### Scenario: Markdown 文件的右键菜单

- **WHEN** 还没有选择要比较的文件，用户在 `README.md` 上右键
- **THEN** 菜单依次为「打开预览」「在 Finder 中显示」、分隔线、「选择以进行比较」、分隔线、「复制路径」「复制相对路径」

### Requirement: 比较文件

用户对一个文件选择「选择以进行比较」后，系统 SHALL 记住它，直到关闭文件夹或再选另一个。之后在另一个文件上选择「与已选项目进行比较」时，SHALL 以普通标签打开一个只读的比较标签：左侧是记住的文件，右侧是这个文件，显示方式与 diff 标签相同（左右对照、未改动行折叠）。标签标题 SHALL 为 `<左侧文件名> ↔ <右侧文件名>`，悬停提示为两个文件的相对路径。两个文件内容相同时 SHALL 显示全部为未改动行的对照。比较标签打开期间，任一文件在磁盘上变化，内容 SHALL 在 1 秒内更新。

#### Scenario: 比较两个文件

- **WHEN** 用户在 `a.rs` 上选「选择以进行比较」，再在 `b.rs` 上选「与已选项目进行比较」
- **THEN** 编辑区新增标题为 `a.rs ↔ b.rs` 的标签，左侧是 `a.rs`，右侧是 `b.rs`，差异行有高亮

#### Scenario: 比较的文件被修改

- **WHEN** `a.rs ↔ b.rs` 标签打开着，终端里修改了 `b.rs`
- **THEN** 1 秒内标签内容更新为 `b.rs` 的新内容

### Requirement: 复制路径与 在 Finder 中显示

键盘焦点不在文本编辑器中时，⌥⌘C、⌥⇧⌘C、⌥⌘R SHALL 分别执行「复制路径」「复制相对路径」「在 Finder 中显示」；焦点在文本编辑器中时，「复制路径」「复制相对路径」改用 ⌘K ⌥⌘C、⌘K ⌥⇧⌘C。作用对象：资源管理器有焦点时为焦点行（合并行为当前段）；否则为当前标签对应的文件（文件标签、diff 标签或比较标签的右侧文件）；都没有时不做任何事。

#### Scenario: 在编辑器中复制路径

- **WHEN** 当前标签是 `src/main.rs`，光标在编辑器中，用户按 ⌘K 再按 ⌥⌘C
- **THEN** 剪贴板内容是 `main.rs` 的绝对路径

#### Scenario: 在文件树中复制相对路径

- **WHEN** 资源管理器有焦点，焦点行是 `README.md`，用户按 ⌥⇧⌘C
- **THEN** 剪贴板内容是 `README.md`
