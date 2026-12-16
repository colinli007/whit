# Tasks

## 1. 设置

- [x] 1.1 `src/settings.rs`：`MarkdownView`、`Category::Markdown`、`markdown.defaultView`
- [x] 1.2 登记 `scripts/vscode_strings.json`
- [x] 1.3 检查点：`cargo test --lib settings` 通过；`python3 scripts/vscode_strings.py` 没有新增问题

## 2. 打开文件

- [x] 2.1 新建文件缓冲区时按设置请求预览
- [x] 2.2 恢复工作状态、另存为沿用标签的显示方式；从源代码管理打开冲突文件显示源码
- [x] 2.3 测试：默认预览、设为 `source`、已打开的标签不变、带位置打开、冲突文件、恢复、另存为
- [x] 2.4 检查点：`cargo test`、`cargo clippy -- -D warnings` 通过

## 3. 界面与文档

- [x] 3.1 截图测试：点击 Markdown 文件直接显示预览；设置页面的新条目
- [x] 3.2 更新 README.md、README.zh-CN.md、CLAUDE.md
- [x] 3.3 检查点：`cargo test --features visual-tests --test visual` 通过并看过截图；`openspec validate markdown-default-view` 通过
