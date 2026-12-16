# markdown-preview Specification

## Purpose

让用户在 Whit 的文件标签里把 Markdown 文件切换成排版后的预览来阅读，外观与 VS Code 扩展 Markdown Preview Enhanced 的默认浅色页面一致，链接行为与 VS Code 内置的 Markdown 预览一致，并能随时回到源码的对应位置。

## Requirements

### Requirement: 打开预览

当前标签是 Markdown 文件的文件标签、显示源码时，标签栏右侧 SHALL 显示「打开预览」按钮（图标 `preview`）。点击按钮或按 ⇧⌘V SHALL 让同一个标签改为显示预览，键盘焦点移到预览。Markdown 文件按扩展名判断（不区分大小写），与 VS Code 的 `markdown` 语言相同：`md`、`mkd`、`mkdn`、`mdwn`、`mdown`、`markdown`、`markdn`、`mdtxt`、`mdtext`、`litcoffee`、`ron`、`ronn`、`workbook`。有未保存修改时同样可用。

#### Scenario: 点击按钮

- **WHEN** 当前标签是 `客户端对接文档.md (未跟踪)`，用户点击「打开预览」
- **THEN** 同一个标签显示排版后的文档，标签数量、位置和标题不变，按钮变为「显示源」

#### Scenario: 快捷键

- **WHEN** 光标在 `README.md` 的编辑器中，用户按 ⇧⌘V
- **THEN** 该标签显示预览，按 ⌘A、⌘C 复制的是预览中的文字

#### Scenario: 不是 Markdown 文件

- **WHEN** 当前标签是 `main.ts`，用户按 ⇧⌘V
- **THEN** 标签内容不变，标签栏右侧没有「打开预览」按钮

#### Scenario: diff 标签

- **WHEN** 当前标签是 `README.md (工作树)` diff 标签
- **THEN** 标签栏右侧没有「打开预览」按钮

#### Scenario: 无法显示的文件

- **WHEN** 用户打开一个内容是二进制数据的 `data.md`
- **THEN** 显示无法显示的提示，没有「打开预览」按钮

### Requirement: 从右键菜单打开预览

资源管理器中 Markdown 文件行的右键菜单，以及对应磁盘上 Markdown 文件的标签的右键菜单，SHALL 提供「打开预览」（VS Code 的 `markdown.showPreview`）。选择后 SHALL 以普通标签打开该文件并显示预览，键盘焦点移到预览；该文件的标签已打开时切换过去并改为显示预览。已经显示预览的标签、只对应 git 版本的标签（暂存的 diff、HEAD 或暂存区版本）和磁盘上已删除的文件 SHALL 不显示该项。

#### Scenario: 资源管理器中没有打开的文件

- **WHEN** `docs/a.md` 没有打开，用户在资源管理器中右键它并选择「打开预览」
- **THEN** 新增 `a.md` 普通标签，直接显示预览，键盘焦点在预览中

#### Scenario: 已经打开源码

- **WHEN** `a.md` 标签显示着源码、有未保存修改，当前标签是 `b.rs`，用户在资源管理器中对 `a.md` 选择「打开预览」
- **THEN** 切换到 `a.md` 标签并显示预览，内容包含未保存的修改，标签数量不变

#### Scenario: 工作树 diff 标签

- **WHEN** 用户在 `README.md (工作树)` diff 标签上右键选择「打开预览」
- **THEN** 打开 `README.md` 的文件标签并显示预览，diff 标签保留

#### Scenario: 暂存的 diff 标签

- **WHEN** 用户在 `README.md (索引)` diff 标签上右键
- **THEN** 菜单中没有「打开预览」

#### Scenario: 已经在预览

- **WHEN** 用户在显示着预览的 `a.md` 标签上右键
- **THEN** 菜单中没有「打开预览」

#### Scenario: 文件夹和其他文件

- **WHEN** 用户在资源管理器中右键 `docs` 文件夹或 `main.ts`
- **THEN** 菜单中没有「打开预览」

### Requirement: 显示源

标签显示预览时，标签栏右侧 SHALL 显示「显示源」按钮（图标 `go-to-file`），点击后同一个标签回到源码，键盘焦点移到编辑器。源码的光标、选区、折叠、撤销历史和未保存修改 SHALL 与进入预览前相同。在预览中按 ⇧⌘V SHALL 不起作用。

#### Scenario: 回到源码

