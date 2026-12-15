# Tasks

## 顺序说明

- 建议在 `search-view` 完成后开始：两者都改 `file_buffer.rs`、`workbench.rs`、`explorer_panel.rs`、`src/session.rs`。
- 第 1 组（组件补丁）不依赖界面；第 2 组依赖第 1 组；第 3～5 组依赖第 2 组，彼此独立。
- 每组最后一项是检查点。界面文字随写随登记到 `scripts/vscode_strings.json`。

## 1. 组件补丁：源文位置（design 第 4 条）

- [x] 1.1 `TextViewState` 加 `source_offset_at_top`、`source_offset_at`、`scroll_to_source`、`headings`，含解析未完成时保留请求、排版后补块内偏移。验证：组件单测覆盖块开头、长代码块中部、空文档、超出末尾、解析在后台时先请求后完成
- [x] 1.2 图片加载失败时画替代文字（块级与行内）；链接「悬停才有下划线」的样式开关，默认保持原样。验证：组件单测断言失败的图片占位为替代文字的宽度；现有 `text::` 测试全部通过
- [x] 1.3 生成 `patches/gpui-base-text-source-position.patch`，更新 README 的补丁说明和应用顺序。验证：在干净的 gpui-base 0.9.1 上按顺序打四个补丁，结果与 `vendor/gpui-base` 一致
- [x] 1.4 检查点：按 README 的方法运行 gpui-base 的 `text::` 和 `input::` 测试，`cargo test`、`cargo clippy -- -D warnings` 通过

## 2. 切换与内容（design 第 1、2、9 条）

- [x] 2.1 `markdown_preview.rs`：按扩展名判断 Markdown 文件、`MarkdownPreview` 实体、按编辑器版本号更新。验证：单测覆盖全部扩展名与大小写；界面测试「未保存的修改」通过，且版本号不变时不重新解析
- [x] 2.2 `FileBuffer` 的 `preview` 与 `visible_editor()`；状态栏和 `sync_blame` 改用后者；渲染与 `focus_active_tab` 接入预览。验证：界面测试覆盖规格「显示源」「在预览中保存」，以及 `file-editor`、`workbench-layout`、`git-blame` 三份增量里关于状态栏与 blame 的场景
- [x] 2.3 「打开预览」「显示源」按钮，action `OpenMarkdownPreview` 与 ⇧⌘V。验证：界面测试覆盖规格「打开预览」的每个场景和「预览中再按快捷键」
- [x] 2.4 `scripts/vscode_strings.py` 支持 `markdown-language-features` 的命令标题，登记两条文字。验证：`python3 scripts/vscode_strings.py` 通过；故意改错一个字时报不一致
- [x] 2.5 会话：`SavedTab::markdown_preview`，文件读完后兑现。验证：界面测试「恢复 Markdown 预览」通过；单测覆盖没有该字段的旧文件
- [x] 2.6 `open_markdown_preview` 与两个右键菜单项（design 第 10 条）；用隔离的 VS Code 实例核对菜单顺序和菜单项右侧是否显示 ⇧⌘V。验证：`tab_menu` 单测覆盖有、无该项的各种标签；界面测试覆盖规格「从右键菜单打开预览」的每个场景，以及 `explorer`、`file-editor` 增量中 Markdown 文件的菜单场景
- [x] 2.7 检查点：`cargo test`、`cargo clippy -- -D warnings` 通过；启动应用，打开本仓库的 `README.md`，点击按钮来回切换

## 3. 外观与写法（design 第 3、8 条）

- [x] 3.1 样式表全部数值与颜色，代码块的 VS2015 配色。验证：单测断言高亮主题是同一个 `Arc`；截图场景「Markdown 预览」（标题、列表、表格、引用、代码块、任务列表）
- [x] 3.2 front matter 不显示、HTML 标签、Mermaid 代码块。验证：界面测试覆盖规格「支持的写法」的每个场景
- [x] 3.3 与 VS Code 对照：用隔离的 VS Code 实例以相同宽度预览同一份文档，逐项比较字号、颜色、边框、间距。验证：差异为零，或写进 design 末尾的「实施中的调整」并说明原因
- [x] 3.4 检查点：`cargo test`、`cargo clippy -- -D warnings`、`cargo test --features visual-tests --test visual` 通过；用生成的 5 MB 文档在 `--release` 下打开预览并滚动，日志确认没有超过 16 毫秒的界面更新。结果：滚动每帧小于 1 毫秒；首次打开预览有一次 24–42 毫秒的更新，没有达到 16 毫秒，用户 2026-12-15 确认接受（见 design「性能实测」）

## 4. 阅读位置（design 第 5 条）

- [x] 4.1 进入、退出时的位置换算，没有滚动过时不动编辑器。验证：界面测试覆盖规格「保持阅读位置」的每个场景
- [x] 4.2 双击回到源码。验证：界面测试「双击段落」「双击链接」通过
- [x] 4.3 `FileBuffer::reveal` 先退出预览。验证：界面测试「从 diff 带位置打开」「切换标签」通过
- [x] 4.4 文字更新后保持位置，按 `line_edits` 映射。验证：界面测试「CLI 改写了文件」通过，另加在视口之前插入内容的情况
- [x] 4.5 键盘滚动。验证：界面测试覆盖规格「预览的键盘滚动」的每个场景
- [x] 4.6 检查点：`cargo test`、`cargo clippy -- -D warnings` 通过

## 5. 链接、锚点与图片（design 第 6、7 条）

- [x] 5.1 `LinkTarget` 的解析（直接依赖 `percent-encoding`）。验证：单测覆盖相对路径、`/` 开头、`../`、百分号编码的中文、`#L10`、各种协议
- [x] 5.2 锚点函数与 `headings` 的匹配。验证：单测覆盖规格「标题锚点」的每个场景，并用一组含中英文标点的标题与 VS Code 生成的 id 比较
- [x] 5.3 执行链接：浏览器、页内跳转、打开标签并预览（用 2.6 的 `open_markdown_preview`）、定位到行、定位文件夹。验证：界面测试覆盖规格「预览中的链接」的每个场景
- [x] 5.4 本地图片、网络图片与读取失败的替代文字、进入时清除图片缓存。验证：界面测试覆盖规格「预览中的图片」的每个场景；用记录请求的 HTTP 客户端断言没有请求；截图场景加一张本地图片
- [x] 5.5 检查点：`cargo test`、`cargo clippy -- -D warnings`、截图测试通过

## 6. 整体验证

- [x] 6.1 更新 README 中英文的功能说明和 `CLAUDE.md` 的架构一节。验证：内容与实现一致
- [x] 6.2 用用户截图里那类文档（中文标题、多张表格、行内代码、任务列表）完整走一遍：从源代码管理打开、切换预览、点击链接、双击回到源码、保存、重启恢复。验证：`cargo test`、`cargo clippy -- -D warnings`、两个截图与原生测试全部通过，截图逐张看过
- [x] 6.3 比对 `specs/explorer/spec.md` 与主规格的「资源管理器的右键菜单」，只应多出「打开预览」相关的内容。验证：`search-view` 已归档，diff 中没有其他差异

## Workflow follow-up

- 在 `search-view` 归档之后再归档本变更。
