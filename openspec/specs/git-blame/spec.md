# git-blame Specification

## Purpose

按 VS Code 1.117 git 扩展的 blame，在编辑文件时显示光标所在行最后由哪次提交、哪位作者在何时修改。显示位置有两处：行尾的灰字和状态栏，悬停可看提交详情，并能打开那次提交。

## Requirements

### Requirement: 适用范围

blame SHALL 只作用于当前标签是文件标签、且该文件是打开的仓库中已跟踪文件的情况。以下情况 SHALL 不显示任何 blame，状态栏 blame 项也隐藏：

- 当前标签是 diff 标签、提交标签、设置标签，或没有标签。
- 文件在仓库外、未跟踪或被忽略。
- 仓库还没有任何提交。
- 文件无法在编辑器中显示（二进制或编码不支持）。
- 文件标签显示着 Markdown 预览（见 `markdown-preview`）。

#### Scenario: 仓库外的文件

- **WHEN** 用户打开 `settings.json`（在仓库外）并把光标移到第 2 行
- **THEN** 行尾没有灰字，状态栏没有 blame 项

#### Scenario: 未跟踪的文件

- **WHEN** 用户打开新建的、还没有 `git add` 的 `new.rs`，把光标移到第 3 行
- **THEN** 行尾没有灰字，状态栏没有 blame 项

#### Scenario: 切到 diff 标签

- **WHEN** `a.rs` 文件标签显示着 blame，用户切到「b.rs (工作树)」diff 标签
- **THEN** 状态栏的 blame 项消失；切回 `a.rs` 后重新出现

#### Scenario: Markdown 预览

- **WHEN** 已跟踪的 `a.md` 显示着 blame，用户打开它的预览
- **THEN** 预览中没有灰字，状态栏的 blame 项消失；回到源码后重新出现

### Requirement: blame 信息的来源

每一行的 blame SHALL 按以下规则得到：

- 对文件在 HEAD 提交中的版本做 blame。
- 再把编辑器当前内容（含未保存的修改）的行号对应到 HEAD 版本的行号，对应不上的行按「未提交的行」处理。
- `git.blame.ignoreWhitespace` 为 `true` 时，只改空白的提交 SHALL 不算作修改。

HEAD 指向的提交变化时（提交、签出、拉取、变基等），以及 `git.blame.ignoreWhitespace` 改变时，正在显示的 blame SHALL 随之更新。

#### Scenario: 编辑后行号仍然对得上

- **WHEN** `a.rs` 第 10 行最后由提交 `945f4be` 修改，用户在第 1 行前插入两行（未保存），把光标移到现在的第 12 行
- **THEN** 第 12 行显示的仍是 `945f4be` 的 blame

#### Scenario: 提交后更新

- **WHEN** 第 5 行显示「尚未提交」，用户暂存并提交了这一行的修改，光标还在第 5 行
- **THEN** 第 5 行改为显示刚才那次提交的标题、作者和「现在」

#### Scenario: 忽略空白

- **WHEN** 第 8 行最近一次提交只改了缩进，用户把 `git.blame.ignoreWhitespace` 设为 `true`
- **THEN** 第 8 行改为显示改缩进之前、最后修改它内容的那次提交

### Requirement: 未提交的行

对不上 HEAD 版本的行 SHALL 按以下规则显示：

- 该行有未暂存或未保存的修改：显示「尚未提交」。
- 该行的修改已全部暂存：显示「尚未提交(暂存)」。

「尚未提交」SHALL 只在光标移动后显示。在一行上打字时，这一行 SHALL 不显示 blame，以免灰字随输入闪烁。「尚未提交(暂存)」不受此限制。

#### Scenario: 打字时不显示

- **WHEN** 用户在第 3 行行尾输入字符
- **THEN** 第 3 行行尾没有灰字；用户按 ↓ 再按 ↑ 回到第 3 行后，显示「尚未提交」

#### Scenario: 已暂存的修改

- **WHEN** 第 4 行的修改已经暂存，工作区里这一行没有再改，用户把光标移到第 4 行
- **THEN** 第 4 行行尾显示「尚未提交(暂存)」

