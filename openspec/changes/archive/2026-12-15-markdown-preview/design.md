# Design

## Context

动机见 proposal.md 的 Why，行为见 `specs/` 增量。和实现相关的现状：

- **文件标签**：`FileBuffer`（`src/workbench/file_buffer.rs`）持有编辑器实体和 `Content`（加载中、文本、图片、不支持、失败）。SVG 的图片与源文本切换是 `can_reopen` / `reopen`，每次重新读磁盘，所以有未保存修改时不提供。按钮由 `editor.rs` 的 `render_file_tools` 画。
- **谁在用 `FileBuffer::editor()`**：状态栏光标位置、blame（`sync_blame`）、保存、重载、`is_dirty`。前两个关心「正在显示的编辑器」，后几个关心「文字在哪」。
- **Markdown 组件**：`gpui-component` 的 `TextView` / `TextViewState`。4 KB 以内的全文替换同步解析，更大的在后台解析；`scrollable` 时用 `gpui::list` 按顶层块虚拟滚动。每个块内部有源文区间（`BlockNode::span`），没有公开。
- **组件的缺口**：没有「按源文位置滚动 / 取位置」；没有标题锚点；图片加载失败时什么都不画；块的数量变化时 `render_root` 会 `list_state.reset`，滚动回到顶部。
- **文字核对**：`scripts/vscode_strings.py` 只认识 VS Code 本体和 git 扩展。
- **网络**：`main.rs` 没有设置 HTTP 客户端，GPUI 用的是 `NullHttpClient`。

VS Code 的依据取自本机 1.117 的 `extensions/markdown-language-features`（`package.json`、`dist/extension.js`、`media/index.js`、`media/markdown.css`、`media/highlight.css`）和 webview 的默认样式（`contrib/webview/browser/pre/index.html`）。

## Goals / Non-Goals

**Goals:**

- 文字只有一份，在编辑器里；预览是它的另一种显示。
- 位置换算只有一种单位：源文的字节偏移。进入、退出、双击、锚点、内容更新后保持位置都用它。
- vendor 补丁保持小，只公开组件已有的信息，不放 Whit 的规则。

**Non-Goals:**

- 不做通用的「自定义编辑器」机制；SVG 的切换保持原样，不与预览合并。
- 不做源码与预览同时显示时的双向同步。

## Decisions

### 1. 预览是文件标签的显示方式，不是新的标签，也不是新的 `Content`

`FileBuffer` 加一个字段：

```rust
/// The rendered view, while the tab shows it in place of the source.
preview: Option<Entity<MarkdownPreview>>,
```

`Content::Text` 不变，表示「文字已经在编辑器里」。`editor()` 继续回答「文字在哪」，保存、`is_dirty`、重载都不用改；新增 `visible_editor()`，显示预览时为 `None`，状态栏和 `sync_blame` 改用它。

- 不用 `Content::Preview`：所有依赖 `Content::Text` 的写入路径都要多认一种情况，漏一处就会丢修改。
- 不用新的 `TabKey`：用户已定原地切换；同一文件两个标签还要处理关闭、会话、去重。
- 不沿用 `reopen`：它重新读磁盘，未保存的修改会丢。

恢复会话时文件还没读完：`FileBuffer` 记下「读完后显示预览」的意图，`show` 读到文本时兑现，读到其他内容时丢弃，做法同现有的 `pending_reveal`。

### 2. 更新的信号是编辑器的版本号

预览本质上是对「编辑器里的文字」的反馈，最精确的信号是 `EditorState::version()`（`patches/gpui-base-undo-version.patch` 加的）。`MarkdownPreview` 观察编辑器，版本号与上次渲染的不同才取文字、调用 `set_text`。

- 不用文件监听：重载由 `FileBuffer` 负责，有未保存修改时磁盘变化不该进预览。
- 不在 `render` 里比较文字：每帧取整份文字的代价与文件大小成正比。

进入预览时新建实体，退出时释放；解析结果不缓存。

### 3. 性能

瓶颈有两个，都与文件大小成正比：解析，以及排版全部块。