- **WHEN** 用户在 `a.md` 中输入了文字但没有保存，打开预览后点击「显示源」
- **THEN** 回到源码，刚输入的文字还在，按 ⌘Z 可以撤销

#### Scenario: 预览中再按快捷键

- **WHEN** `a.md` 显示着预览，用户按 ⇧⌘V
- **THEN** 仍然显示预览

### Requirement: 预览的内容

预览 SHALL 显示编辑器中的当前文字，包括未保存的修改。预览打开期间文字发生变化时（文件在磁盘上被修改后重新载入，或还原），预览 SHALL 自动更新并停在原来的阅读位置。预览不能编辑；未保存圆点、保存、关闭前询问等与显示源码时相同。

#### Scenario: 未保存的修改

- **WHEN** 用户把 `a.md` 第一行改成 `# 新标题`，不保存就打开预览
- **THEN** 预览的第一个标题是「新标题」，标签上仍有未保存圆点

#### Scenario: CLI 改写了文件

- **WHEN** `a.md` 显示着预览并滚到中部，没有未保存修改，CLI 在文件末尾追加了一节
- **THEN** 1 秒内预览中出现新的一节，视口中的内容不跳动

#### Scenario: 在预览中保存

- **WHEN** `a.md` 有未保存修改并显示着预览，用户按 ⌘S
- **THEN** 修改写入文件，未保存圆点消失，仍然显示预览

#### Scenario: 大文件

- **WHEN** 用户对一个 5 MB 的 Markdown 文件点击「打开预览」
- **THEN** 解析期间窗口仍能响应点击和滚动，解析完成后显示内容

### Requirement: 支持的写法

预览 SHALL 排版 CommonMark 和 GitHub 扩展的写法：标题、段落、粗体、斜体、删除线、行内代码、带语法高亮的代码块、引用、有序和无序列表、任务列表、表格、分隔线、链接（包括直接写出的网址）和图片，以及 `<br>`、`<img>`、`<kbd>` 等基本 HTML 标签。段落内的单个换行 SHALL 显示为换行。文件开头的 front matter SHALL 不显示。脚本 MUST NOT 被执行。

#### Scenario: 表格

- **WHEN** 文档中有三列的表格，单元格里有行内代码
- **THEN** 预览显示为对齐的表格，行内代码有底色

#### Scenario: front matter

- **WHEN** 文档以 `---`、`title: x`、`---` 开头，后面是 `# 正文`
- **THEN** 预览的第一项内容是标题「正文」

#### Scenario: 任务列表

- **WHEN** 文档中有 `- [x] 完成`，用户点击它的复选框
- **THEN** 复选框显示为勾选，点击不改变文档

#### Scenario: 脚本

- **WHEN** 文档中有 `<script>alert(1)</script>`
- **THEN** 没有任何脚本运行，其余内容照常显示

#### Scenario: Mermaid 代码块

- **WHEN** 文档中有语言标为 `mermaid` 的代码块
- **THEN** 按普通代码块显示它的源文字

### Requirement: 预览的外观

预览的字体、字号、间距和颜色 SHALL 与 VS Code 扩展 Markdown Preview Enhanced 0.8.14 在默认设置下（`github-light` 主题）相同，不随 Whit 的深色主题变化：白色背景、`#333333` 文字，Helvetica Neue 16px、行高 1.6，四周留白 32px；标题为黑色、没有分隔线；表格有完整的网格线；代码块是浅灰底色和 GitHub 浅色配色。宽度超出的段落自动换行；代码块不换行，SHALL 可以横向滚动。标签栏、面包屑和窗口其他部分保持深色。最后一行 SHALL 可以滚动到视口顶部。

#### Scenario: 与扩展对照

- **WHEN** 同一份包含各级标题、列表、表格、引用和代码块的文档，分别在 Whit 和装有该扩展的 VS Code 中以相同宽度预览
- **THEN** 字号、颜色、边框、内边距和换行位置相同

#### Scenario: 窄窗口

- **WHEN** 用户把窗口拖窄
- **THEN** 段落重新换行，代码块中的长行不换行，没有出现整页的横向滚动条

#### Scenario: 单个换行

- **WHEN** 文档中相邻两行是 `第一行`、`第二行`，中间没有空行
- **THEN** 预览中分两行显示

### Requirement: 保持阅读位置

