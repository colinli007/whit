## 顺序说明

- 归档顺序在 `editor-tabs-parity`、`workbench-shell-parity` 之后：`explorer`「单击、双击与键盘」、`file-editor`「多标签」的 MODIFIED 以 `editor-tabs-parity` 的版本为底稿。
- 第 4 组的比较标签依赖 `scm-vscode-parity`（已归档）的「合成只有上下文行的 patch」函数。
- 每组最后一项是检查点。

## 1. 资源管理器：焦点与选中、键盘、定位（design 第 1、6 条）

- [x] 1.1 `Explorer` 的 `selected` 拆成 `focused`、`selected`、`active_segment`；渲染按 design 第 1 条区分选中背景和焦点框；单击、右键、定位同时设两者。验证：`explorer.rs` 单测覆盖三份状态的独立变化；界面测试「单击文件」「双击文件」通过
- [x] 1.2 `explorer_key_down` 改为先映射成 `ExplorerKey` 再处理：↑↓、⌃N/⌃P、Home/End、PageUp/PageDown、→、←/⌘↑、⌘←、空格、⌘↓、Esc、Enter（不做事）。验证：界面测试「方向键不改变选中」「空格展开文件夹」「空格打开文件」「Esc 清除选择」「Home 与 End」「全部折叠的快捷键」「Enter 不打开文件」「键盘折叠」通过
- [x] 1.3 定位改为 `ScrollStrategy::Center`，排除规则改为路径中含 `node_modules` 或 `bower_components`，删除按 `.gitignore` 跳过的分支。验证：界面测试「滚动到中间」（断言滚动后该行下标位于可见范围中段）「被忽略的文件照常定位」「node_modules 不定位」通过
- [x] 1.4 改写 `src/workbench/tests/explorer.rs` 里依赖「方向键改变选中」「被忽略文件不展开」的旧断言，每处注释写明新规格场景。验证：`cargo test --lib workbench::tests::explorer` 通过，没有 `#[ignore]`
- [x] 1.5 检查点：`cargo test`、`cargo clippy -- -D warnings` 通过；`cargo run --release` 在资源管理器里用方向键移动，选中背景留在原行

## 2. 紧凑文件夹与打字跳转（design 第 2、3 条）

- [x] 2.1 `explorer::read_chain` 读取单子文件夹链，`read_folders` 改用它。验证：`explorer.rs` 单测在临时目录里构造 `src/main/java/` 加 20 个文件，断言一次读取返回 `src`、`src/main`、`src/main/java` 三层，且不读 `java` 下的子文件夹
- [x] 2.2 `push_rows` 合并链为一行（`segments`），根目录直接子条目只做链头；展开时链上全部加入 `expanded`，折叠只移除最后一段。验证：`explorer.rs` 单测覆盖合并、折叠后仍是一行、链头多出子条目后拆开且链头保持展开；界面测试「合并单子文件夹链」「再折叠」「新增条目后拆开」（直接喂监听批次）「合并行的 git 颜色」通过
- [x] 2.3 合并行的段：每段可按下设为当前段，焦点行当前段和悬停段加下划线，各段之间是较淡的 `/`；←→、Home、End 在段间移动。验证：界面测试「点击中间一段」（配合 4.2 的复制相对路径，或先断言 `active_segment`）「键盘在段间移动」通过
- [x] 2.4 打字跳转：800 毫秒清空、从焦点行下一行或本行开始、前缀或至少 2 个字符的连续片段匹配、合并行用 `/` 连接的名称、空格不参与。验证：界面测试「按前缀跳转」「停顿后重新开始」通过（用 `advance_clock` 推进 800 毫秒）；单测覆盖匹配函数的前缀、片段、单字符不做片段匹配三种情况
- [x] 2.5 `tests/visual.rs` 新增截图场景「紧凑文件夹」：合并行、当前段下划线。验证：`cargo test --features visual-tests --test visual` 通过，人工对照 VS Code
- [x] 2.6 检查点：`cargo test`、`cargo clippy -- -D warnings` 通过

