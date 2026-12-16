# settings-editor Specification

## Purpose

按 VS Code 1.117 设置编辑器的布局与交互，在编辑区以「设置」标签列出 Whit 的全部设置，可搜索、可修改、可重置，并能跳到 `settings.json` 直接编辑。

## Requirements

### Requirement: 打开设置

系统 SHALL 提供以下入口打开设置页面：

- 快捷键 ⌘,；
- 菜单「Whit → 首选项 → 设置」；
- 活动栏位置为 `default` 时，活动栏底部的「管理」齿轮：点击后弹出菜单，其中有「设置」（右侧显示 ⌘,）；
- 打开 `whit://settings/<设置 ID>` 链接（例如「将设置复制为 URL」复制出的链接）：在最前面的 Whit 窗口打开设置页面；没有窗口时先新开一个显示欢迎页的窗口。`<设置 ID>` 是 Whit 的设置时，搜索框填入这个 ID 并按它搜索；不是 Whit 的设置或为空时，只打开设置页面，不改变搜索内容（VS Code 的 `handleURL`）。

设置页面 SHALL 以编辑区中的标签打开：标题「设置」，带设置图标，以普通标签（非预览）打开。整个窗口 SHALL 最多一个设置标签，再次打开时切换到已有的标签。打开后焦点 SHALL 在搜索框。未打开仓库时，SHALL 也能打开设置页面（见 `workbench-layout` 的「编辑区」）。

#### Scenario: 用快捷键打开

- **WHEN** 已打开仓库，当前标签是 `a.rs`，用户按 ⌘,
- **THEN** `a.rs` 右侧新增「设置」标签并成为当前标签，光标在搜索框中

#### Scenario: 不重复打开

- **WHEN** 已有「设置」标签但当前标签是 `a.rs`，用户点击齿轮菜单中的「设置」
- **THEN** 切换到已有的「设置」标签，标签数量不变

#### Scenario: 欢迎页上打开

- **WHEN** 未打开仓库，用户按 ⌘,
- **THEN** 编辑区出现「设置」标签和设置页面；关闭该标签后，编辑区重新显示欢迎页内容

#### Scenario: 用链接打开

- **WHEN** Whit 正在运行，用户在浏览器中打开 `whit://settings/git.confirmSync`
- **THEN** Whit 被激活，最前面的窗口切换到「设置」标签，搜索框内容为 `git.confirmSync`，列表只显示 Git: Confirm Sync

#### Scenario: 链接里的 ID 不存在

- **WHEN** 用户打开 `whit://settings/editor.fontSize`
- **THEN** 打开设置页面，搜索框保持原来的内容

### Requirement: 页面结构

设置页面 SHALL 按 VS Code 1.117 的结构从上到下排列。尺寸和颜色取自 VS Code 1.117 的设置编辑器样式，颜色按当前主题。

- **标题区**（左右各留 24 像素边距，最大宽度 1400 像素，居中）：
  - 搜索框，占位文字「搜索设置」，右端依次是结果计数、清除按钮和筛选按钮。
  - 搜索框下方是页签行，只有一个「用户」页签，处于选中状态，下方有一条分隔线。
- **主体**：
  - 左侧是目录，默认宽 200 像素；右侧是设置列表。编辑区宽度小于 700 像素时，SHALL 隐藏目录。
  - 目录列出有设置的分类，以及它们在 VS Code 中的父分类；分类和顺序见「目录与分类筛选」，每个设置属于哪个分类见「设置项的显示」的表格。
  - 点击目录项 SHALL 筛选列表，只显示这个分类，规则见「目录与分类筛选」。滚动列表 SHALL NOT 改变目录的选中项。
  - 没有搜索结果时，目录和列表 SHALL 隐藏，主体只显示一行「未找到设置」（颜色为 VS Code 的 `editor.foreground`），见「搜索设置」。