### Requirement: 跟随光标

blame SHALL 只显示在光标所在的行上。有多个光标时，每个光标所在的行各显示一个（同一行只显示一个），状态栏只显示主光标所在行。

刚打开或切换到文件标签时，如果只有一个光标、位于第 1 行第 1 列且没有选中文字，SHALL 不显示 blame，直到光标第一次移动。光标移动后，blame SHALL 立即显示，不需要等待 git，只要该文件的 blame 已经读取过。

#### Scenario: 刚打开文件

- **WHEN** 用户在资源管理器中单击 `a.rs`，光标在第 1 行第 1 列
- **THEN** 第 1 行行尾没有灰字，状态栏没有 blame 项；用户按 ↓ 后，第 2 行显示 blame

#### Scenario: 多个光标

- **WHEN** 用户在第 3 行和第 7 行各放一个光标，主光标在第 7 行
- **THEN** 第 3 行和第 7 行行尾各有一段灰字，状态栏显示第 7 行的作者和时间

### Requirement: 行尾灰字

`git.blame.editorDecoration.enabled` 为 `true`（Whit 的默认值）时，blame SHALL 显示在行尾：

- 位置：行内容末尾之后，向右空 50 像素。
- 样式：编辑器字体，颜色为 `editorInlayHint.foreground`（`#969696`）。
- 内容：按 `git.blame.editorDecoration.template` 格式化，默认 `${subject}, ${authorName} (${authorDateAgo})`。未提交的行显示「尚未提交」或「尚未提交(暂存)」。

灰字 SHALL 不影响文字的编辑、选择和光标位置。设为 `false` 时，SHALL 不显示灰字，状态栏项不受影响。

#### Scenario: 默认显示

- **WHEN** `settings.json` 里没有 blame 相关设置，用户把光标移到 `a.rs` 第 16 行，这一行最后由 4 天前李飞的提交「数字人和声音」修改
- **THEN** 第 16 行行尾向右 50 像素处显示灰色的 `数字人和声音, 李飞 (4 天前)`

#### Scenario: 关闭灰字

- **WHEN** 用户在设置页面取消勾选 Git › Blame › Editor Decoration: Enabled
- **THEN** 行尾的灰字立即消失，状态栏 blame 项仍在

#### Scenario: 点击灰字右侧

- **WHEN** 用户点击第 16 行灰字所在的位置
- **THEN** 光标落在第 16 行行尾，内容不变

### Requirement: 模板

行尾灰字和状态栏项的模板 SHALL 支持以下变量。模板中其它 `${...}` SHALL 原样显示。

| 变量 | 内容 |
|---|---|
| `hash` | 完整提交哈希 |
| `hashShort` | 提交哈希的前 7 个字符 |
| `subject` | 提交信息的第一行，超过 50 个字符时截断并以「…」结尾 |
| `authorName` | 作者姓名 |
| `authorEmail` | 作者邮箱 |
| `authorDate` | 作者日期，格式如 `2026/11/20 19:06:58` |
| `authorDateAgo` | 距今多久，如 `4 天前`（与分支选择框里的写法相同） |

#### Scenario: 自定义模板

- **WHEN** `git.blame.editorDecoration.template` 设为 `${authorName} [${authorDateAgo}] • ${subject}`，光标在第 16 行
- **THEN** 灰字显示 `李飞 [4 天前] • 数字人和声音`

#### Scenario: 未知变量

- **WHEN** 模板设为 `${authorName} ${foo}`
- **THEN** 灰字显示 `李飞 ${foo}`

#### Scenario: 长标题截断

- **WHEN** 提交信息第一行有 80 个字符，模板含 `${subject}`
- **THEN** 灰字里的标题只显示前 50 个字符，末尾是「…」

### Requirement: 状态栏 blame 项

`git.blame.statusBarItem.enabled` 为 `true`（默认）且主光标所在行有 blame 时，状态栏右侧 SHALL 显示 blame 项，位于「行 x，列 y」左边，内容为 `git-commit` 图标加按 `git.blame.statusBarItem.template` 格式化的文字，默认 `${authorName} (${authorDateAgo})`。