进入预览时，预览 SHALL 滚动到源码第一可见行所在的内容；回到源码时，源码的第一可见行 SHALL 对应预览顶部的内容。预览没有滚动过时，源码 SHALL 停在进入预览前的滚动位置。表格、列表、代码块等占多行的内容按行数比例估算位置。

#### Scenario: 进入预览

- **WHEN** 源码的第一可见行是第 120 行的 `## 2.2 参数`，用户打开预览
- **THEN** 「2.2 参数」标题在预览视口的顶部

#### Scenario: 滚动后回到源码

- **WHEN** 用户在预览中滚动，使第 300 行的标题位于顶部，然后点击「显示源」
- **THEN** 源码的第一可见行是第 300 行

#### Scenario: 没有滚动

- **WHEN** 用户打开预览后不滚动，直接点击「显示源」
- **THEN** 源码的滚动位置和进入预览前完全相同

### Requirement: 双击回到源码

在预览中双击链接以外的内容时，标签 SHALL 回到源码，光标放在对应源码行的行首，该行不在可见范围内时在视口中居中（VS Code 的 `markdown.preview.doubleClickToSwitchToEditor`，默认开启）。

#### Scenario: 双击段落

- **WHEN** 用户在预览中双击源码第 45 行的段落
- **THEN** 显示源码，光标在第 45 行行首，该行可见

#### Scenario: 双击链接

- **WHEN** 用户双击预览中的链接
- **THEN** 按点击链接处理，不回到源码

### Requirement: 跳转到某一行时回到源码

标签显示预览时，需要定位到文件中某个位置的操作（例如从同一文件的 diff 标签「打开文件」）SHALL 先让标签回到源码，再按原有规则定位。不带位置的打开或切换标签 SHALL 保持预览。

#### Scenario: 从 diff 带位置打开

- **WHEN** `a.md` 的文件标签显示着预览，当前标签是 `a.md (工作树)`，光标在右侧第 40 行，用户点击「打开文件」
- **THEN** 切换到 `a.md` 文件标签，显示源码，光标在第 40 行

#### Scenario: 切换标签

- **WHEN** `a.md` 显示着预览，用户切到 `b.rs` 再切回来
- **THEN** `a.md` 仍是预览，滚动位置不变

### Requirement: 预览中的链接

单击链接时，`http`、`https`、`mailto` 链接 SHALL 用系统默认程序打开；`#标题` SHALL 滚动到对应标题；相对路径以文档所在目录为准，以 `/` 开头的以打开的文件夹为根。指向 Markdown 文件的 SHALL 以普通标签打开它并显示预览，带 `#标题` 时滚动到该标题；指向其他文件的以普通标签打开，`#L10` 形式定位到该行；指向仓库内文件夹的在资源管理器中定位。其他协议的链接 SHALL 不起作用。

#### Scenario: 打开网页

- **WHEN** 用户单击 `[文档](https://example.com)`
- **THEN** 系统默认浏览器打开该网址，Whit 的标签不变

#### Scenario: 另一个 Markdown 文件

- **WHEN** `docs/a.md` 的预览中有 `[后端](./后端对接文档.md#参数)`，用户单击它
- **THEN** 打开 `docs/后端对接文档.md` 标签，显示预览，「参数」标题在顶部

#### Scenario: 代码文件的某一行

- **WHEN** 用户单击 `[入口](../src/main.ts#L10)`
- **THEN** `src/main.ts` 以普通标签打开，光标在第 10 行

#### Scenario: 文件不存在

- **WHEN** 用户单击指向不存在文件的链接
- **THEN** 打开该文件的标签，显示系统给出的读取失败原因

#### Scenario: 不支持的协议

- **WHEN** 用户单击 `[x](javascript:alert(1))` 或 `[x](file:///etc/hosts)`
- **THEN** 什么都不发生

### Requirement: 标题锚点

`#标题` 的匹配规则 SHALL 与 VS Code 相同：标题文字去掉首尾空白、转为小写、去掉标点、空格换成 `-`，标题里的图片按替代文字计入；同名标题从第二个起依次加 `-1`、`-2`。链接中的百分号编码先解码，比较时不区分大小写。找不到对应标题时 SHALL 不滚动。

#### Scenario: 中文标题

- **WHEN** 文档有标题 `## 2.1 唤起链接`，用户单击 `[跳转](#21-唤起链接)`
- **THEN** 该标题滚动到视口顶部

#### Scenario: 同名标题

- **WHEN** 文档有两个 `## 示例`，用户单击 `[第二个](#示例-1)`
- **THEN** 第二个「示例」滚动到视口顶部

