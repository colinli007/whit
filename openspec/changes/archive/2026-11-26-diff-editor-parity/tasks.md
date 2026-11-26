## 0. 前置条件

- [x] 0.1 确认 `scm-vscode-parity` 已归档，`git-blame` 的进度已知（它的提交标签也用共用的 `DiffState`，也改 `settings.rs` 和设置页）。以合入后的代码为底开始实现。验证：`openspec list` 中没有 `scm-vscode-parity`；`openspec/specs/worktree-diff/spec.md` 的「刷新」已是「diff 标签和 git 版本标签一律保持打开」的版本

## 1. 设置与设置页（design 第 7 条）

- [x] 1.1 在 `src/settings.rs` 增加四个布尔设置：`Values` 字段、`SettingItem` 条目（标题、语言包说明照 `settings-editor` 增量）、`Category::DiffEditor`（父级「文本编辑器」），并排在最前。`diffEditor.ignoreTrimWhitespace` 默认 `false`，在代码注释里写明这是取用户本人 VS Code 配置、有意偏离 VS Code。验证：`settings.rs` 单测覆盖四项的默认值、合法值读取、非法值退回默认值、写回默认值时删除键
- [x] 1.2 设置页按新分类显示四项，目录顺序为「文本编辑器 / 差异编辑器 / 工作台 / 外观 / 扩展 / Git」。验证：`src/workbench/tests/settings_editor.rs` 的「列表内容」测试按新规格改写并通过；新增「目录顺序」测试
- [x] 1.3 检查点：`cargo test`、`cargo clippy -- -D warnings` 通过

## 2. 组件：两侧光标与跳转（design 第 3、10 条）

- [x] 2.1 vendor `diff/state.rs`：`Caret` 扩成左右两侧各一个光标，并记录最后按下的一侧。括号参考线跟随最后按下的一侧；鼠标按下时总是记录光标，不再要求打开参考线；行号区选择结束时，移动选择那一侧的光标。验证：组件单测覆盖三点：在右侧按下后右侧光标改变；在左侧按下后右侧光标不变；参考线测试（`decoration_tests.rs`、`guides` 相关）不回退
- [x] 2.2 按源码计算改动块（右侧起始行；纯删除取删除位置之后的行；文件末尾取最后一行 + 1），实现 `go_to_change(forward)`、`go_to_first_change()`、`has_changes()`，规则照 VS Code `goToDiff`。删除旧的 `next_change` / `previous_change` / `move_change`，改写依赖它们的组件测试。验证：组件单测覆盖五种情况：下一个、上一个、光标在最后一行时回到第一处、纯删除块的起始行、内联与并排下结果相同
- [x] 2.3 居中：从块的第一行往上累加行高，算出顶行和行内偏移；块高于视口时块顶对齐视口顶部。视口尚未测量时记下待居中的块，在首次测量后执行。验证：组件单测用固定行高和视口高，断言块在中间、超高块顶对齐、靠近文件开头时不出现负偏移
- [x] 2.4 折叠参数：创建时 `with_min_collapsed_lines(3)`、`with_expansion_lines(20)`。验证：组件单测按 VS Code `fromDiffs` 的阈值覆盖四个边界：开头 5 行未改动时不折叠，6 行时折叠第 1–3 行；两处改动之间 8 行未改动时不折叠，9 行时折叠中间 3 行
- [x] 2.5 检查点：组件自己的 diff 测试通过（按 README「Bundled gpui-component patches」所说的上游目录布局运行 `cargo test --lib diff::`）；`cargo test`、`cargo clippy -- -D warnings` 通过

## 3. 组件：视图状态与原地更新（design 第 1、2 条）

- [x] 3.1 新增 `DiffViewState` 与 `view_state()`，以及 `show(files, DiffView::{Fresh, Restore})`；`set_files` 改为 `show(files, Fresh)` 的简写。视口锚点存为源码位置加行内偏移，折叠区存为右侧行号区间；文件相同时复用保存的语法高亮结果。验证：组件单测做往返：滚动、展开折叠、选中行、设光标后 `view_state` → `show(Fresh)` → `show(Restore)`，各项都回到原样，且没有重新排队生成高亮
- [x] 3.2 文件内容不同时，用 `similar` 对锚点所在一侧做行映射（带超时；文本相同时跳过）。光标、行号区选择和折叠区间都按同一映射移动；文本选择的两端按行映射换算，落在被替换块里的端点再按该块的字符级 diff 换算（design 第 2 条）；被删的锚点行取其后最近的一行。验证：组件单测覆盖五点：开头插入 2 行后锚点行号加 2；锚点行被删除；只有左侧变化时右侧映射为恒等；开头插入 2 行后选中的文字不变、行号加 2；选中文字所在行的前半行被改写时，选区跟着剩下的文字移动
- [x] 3.3 检查点：同 2.5

## 4. 组件：内联断点与两侧原文组装（design 第 8、9 条）