## 3. 标题行按钮与缩进参考线（design 第 4 条）

- [x] 3.1 区域标题按钮改为「刷新资源管理器」「在资源管理器中折叠文件夹」两个，显示条件为鼠标在整个区域内或焦点在区域内、且区域展开；「刷新资源管理器」重读全部展开的文件夹；补 `refresh` 用法（codicon 已有）。验证：界面测试「鼠标在文件树上时显示按钮」「折叠的区域不显示按钮」「刷新资源管理器」「全部折叠」通过
- [x] 3.2 `Row` 增加 `parent`；参考线按「当前层级」常亮 `#585858`，其余在悬停时以 40% 不透明度显示；颜色补进 `theme.rs`。验证：`explorer.rs` 单测覆盖 `parent` 的填写（含合并行）；界面测试「当前层级常亮」「悬停时显示其余参考线」通过（断言参考线元素的颜色）
- [x] 3.3 `tests/visual.rs` 新增截图场景「参考线」：不悬停时只有当前层级的参考线。验证：`cargo test --features visual-tests --test visual` 通过，人工对照 VS Code
- [x] 3.4 检查点：`cargo test`、`cargo clippy -- -D warnings` 通过

## 4. 右键菜单、复制路径、比较（design 第 5 条）

- [x] 4.1 每行加 `context_menu`，右键先设焦点和选中；文件与文件夹的菜单条目、分组、顺序按规格；合并行取当前段（点在段外取最后一段）。验证：界面测试「文件的右键菜单」「文件夹的右键菜单」通过，断言条目和分隔线
- [x] 4.2 action `RevealInFinder`、`CopyPath`、`CopyRelativePath` 与 `Workbench::path_target`；绑定 `alt-cmd-r`、`alt-cmd-c`、`alt-shift-cmd-c`（`!Input`）和 `cmd-k alt-cmd-c`、`cmd-k alt-shift-cmd-c`（`Input`）。验证：界面测试「复制相对路径」「在编辑器中复制路径」「在文件树中复制相对路径」通过（读测试平台的剪贴板）；`RevealInFinder` 断言测试平台记录的 `reveal_path` 参数
- [x] 4.3 `git::compare(root, left, right)`：`git diff --no-index` 加 `DIFF_ARGS`，退出码 0 和 1 都算成功，相同时合成只有上下文行的 patch。验证：`git` 模块单测覆盖有差异、内容相同、二进制文件三种情况，并断言结果能被 `DiffFile::parse` 解析
- [x] 4.4 `TabKey::Compare` 与比较标签：标题 `a ↔ b`、悬停提示两个相对路径、共用 `DiffState` 显示、两侧文件变化时后台重算；`Repository.compare_source`。验证：界面测试「比较两个文件」「比较的文件被修改」（直接喂监听批次）「比较标签不重复」通过
- [x] 4.5 检查点：`cargo test`、`cargo clippy -- -D warnings` 通过；`cargo run --release` 右键两个文件做比较，对照 VS Code 的同一操作


## 5. 集成检查

- [x] 5.1 `cargo test`、`cargo test --features visual-tests --test visual`、`cargo clippy --all-targets -- -D warnings` 全部通过；`openspec validate explorer-parity` 通过；`--strict` 只剩「多标签」这类原文就超过 500 字的描述过长警告
- [x] 5.2 `tests/visual.rs` 新增截图场景：紧凑文件夹、参考线（焦点层级常亮）、右键菜单、比较标签。截图写到 `target/visual-shots/`，与 VS Code 1.117 对照
- [x] 5.3 `python3 scripts/vscode_strings.py` 无报告：本提案新增或改动的界面文字都已在 `scripts/vscode_strings.json` 登记来源，与 VS Code 中文版逐字相同（`ui-text`）

## Workflow follow-up

- 实施完成后执行 `/opsx:archive explorer-parity`。归档前确认 `editor-tabs-parity`、`workbench-shell-parity` 已归档；`file-editor`「多标签」、`explorer`「单击、双击与键盘」以归档后的主规格为底稿核对一次。
