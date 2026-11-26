## 1. 核对脚本与对照表（design 第 1、2、3 条）

- [x] 1.1 新建 `scripts/vscode_strings.py`：检查 `/Applications/Visual Studio Code.app` 的版本是 1.117.x；下载 `MS-CEINTL.vscode-language-pack-zh-hans` 1.110.2026050117 的 VSIX 到 `target/vscode-strings/`（已有则跳过，下载失败时提示手动放置的路径）；按 design 第 1 条的规则算出本体、git 菜单命令、git 提示的显示文字。验证：脚本对 `binaryEditor#binaryError` 输出「此文件是二进制文件或使用了不受支持的文本编码，所以无法在文本编辑器中显示。」，对 git `Restore File` 输出「还原文件」，对 `settingsTree#copySettingAsURLLabel` 输出「将设置复制为 URL」
- [x] 1.2 收集源码字面量：扫描 `src/**/*.rs`，跳过测试代码和整行注释；规整占位符和助记符后与对照表比较，报告「未登记」「不一致」「已失效」三类并以非零状态退出；「未登记」附上最接近的几条 VS Code 文字和它们的键。验证：故意在源码里放一条未登记的中文字面量、改错一条已登记的、删掉一条已登记的，三类各报一次；还原后无报告
- [x] 1.3 建 `scripts/vscode_strings.json`，把现有的全部界面字面量登记来源：能对上 VS Code 的按它实际调用的键登记，VS Code 写死的英文登记为 `hardcoded`，没有对应的登记为 `whit` 并写明原因。验证：脚本只剩「不一致」一类报告，每条都对应第 2 组要改的文字
- [x] 1.4 检查点：`python3 scripts/vscode_strings.py` 能运行完，输出的差异清单与 design 第 4 条的表一致（加上脚本新发现的条目）

## 2. 修正已实现部分的文字（design 第 4 条）

- [x] 2.1 `discard.rs` 照 `git.clean` / `git.cleanAll` 重写四种确认框：每段文字各是一个登记在表里的字面量；多个已跟踪文件时整段是正文、没有说明；混合情况按 `{未跟踪的问句} {说明}` + 「是否确实要放弃…」+ 写死的英文结尾拼接。验证：`src/workbench/tests/discard.rs` 按 `source-control`「放弃更改的确认框」的六个场景逐字断言后通过
- [x] 2.2 智能提交询问、提交按钮下拉菜单（「提交和推送」「提交和同步」）、右键菜单（「打开文件 (HEAD)」「在查找器中显示」）、「签出已分离...」、二进制文件提示、活动栏位置的设置说明。验证：相关界面测试按新文字断言后通过（`commit.rs`、`context_menu.rs`、`branches.rs`、`settings_editor.rs` 等）
- [x] 2.3 脚本报告的其余差异逐条修正（快速选择框提示的空格、「筛选器设置」「更多操作...」「提交消息」「此操作不可撤消」等）。修正时如果发现规格里也引用了这段文字，在本提案的 specs 里补 MODIFIED。验证：`python3 scripts/vscode_strings.py` 无报告
- [x] 2.4 检查点：`cargo test`、`cargo test --features visual-tests --test visual`、`cargo clippy --all-targets -- -D warnings` 通过；`openspec validate vscode-strings-parity --strict` 只剩从主规格原样复制的描述过长警告

## 3. 文档与后续提案（design 第 5 条）

- [x] 3.1 `CLAUDE.md`：「界面文字用简体中文，与装了中文语言包的 VS Code 一致」改为写明基准（1.117 + 中文包 1.110.2026050117，没有译文的保持英文），并说明新文字要登记进 `scripts/vscode_strings.json`；「常用命令」加 `python3 scripts/vscode_strings.py`。验证：文档里的命令能直接运行
- [x] 3.2 用 openspec-update-change 改后续 6 份 parity 提案：引用到本次改动文字的 MODIFIED 块换成新文字；「Reveal in Finder」「Configure Editors」「Copy Setting as URL」「Revert」按 design 第 5 条改为新基准的译文；删掉 `editor-tabs-parity` 里并入本提案的 `source-control`「右键菜单」修改；各份的实施检查点加上「`python3 scripts/vscode_strings.py` 无报告」。验证：6 份 `openspec validate` 都没有错误；按归档顺序（本提案 → diff → editor-tabs → workbench-shell → explorer → branches → settings）用脚本模拟归档，没有找不到的要求、丢失的场景或重名的新增
- [x] 3.3 检查点：本提案所有任务完成后，`python3 scripts/vscode_strings.py` 与 `cargo test` 再跑一遍都通过
