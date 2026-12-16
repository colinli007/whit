# settings Specification

## Purpose

按 VS Code 用户设置的方式保存和读取 Whit 的设置：一个带注释也能读的 `settings.json`，键名与 VS Code 相同，界面和外部编辑都只改动到的键，改动立即生效。

## Requirements

### Requirement: 设置文件

用户设置 SHALL 保存在 `~/Library/Application Support/Whit/settings.json`，内容是一个顶层 JSON 对象，键名使用 VS Code 的设置 ID（如 `git.confirmSync`）。读取时 SHALL 允许 `//` 和 `/* */` 注释以及尾逗号（VS Code 的 JSONC）。以下情况下，系统 SHALL 按设置项的默认值工作，且不修改该文件：

- 文件不存在；
- 文件中缺少某个键；
- 某个键的值类型不对，或不在该设置允许的取值里（此时只影响这一项）。

Whit 不认识的键 SHALL 被忽略，并在写入时原样保留。

#### Scenario: 带注释的设置文件

- **WHEN** `settings.json` 内容为 `{ // 同步前不确认` 换行 `"git.confirmSync": false, }`
- **THEN** 同步时不弹出确认框

#### Scenario: 值不合法

- **WHEN** `settings.json` 内容为 `{ "git.confirmSync": "no", "workbench.activityBar.location": "top" }`
- **THEN** 同步时照默认值弹出确认框，活动栏显示在侧栏顶部

#### Scenario: 没有设置文件

- **WHEN** `settings.json` 不存在，用户启动 Whit
- **THEN** 所有设置取默认值，不创建该文件

### Requirement: 设置项

系统 SHALL 只提供下表中的设置，以及「diff 编辑器设置」中的设置（来自 `diff-editor-parity`）。默认值与 VS Code 1.117 相同，例外见「与 VS Code 不同的默认值」。`markdown.defaultView` 是 Whit 自有的设置，VS Code 没有对应项（它用 `workbench.editorAssociations` 把文件类型关联到编辑器）：

| 设置 ID | 类型 | 默认值 | 作用 |
|---|---|---|---|
| `workbench.activityBar.location` | `default` / `top` / `bottom` / `hidden` | `default` | 活动栏的位置，见 `explorer` 的「活动栏与侧栏视图」 |
| `workbench.editor.enablePreview` | 布尔 | `false` | 是否使用预览标签，见 `file-editor` 的「预览标签」 |
| `markdown.defaultView` | `preview` / `source` | `preview` | 打开 Markdown 文件时默认显示预览还是源码，见 `markdown-preview` 的「默认显示方式」 |
| `git.enableSmartCommit` | 布尔 | `false` | 没有暂存的更改时，直接提交所有更改 |
| `git.suggestSmartCommit` | 布尔 | `true` | 没有暂存的更改时，询问是否提交所有更改 |
| `git.confirmSync` | 布尔 | `true` | 同步前确认 |
| `git.blame.editorDecoration.enabled` | 布尔 | `true`（VS Code 为 `false`，见「与 VS Code 不同的默认值」） | 在光标所在行的行尾显示 blame，见 `git-blame` 的「行尾灰字」 |
| `git.blame.editorDecoration.template` | 字符串 | `${subject}, ${authorName} (${authorDateAgo})` | 行尾 blame 的模板，见 `git-blame` 的「模板」 |
| `git.blame.editorDecoration.disableHover` | 布尔 | `false` | 悬停行尾 blame 时不弹出详情卡片 |
| `git.blame.statusBarItem.enabled` | 布尔 | `true` | 在状态栏显示 blame |
| `git.blame.statusBarItem.template` | 字符串 | `${authorName} (${authorDateAgo})` | 状态栏 blame 的模板 |
| `git.blame.ignoreWhitespace` | 布尔 | `false` | 计算 blame 时忽略只改空白的提交 |

#### Scenario: 默认的活动栏位置

- **WHEN** `settings.json` 里没有 `workbench.activityBar.location`
- **THEN** 活动栏在侧栏左侧竖排显示

#### Scenario: 默认关闭预览

- **WHEN** `settings.json` 里没有 `workbench.editor.enablePreview`，用户单击资源管理器中的文件
- **THEN** 文件以正常字体的普通标签打开

#### Scenario: 默认显示行尾 blame

- **WHEN** `settings.json` 里没有 `git.blame.editorDecoration.enabled`，用户在已跟踪的文件里移动光标
- **THEN** 光标所在行的行尾显示 blame 灰字

#### Scenario: 模板的值类型不对

- **WHEN** `settings.json` 中有 `"git.blame.statusBarItem.template": 42`
- **THEN** 状态栏 blame 项按默认模板 `${authorName} (${authorDateAgo})` 显示

#### Scenario: 默认显示 Markdown 预览

- **WHEN** `settings.json` 里没有 `markdown.defaultView`，或它的值不是 `preview`、`source`
- **THEN** 新打开的 Markdown 文件显示预览

