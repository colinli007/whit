## ADDED Requirements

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
