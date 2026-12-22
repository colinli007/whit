# Proposal

## Why

在 kitty 里 cmd+点击一个文件路径时，希望用 Whit 打开它。现在 `open -a Whit <文件>` 只会启动或激活 Whit，文件地址被当成不认识的链接丢弃。

## What Changes

- `open -a Whit <文件>...` 在 Whit 的文件标签里打开这些文件，并把 Whit 和目标窗口提到最前。
- 选窗口：先找已打开该文件所属仓库的窗口（多个时取层级最深的），否则用最前面的窗口，没有窗口时新开一个。这与 VS Code 的默认行为一致（见 design 第 2 节）。不切换、不替换窗口当前的仓库。
- Whit 没在运行时，先照常恢复上次的窗口，再打开文件。
- 「最前面的窗口」改按系统的窗口叠放顺序判断。现在的判断在 Whit 处于后台时不可靠，而从 kitty 点击时 Whit 正好在后台。`whit://settings` 链接共用这个判断，它的规格不变。
- 本仓库之外：Whit 装好后，把 `~/.config/kitty/open_path.sh` 里的文本文件改为用 Whit 打开。

## 不做的事

- **注册文件类型**：不声明 `CFBundleDocumentTypes`，不改系统默认打开程序，访达的「打开方式」里也不会因此多出 Whit。
- **用 `file://` 地址打开文件夹**：记日志后忽略。
- **`路径:行号` 跳转**：kitty 脚本照旧去掉行号，只打开文件。
- **命令行参数**：第一个参数仍然只当文件夹处理。
- **新的链接协议**：不加 `whit://file` 之类的地址。

## 已知的结果

- 判断「文本文件」只看编码，所以 `.html`、`.svg`、脚本等在 kitty 里点击后也会用 Whit 打开，不再交给浏览器等默认程序。例外是 WPS 的文件（用户 2026-12-21 定）：`.csv`、`.rtf` 虽是文本，仍交给系统默认程序，即 WPS；`.docx`、`.xlsx`、`.pptx` 等是二进制，本来就如此。
- 点击指向文件的符号链接时，打开的是它指向的文件：`open` 命令在交给 Whit 之前已经解析了链接。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `file-editor`：新增「从外部打开文件」「从外部打开文件时选择窗口」「启动时从外部打开文件」。

## Impact

- 代码：`src/main.rs`、`src/lib.rs`、`src/workbench.rs`、`src/workbench/session.rs`、`src/workbench/user_settings.rs`，新增 `src/workbench/open_url.rs`；测试在 `src/workbench/tests/` 和 `tests/native_shell.rs`。
- README 两份同步。没有新的界面文字，不加依赖，不改 vendor，不改 `Info.plist`。
- 本机：替换 `/Applications/Whit.app`（现为 0.4.0；`Cargo.toml` 已是 0.4.1，本提案不改版本号），修改 `~/.config/kitty/open_path.sh` 和 `kitty.conf` 的注释。