| 环节 | 做法 |
|---|---|
| 解析 | 大于 4 KB 由 `TextViewState` 放到后台，连续更新只取最新一次；界面线程只付一次取全文的代价 |
| 排版 | `scrollable(true)`，`gpui::list` 只排版视口内和上下少量块 |
| 代码高亮 | 只对排版到的代码块做；高亮主题放进一个 `LazyLock<Arc<HighlightTheme>>`，组件按同一个 `Arc` 复用结果，每帧新建会导致反复重新解析 |
| 锚点 | 点击 `#标题` 时才计算，不随每次更新计算 |

Zed 的对应实现是 `crates/markdown_preview/src/markdown_preview_view.rs`（后台解析、按块的列表、按源文区间与编辑器对应位置）。这里只参考做法，用 gpui-kit 的组件重写，不复制代码。

### 4. vendor 补丁：按源文位置滚动

新补丁 `patches/gpui-base-text-source-position.patch`（排在现有三个之后），给 `TextViewState` 加：

| 方法 | 用途 |
|---|---|
| `source_offset_at_top() -> Option<usize>` | 视口顶部对应的源文偏移 |
| `source_offset_at(Point<Pixels>) -> Option<usize>` | 双击处对应的源文偏移 |
| `scroll_to_source(usize)` | 让该偏移到视口顶部 |
| `headings() -> Vec<(String, Range<usize>)>` | 标题的文字和源文区间，供锚点使用 |

换算：先按 `span` 二分找到顶层块，再在块内按行数比例插值，这是 VS Code `getLineElementsAtPageOffset` 加比例的算法（它的粒度到列表项，我们到顶层块，长列表的误差更大）。

块的高度在排版后才知道，所以 `scroll_to_source` 分两步：先用 `list_state.scroll_to` 把块放到顶部，该块排版后再按比例补上块内偏移，一次完成后清除。解析还没完成时请求先保留，解析结果提交后执行。**文字更新后保持位置**也走它：`set_text` 之前取 `source_offset_at_top()`，提交后滚回去，这样不受列表重置影响。追加内容时偏移不变；在视口之前插入内容时位置会偏移插入的长度，用 `similar` 行 diff 把旧行映射到新行（`FileBuffer::disk_changed` 已经算出 `line_edits`，直接复用）。

同一补丁里再改一处：图片加载失败时画出替代文字（块级用 `with_fallback`，行内流按文字测量）。

- 不用 `reveal_range`：它的单位是渲染后的文字，而且只保证可见，不保证在顶部。

### 5. 阅读位置的换算规则

- 进入预览：`editor.visible_row_range().start` → 行首偏移 → `scroll_to_source`。
- 回到源码：记住进入时滚动完成后的列表位置。没变过就不动编辑器；变过才用 `source_offset_at_top()` 算出行号，调用 `set_first_visible_line`。这样「没有滚动」时不受估算误差影响。
- 双击：`source_offset_at(position)` → 行号 → 光标放到行首，不可见时居中。双击的判定挂在预览的外层容器上，取 `ClickEvent` 的点击次数；落在链接上时组件已先处理并拦下事件。

`FileBuffer::reveal` 和搜索结果的定位（`search-view` 将要加的）在定位之前先退出预览，写在 `FileBuffer` 内部，调用方不需要知道有预览。

### 6. 链接

`MarkdownPreview` 把链接解析成一个枚举，再由 `Workbench` 执行：

```rust
enum LinkTarget {
    External(SharedString),            // http, https, mailto
    Heading(String),                   // #...
    Markdown { path: PathBuf, heading: Option<String> },
    File { path: PathBuf, line: Option<u32> },
    Folder(PathBuf),
}
```

解析是纯函数（输入：链接、文档所在目录、打开的文件夹），便于单测：有协议的只放行三种；其余去掉 `#` 之后的部分、百分号解码、按目录拼接。是否是文件夹需要访问磁盘，放到后台判断。**安全**：仓库里的文档不可信，`file:`、`javascript:` 和自定义协议一律不执行；打开的只会是标签，不交给系统打开。

VS Code 点击外部网址时会先问是否信任该域名。Whit 现有的外部链接都是直接打开，这里保持一致。

