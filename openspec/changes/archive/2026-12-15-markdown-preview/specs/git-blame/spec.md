# git-blame Specification Delta

## MODIFIED Requirements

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
