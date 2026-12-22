# Tasks

## 1. 选窗口

- [x] 1.1 收成一个「从前到后列出窗口及其 `Workbench`」的函数，`window_showing`、`back_to_front` 和取最前面的窗口改用它；现有的 `windows`、`session`、`settings_editor` 测试通过
- [x] 1.2 `open_url` 移到 `src/workbench/open_url.rs`，`whit://settings` 的现有测试不改断言即通过
- [x] 1.3 `tests/native_shell.rs`：用真实 AppKit 核对最前面的窗口按叠放顺序取，全部最小化时不新开窗口且能还原；该测试通过
- [x] 1.4 检查点：`cargo test`、`cargo clippy -- -D warnings` 通过

## 2. 打开文件

- [x] 2.1 解析 `file://` 地址并按规则打开；单测覆盖中文、空格、结尾的 `/`、不认识的链接
- [x] 2.2 界面测试：中文和空格路径、命中所属仓库的窗口、嵌套仓库取最深、退回最前面的窗口且仓库不变、没有窗口时新开、已打开时不重复、一次多个文件、文件夹被忽略、Markdown 按 `markdown.defaultView` 显示，全部通过
- [x] 2.3 README.md、README.zh-CN.md 写明 `open -a Whit <文件>`；`CLAUDE.md` 架构一节补上地址入口
- [x] 2.4 检查点：`cargo test`、`cargo clippy -- -D warnings` 通过

## 3. 冷启动

- [x] 3.1 `restore_or_open` 返回「全部恢复完」的任务，`main.rs` 等它完成再处理地址
- [x] 3.2 界面测试：恢复两个窗口后文件进所属仓库的窗口并成为当前标签、没有可恢复的窗口时只有一个窗口、文件夹打不开或窗口被关掉时不会一直等，全部通过
- [x] 3.3 检查点：`cargo test`、`cargo clippy -- -D warnings`、`cargo test --features visual-tests --test native_shell`、`openspec validate open-files-from-outside --strict` 通过

## 4. 打包安装

- [x] 4.1 用 cargo-packager 打包，核对产物的版本和签名
- [x] 4.2 先问用户能否退出 Whit；用户自己退出后，不备份旧版本（用户要求），直接替换 `/Applications/Whit.app`，核对装上的版本
- [x] 4.3 验收：Whit 已运行时 `open -a Whit` 打开验收文件，标签正确、窗口来到最前
- [x] 4.4 验收：征得同意后退出 Whit，再执行一次，上次的窗口恢复且文件打开

## 5. kitty 脚本（4.3、4.4 通过后）

- [x] 5.1 修改 `~/.config/kitty/open_path.sh`：图片不变；`.csv`、`.rtf` 用 `open "$p"`（默认程序是 WPS）；`file -b --mime-encoding` 不是 `binary` 的和空文件用 `open -a Whit "$p"`；其余 `open "$p"`。同步脚本和 `kitty.conf` 的注释；`bash -n` 通过
- [x] 5.2 直接运行脚本，分别传入文本文件、空文件、文件夹、PDF、`.csv`、`.docx`，确认打开的程序正确
- [x] 5.3 请用户在 kitty 里 cmd+点击验收文件，由用户确认