锚点函数照 VS Code 的 `githubSlugifier`：去首尾空白、转小写、去标点、空白换 `-`、重名加序号。标点表用 Unicode 类别判断（保留字母、数字、组合符、`-`、`_` 和空白），不照抄它几 KB 的正则。

### 7. 图片

`image_source` 回调里解析路径，规则同链接，返回本地文件的 `ImageSource`。网络地址返回一个立即失败的自定义来源，于是画出替代文字，也不会走到 HTTP 客户端。GPUI 按路径缓存图片，进入预览时对用到的来源调用 `remove_asset`，所以重新进入能看到新图。

### 8. 样式

> 已改为 Markdown Preview Enhanced 的浅色页面，见文末「外观改为浅色」。下表是最初照 VS Code 内置预览的取值。

数值集中在 `markdown_preview.rs`，颜色放 `theme.rs` 的 `colors`。`rem` 是 13px，间距一律由 px 换算。

| 元素 | VS Code 的值 |
|---|---|
| 正文 | 14px / 22.4px，`#C5C8C6`，内边距上 14px、左右 26px |
| 标题 | 600，28 / 21 / 17.5 / 14 / 12.25 / 11.9px，行高 1.25，上 24px 下 16px |
| h1、h2 | 下内边距 0.3em，下边线 1px `rgba(255,255,255,.18)` |
| 段落 | 下 16px；列表、表格下 0.7em |
| 行内代码 | `#D7BA7D`，底色 `#FFFFFF1A`，内边距 1px 3px，圆角 4px，编辑器字体 14px |
| 代码块 | 底色 `#0A0A0A66`，内边距 16px，圆角 3px，无边框（`widget.border` 未设置） |
| 引用 | 底色 `#222222`，左边线 5px `#007ACC80`，内边距 0 16px 0 10px，圆角 2px |
| 表格 | 单元格 5px 10px；表头下边线 `rgba(255,255,255,.69)`，行间线 `.18`；无外框、无斑马纹 |
| 链接 | `#3794FF`，悬停时才有下划线 |

代码块的语法颜色照 `highlight.css`（VS2015 配色），不用编辑器的 Monokai：VS Code 的预览就是两套颜色。highlight.js 与 tree-sitter 的分类不完全对应，按最接近的一类取色。

front matter：打开组件的 front matter 解析，注册一个画不出任何内容的块。

### 9. 快捷键与会话

- action `OpenMarkdownPreview`，绑定 `shift-cmd-v`，在 `lib.rs` 的 `init` 注册；当前标签不是显示源码的 Markdown 文件时不处理。
- `SavedTab` 加 `#[serde(default)] markdown_preview: bool`。旧文件没有它时为 `false`；旧版本读到它会忽略。与现有的 `preview`（预览标签）含义不同，所以不复用名字。

### 10. 右键菜单共用一个入口

`Workbench::open_markdown_preview(path)`：以 `OpenAs::Open` 打开文件标签，再让它的 `FileBuffer` 进入预览。文件还没读完时，用第 1 条里恢复会话的同一个意图兑现，不另加状态。资源管理器菜单、标签菜单、预览里指向 Markdown 文件的链接都走它；按钮和 ⇧⌘V 作用于当前标签，直接切换。

- **资源管理器**（`explorer_panel.rs` 的 `explorer_menu`）：VS Code 把它放在 `navigation` 组且没有 `order`，按 0 排序，所以在「在 Finder 中显示」（`order: 20`）之前。
- **标签**（`tab_menu.rs`）：`1_open` 按组名排在 `1_cutcopypaste` 和 `2_files` 之间。显示条件是「对应磁盘上的文件」（现有的 `Scheme::File`）且是 Markdown、文件存在、没有在显示预览。`tab_menu` 是不访问状态的纯函数，后两项由调用方算好，以一个 `can_preview: bool` 传入，保持可单测。

暂存的 diff 和 HEAD 版本在 VS Code 里能预览 git 中的内容，Whit 的预览只属于文件标签，所以不提供。

## Risks / Trade-offs