- **标签栏右侧**：设置标签为当前标签时，标签栏右侧 SHALL 显示「打开设置 (json)」按钮（VS Code 的 `go-to-file` codicon），点击后在编辑器中打开 `settings.json`，规则见 `file-editor` 的「多标签」。文件不存在时，SHALL 先以内容 `{` 换行 `}` 创建该文件再打开（VS Code 的 `createIfNotExists`），空对象不改变任何设置。

#### Scenario: 目录跳转

- **WHEN** 用户点击目录中折叠着的「扩展」，再点击展开后露出的「Git」
- **THEN** 列表回到顶部，只显示「扩展」「Git」两个标题和 Git 的三项设置；目录中只有「Git」是粗体

#### Scenario: 窄编辑区隐藏目录

- **WHEN** 侧栏被拖宽，编辑区只剩 650 像素宽
- **THEN** 设置页面不显示目录，列表占满宽度

#### Scenario: 目录顺序

- **WHEN** 用户打开设置页面，再展开目录中的全部分类
- **THEN** 目录从上到下是「文本编辑器」「差异编辑器」「工作台」「外观」「编辑管理」「扩展」「Git」「Markdown」，打开时选中的是「文本编辑器」

#### Scenario: 编辑管理目录项

- **WHEN** 用户点击目录中的「编辑管理」
- **THEN** 列表回到顶部，只显示「工作台」「编辑管理」两个标题和 Enable Preview 一项

#### Scenario: 滚动不改变目录选中

- **WHEN** 用户输入 `git` 后清空搜索（列表显示全部设置，目录没有选中项），再把列表滚动到 Git 分类
- **THEN** 目录中仍然没有粗体项

#### Scenario: 打开 JSON

- **WHEN** 用户点击标签栏右侧的「打开设置 (json)」
- **THEN** 新增 `settings.json` 文件标签并成为当前标签，可编辑并用 ⌘S 保存

### Requirement: 设置项的显示

不搜索时，列表 SHALL 按分类分组，每组以分类名作为标题，组内按下表顺序显示设置项（与 VS Code 一致，按设置 ID 的字母顺序）；搜索时列表是不带分类标题的平铺结果，见「搜索设置」。每项自上而下 SHALL 依次是：

- **标题**：`<类别>: <名称>`，粗体，类别部分稍暗。设置 ID 去掉所在分类的前缀后没有剩余的类别时（如「编辑管理」下的 `workbench.editor.enablePreview`、「差异编辑器」下的四项），只显示名称，没有冒号（VS Code 设置编辑器的 `settingKeyToDisplayFormat`）。 设置 ID 有多级时，类别各级用 ` › ` 连接，如 `Git › Blame › Editor Decoration: Enabled`。
- **说明**：使用 VS Code 中文语言包的措辞，Whit 自有的设置除外；多行的说明按行显示。
- **控件**：
  - 枚举类型用 320 像素宽的下拉框，选项为取值本身，展开时显示每个选项的说明。
  - 布尔类型用复选框，放在说明文字左侧，点击说明文字也能切换。
  - 字符串类型用 420 像素宽的单行输入框，显示当前生效的值。输入停止 1 秒后写入（VS Code 设置编辑器对文本设置的延迟），不需要按回车。

