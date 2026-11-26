## MODIFIED Requirements

### Requirement: 设置项

系统 SHALL 只提供下表中的设置，以及「diff 编辑器设置」中的设置。默认值与 VS Code 1.117 相同，注明「与 VS Code 不同」的除外：

| 设置 ID | 类型 | 默认值 | 作用 |
|---|---|---|---|
| `workbench.activityBar.location` | `default` / `top` / `bottom` / `hidden` | `default` | 活动栏的位置，见 `explorer` 的「活动栏与侧栏视图」 |
| `git.enableSmartCommit` | 布尔 | `false` | 没有暂存的更改时，直接提交所有更改 |
| `git.suggestSmartCommit` | 布尔 | `true` | 没有暂存的更改时，询问是否提交所有更改 |
| `git.confirmSync` | 布尔 | `true` | 同步前确认 |
| `git.blame.editorDecoration.enabled` | 布尔 | `true`（与 VS Code 不同：VS Code 为 `false`） | 在光标所在行的行尾显示 blame，见 `git-blame` 的「行尾灰字」 |
| `git.blame.editorDecoration.template` | 字符串 | `${subject}, ${authorName} (${authorDateAgo})` | 行尾 blame 的模板，见 `git-blame` 的「模板」 |
| `git.blame.editorDecoration.disableHover` | 布尔 | `false` | 悬停行尾 blame 时不弹出详情卡片 |
| `git.blame.statusBarItem.enabled` | 布尔 | `true` | 在状态栏显示 blame |
| `git.blame.statusBarItem.template` | 字符串 | `${authorName} (${authorDateAgo})` | 状态栏 blame 的模板 |
| `git.blame.ignoreWhitespace` | 布尔 | `false` | 计算 blame 时忽略只改空白的提交 |

#### Scenario: 默认的活动栏位置

- **WHEN** `settings.json` 里没有 `workbench.activityBar.location`
- **THEN** 活动栏在侧栏左侧竖排显示

#### Scenario: 默认显示行尾 blame

- **WHEN** `settings.json` 里没有 `git.blame.editorDecoration.enabled`，用户在已跟踪的文件里移动光标
- **THEN** 光标所在行的行尾显示 blame 灰字

#### Scenario: 模板的值类型不对

- **WHEN** `settings.json` 中有 `"git.blame.statusBarItem.template": 42`
- **THEN** 状态栏 blame 项按默认模板 `${authorName} (${authorDateAgo})` 显示

## ADDED Requirements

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