- [长列表、长表格内的位置是估算的] → 顶层块的开头总是准确的；误差大到影响使用时，再把补丁的粒度细化到列表项和表格行。
- [组件的间距不是 CSS 的外边距折叠] → 用截图和 VS Code 逐项对照；`StyleRefinement` 覆盖不了的才进补丁，并写进本文末尾的「实施中的调整」。
- [链接的「悬停才有下划线」组件可能做不到（`link_underline` 固定画线）] → 放进同一个补丁，加一个样式开关。
- [vendor 补丁增加升级成本] → 只加方法和一处图片回退，不改已有行为；README 的补丁说明同步更新。
- [与 `search-view` 改同一条 `explorer` 需求，后归档的整条覆盖先归档的] → 固定在它之后归档，归档前重新比对主规格（tasks 6.3）。
- [菜单项右侧是否显示 ⇧⌘V 取决于 VS Code 按上下文查找快捷键的结果，没有从源码确认] → 实施时用隔离的 VS Code 实例核对，照它显示（tasks 2.6）。
- [与 `search-view` 改同几个文件] → 等它完成后实施；冲突集中在 `FileBuffer::reveal`，第 5 条已约定退出预览写在内部。
- [5 MB 级文件第一次解析需要一段时间，期间是空白] → 解析在后台，界面不卡；不加进度提示，与 VS Code 相同。

## Migration Plan

没有数据迁移。会话文件多一个可选字段，新旧版本互相可读。

## 实施中的调整

**与 VS Code 实测不符、照实测改的**（用隔离的 VS Code 1.117 实例读预览的计算样式得到）：

- 左右空白是 52px，不是 26px：`html` 和 `body` 各有 26px 内边距。
- 代码块默认自动换行（`markdown.preview` 给 `body` 加了 `wordWrap`），不是横向滚动。
- 最后一行可以滚动到视口顶部（`scrollBeyondLastLine`），底部留 `100vh - 22px`。
- 两处右键菜单的「打开预览」右侧都显示 ⇧⌘V。
- 标题里的图片按替代文字计入锚点。22 个含中英文标点、全角、emoji、重名的标题，锚点与 VS Code 生成的 id 全部一致，写成了界面测试 `headings_have_vs_codes_anchors`。

**补丁比第 4 条设想的大**，仍是同一个文件 `patches/gpui-base-text-source-position.patch`：

- 浏览器式排版（`DocumentLayout`，默认不开）：组件的块间距、列表标记和表格宽度都是固定做法，样式覆盖不了，逐块对照时每块差几到十几像素。
- `lazily_measured`：第 3 条说「只排版视口内的块」，实际上组件在第一帧会排版全部块。超过 16 KB 的文档改为只排版视口附近，其余按估算高度，滚动条位置因此是近似值。
- 没有选区时，按下鼠标不再遍历全部块清除选区。原来 5 MB 文档里每次点击要 40 毫秒。
- 全角标点后面紧跟行内代码时不再缩成半宽：Core Text 会裁掉行尾标点的后半格，而组件把一行拆成几段分别排版。
- `<br>` 之后的空格不显示；`<kbd>` 有自己的样式。

**模块拆分**：样式在 `markdown_style.rs`，链接和锚点在 `markdown_links.rs`，从窗口打开的入口在 `markdown_tabs.rs`。`LinkTarget` 没有 `Folder`，文件和文件夹都是 `File`，执行时在后台判断。

**图片缓存**在预览关闭时清除，不在进入时清除，效果相同。

**与 VS Code 对照的结果**：同一份文档、同为 1092px 宽，逐行换行位置相同，全部 23 个顶层块的位置和高度逐个量过；字号、颜色、边框、内边距都取自 VS Code 的计算样式，截图逐页看过。剩下的差异：

- 整篇 1389px 高，累计差 3.6px：GPUI 把每行 22.4px 取整到设备像素（2 倍屏上 22.5px）。
- 中文斜体不倾斜：GPUI 不为没有斜体的字体合成倾斜。
- 代码块用编辑器字体 Fira Code，它没有斜体，注释不倾斜；VS Code 在没有设置字体时用 Menlo。
- 任务列表显示复选框，见 proposal。
- VS Code 在当前行和悬停的块左侧画一条 3px 竖线（`markEditorSelection`），它标的是旁边编辑器的光标；Whit 不同时显示两者，没有做。