| 分类 | 标题 | 说明 | 控件 |
|---|---|---|---|
| 文本编辑器 > 差异编辑器 | Hide Unchanged Regions: Enabled | 控制差异编辑器是否显示未更改的区域。 | 复选框 |
| 文本编辑器 > 差异编辑器 | Ignore Trim Whitespace | 启用后，差异编辑器将忽略前导空格或尾随空格中的更改。 | 复选框 |
| 文本编辑器 > 差异编辑器 | Render Side By Side | 控制差异编辑器的显示方式是并排还是内联。 | 复选框 |
| 文本编辑器 > 差异编辑器 | Use Inline View When Space Is Limited | 如果启用并且编辑器宽度太小，则使用内联视图。 | 复选框 |
| 工作台 > 外观 | Activity Bar: Location | 控制活动栏相对于主边栏和辅助侧栏的位置。 | 下拉框：`default`（在主侧栏的一侧和辅助侧栏的顶部显示活动栏。）、`top`（在主边栏和辅助边栏上方显示活动栏。）、`bottom`（在主侧栏和辅助侧栏的底部显示活动栏。）、`hidden`（在主边栏和辅助边栏中隐藏活动栏。） |
| 工作台 > 编辑管理 | Enable Preview | 控制在编辑器打开时是否使用预览模式。每个编辑器组最多只能有一个预览模式编辑器。此编辑器在其选项卡或标题标签和“打开编辑器”视图中以斜体显示其文件名。其内容将替换为在预览模式下打开的下一个编辑器。在预览模式编辑器中进行更改将保留它，就像双击其标签或其标签上下文菜单中的“保持打开”选项一样。通过双击从资源管理器打开文件会立即保留其编辑器。 | 复选框 |
| 扩展 > Git | Git › Blame › Editor Decoration: Disable Hover | 控制是否禁用追溯信息编辑器修饰悬停。 | 复选框 |
| 扩展 > Git | Git › Blame › Editor Decoration: Enabled | 控制是否使用编辑器修饰在编辑器中显示追溯信息。 | 复选框 |
| 扩展 > Git | Git › Blame › Editor Decoration: Template | 追溯信息编辑器修饰的模板。支持的变量:（变量列表见下） | 输入框 |
| 扩展 > Git | Git › Blame: Ignore Whitespace | 控制在计算追溯信息时是否忽略空白字符的更改。 | 复选框 |
| 扩展 > Git | Git › Blame › Status Bar Item: Enabled | 控制是否在状态栏中显示追溯信息。 | 复选框 |
| 扩展 > Git | Git › Blame › Status Bar Item: Template | 追溯信息状态栏项的模板。支持的变量:（变量列表见下） | 输入框 |
| 扩展 > Git | Git: Confirm Sync | 同步 Git 存储库前请先进行确认。 | 复选框 |
| 扩展 > Git | Git: Enable Smart Commit | 在没有暂存的更改时提交所有更改。 | 复选框 |
| 扩展 > Git | Git: Suggest Smart Commit | 建议启用智能提交(在无暂存更改时提交所有更改)。 | 复选框 |
| 扩展 > Markdown | Markdown: Default View | 控制打开 Markdown 文件时默认显示预览还是源码。 | 下拉框：`preview`（显示排版后的预览。）、`source`（显示可以编辑的源码。） |

两个模板设置的说明在第一行之后，SHALL 逐行列出变量，措辞取自语言包：

- `hash`: 提交哈希
- `hashShort`: 提交哈希的前 7 个字符（语言包原文引用了 `git.commitShortHashLength` 设置，Whit 没有该设置，短哈希固定 7 位，故改写）
- `subject`: 提交消息的第一行
- `authorName`: 作者姓名
- `authorEmail`: 作者电子邮件地址
- `authorDate`: 作者日期
- `authorDateAgo`: 现在和作者日期之间的时间差

鼠标悬停的行 SHALL 使用 VS Code 的 `settings.rowHoverBackground` 背景；获得焦点的行使用 `settings.focusedRowBackground` 背景。

#### Scenario: 列表内容

- **WHEN** 用户打开设置页面，`settings.json` 为空
- **THEN** 列表只显示「文本编辑器」「差异编辑器」两个标题和差异编辑器的四项（Render Side By Side 和 Use Inline View When Space Is Limited 已勾选，另外两项未勾选）；点击目录中的「扩展」后，列表显示「扩展」「Git」「Markdown」三个标题、Markdown: Default View（下拉框为 `preview`）和九项 Git 设置（Editor Decoration: Enabled、Status Bar Item: Enabled、Confirm Sync、Suggest Smart Commit 已勾选；Editor Decoration: Disable Hover、Ignore Whitespace、Enable Smart Commit 未勾选；两个模板输入框分别显示 `${subject}, ${authorName} (${authorDateAgo})` 和 `${authorName} (${authorDateAgo})`）

#### Scenario: 从 diff 标题栏改的设置

