# Spec Delta

## ADDED Requirements

### Requirement: 从外部打开文件

系统交来 `file://` 地址时（例如 `open -a Whit <文件>`），应用 SHALL 把地址解码成本地路径，以普通标签（不是预览标签）打开该文件，并把 Whit 和目标窗口提到最前。一次交来多个文件时 SHALL 全部打开。文件已在目标窗口的标签里时 SHALL 切换到那个标签。Markdown 文件显示预览还是源码由 `markdown.defaultView` 决定。文件夹地址和其他不认识的链接 SHALL 只记日志，不改变任何窗口。

#### Scenario: 路径含中文和空格

- **WHEN** Whit 正在运行，用户执行 `open -a Whit "/tmp/中文 目录/成稿_待审.md"`
- **THEN** 窗口打开 `成稿_待审.md` 的普通标签并显示其内容，Whit 来到最前

#### Scenario: 一次打开多个文件

- **WHEN** 用户执行 `open -a Whit a.txt b.txt`，两个文件都不属于已打开的仓库
- **THEN** 最前面的窗口有 `a.txt` 和 `b.txt` 两个标签，当前标签是 `b.txt`

#### Scenario: 文件已经打开

- **WHEN** 目标窗口的标签依次为 `a.txt`、`b.txt`，当前是 `b.txt`，用户执行 `open -a Whit a.txt`
- **THEN** 当前标签变为 `a.txt`，没有新增标签

#### Scenario: 传入文件夹

- **WHEN** 用户执行 `open -a Whit ~/code/app`，其中 `~/code/app` 是文件夹
- **THEN** 所有窗口的仓库和标签不变

### Requirement: 从外部打开文件时选择窗口

从外部打开文件时，系统 SHALL 依次选择：仓库根目录是该文件上级目录的窗口，有多个时取层级最深的；最前面的窗口，Whit 在后台时指它的窗口中叠放在最上面的那个；一个窗口都没有时，新开一个。系统 MUST NOT 因此切换或替换任何窗口当前的仓库。

#### Scenario: 仓库已在后面的窗口打开

- **WHEN** 窗口一显示仓库 A，窗口二显示仓库 B 且在最前，用户从外部打开 A 中的 `a.txt`
- **THEN** `a.txt` 在窗口一的标签里打开，窗口一来到最前，窗口二不变

#### Scenario: 嵌套的仓库

- **WHEN** 窗口一显示仓库 A，窗口二显示 A 里面的仓库 `A/sub`，用户从外部打开 `A/sub/x.txt`
- **THEN** `x.txt` 在窗口二打开

#### Scenario: 不属于任何已打开的仓库

- **WHEN** 窗口一显示仓库 A，窗口二显示仓库 B 且叠放在窗口一之上，当前使用的是别的应用，用户从外部打开仓库 C 中的 `c.md`
- **THEN** `c.md` 在窗口二的标签里打开，窗口二仍显示仓库 B

#### Scenario: 没有窗口

- **WHEN** Whit 在运行但没有窗口，用户从外部打开 `c.md`
- **THEN** 出现一个没有打开文件夹的新窗口，标签栏只有 `c.md`

### Requirement: 启动时从外部打开文件

Whit 因打开文件而启动时，系统 SHALL 先按 `workbench-layout` 的「启动时恢复窗口」「恢复文件夹的工作状态」恢复，再按「从外部打开文件时选择窗口」打开文件。打开的文件 SHALL 是目标窗口的当前标签，恢复出来的标签保留。

#### Scenario: 恢复后再打开

- **WHEN** 上次退出时窗口一显示仓库 A，标签为 `a.txt`、`b.txt`，当前是 `b.txt`，窗口二显示仓库 B 且在最前；Whit 未运行，用户从外部打开 A 中的 `c.txt`
- **THEN** 两个窗口都恢复；窗口一的标签有 `a.txt`、`b.txt`、`c.txt`，当前是 `c.txt`；窗口一在最前

#### Scenario: 没有可恢复的窗口

- **WHEN** Whit 从未保存过窗口且未运行，用户从外部打开 `c.md`
- **THEN** 只出现一个窗口，标签栏只有 `c.md`