- 普通的行：点击 SHALL 打开该提交（见 `commit-diff`），悬停 SHALL 显示详情卡片。
- 未提交的行：文字为「尚未提交」或「尚未提交(暂存)」，悬停提示「Git 责任信息」，点击不做任何事。
- 设为 `false` 时 SHALL 不显示该项。

#### Scenario: 状态栏显示

- **WHEN** 光标在第 16 行，这一行最后由 4 天前李飞的提交修改
- **THEN** 状态栏右侧在 `行 16，列 31` 左边显示提交图标和 `李飞 (4 天前)`

#### Scenario: 点击打开提交

- **WHEN** 用户点击状态栏的 blame 项
- **THEN** 打开该提交的提交标签，并滚动到 `a.rs` 的改动

#### Scenario: 未提交的行

- **WHEN** 主光标所在行有未保存的修改，光标移动到这一行
- **THEN** 状态栏 blame 项显示提交图标和「尚未提交」，点击它没有反应

### Requirement: 详情卡片

详情卡片 SHALL 自上而下显示：

- 账户图标、粗体作者名、时钟图标、相对时间和括号里的完整时间（如 `4 天前 (2026年11月20日 19:06)`）。
- 每位共同创作者（来自提交信息的 `Co-authored-by` 行）：账户图标、粗体姓名和斜体的「(共同创作者)」。
- 完整的提交信息，保留换行。
- 分隔线，然后是改动统计：`已更改 N 个文件`；有插入时加 `, N 行插入(+)`，颜色 `#81B88B`；有删除时加 `, N 行删除(-)`，颜色 `#C74E39`。只有 1 行时写作 `1 个插入(+)` / `1 个删除(-)`。
- 分隔线，然后是按钮行（见「详情卡片的按钮」）。

#### Scenario: 卡片内容

- **WHEN** 用户悬停在第 16 行的灰字上，这一行来自提交 `945f4be`：作者李飞，提交信息两行，改了 32 个文件，590 行插入，142 行删除
- **THEN** 卡片依次显示 `李飞, 4 天前 (2026年11月20日 19:06)`、两行提交信息、`已更改 32 个文件, 590 行插入(+), 142 行删除(-)`，以及按钮行

### Requirement: 详情卡片的按钮

详情卡片底部 SHALL 依次有：

- 提交图标加短哈希（如 `945f4be`），悬停提示「打开提交」，点击后打开该提交（见 `commit-diff`）。
- 复制图标，悬停提示「复制提交哈希」，点击后把完整哈希复制到剪贴板。
- 竖线分隔，然后是齿轮图标，悬停提示「打开“设置”」，点击后打开设置页面，并在搜索框中填入 `git.blame`。

#### Scenario: 复制哈希

- **WHEN** 用户在卡片上点击复制图标
- **THEN** 剪贴板内容为该提交的 40 位完整哈希

#### Scenario: 打开设置

- **WHEN** 用户在卡片上点击齿轮图标
- **THEN** 编辑区打开或切换到设置标签，搜索框内容为 `git.blame`，列表只显示 6 个 blame 设置

### Requirement: 悬停行尾灰字显示卡片

鼠标在行尾灰字上停留片刻后，SHALL 在灰字附近弹出详情卡片。鼠标可以移入卡片并点击其中的按钮；离开灰字和卡片后，卡片 SHALL 关闭。

- 未提交的行 SHALL 不弹出卡片。
- `git.blame.editorDecoration.disableHover` 为 `true` 时，悬停灰字 SHALL 不弹出卡片；状态栏 blame 项的卡片不受影响。

#### Scenario: 悬停弹出

- **WHEN** 鼠标移到第 16 行的灰字上并停住
- **THEN** 弹出详情卡片；鼠标移进卡片点击短哈希，打开该提交

#### Scenario: 禁用悬停

- **WHEN** `git.blame.editorDecoration.disableHover` 为 `true`，鼠标停在灰字上
- **THEN** 不弹出卡片；鼠标停在状态栏 blame 项上时仍弹出卡片