- **WHEN** 设置页面打开着，用户在 diff 标签上点击「切换折叠未更改的区域」，再切回设置页面
- **THEN** Hide Unchanged Regions: Enabled 已勾选并带已修改标记

#### Scenario: 修改模板

- **WHEN** 用户把 Git › Blame › Status Bar Item: Template 输入框改为 `${authorName}`，然后停止输入
- **THEN** 约 1 秒后 `settings.json` 中出现 `"git.blame.statusBarItem.template": "${authorName}"`，该项出现已修改标记，状态栏 blame 项只显示作者名

#### Scenario: 模板改回默认值

- **WHEN** `settings.json` 中有自定义的 `git.blame.statusBarItem.template`，用户把输入框内容改回 `${authorName} (${authorDateAgo})`
- **THEN** 停止输入约 1 秒后，`settings.json` 中不再有该键，已修改标记消失

#### Scenario: 切换 Markdown 的默认显示方式

- **WHEN** 用户把 Markdown: Default View 选为 `source`
- **THEN** `settings.json` 中出现 `"markdown.defaultView": "source"`，之后新打开的 Markdown 文件显示源码；选回 `preview` 时这个键被删除

### Requirement: 修改与重置

用户通过控件修改设置时，系统 SHALL 立即按 `settings` 的「写入设置」写入并生效。`settings.json` 中存在某个键时（无论值是否等于默认值），该项 SHALL 显示已修改标记：标题左侧有一条 2 像素宽的竖线，颜色为 VS Code 的 `settings.modifiedItemIndicator`。

每项左侧 SHALL 有齿轮按钮（「更多操作...」，何时显示见「悬停与焦点时的显示」）。点击后弹出菜单，条目和顺序固定（VS Code 的 `settingActions`），与该项是否已修改无关：

- 「重置此设置」：删除该键，恢复默认值。该项未修改时也可点击，但不改变任何东西。
- 分隔线。
- 「复制设置 id」：把设置 ID（如 `git.confirmSync`）复制到剪贴板。
- 「将设置复制为 JSON 文本」：复制 `"git.confirmSync": true` 形式的文本，值为当前生效的值。
- 「将设置复制为 URL」：复制 `whit://settings/<设置 ID>`，打开它的效果见「打开设置」。

#### Scenario: 修改后出现标记

- **WHEN** 用户在 Activity Bar: Location 下拉框中选择 `top`
- **THEN** 活动栏立即移到侧栏顶部，该项标题左侧出现竖线

#### Scenario: 重置

- **WHEN** Activity Bar: Location 当前为 `top`，用户点击它的齿轮按钮并选择「重置此设置」
- **THEN** 下拉框回到 `default`，竖线消失，活动栏回到侧栏左侧，`settings.json` 中不再有该键

#### Scenario: 未修改时的菜单

- **WHEN** `settings.json` 为空，用户点击 Git: Confirm Sync 的齿轮按钮
- **THEN** 菜单依次为「重置此设置」、分隔线、「复制设置 id」「将设置复制为 JSON 文本」「将设置复制为 URL」；点击「重置此设置」后 `settings.json` 仍不存在

#### Scenario: 复制设置 ID

- **WHEN** 用户点击 Git: Confirm Sync 的齿轮按钮并选择「复制设置 id」
- **THEN** 剪贴板内容为 `git.confirmSync`

#### Scenario: 将设置复制为 URL

- **WHEN** 用户点击 Git: Confirm Sync 的齿轮按钮并选择「将设置复制为 URL」
- **THEN** 剪贴板内容为 `whit://settings/git.confirmSync`

### Requirement: 搜索设置

在搜索框中输入时，列表 SHALL 立即只显示匹配的设置项，平铺显示、不带分类标题。匹配和排序见「搜索的匹配规则」「搜索结果的取舍与排序」。

