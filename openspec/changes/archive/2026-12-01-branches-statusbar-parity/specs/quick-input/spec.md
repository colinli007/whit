## MODIFIED Requirements

### Requirement: 列表行的内容

每一行 SHALL 显示：可选的前置图标、名称、名称右侧的灰色说明；有详情时 SHALL 在第二行显示灰色详情，过长时用省略号截断。条目分组时，组与组之间 SHALL 有一条分隔线，组名 SHALL 显示在该组第一行的最右侧（如「分支」「远程分支」「标记」）。键盘高亮的行 SHALL 有高亮背景（`quickInputList.focusBackground`）；鼠标悬停的行 SHALL 只显示悬停背景（`list.hoverBackground`），MUST NOT 移动高亮（与 VS Code 相同）。

#### Scenario: 分支条目两行显示

- **WHEN** 列表中有本地分支 `main`，落后上游 2 个、领先 0 个，最后一次提交在 2 天前，作者「李飞」，短哈希 `05c648e`，标题「Merge branch 'x' into 'main'」
- **THEN** 第一行显示分支图标、`main` 和灰色的 `2↓ 0↑ • 2 天前`，第二行显示 `李飞 • 05c648e • Merge branch 'x' into 'main'`

#### Scenario: 悬停不移动高亮

- **WHEN** 签出列表打开，高亮在第一项「创建新分支...」，鼠标移到 `dev` 那一行上
- **THEN** `dev` 那一行显示悬停背景，高亮背景仍在「创建新分支...」上

### Requirement: 过滤

在输入框中打字 SHALL 实时过滤列表，只比较名称，说明和详情不参与；输入内容先去掉首尾空白。名称匹配的规则与 VS Code 的快速选择框相同：先把输入当作不区分大小写的连续子串去找，其中 `*` 匹配任意多个字符；找不到时，再按 VS Code 的驼峰规则匹配：输入可以分段对上名称里各个单词的开头（大写字母、数字、跟在 `-` `/` 等符号后的字符都算单词开头），如 `fl` 匹配 `featureLogin` 和 `feature-login`。名称中匹配的部分 SHALL 高亮，可以是多段。被标为「始终显示」的条目（如「创建新分支...」）SHALL 不受过滤影响。所有分组都没有匹配项时，SHALL 只显示始终显示的条目；连始终显示的条目也没有时，SHALL 显示「没有匹配的结果」。过滤后高亮 SHALL 回到第一个可选的条目。

#### Scenario: 过滤分支

- **WHEN** 签出列表中有 `main`、`main-next`、`dev`，用户输入 `MAIN`
- **THEN** 列表只剩 `main` 和 `main-next`（以及始终显示的创建条目），两者名称里的 `main` 被高亮

#### Scenario: 通配符

- **WHEN** 签出列表中有 `feature/login`、`feature/logout`、`fix/login`，用户输入 `f*login`
- **THEN** 列表只剩 `feature/login` 和 `fix/login`，高亮从 `f` 一直到 `login` 结尾

#### Scenario: 驼峰匹配

- **WHEN** 签出列表中有 `featureLogin`、`feature-login`、`dev`，用户输入 `fl`
- **THEN** 只剩 `featureLogin` 和 `feature-login`；前者的 `f` 和 `L`、后者的 `f` 和 `-` 后面的 `l` 分别高亮

### Requirement: 键盘与鼠标操作

快速选择框 SHALL 支持：↑ / ↓ 在可选条目之间移动高亮（到头时循环），⌘↑ / ⌘↓ 跳到第一个 / 最后一个，PageUp / PageDown 翻页；回车 SHALL 确认键盘高亮的条目，与鼠标停在哪一行无关；单击 SHALL 确认被点击的条目。确认后快速选择框关闭并执行该条目的操作；Esc、点击快速选择框以外的区域或窗口失去焦点时 SHALL 关闭且不执行任何操作。分隔线和组名 SHALL 不可被选中。

#### Scenario: Esc 取消

- **WHEN** 签出列表打开，用户按 Esc
- **THEN** 快速选择框关闭，仓库不发生任何变化

#### Scenario: 回车确认

- **WHEN** 用户用 ↓ 把高亮移到 `dev` 后按回车
- **THEN** 快速选择框关闭并签出 `dev`

#### Scenario: 鼠标停在别处时按回车

- **WHEN** 用户用 ↓ 把高亮移到 `dev`，鼠标停在 `test` 那一行上，然后按回车
- **THEN** 签出的是 `dev`，不是 `test`

### Requirement: 输入框模式

需要用户输入文字时（如分支名），SHALL 在同一位置显示输入框：带占位文字，输入框下方显示提示文字（如「请提供新的分支名称」）。系统可以在每次输入后给出校验结果：错误信息（如分支已存在）以错误样式显示，提示信息（如「新分支将为“a-b”」）以提示样式显示；两者都只是提示，回车 SHALL 照样接受输入（与 VS Code 分支名输入框相同），由调用方决定接下来怎么做。输入框可以带初始值并预先选中其中一段文字。回车接受，Esc 取消；与快速选择框不同，点击外部或窗口失去焦点时输入框 SHALL 保持打开（VS Code 的分支名输入框也是这样，避免切出去查名字时丢失输入）。

#### Scenario: 名称已存在

- **WHEN** 已有分支 `dev`，用户在新分支名输入框中输入 `dev`
- **THEN** 输入框下方以错误样式显示「分支“dev”已存在」；按回车后输入框关闭，接下来按 `branches` 的「创建新分支」由 git 拒绝并报错

#### Scenario: 含空格的名称

- **WHEN** 用户输入 `fix login bug`
- **THEN** 输入框下方显示「新分支将为“fix-login-bug”」，按回车创建 `fix-login-bug`

## ADDED Requirements

### Requirement: 按匹配质量排序

「选择一个 ref 以从中创建分支」和「选取要将分支“x”发布到的远程:」两个快速选择框（VS Code 中保持默认 `sortByLabel` 的列表）输入了文字时，SHALL 不再显示组名和分隔线，所有条目按匹配质量排序：名称匹配的在前，始终显示但不匹配的在后；名称匹配的条目里，以输入开头的在前（都以输入开头时名称短的在前），其次是以输入结尾的，其余按名称的自然顺序（不区分大小写，数字按数值比较）。其它快速选择框（签出、分离签出、合并、变基、删除分支、删除远程分支）保持原有的顺序和分组。

#### Scenario: 起点列表按匹配质量排序

- **WHEN** 「选择一个 ref 以从中创建分支」中有本地分支 `main`、`main-next`、`domain` 和远程分支 `origin/main`，用户输入 `main`
- **THEN** 列表依次为 `main`、`main-next`、`domain`、`origin/main`、`HEAD`，没有组名和分隔线

#### Scenario: HEAD 始终显示

- **WHEN** 「选择一个 ref 以从中创建分支」打开，用户输入 `dev`
- **THEN** 列表为 `dev`、`HEAD`（`HEAD` 始终显示，不匹配时排在最后）；清空输入后 `HEAD` 回到第一项

#### Scenario: 签出列表保持分组

- **WHEN** 签出列表中有本地分支 `main` 和远程分支 `origin/main`，用户输入 `main`
- **THEN** 先是「分支」组的 `main`，再是「远程分支」组的 `origin/main`，之后是分隔线和创建分支的条目