### Requirement: 写入设置

通过设置页面或询问框中的「始终 / 从不 / 不再显示」修改设置时，系统 SHALL 只修改 `settings.json` 中这一个键的值文本；文件中的其它键、注释、空行和缩进 SHALL 原样保留。新值等于默认值时，系统 SHALL 删除这个键，而不是写入默认值。文件中没有这个键时，SHALL 追加在对象末尾。文件不存在时，SHALL 新建，用 4 个空格缩进。写入 SHALL 先写临时文件再改名替换，写到一半中断不会留下损坏的文件。修改 SHALL 立即生效，没有「应用」步骤。

#### Scenario: 保留注释和其它键

- **WHEN** `settings.json` 内容为 `{ // 我的设置` 换行 `"editor.fontSize": 14 }`，用户在设置页面取消勾选 Git: Confirm Sync
- **THEN** 文件变为在 `"editor.fontSize": 14` 之后追加 `"git.confirmSync": false`，注释 `// 我的设置` 仍在

#### Scenario: 改回默认值删除键

- **WHEN** `settings.json` 中有 `"workbench.activityBar.location": "top"`，用户在设置页面选择 `default`
- **THEN** 文件中不再有 `workbench.activityBar.location` 这个键，活动栏回到侧栏左侧

#### Scenario: 询问框的选择也写入同一文件

- **WHEN** 用户在同步确认框中选择「确定，不再显示」
- **THEN** `settings.json` 中出现 `"git.confirmSync": false`，设置页面中该项的复选框取消勾选并显示已修改标记

### Requirement: 外部修改立即生效

系统 SHALL 监视 `settings.json`。在其它编辑器中修改、保存，或在 Whit 的编辑器中保存后，新的设置 SHALL 在 1 秒内生效，界面随之更新，不需要重启。如果文件被删除，SHALL 按默认值工作。

#### Scenario: 外部改了活动栏位置

- **WHEN** Whit 已打开仓库，用户在终端执行命令，把 `settings.json` 改为 `{ "workbench.activityBar.location": "top" }`
- **THEN** 1 秒内活动栏变为横排显示在侧栏顶部

#### Scenario: 在 Whit 中编辑 settings.json 后保存

- **WHEN** 用户在 Whit 的编辑器中打开 `settings.json`，加入 `"git.confirmSync": false` 并按 ⌘S
- **THEN** 之后同步时不再弹出确认框；设置页面中该项显示为未勾选且带已修改标记

### Requirement: 设置文件有语法错误

`settings.json` 存在但无法解析时（JSONC 允许的注释和尾逗号不算错误），系统 SHALL 继续使用上一次成功读取的设置；如果启动时就无法解析，则使用默认值。同时 SHALL 弹出一条不自动消失的错误通知「无法读取用户设置：settings.json 有语法错误。在修正之前，继续使用上一次读到的设置。」，附带「打开设置」按钮，点击后在编辑器中打开 `settings.json`。修正并保存后，新的设置 SHALL 生效，错误通知 SHALL 消失。

#### Scenario: 写坏后继续使用原来的设置

- **WHEN** `settings.json` 中有 `"workbench.activityBar.location": "top"`，用户在外部编辑器里删掉一个右花括号并保存
- **THEN** 活动栏仍在顶部，窗口弹出语法错误通知；点击「打开设置」后，编辑器打开 `settings.json`

### Requirement: 拒绝写入

在以下情况下修改设置时，系统 SHALL 不写入文件、不改变当前设置：

- `settings.json` 有语法错误（文件在编辑器中打开着时按编辑器里的内容判断）。
- 通过询问框修改，而 `settings.json` 在 Whit 的编辑器中有未保存的修改。通过设置页面修改时不拒绝，见「设置页面写入时先保存」。

拒绝后的提示 SHALL 与 VS Code 1.117 相同，按修改的来源区分：

- 设置页面：错误通知「无法写入用户设置。请打开用户设置并清除错误或警告，然后重试。」，按钮「打开设置」，一直显示到用户点击按钮或关闭它。
- 智能提交询问框的「始终」「从不」：不提示，这次的选择照常生效，只是没有记住。
- 同步确认框的「确定，不再显示」：弹出模态错误框「Git: <拒绝的原因>」，按钮「打开 GIT 日志」「取消」，这次同步不执行（按 `source-control` 的「git 操作失败的提示」）。

#### Scenario: 编辑器里有未保存的修改

- **WHEN** `settings.json` 在编辑器中有未保存的修改（加了 `"git.confirmSync": false`），用户在设置页面勾选 Git: Enable Smart Commit
- **THEN** 不弹出通知；`settings.json` 被保存，文件里同时有 `"git.confirmSync": false` 和 `"git.enableSmartCommit": true`，编辑器标签不再显示未保存圆点，复选框保持勾选

#### Scenario: 询问框写入时有未保存的修改

