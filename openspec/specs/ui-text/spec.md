# ui-text Specification

## Purpose

Whit 界面文字的统一基准：与 VS Code 有对应的文字，逐字照 VS Code 1.117 装上能安装在 1.117 上的最新官方中文语言包后显示的内容，没有译文的保持英文；VS Code 没有对应的文字，按 Whit 自有文字的写法另行约定，并都能用核对脚本检查。

## Requirements

### Requirement: 界面文字以 VS Code 中文版为准

Whit 界面上与 VS Code 有对应的文字（菜单项、按钮、提示、确认框、设置说明、快速选择框等），SHALL 与 VS Code 1.117 装上能安装在 1.117 上的最新官方中文语言包（`MS-CEINTL.vscode-language-pack-zh-hans` 1.110.2026050117）后显示的文字逐字相同，包括标点、空格和省略号的写法。对应关系按 VS Code 里实际显示这段文字的来源确定：VS Code 本体的文字按模块和键名，git 扩展的菜单命令按命令的标题键，git 扩展的提示按英文原文。语言包里没有这个键的，以及 VS Code 源码里没有走翻译、直接写死的英文，SHALL 显示英文原文。同一个英文在不同模块里译法不同时，以 VS Code 在这个位置用的那一个为准。

#### Scenario: 语言包的原文照用

- **WHEN** 用户放弃「更改」组里修改过的 `a.rs`
- **THEN** 确认框为「是否确实要放弃“a.rs”中的更改?」，而不是改写后的「确定要放弃 'a.rs' 中的更改吗?」

#### Scenario: 同一个英文在不同位置

- **WHEN** 用户分别打开源代码管理改动行的右键菜单和标签的右键菜单
- **THEN** 前者显示 git 扩展的「在查找器中显示」，后者显示 VS Code 本体的「在 Finder 中显示」

#### Scenario: 写死的英文

- **WHEN** 用户同时放弃一个修改过的文件和一个未跟踪的文件
- **THEN** 确认框正文最后两行是英文「This is IRREVERSIBLE!」「Your current working set will be FOREVER LOST if you proceed.」，与 VS Code 一样

### Requirement: Whit 自有的文字

VS Code 没有对应的文字（例如欢迎页的介绍、找不到 git 命令之类 Whit 自己的错误）SHALL 使用简体中文，措辞和标点跟随 VS Code 中文版的习惯：问句用半角问号，提示句以「。」结尾，菜单里打开对话框的项以「...」结尾。

#### Scenario: Whit 自己的错误

- **WHEN** 本机没有安装 git，用户打开一个文件夹
- **THEN** 提示是中文，不是英文