#### Scenario: 没有对应的标题

- **WHEN** 用户单击 `[x](#不存在)`
- **THEN** 滚动位置不变

### Requirement: 预览中的图片

本地图片 SHALL 显示在文档中，路径规则与链接相同，宽度超过内容区时等比缩小。支持的格式见 `file-editor` 的「图片预览」。网络图片 MUST NOT 被下载，网络图片和无法读取的图片 SHALL 在原位置显示替代文字。

#### Scenario: 相对路径的图片

- **WHEN** `docs/a.md` 中有 `![流程](images/flow.png)`，文件存在
- **THEN** 预览在该位置显示 `docs/images/flow.png`

#### Scenario: 网络图片

- **WHEN** README 中有 `![build](https://img.shields.io/x.svg)`
- **THEN** 显示文字「build」，Whit 没有发出网络请求

#### Scenario: 图片不存在

- **WHEN** 文档引用了不存在的 `missing.png`，替代文字是「架构图」
- **THEN** 显示文字「架构图」，其余内容照常显示

### Requirement: 预览的键盘滚动

预览有键盘焦点时，↑↓ SHALL 滚动 40 像素，PageUp、PageDown、⇧空格、空格滚动一屏的 87.5%，Home、End、⌘↑、⌘↓ 滚动到开头或末尾，与 VS Code 预览（Chromium 页面）相同。

#### Scenario: 空格翻页

- **WHEN** 预览有焦点，用户按空格
- **THEN** 内容向下滚动约一屏，上一屏的最后几行仍然可见

#### Scenario: 到末尾

- **WHEN** 预览有焦点，用户按 ⌘↓
- **THEN** 滚动到文档末尾

### Requirement: 默认显示方式

新打开一个 Markdown 文件的文件标签时，显示方式 SHALL 取决于设置 `markdown.defaultView`（见 `settings` 的「设置项」）：`preview`（默认）直接显示预览，`source` 显示源码。从资源管理器、源代码管理、「打开...」和 ⇧⌘T 打开时都适用。键盘焦点的去向 SHALL 与显示源码时相同：单击时留在原处，以普通方式打开时移到预览。

以下情况 SHALL 不按设置：

- 文件的标签已经打开：保持它当前的显示方式。修改设置也不改变已经打开的标签。
- 打开时指定了位置（搜索结果、从 diff 带位置「打开文件」）：显示源码并定位。
- 从源代码管理打开「合并更改」中的文件：显示源码，标签已打开并显示着预览时也回到源码。
- 恢复文件夹的工作状态：见 `workbench-layout` 的「恢复文件夹的工作状态」。
- 「另存为...」：新标签沿用原标签的显示方式。

#### Scenario: 默认显示预览

- **WHEN** `settings.json` 里没有 `markdown.defaultView`，用户在资源管理器中单击没有打开的 `a.md`
- **THEN** 新标签直接显示预览，标签栏右侧是「显示源」按钮，键盘焦点留在资源管理器

#### Scenario: 默认显示源码

- **WHEN** `markdown.defaultView` 为 `source`，用户单击没有打开的 `a.md`
- **THEN** 新标签显示源码，标签栏右侧是「打开预览」按钮

#### Scenario: 已经打开的标签

- **WHEN** `a.md` 显示着预览、`b.md` 已被切到源码，用户把设置改为 `source`，再在资源管理器中依次单击这两个文件
- **THEN** `a.md` 仍是预览，`b.md` 仍是源码

#### Scenario: 打开时指定了位置

- **WHEN** 设置为 `preview`，`a.md` 没有打开，用户在它的 diff 标签中光标位于右侧第 40 行时点击「打开文件」，或在搜索视图中单击它的一条结果
- **THEN** `a.md` 显示源码并定位到那一处

#### Scenario: 有冲突的文件

- **WHEN** 设置为 `preview`，用户单击「合并更改」中的 `a.md`
- **THEN** 显示源码，可以看到冲突标记

#### Scenario: 重新打开关闭的标签

- **WHEN** 设置为 `preview`，用户关闭显示着源码的 `a.md`，再按 ⇧⌘T
- **THEN** `a.md` 显示预览

#### Scenario: 另存为

- **WHEN** 设置为 `preview`，用户在 `a.md` 的源码中通过「另存为...」存为 `b.md`
- **THEN** `b.md` 的标签显示源码