**性能实测**（release，M 系列芯片，以 `tests/fixtures/preview.md` 重复拼成的文档）：

| 文档 | 后台解析 | 解析后首次显示（界面线程） | 滚动时每帧 |
|---|---|---|---|
| 64 KB | 约 20 ms | 第一次 24 ms，之后 4 ms | 小于 1 ms |
| 1 MB | 约 1.6 s | 第一次 24 ms，之后 6 ms | 小于 1 ms |
| 5 MB | 约 40 s | 第一次 42 ms，之后 15 ms | 小于 1 ms |

- 滚动没有超过 16 毫秒的更新。超过的只有打开预览时的一次：首次加载字体和编译代码高亮规则，每次启动只有一次；5 MB 时点击按钮本身还要约 30 ms。
- 解析时间随文件大小按平方增长，耗在 `markdown` 1.0.0 的 `EditMap::add`（逐个查找已有的编辑）。解析在后台，窗口不受影响，但 5 MB 的文档要等约 40 秒才显示内容。真实文档很少超过几百 KB，这次不改第三方库。
- 以上是外观改为浅色之前测的，改后没有重测。首次打开超过 16 毫秒和大文档的解析时间，用户 2026-12-15 确认接受。

## 外观改为浅色

用户看过深色预览后，要求改成和自己 VS Code 里一样的页面，即扩展 Markdown Preview Enhanced 0.8.14 的默认样式。上文「与 VS Code 对照的结果」随之作废，以本节为准。

**取值来源**：把用户装的扩展复制到隔离的 VS Code 实例，读预览的计算样式；样式表是扩展里的 `crossnote/styles/preview_theme/github-light.css` 和 `prism_theme/github.css`。

| 元素 | 值 |
|---|---|
| 页面 | 白底，`#333333`，Helvetica Neue 16px / 25.6px，四周 32px |
| 标题 | 600，36 / 28 / 24 / 20 / 16 / 16px，行高 1.2，上 1em 下 16px，黑色；六级 `#5C5C5C` |
| 粗体、行内代码 | 黑色；代码 Menlo 13.6px，底色 `#F0F0F0`，圆角 3px |
| 代码块 | 底色 `#F5F5F5`，内边距 12.8px，行高 22.4px，不换行 |
| 引用 | 底色 `#F0F0F0`，左边线 4px `#D6D6D6`，文字 `#5C5C5C`，内边距 0 15px |
| 表格 | 1px `#D6D6D6` 网格线，单元格 6px 13px，上 10px 下 15px |
| 列表 | 缩进 32px，下 16px；松散列表和嵌套列表没有额外间距 |
| 分隔线 | 4px `#D6D6D6`，上下 32px |
| 链接 | `#0088CC`，没有下划线 |

**内容上的一处不同**：该扩展默认 `breakOnSingleNewLine`，段落里的单个换行就换行；VS Code 内置预览不换行。照扩展做。

**组件补丁的变化**：`DocumentLayout` 加了引用的外边距、表格的上外边距、列线和分隔线粗细；去掉只为 VS Code 内置样式存在的「松散列表段落间距」「嵌套列表是否为第一个元素」两条规则。另加 `LinkUnderline::Never`、粗体颜色、代码块横向滚动，以及 `MarkdownExtensions::line_breaks`。

**对照结果**：同一份文档、同为 792px 宽，逐行换行位置相同；到第 23 个块为止 1654px 高，累计差 3.7px，来自行高取整到设备像素。剩下的差异：

- 最后一行可以滚动到顶部，扩展的页面到末尾为止。保留它，源码和预览在文末切换时才能对上位置。
- 链接悬停时不变色；中文斜体不倾斜（GPUI 不合成倾斜）。
- 图片所在的行少 7px：浏览器把图片放在基线上，下面留出字母下沿的空间。
- 表格里的中文长句可能在词中间折行，扩展只在标点处折行；列的最小宽度已按标点分词计算。
- 复选框用组件自己的样式，扩展用系统样式。
- 个别代码记号（如 Rust 的 `=`）没有着色，tree-sitter 的规则没有把它归为运算符。