- [x] 4.1 `DiffState` 区分设置的 `mode` 和 `effective_mode()`，新增 `set_inline_breakpoint` 和 `breakpoint_reached()`。在 canvas prepaint 中宽度跨过断点（`<=`）时，`rebuild_at_anchor` 并请求下一帧。行投影、`LayoutKey`、选区判断改用实际显示方式。验证：组件单测模拟记录 1200、900、850、1000 四个宽度，断言实际显示方式依次为并排、内联、内联、并排，`mode()` 始终不变
- [x] 4.2 新增 `DiffFile::parse_with_sources(patch, original, modified)`：结构取自 patch，每行文字按行号取自两侧原文。验证：`parser_tests.rs` 新增用例：上下文行两侧文字不同时，左右各显示自己的原文；行号与 patch 一致；行数不符时返回错误
- [x] 4.3 把第 2–4 组的 vendor 改动存为 `patches/gpui-component-diff-view-state.patch`。需要时更新 `patches/gpui-component-modification-notices.patch`。在 `README.md` 和 `README.zh-CN.md` 的「Bundled gpui-component patches」补上这一条和应用顺序。验证：对上游 gpui-component 0.9.1 的干净副本按 README 顺序 `patch -p1` 全部补丁，结果与 `vendor/gpui-component` 一致（`diff -r` 无差异）
- [x] 4.4 检查点：同 2.5

## 5. 按标签的视图状态（design 第 1、4 条）

- [x] 5.1 `Editors` 增加 `diff_views`，`tab_gone` 时删除；`Repository.shown_patch` 换成 `shown: Option<(TabKey, Arc<str>)>`；`show_active_diff` 按 design 第 1 条的表分支处理。第一次显示时跳到第一处改动；提交标签（如已合入）的第一次显示仍滚到发起的文件。验证：界面测试覆盖规格的四个场景：「打开时跳到第一处改动」「切换标签后恢复」「预览被替换后重新打开」「没有改动的 diff」
- [x] 5.2 原地更新接入刷新。验证：界面测试覆盖「当前文件变化后原地更新」「暂存后视口不变」「离开期间内容变了」；改写 `changes_to_other_files_leave_the_shown_diff_alone` 的最后一段：内容变化后，选中的行跟着代码移动，不再清空
- [x] 5.3 检查点：`cargo test`、`cargo clippy -- -D warnings` 通过；`cargo run --release -- <有改动的仓库>` 中，点开一个改动在文件中部的文件，改动居中显示

## 6. 标题栏、跳转快捷键与「更多操作...」（design 第 3、6 条）

- [x] 6.1 把 VS Code `@vscode/codicons` 的 `map.svg`、`whitespace.svg` 原样放进 `assets/codicons/icons`，`Codicon` 加 `Map`、`Whitespace`；删除 `SplitHorizontal`、`SplitVertical` 及其 SVG。`theme.rs` 的 `colors` 增加 `actionBar.toggledBackground`（`#3655B566`）；`icon_button` 增加 toggled 状态。验证：`codicons.rs` 现有的「每个枚举项都有 SVG」测试通过；`cargo build` 没有未使用的警告
- [x] 6.2 `render_diff_tools` 改为五个按钮加「更多操作...」，顺序、提示（「上一个更改 (⇧⌥F5)」「下一个更改 (⌥F5)」）、禁用和高亮照规格；去掉 `toggle-inline`。验证：界面测试「按钮与顺序」通过；没有改动的 diff 上两个跳转按钮禁用
- [x] 6.3 `lib.rs` 注册 `GoToNextChange`（`alt-f5`）和 `GoToPreviousChange`（`alt-shift-f5`），不设 key context，由 `Workbench` 在当前标签是 diff 时处理。验证：界面测试覆盖「跳到下一个更改」「以光标为基准」「到头回绕」「点击改变基准」「焦点在列表时也生效」「没有改动时禁用」
- [x] 6.4 「更多操作...」菜单：「内联视图」和（断点内）「空间受限时使用内联视图」两个勾选项，点击走 `write_setting`。验证：界面测试覆盖「宽编辑区的菜单」「窄编辑区的菜单」（直接给 `DiffState` 记录一个宽度，不依赖真实布局）
- [x] 6.4a 「更多操作...」菜单的 `2_git` 组：「更改」组 diff 显示「暂存更改」，「暂存的更改」组 diff 显示「取消暂存更改」，分别调 `stage_changes` / `unstage`，传当前标签的文件（design 第 6 条）。验证：界面测试「从菜单暂存」通过；含冲突标记的文件从菜单暂存时同样先确认
- [x] 6.5 两个开关按钮和菜单项写设置，失败时沿用 `write_setting` 的通知。验证：界面测试覆盖「切换折叠」「设置文件有未保存修改」，以及 `settings` 的「写回默认值删除键」；改写 `toggling_inline_keeps_the_file`，改为通过菜单勾选「内联视图」，并断言 `settings.json` 的内容
- [x] 6.6 检查点：`cargo test`、`cargo clippy -- -D warnings` 通过；`tests/visual.rs` 新增截图场景「diff 标题栏」（默认设置下空白开关高亮、打开折叠后折叠开关也高亮），截图写到 `target/visual-shots/`，并与 VS Code 对照