- 搜索框中含 `@modified` 时，SHALL 只显示已修改的项；它可以和其它词组合使用。
- 筛选按钮弹出的菜单中有「已更改」，带勾选状态；点击后在搜索内容末尾加上 `@modified`，或去掉已有的 `@modified`，焦点回到搜索框。
- 结果计数：有搜索内容时显示「找到 N 个设置」（只有 1 个时为「找到 1 个设置」，没有时为「未找到设置」）；没有搜索内容时不显示计数。
- 没有匹配时，SHALL 隐藏目录和列表，主体显示「未找到设置」；搜索框中有 `@modified` 时，后面接着显示「 - 清除筛选」链接，点击后去掉 `@modified`、保留其它词。
- 点击清除按钮，或在搜索框中按 Esc，SHALL 清空搜索并恢复完整列表（目录的状态见「搜索时的目录」）。
- 焦点在设置页面内时按 ⌘F，焦点 SHALL 回到搜索框并选中其中的文字。

#### Scenario: 按词搜索

- **WHEN** 用户在搜索框输入 `smart`
- **THEN** 列表只显示 Git: Enable Smart Commit 和 Git: Suggest Smart Commit，没有分类标题，计数显示「找到 2 个设置」

#### Scenario: 按设置 ID 前缀搜索

- **WHEN** 用户输入 `git.blame`
- **THEN** 列表只显示 6 个 `git.blame.` 开头的设置，计数显示「找到 6 个设置」

#### Scenario: 只看已修改

- **WHEN** `settings.json` 中只有 `"git.confirmSync": false`，搜索框内容为 `sync`，用户点击筛选按钮并选择「已更改」
- **THEN** 搜索框内容变为 `sync @modified`，列表只显示 Git: Confirm Sync，计数显示「找到 1 个设置」

#### Scenario: 没有结果

- **WHEN** 用户输入 `font`
- **THEN** 目录和列表隐藏，计数和主体都显示「未找到设置」，没有「清除筛选」链接

#### Scenario: 清除筛选

- **WHEN** `settings.json` 为空，用户输入 `@modified git`
- **THEN** 主体显示「未找到设置 - 清除筛选」；点击「清除筛选」后搜索框内容变为 `git`，列表显示九项 Git 设置

### Requirement: 与设置文件保持一致

设置页面显示的值和已修改标记 SHALL 始终与 `settings` 中当前生效的设置一致。`settings.json` 被外部修改，或通过询问框、设置页面写入时，页面 SHALL 随之更新各项的值和标记，并保持当前的搜索内容、搜索结果中的项、目录的分类筛选和滚动位置。

#### Scenario: 外部修改后页面更新

- **WHEN** 设置页面打开着，用户在 `settings.json` 标签中加入 `"git.enableSmartCommit": true` 并保存
- **THEN** 切回设置页面时，Git: Enable Smart Commit 已勾选并带已修改标记

#### Scenario: 已修改筛选下重置

- **WHEN** 搜索框内容为 `@modified`，列表显示已修改的 Git: Confirm Sync，用户用齿轮菜单重置它
- **THEN** Git: Confirm Sync 仍留在列表中，复选框变为勾选，竖线消失，计数不变；用户再修改搜索内容后它才从列表中消失

### Requirement: 搜索的匹配规则

搜索 SHALL 与 VS Code 1.117 的本地设置搜索（`SettingMatches`）命中同样的设置，不区分大小写。搜索内容含 `"<ID>": ` 时只用其中的 ID；否则去掉 `@modified`，把 `"`、`:`、`›` 换成空格，按空格拆词。设置 ID 按 `.`、`-`、`_`、驼峰、字母数字交界拆成词，依次尝试：每个搜索词都从某个词的开头连续匹配；搜索内容去掉空格和标点后是 ID 的连续子串；搜索词跳着匹配几个词的开头，或是 ID 的不连续子序列。ID 只命中最后一种或没有命中时，再看说明文字和枚举取值，每个词都是其中的子串才算命中。

#### Scenario: 按设置 ID 搜索

- **WHEN** 用户输入 `git.enableSmartCommit`
- **THEN** 列表只显示 Git: Enable Smart Commit，计数显示「找到 1 个设置」

#### Scenario: ID 的一部分

