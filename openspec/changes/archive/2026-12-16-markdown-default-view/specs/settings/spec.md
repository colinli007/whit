## MODIFIED Requirements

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
