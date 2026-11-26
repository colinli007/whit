## MODIFIED Requirements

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
