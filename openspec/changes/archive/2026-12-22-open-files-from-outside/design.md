# Design

## Context

动机见 proposal.md。入口已经存在：`main.rs` 的 `on_open_urls` 把地址经 channel 交给 `Workbench::open_url`，后者只认 `whit://settings`。

动手前用已安装的 0.4.0 复制出一份独立 bundle id、独立 HOME 的副本，实测（2026-12-21）：

| 验证的事 | 结果 |
|---|---|
| `Info.plist` 没有 `CFBundleDocumentTypes`，`open -a` 是否仍送来 `file://` | 是，未运行时启动和已运行时都送到 `on_open_urls` |
| 中文、空格 | 百分号编码的 UTF-8，如 `%E6%88%90`、`%20` |
| 一次多个文件 | 每个文件一个地址，全部送到 |
| 符号链接、大小写不同、NFC 写法的文件名 | `open` 已换成磁盘上的真实路径和写法 |
| 文件夹 | 地址以 `/` 结尾 |

## Goals / Non-Goals

**Goals:** 复用现有的地址入口、开标签和找窗口的逻辑；冷启动时不和窗口恢复抢先后。

**Non-Goals:** 不处理「收到文件时，某个窗口正在切换仓库」的先后问题，按当时窗口显示的仓库选择。

## Decisions

### 1. 要打开什么：以系统送来的地址为准

地址本身就够用，不查磁盘：

- **路径**：去掉 `file://` 后做百分号解码，用已有的 `percent-encoding`。解码成字节再转成路径，不要求是合法 UTF-8。路径已是真实路径，与仓库文件的标签键（git 给出的根目录加相对路径）写法一致，直接作 `TabKey::File`，「不重复打开」由现有的标签组保证。不再调用 `real_path`。
- **是不是文件夹**：看结尾的 `/`，这是 `NSURL` 对目录的标记。不选 `is_dir()`：主线程上多一次磁盘访问，路径在网络盘上时会卡住界面。

出处：Zed 的 `OpenRequest::parse`（`crates/zed/src/zed/open_listener.rs`）同样是去前缀、解码、收进待打开的路径。只参考做法，重写。

打开用 `open_tab(TabKey::File(..), OpenAs::Open, ..)`，与「打开...」选中文件时相同，对应 VS Code 从外部打开文件时传的 `pinned: true`（`workbench.desktop.main.js` 的 `onOpenFiles`）。Markdown 的显示方式在这条路径里已经由设置决定。

### 2. 在哪个窗口打开

规则与 VS Code 的默认行为相同：`main.js` 的 `windowsMainService.doOpen` 先找文件夹是文件上级目录的窗口，取路径最长的，否则用上次活动的窗口，再没有就新开。

**最前面的窗口用叠放顺序（`cx.window_stack()`，即 `NSApp.orderedWindows`）判断。** 现在的 `Workbench::open_url` 用 `cx.active_window()`（`NSApp.mainWindow`），取不到时退回最后打开的窗口。AppKit 文档写明应用不在前台时 `mainWindow` 可能为 `nil`，而 cmd+点击发生时在前台的是 kitty，于是可能选到「最后打开的」而不是「最前面的」。叠放顺序不受应用是否在前台影响，保存会话的 `back_to_front` 已经在用。

- 实测（2026-12-21，真实 AppKit，应用不在前台）：最小化的窗口在列表里，排在可见窗口之后；用 ⌘H 隐藏应用后列表不变。所以全部窗口最小化时也不会新开窗口。
- 测试平台没有叠放顺序，退回「活动窗口，然后按打开的先后倒序」。

不选 Zed 的做法（`crates/workspace/src/workspace.rs` 的 `activate_any_workspace_window`：活动窗口，否则任意一个），它不保证是最前面的。

找窗口的代码现在有几份近似的写法。收成一个「从前到后列出所有窗口及其 `Workbench`」的函数，`window_showing`、按仓库找窗口、取最前面的窗口都基于它；`back_to_front` 与它共用叠放顺序。

### 3. 冷启动：等窗口恢复完再处理地址

`restore_or_open` 返回时窗口已出现，但各窗口的仓库还在后台打开（先跑 `git rev-parse`，再读保存的状态，最后 `show_repository` 恢复标签）。这时处理地址会有两个错误：

- 所有窗口都还没有仓库，认不出文件属于哪个窗口；
- 之后恢复标签时，会把当前标签改回上次的那个，用户点的文件被盖住。

最精确的信号是**「这个窗口打开文件夹的流程结束了」**，不论结果是显示了仓库、显示了错误，还是转到了别的窗口。实现：启动时给每个窗口的打开流程带一个令牌，它随流程移动，流程以任何方式结束（包括窗口被关掉）时随之销毁；`restore_or_open` 返回一个任务，全部令牌销毁后完成。`main.rs` 处理地址的循环先等这个任务，再开始取；先到的地址留在 channel 里。

不选的做法：

- 观察 `repository` 或 `open_error` 是否有值：漏掉「该仓库已在另一个窗口显示，本窗口停在欢迎页」的情况，会一直等下去。
- 用保存的文件夹路径提前匹配窗口：解决不了标签被盖住的问题。
- 固定延时：慢的时候不够，快的时候白等。

VS Code 对应的做法是 `sendWhenReady("vscode:openFiles")`：窗口就绪后才把文件交给它。

启动时送来的 `whit://settings` 链接也会一起等，最终显示的页面不变。

### 4. 代码放在哪里

`open_url` 从 `user_settings.rs` 移到新文件 `src/workbench/open_url.rs`：解析地址（设置、文件、不认识）、选窗口、打开。`user_settings.rs` 只留 `open_settings_with`。

地址逐个处理，一次多个文件不需要另外的批处理：处理期间不让出主线程，提到最前的请求按顺序执行，所以最后一个文件的窗口在最前。

## 性能

已运行时，除了读入文件（现有的后台流程），只有几次内存里的比较，没有磁盘访问和 git 调用。冷启动多等的是窗口恢复本来就要做的事，不增加工作量；窗口照常立即出现。

## Risks / Trade-offs

- [某个窗口的仓库在无响应的网络盘上，恢复一直不结束，文件也迟迟打不开] → 接受。这时窗口本身也打不开仓库；不加超时，否则正常但较慢的恢复会再次出现标签被盖住的问题。
- [最小化的窗口能否被 `activate_window` 还原] → 实测能还原，`tests/native_shell.rs` 有核对。
- [退出和替换正在运行的 Whit 可能丢失未保存的内容] → 先问用户，由用户确认或自行退出。用户要求不备份旧版本，出问题就重新打包旧版本（标签 v0.4.0）。

## Migration Plan

打包 → 征得同意后退出 Whit → 替换 `/Applications/Whit.app` → 确认 `open -a Whit` 可用 → 最后才改 kitty 脚本。回滚：从 v0.4.0 标签重新打包安装，还原脚本。
