## MODIFIED Requirements

### Requirement: 设置项的显示

列表 SHALL 按分类分组，每组以分类名作为标题，组内按下表顺序显示设置项（与 VS Code 一致，按设置 ID 的字母顺序）。每项自上而下 SHALL 依次是：

- **标题**：`<类别>: <名称>`，粗体，类别部分稍暗。设置 ID 有多级时，类别各级用 ` › ` 连接，如 `Git › Blame › Editor Decoration: Enabled`。
- **说明**：使用 VS Code 中文语言包的措辞；多行的说明按行显示。
- **控件**：
  - 枚举类型用 320 像素宽的下拉框，选项为取值本身，展开时显示每个选项的说明。
  - 布尔类型用复选框，放在说明文字左侧，点击说明文字也能切换。
  - 字符串类型用 420 像素宽的单行输入框，显示当前生效的值。输入停止 1 秒后写入（VS Code 设置编辑器对文本设置的延迟），不需要按回车。

| 分类 | 标题 | 说明 | 控件 |
|---|---|---|---|
| 工作台 > 外观 | Activity Bar: Location | 控制活动栏相对于主侧边栏的位置。 | 下拉框：`default`（在主侧边栏的侧边显示活动栏。）、`top`（在主侧边栏的顶部显示活动栏。）、`bottom`（在主侧边栏的底部显示活动栏。）、`hidden`（隐藏活动栏。） |
| 扩展 > Git | Git › Blame › Editor Decoration: Disable Hover | 控制是否禁用追溯信息编辑器修饰悬停。 | 复选框 |
| 扩展 > Git | Git › Blame › Editor Decoration: Enabled | 控制是否使用编辑器修饰在编辑器中显示追溯信息。 | 复选框 |
| 扩展 > Git | Git › Blame › Editor Decoration: Template | 追溯信息编辑器修饰的模板。支持的变量:（变量列表见下） | 输入框 |
| 扩展 > Git | Git › Blame: Ignore Whitespace | 控制在计算追溯信息时是否忽略空白字符的更改。 | 复选框 |
| 扩展 > Git | Git › Blame › Status Bar Item: Enabled | 控制是否在状态栏中显示追溯信息。 | 复选框 |
| 扩展 > Git | Git › Blame › Status Bar Item: Template | 追溯信息状态栏项的模板。支持的变量:（变量列表见下） | 输入框 |
| 扩展 > Git | Git: Confirm Sync | 同步 Git 存储库前请先进行确认。 | 复选框 |
| 扩展 > Git | Git: Enable Smart Commit | 在没有暂存的更改时提交所有更改。 | 复选框 |
| 扩展 > Git | Git: Suggest Smart Commit | 建议启用智能提交(在无暂存更改时提交所有更改)。 | 复选框 |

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
- **THEN** 列表先显示「外观」组的 Activity Bar: Location（下拉框显示 `default`），再按上表顺序显示「Git」组的九项：Editor Decoration: Enabled、Status Bar Item: Enabled、Confirm Sync、Suggest Smart Commit 已勾选；Editor Decoration: Disable Hover、Ignore Whitespace、Enable Smart Commit 未勾选；两个模板输入框分别显示 `${subject}, ${authorName} (${authorDateAgo})` 和 `${authorName} (${authorDateAgo})`

#### Scenario: 修改模板

- **WHEN** 用户把 Git › Blame › Status Bar Item: Template 输入框改为 `${authorName}`，然后停止输入
- **THEN** 约 1 秒后 `settings.json` 中出现 `"git.blame.statusBarItem.template": "${authorName}"`，该项出现已修改标记，状态栏 blame 项只显示作者名

#### Scenario: 模板改回默认值

- **WHEN** `settings.json` 中有自定义的 `git.blame.statusBarItem.template`，用户把输入框内容改回 `${authorName} (${authorDateAgo})`
- **THEN** 停止输入约 1 秒后，`settings.json` 中不再有该键，已修改标记消失

### Requirement: 搜索设置

在搜索框中输入时，列表 SHALL 立即只显示匹配的设置项，并隐藏没有匹配项的分类标题。匹配规则：把输入按空格拆成若干词，每个词都要以不区分大小写的前缀方式，匹配到设置 ID、标题或说明中的某个词，或者是完整设置 ID 的前缀（如 `git.blame` 匹配所有以它开头的设置）。

- 搜索框中含 `@modified` 时，SHALL 只显示已修改的项；它可以和其它词组合使用。
- 筛选按钮弹出的菜单中有「已更改」，点击后在搜索框中加入或去掉 `@modified`。
- 结果计数：有搜索内容时显示「找到 N 个设置」（只有 1 个时为「找到 1 个设置」）；没有匹配时，列表和目录都隐藏，只显示「未找到设置」；没有搜索内容时不显示计数。
- 点击清除按钮，或在搜索框中按 Esc，SHALL 清空搜索并恢复完整列表。
- 焦点在设置页面内时按 ⌘F，焦点 SHALL 回到搜索框并选中其中的文字。

#### Scenario: 按词搜索

- **WHEN** 用户在搜索框输入 `smart`
- **THEN** 列表只显示 Git: Enable Smart Commit 和 Git: Suggest Smart Commit，计数显示「找到 2 个设置」

#### Scenario: 按设置 ID 前缀搜索

- **WHEN** 用户在搜索框输入 `git.blame`
- **THEN** 列表只显示 6 个 `git.blame.` 开头的设置，计数显示「找到 6 个设置」

#### Scenario: 只看已修改

- **WHEN** `settings.json` 中只有 `"git.confirmSync": false`，用户点击筛选按钮并选择「已更改」
- **THEN** 搜索框内容变为 `@modified`，列表只显示 Git: Confirm Sync，计数显示「找到 1 个设置」

#### Scenario: 没有结果

- **WHEN** 用户输入 `font`
- **THEN** 目录和列表隐藏，页面显示「未找到设置」
