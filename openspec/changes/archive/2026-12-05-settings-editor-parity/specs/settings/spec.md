## MODIFIED Requirements

### Requirement: 拒绝写入

在以下情况下修改设置时，系统 SHALL 不写入文件、不改变当前设置：

- `settings.json` 有语法错误（文件在编辑器中打开着时按编辑器里的内容判断）。
- 通过询问框修改，而 `settings.json` 在 Whit 的编辑器中有未保存的修改。通过设置页面修改时不拒绝，见「设置页面写入时先保存」。

拒绝后的提示 SHALL 与 VS Code 1.117 相同，按修改的来源区分：

- 设置页面：错误通知「无法写入用户设置。请打开用户设置并清除错误或警告，然后重试。」，按钮「打开设置」，一直显示到用户点击按钮或关闭它。
- 智能提交询问框的「始终」「从不」：不提示，这次的选择照常生效，只是没有记住。
- 同步确认框的「确定，不再显示」：弹出模态错误框「Git: <拒绝的原因>」，按钮「打开 GIT 日志」「取消」，这次同步不执行（按 `source-control` 的「git 操作失败的提示」）。

#### Scenario: 编辑器里有未保存的修改

- **WHEN** `settings.json` 在编辑器中有未保存的修改（加了 `"git.confirmSync": false`），用户在设置页面勾选 Git: Enable Smart Commit
- **THEN** 不弹出通知；`settings.json` 被保存，文件里同时有 `"git.confirmSync": false` 和 `"git.enableSmartCommit": true`，编辑器标签不再显示未保存圆点，复选框保持勾选

#### Scenario: 询问框写入时有未保存的修改

- **WHEN** `settings.json` 在编辑器中有未保存的修改，用户在同步确认框中选择「确定，不再显示」
- **THEN** 弹出模态错误框「Git: 由于该文件具有未保存的更改，因此无法写入到用户设置。请先保存该用户设置文件，然后重试。」，按钮为「打开 GIT 日志」「取消」；同步不执行，`git.confirmSync` 仍为 `true`

#### Scenario: 智能提交询问框写入失败

- **WHEN** `settings.json` 在编辑器中有未保存的修改，暂存区为空，用户提交时在智能提交询问框中选择「始终」
- **THEN** 不弹出任何提示，全部更改被暂存并提交；`settings.json` 里没有写入 `git.enableSmartCommit`

#### Scenario: 文件有语法错误时修改

- **WHEN** `settings.json` 有语法错误，用户在设置页面把活动栏位置改为 `top`
- **THEN** 弹出「无法写入用户设置…」通知，活动栏位置不变，文件内容不变

#### Scenario: 编辑器里的内容有语法错误

- **WHEN** `settings.json` 在编辑器中有未保存的修改，且删掉了一个右花括号，用户在设置页面勾选 Git: Enable Smart Commit
- **THEN** 弹出「无法写入用户设置…」通知；编辑器里的修改没有被保存，磁盘上的文件不变

#### Scenario: 通知不自动消失

- **WHEN** 弹出「无法写入用户设置…」通知后，用户 30 秒内没有操作
- **THEN** 通知仍在；点击「打开设置」后通知关闭，编辑器打开 `settings.json`

## ADDED Requirements

### Requirement: 设置页面写入时先保存

通过设置页面修改设置时，如果 `settings.json` 在 Whit 的编辑器中有未保存的修改，且编辑器里的内容没有语法错误，系统 SHALL 先保存该文件（包括用户未保存的修改），再写入这次修改，不弹出通知（VS Code 设置页面的 `handleDirtyFile: "save"`）。保存时发现磁盘上的文件已被外部修改，SHALL 放弃编辑器中未保存的修改，按磁盘内容写入这次修改。保存因其它原因失败时，SHALL 弹出保存失败的通知，不写入。

#### Scenario: 保存时磁盘上的文件较新

- **WHEN** `settings.json` 在编辑器中有未保存的修改，同时被外部程序改过，用户在设置页面勾选 Git: Enable Smart Commit
- **THEN** 编辑器中的未保存修改被放弃，内容变为磁盘上的版本加上 `"git.enableSmartCommit": true`，不弹出「文件内容较新」的通知