## 7. 设置驱动 diff：显示方式、自动内联、折叠（design 第 7、8、10 条）

- [x] 7.1 `apply_diff_settings`：建 `Repository` 时和 `_settings_observation` 中调用，设置显示方式、内联断点（900 或关闭）、折叠上下文（3 或不折叠）。验证：界面测试用 `write_settings` 覆盖规格的四个场景：「内联视图」「外部修改显示方式」「默认显示整个文件」「短的未改动区域不折叠」，并验证切换折叠前后视口顶行不变
- [x] 7.2 自动内联在真实布局中生效。验证：`tests/visual.rs` 新增截图场景：窗口 1200 宽时并排；拖宽侧栏使 diff 不到 900 宽时内联，截图里只有一栏；拖回后恢复并排。同时覆盖「启动后第一个 diff 居中」的截图
- [x] 7.3 检查点：`cargo test`、`cargo test --features visual-tests --test visual`、`cargo clippy -- -D warnings` 通过

## 8. 忽略前导/尾随空白（design 第 9 条）

- [x] 8.1 在 `src/git/` 新增生成「去空白比较」patch 的函数：两侧去首尾空白写入临时文件，`git diff --no-index` 沿用 `DIFF_ARGS`，退出码 1 视为有差异。验证：`git` 模块单测覆盖三种情况：缩进变化视为相同；`a  b` → `a b` 仍是修改；只改空白的文件没有改动块
- [x] 8.2 设置打开时，只为显示中的 diff 标签在后台计算，用 `parse_with_sources` 组装；结果按原 patch 缓存在 `Editors.trimmed`，标签关闭时删除，设置关闭时清空；计算完成前保留原内容，完成后原地更新。验证：界面测试覆盖规格的四个场景：「默认显示空白差异」「忽略前导空白」「行中间的空白照常比较」「只改了空白的文件」。测试在后台任务完成后再断言
- [x] 8.3 检查点：`cargo test`、`cargo clippy -- -D warnings` 通过

## 9. 打开文件：位置与焦点（design 第 5 条）

- [x] 9.1 vendor 新增 `reveal_position()`：右侧的字符选区、行号区选择或光标，加右侧第一可见行；折叠时取与选区相交的可见区间。验证：组件单测分别覆盖：只有光标、字符选区、行号区选择、折叠打开时的情况
- [x] 9.2 `open_changed_file` 增加来源参数：标题栏打开时获得焦点；改动行的按钮和右键菜单打开时不抢焦点。当前标签是同一路径的 diff 或 git 版本标签时，把位置交给 `FileBuffer` 暂存，内容加载完后用 `set_selected_range` 和 `set_scroll_offset` 应用，不调用会抢焦点的 `set_cursor_position`。验证：界面测试覆盖 `file-editor` 增量的所有场景：「从改动行打开」「从标题栏打开」「带上 diff 中的位置」「带上选中的文字」「刚打开的 diff」「已打开的文件标签」「当前标签是别的文件」；原有测试 `the_open_file_button_opens_an_editable_tab`、`the_diff_tab_opens_its_file_from_the_tab_bar` 按新的焦点规则调整断言
- [x] 9.3 如果 gpui-base 缺少「不抢焦点地滚动到某行」的接口而需要补，同步更新 `patches/` 里 gpui-base 的补丁和 README。验证：同 4.3 的方法，对 gpui-base 打补丁后 `diff -r` 一致
- [x] 9.4 检查点：`cargo test`、`cargo clippy -- -D warnings` 通过

## 10. 集成检查

- [x] 10.1 `cargo test`、`cargo test --features visual-tests --test visual`、`cargo clippy --all-targets -- -D warnings` 全部通过。`openspec validate diff-editor-parity` 通过；`--strict` 只剩三条描述过长的警告：`settings-editor`「页面结构」「设置项的显示」和 `workbench-layout`「编辑区」。这三条的现行原文已超过 500 字，按 OpenSpec 规则在 MODIFIED 中不拆
- [x] 10.2 用 `cargo run --release -- <真实仓库>` 对照 VS Code 1.117 走一遍：
  - 打开 diff 后居中在第一处改动；
  - 两个 diff 标签来回切换，位置各自保留；
  - CLI 修改当前文件后原地更新；
  - ⌥F5 / ⇧⌥F5 跳转；
  - 「打开文件」带上位置；
  - 三个开关和两个菜单项写进 `settings.json`，并在设置页同步显示；
  - 窗口拉窄后自动内联。
- [x] 10.3 `python3 scripts/vscode_strings.py` 无报告：本提案新增或改动的界面文字都已在 `scripts/vscode_strings.json` 登记来源，与 VS Code 中文版逐字相同（`ui-text`）

## Workflow follow-up

- 实施完成后执行 `/opsx:archive diff-editor-parity`。如果 `git-blame` 或 `editor-tabs-parity` 先归档，归档前按它们合入后的规格，重写本提案中 `settings`「设置项」、`settings-editor`「设置项的显示」和 `workbench-layout`「编辑区」三个 MODIFIED 块。