- **WHEN** 用户分别输入 `git.confirm` 和 `smartcommit`
- **THEN** 输入 `git.confirm` 时只显示 Git: Confirm Sync；输入 `smartcommit` 时显示两个 Smart Commit 设置

#### Scenario: 搜索说明和取值

- **WHEN** 用户分别输入 `提交` 和 `hidden`
- **THEN** 输入 `提交` 时显示两个 Smart Commit 设置和两个 blame 模板设置（模板说明的变量列表里有「提交哈希」「提交消息的第一行」）；输入 `hidden` 时显示 Activity Bar: Location

#### Scenario: 粘贴 JSON 行

- **WHEN** 用户粘贴 `"git.confirmSync": false`
- **THEN** 列表只显示 Git: Confirm Sync

### Requirement: 搜索结果的取舍与排序

所有结果中设置 ID 命中得最好的那一档，SHALL 只保留与它同档的结果；靠说明或取值命中的结果始终保留。结果先按命中档次从高到低排列，同档按目录中的顺序；搜索内容与某个设置 ID 完全相同时，该项排第一。只有 `@modified` 时按目录顺序。命中的文字 SHALL NOT 加高亮。结果的集合 SHALL 只在搜索内容变化时重新计算，设置值变化（包括重置）后列表中的项不增不减。

#### Scenario: 只保留最好的一档

- **WHEN** 用户输入 `gsc`
- **THEN** 显示两个 Smart Commit 设置（跳着命中了 git、smart、commit 的开头），不显示 Git: Confirm Sync（只是 ID 的不连续子序列）

#### Scenario: 同档按目录顺序

- **WHEN** 用户输入 `o`（多数设置是 ID 的连续子串命中）
- **THEN** 列表依次为差异编辑器的四项、Activity Bar: Location、Enable Preview、Git › Blame › Editor Decoration: Disable Hover、Git › Blame › Editor Decoration: Enabled、Git › Blame › Editor Decoration: Template、Git › Blame: Ignore Whitespace、Git: Confirm Sync、Git: Enable Smart Commit、Git: Suggest Smart Commit、Markdown: Default View，最后是只靠说明命中的 Git › Blame › Status Bar Item: Template

### Requirement: 目录与分类筛选

目录 SHALL 是两级的树，分类和顺序与 VS Code 1.117 的 `settingsLayout` 相同（文本编辑器、工作台、窗口、聊天、功能、应用程序、安全性，最后是扩展；扩展下按名称排序），只列出有设置的分类，名称用 VS Code 中文语言包的措辞。行高 22 像素，有子分类的项带展开箭头。目录的选中项 SHALL 就是列表的分类筛选：选中父分类时列表显示它和全部子分类，选中子分类时显示它和父分类的标题。选中项为粗体。

#### Scenario: 打开时的目录

- **WHEN** 用户打开设置页面，搜索框为空
- **THEN** 目录只显示折叠着的「文本编辑器」「工作台」「扩展」，「文本编辑器」为粗体，列表只显示文本编辑器的设置

#### Scenario: 点击父分类

- **WHEN** 「扩展」折叠着，用户点击它
- **THEN** 「扩展」展开并露出「Git」「Markdown」，「扩展」变为粗体，列表回到顶部并只显示扩展下的设置；再点一次「扩展」只把它折叠，筛选不变

#### Scenario: 变窄时保留筛选

- **WHEN** 目录中选中「Git」，编辑区变到 650 像素宽
- **THEN** 目录隐藏，列表仍只显示 Git 的设置

### Requirement: 搜索时的目录

有搜索内容时，目录 SHALL 全部展开，每项后面以 80% 不透明度显示「 (N)」，N 是该分类（含子分类）中的结果数；没有结果的分类 SHALL 隐藏。搜索内容每次变化后，SHALL 取消分类筛选、目录不选中任何项、列表回到顶部；此时点击目录项按「目录与分类筛选」筛选搜索结果，计数仍是全部结果数。清空搜索后，目录 SHALL 全部折叠且不选中任何项，列表显示全部设置。