- **WHEN** `settings.json` 在编辑器中有未保存的修改，用户在同步确认框中选择「确定，不再显示」
- **THEN** 弹出模态错误框「Git: 由于该文件具有未保存的更改，因此无法写入到用户设置。请先保存该用户设置文件，然后重试。」，按钮为「打开 GIT 日志」「取消」；同步不执行，`git.confirmSync` 仍为 `true`

#### Scenario: 智能提交询问框写入失败

- **WHEN** `settings.json` 在编辑器中有未保存的修改，暂存区为空，用户提交时在智能提交询问框中选择「始终」
- **THEN** 不弹出任何提示，全部更改被暂存并提交；`settings.json` 里没有写入 `git.enableSmartCommit`

#### Scenario: 文件有语法错误时修改

- **WHEN** `settings.json` 有语法错误，用户在设置页面把活动栏位置改为 `top`
- **THEN** 弹出「无法写入用户设置…」通知，活动栏位置不变，文件内容不变

#### Scenario: 编辑器里的内容有语法错误

- **WHEN** `settings.json` 在编辑器中有未保存的修改，且删掉了一个右花括号，用户在设置页面勾选 Git: Enable Smart Commit
- **THEN** 弹出「无法写入用户设置…」通知；编辑器里的修改没有被保存，磁盘上的文件不变

#### Scenario: 通知不自动消失

- **WHEN** 弹出「无法写入用户设置…」通知后，用户 30 秒内没有操作
- **THEN** 通知仍在；点击「打开设置」后通知关闭，编辑器打开 `settings.json`

### Requirement: diff 编辑器设置

系统 SHALL 提供以下 diff 设置，作用见 `worktree-diff`。默认值与 VS Code 不同的，取用户本人 VS Code 的配置：

| 设置 ID | 类型 | 默认值 | 作用 |
|---|---|---|---|
| `diffEditor.hideUnchangedRegions.enabled` | 布尔 | `false` | 折叠未改动的区域 |
| `diffEditor.ignoreTrimWhitespace` | 布尔 | `false`（与 VS Code 不同，VS Code 是 `true`） | 忽略行首和行尾空白的差异 |
| `diffEditor.renderSideBySide` | 布尔 | `true` | 左右对照显示，`false` 时内联 |
| `diffEditor.useInlineViewWhenSpaceIsLimited` | 布尔 | `true` | 宽度不超过 900 像素时改为内联 |

#### Scenario: 默认显示空白差异

- **WHEN** `settings.json` 里没有 `diffEditor.ignoreTrimWhitespace`，`a.rs` 只改了缩进
- **THEN** 打开 `a.rs` 的 diff，改了缩进的行显示为修改

#### Scenario: 写回默认值删除键

- **WHEN** `settings.json` 中有 `"diffEditor.ignoreTrimWhitespace": true`，用户点击 diff 标题栏的「显示前导/尾随空格差异」
- **THEN** 文件中不再有 `diffEditor.ignoreTrimWhitespace` 这个键，diff 重新显示空白的差异

### Requirement: 与 VS Code 不同的默认值

`workbench.editor.enablePreview` 的默认值 SHALL 为 `false`，有意不同于 VS Code 1.117 的出厂默认值 `true`，取用户本人 VS Code 的配置。凡是与默认值比较的地方（「写入设置」中「新值等于默认值时删除这个键」、设置页面的重置），都 SHALL 以 Whit 的默认值为准。另一个例外 `diffEditor.ignoreTrimWhitespace` 见「diff 编辑器设置」，规则相同。`git.blame.editorDecoration.enabled` 的默认值为 `true`（VS Code 为 `false`，来自已归档的 `git-blame`），规则也相同。

#### Scenario: 写入 VS Code 的默认值

- **WHEN** 用户在设置页面勾选 Enable Preview
- **THEN** `settings.json` 中写入 `"workbench.editor.enablePreview": true`（不等于 Whit 的默认值，所以按「写入设置」保留这个键），该项显示已修改标记；再取消勾选时，这个键被删除

### Requirement: 设置页面写入时先保存

通过设置页面修改设置时，如果 `settings.json` 在 Whit 的编辑器中有未保存的修改，且编辑器里的内容没有语法错误，系统 SHALL 先保存该文件（包括用户未保存的修改），再写入这次修改，不弹出通知（VS Code 设置页面的 `handleDirtyFile: "save"`）。保存时发现磁盘上的文件已被外部修改，SHALL 放弃编辑器中未保存的修改，按磁盘内容写入这次修改。保存因其它原因失败时，SHALL 弹出保存失败的通知，不写入。

#### Scenario: 保存时磁盘上的文件较新

- **WHEN** `settings.json` 在编辑器中有未保存的修改，同时被外部程序改过，用户在设置页面勾选 Git: Enable Smart Commit
- **THEN** 编辑器中的未保存修改被放弃，内容变为磁盘上的版本加上 `"git.enableSmartCommit": true`，不弹出「文件内容较新」的通知