#### Scenario: 搜索时的计数

- **WHEN** 用户输入 `git`
- **THEN** 目录显示「扩展 (3)」和「Git (3)」，不显示「工作台」

#### Scenario: 在搜索结果中筛选

- **WHEN** 用户输入 `o`，再点击目录中的「外观」
- **THEN** 列表只显示搜索结果中属于「外观」的项，搜索框的计数不变

#### Scenario: 清空搜索

- **WHEN** 用户输入 `git` 后按 Esc
- **THEN** 搜索框清空，计数消失，目录折叠且没有粗体项，列表按分类显示全部设置

### Requirement: 悬停与焦点时的显示

每项左侧的齿轮 SHALL 只在以下任一情况下显示，其它时候透明：鼠标位于该项的标题上、该项是列表的焦点行、鼠标在齿轮上、齿轮菜单正打开着。鼠标停在标题上时，SHALL 显示该项的设置 ID，已修改时为 `<设置 ID> - Modified`。鼠标停在已修改竖线上时，SHALL 显示「该设置已在当前作用域中配置。」。提示的样式与按钮的悬停提示相同。

#### Scenario: 齿轮只跟着标题出现

- **WHEN** 鼠标停在 Git: Confirm Sync 的说明文字上（不在标题上），该行不是焦点行
- **THEN** 齿轮保持透明；鼠标移到标题上后齿轮出现

#### Scenario: 标题的提示

- **WHEN** `settings.json` 中有 `"git.confirmSync": false`，鼠标停在 Git: Confirm Sync 的标题上
- **THEN** 出现提示 `git.confirmSync - Modified`

#### Scenario: 竖线的提示

- **WHEN** 鼠标停在 Git: Confirm Sync 的已修改竖线上
- **THEN** 出现提示「该设置已在当前作用域中配置。」

### Requirement: 键盘操作

设置页面 SHALL 有三个焦点区域：搜索框、目录、列表。列表的焦点行 SHALL 使用 `settings.focusedRowBackground` 背景和 1 像素焦点边框，焦点行移动时滚动到可见范围。按键与 VS Code 1.117 的 `settings.action.*` 命令相同，见下列场景。

#### Scenario: 从搜索框进入列表

- **WHEN** 焦点在搜索框，用户按 ↓
- **THEN** 焦点移到列表，第一行（或上次的焦点行）成为焦点行

#### Scenario: 在列表中移动和编辑

- **WHEN** 焦点在列表的 Git: Confirm Sync 行，用户按 ↓，再按 Enter，再按 Space
- **THEN** 焦点行移到 Git: Enable Smart Commit，Enter 后焦点进入它的复选框，Space 切换勾选并写入设置

#### Scenario: 下拉框

- **WHEN** 焦点在 Activity Bar: Location 的下拉框上，用户按 Space 或 Enter
- **THEN** 展开选项菜单，可以用 ↑↓ 选择、Enter 确认

#### Scenario: 逐级退回

- **WHEN** 焦点在某项的控件上，用户连按三次 Esc
- **THEN** 焦点依次回到该行、目录、搜索框；目录被隐藏（窄编辑区）时，从行直接回到搜索框

#### Scenario: 去目录

- **WHEN** 焦点在列表，用户按 ←
- **THEN** 焦点移到目录

#### Scenario: 在目录中移动

- **WHEN** 焦点在目录的「工作台」上，用户按 ↓，再按 Enter
- **THEN** 焦点移到「扩展」，列表随即只显示扩展下的设置；Enter 后焦点进入列表

#### Scenario: 目录的展开和折叠

- **WHEN** 焦点在折叠着的「扩展」上，用户按 →，再按 ←
- **THEN** → 展开「扩展」，← 把它折叠；焦点在「Git」上按 ← 时，焦点移到「扩展」

#### Scenario: 打开齿轮菜单

- **WHEN** 焦点在列表的 Git: Confirm Sync 行，用户按 ⇧F9
- **THEN** 弹出该项的齿轮菜单
