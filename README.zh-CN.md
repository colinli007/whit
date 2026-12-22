# Whit

[English](README.md) | 简体中文

git 改动查看与提交工具，布局和交互参照 VS Code 的源代码管理面板（VS Code 1.117）。界面和代码配色是 VS Code 的 Monokai Dimmed，代码字体 Fira Code 14px（带连字；本机没装时退回系统等宽字体），文件图标是 vscode-icons（见下面「文件图标」）：

- **欢迎页**：未打开文件夹时显示，「最近」列出最近打开的仓库（最多保存 50 个，默认显示 10 个）。
- **多窗口**：⌘⇧N 或「文件 → 新建窗口」新开一个窗口，每个窗口各自打开一个仓库，共用「最近」列表；打开别的窗口已在显示的仓库时切到那个窗口。关闭最后一个窗口不退出（点 Dock 图标再开一个）；⌘Q 退出前逐个询问有未保存修改的窗口，下次启动恢复上次的窗口及其标签和侧栏。
- **源代码管理侧栏**：提交信息（⌘Enter 提交）；输入框下方的操作按钮和 VS Code 一样随仓库状态变化：有改动时是带下拉菜单的「提交」（提交 / 提交(修改) / 提交并推送 / 提交并同步），没有改动时是「同步更改 N↓ M↑」或「发布分支」，合并或变基停在冲突上时是「继续」；「合并更改」「暂存的更改」「更改」三组文件，文件行悬停时可打开、暂存、取消暂存、放弃更改。
- **编辑区**：点击文件显示这个文件完整的左右对照 diff（不折叠未改动的行）；长行在每栏内裁切、两栏同步横向滚动；可切换并排 / 内联，跳到上一处 / 下一处更改。和 VS Code 一样画缩进参考线和括号配对参考线（在代码里点一下，当前缩进块和当前括号对会高亮），最右侧是改动标记条（左道删除、右道新增，灰色滑块是当前可见范围，可点击、拖动、滚动）。
- **状态栏**：分支名（有改动时带 `*`），点击打开「签出到」；`↓ ↑` 待拉取 / 待推送提交数，点击同步；分支没有上游时显示「发布分支」；分离头指针时不显示同步入口。右侧是光标所在行的 blame 和行列号。
- **Git blame**（同 VS Code 的 git 扩展，行尾灰字默认打开）：在 git 跟踪的文件里，每个光标所在行的行尾向右 50px 显示 `标题, 作者 (多久前)`；有改动尚未提交的行在光标移动后显示「尚未提交」或「尚未提交(暂存)」。状态栏显示主光标行的 `作者 (多久前)`，点击打开该提交。悬停在两者上显示提交详情：作者和时间、共同创作者、完整提交信息、改动的文件数和增删行数，以及打开提交、复制哈希、打开 blame 设置的链接。文件按 HEAD 的版本 blame 一次，编辑器里的行用进程内的行 diff 对应到 HEAD 的行，所以移动光标和打字都不跑 git；blame（20 个文件）和提交详情（100 个）在 HEAD 移动前一直缓存。
- **提交标签**：一个提交相对第一个父提交的全部改动，每个文件一节、带节头（同 VS Code `git.viewCommit` 的多文件 diff 编辑器），打开时滚动到发起时所在的文件。
- **「…」菜单**（VS Code 的结构）：拉取、推送、签出到...、抓取，以及「提交」「更改」「拉取，推送」「分支」四个子菜单。
- **分支**：VS Code 式的快速选择框（窗口顶部居中，可输入过滤）。签出分支 / 远程分支 / 标记（远程分支自动建立本地跟踪分支），签出被本地改动挡住时可「储藏并签出 / 迁移更改 / 强制签出」；创建分支、从指定起点创建、签出已分离；重命名、删除本地 / 远程分支；合并、变基，冲突解决并暂存后点「继续」，也可中止合并 / 变基；发布分支（多个远程时选择推到哪个）。
- **资源管理器**（⇧⌘E）：仓库的文件树，带 git 颜色。「新建文件...」「新建文件夹...」（文件夹标题右侧的前两个按钮、文件夹的右键菜单，或在空白处双击）在焦点所在的位置新建，直接在树里输入名称，Enter 创建，Esc 取消；输入 `a/b/c.rs` 会一并创建中间的文件夹，新文件直接打开编辑。重命名、删除还没有做。
- **搜索**（⇧⌘F；⇧⌘H 同时展开替换框；在活动栏的资源管理器和源代码管理之间）：VS Code 的搜索视图，支持区分大小写、全字匹配、正则表达式（含环视和反向引用）、包含与排除的文件，结果可按列表或树查看。VS Code 调用 ripgrep 命令，Whit 用的是 ripgrep 的同一套库，所以两者搜到的结果相同；打开的文件按编辑器里的内容搜索。F4 / ⇧F4 依次跳到下一处 / 上一处。可以替换一处、一个文件、一个文件夹或全部，替换前有预览。VS Code 的搜索编辑器还没有做。
- **Markdown 预览**（⇧⌘V、标签栏右侧的按钮，或资源管理器、标签右键菜单里的「打开预览」）：在同一个标签里把 Markdown 文件显示成排版后的样子，外观同 VS Code 扩展 Markdown Preview Enhanced 默认的浅色页面；打开 Markdown 文件时默认就显示预览，把设置 `markdown.defaultView` 改为 `source` 则默认显示源码；从搜索结果等带位置的地方打开，以及从源代码管理打开有冲突的文件时，总是显示源码。点「显示源」或双击回到源码的对应位置。未保存的修改也会显示，文件在磁盘上变化时自动更新。链接可以跳到标题、用标签打开其它文件（Markdown 文件直接显示预览）、用浏览器打开网页；图片只读本地的，不访问网络。和 VS Code 不同的是：VS Code 另开一个预览标签，Whit 在原标签里切换。不渲染数学公式和 Mermaid 图。
- **⇧⌘C 打开新的外部终端**：用 Ghostty 新开一个窗口或标签，工作目录是当前仓库根目录，没有仓库时是当前文件所在的文件夹；需要本机装有 Ghostty。
- **设置**（⌘, 或「Whit → 首选项 → 设置」，没打开文件夹时也能用）：VS Code 的设置编辑器，以标签打开，可搜索（含 `@modified`），只有「用户」页签，`{}` 按钮打开 `settings.json`。只列出 Whit 真正生效的设置：`workbench.activityBar.location`（`default`、`top`、`bottom`、`hidden`；没有活动栏时用 ⇧⌘E、⌃⇧G 切换视图）、`git.confirmSync`、`git.enableSmartCommit`、`git.suggestSmartCommit`、6 个 `git.blame.*` 设置（`git.blame.editorDecoration.enabled` 默认为 `true`，VS Code 默认为 `false`），以及 Whit 自有的 `markdown.defaultView`（`preview`、`source`）。

磁盘上的文件变化、每次写操作之后都会自动刷新，也可以点源代码管理标题栏的刷新按钮（和 VS Code 一样没有快捷键）。

## 写操作的注意事项

- 暂存、提交、拉取、推送都直接调用本机 `git`，遵循你自己的 git 配置，会执行仓库的钩子（pre-commit 等）和提交签名，和在终端里执行一样。
- 打开、浏览仓库不会执行仓库配置里的外部程序（读取时关闭了 fsmonitor、外部 diff 和 textconv，blame 也一样）。
- 远程认证只用本机已配置的凭据（ssh-agent、钥匙串、凭据助手）。需要输入密码或口令时操作会直接失败并提示，请在终端里配置好认证后重试。
- 放弃未跟踪文件会永久删除它，执行前会二次确认。
- 「全部替换」确认后立即写入文件：有标签的文件在编辑器里替换，可以用 ⌘Z 撤销；其它文件直接改磁盘，不能一步撤销（git 跟踪的文件可以在「更改」里看到改动）。和 VS Code 一样，替换的是搜索时记下的位置；搜索后文件被别的程序改过时，请先重新搜索。
- 签出时选「强制签出」会丢掉全部未提交的改动并删除未跟踪文件；删除未完全合并的分支前会再确认一次。
- 最近项目列表保存在 `~/Library/Application Support/Whit/recent.json`。
- 设置保存在 `~/Library/Application Support/Whit/settings.json`，键名与 VS Code 相同。读取方式和 VS Code 一样（允许注释和尾逗号）；修改时只改动变的那个键，文件里其它内容原样保留；改回默认值会删掉这个键。在其它地方修改这个文件，1 秒内生效；文件有语法错误时，继续使用上一次读对的设置。

## 下载安装

在 [Releases](https://github.com/colinli007/whit/releases/latest) 下载 `.dmg`：Apple 芯片选 `aarch64`，Intel 选 `x64`。需要 macOS 12 及以上，本机装有 `git`。

打开 `.dmg`，把 Whit 拖进「应用程序」。安装包没有经过 Apple 公证，第一次打开会提示「无法验证开发者」，二选一：

- 在「系统设置 → 隐私与安全性」底部点「仍要打开」；
- 或在终端执行 `xattr -dr com.apple.quarantine /Applications/Whit.app`，之后正常双击打开。

发布新版本：改 `Cargo.toml` 的 `version` 并提交，然后推送同名标签（如 `git tag v0.2.0 && git push origin v0.2.0`），GitHub Actions 会打出两种架构的 `.dmg` 并附到这个标签的 Release 上。

## 性能对比

用默认配置打开同一个前端项目（1813 个跟踪文件）、不做任何操作，空闲时的内存占用（活动监视器「内存」列口径，整棵进程树合计，12 次采样的中位数）：

| 应用 | 内存 | 进程数 |
|---|---|---|
| **Whit 0.1.0** | **79.4 MB** | 1 |
| Zed 1.28.1 | 171.9 MB | 2 |
| VS Code 1.117.0 | 583.3 MB | 9 |

测试条件、测量方法和各进程明细见 [docs/performance.zh-CN.md](docs/performance.zh-CN.md)，用 `scripts/memory_bench.sh` 可以重现。

## 构建前提

- Rust（stable，edition 2024）
- macOS 需要 Xcode 的 Metal Toolchain（Xcode → Settings → Components），gpui 编译着色器时要用
- 运行时需要本机安装 `git`

## 运行

```sh
cargo run --release -- <仓库路径>
```

不带路径启动时显示欢迎页，用「打开…」、cmd-O 或最近项目打开文件夹。

安装后可以用 `open -a Whit <文件>...` 在标签里打开文件：优先用已打开该文件所属仓库的窗口，否则用最前面的窗口。Whit 不注册文件类型，不会成为任何文件的默认打开程序。

## 测试

- `cargo test`：git 读写的单元测试，以及用 gpui 测试平台驱动整个窗口的无头界面测试（点击、按键、确认框都是模拟的，不显示窗口）。
- `cargo test --features visual-tests --test visual`：截图测试。用真实的 macOS 平台和 Metal 渲染，窗口开在屏幕外（-10000, -10000）、不获取焦点，事件直接注入应用，截图从渲染结果读出，存到 `target/visual-shots/`。不会移动鼠标、不抢焦点，锁屏时也能跑。原生确认框在这里换成窗口内绘制的版本（按钮 id 为 `prompt-<文字>`），以便截图和点击。AppKit 必须在主线程上运行，所以这个测试目标自带 `main`（`harness = false`），场景在 `tests/visual.rs` 的 `main` 里登记。
- `cargo test --features visual-tests --test native_shell`：核对交给 AppKit 的东西，这些另外两种测试平台都不保留。它运行真实的 `NSApplication`，读回菜单栏（标题、快捷键、由 AppKit 自己发送的 selector）和 Dock 菜单，按 Dock 点击的方式调用 application delegate，并检查关闭最后一个窗口时写下的窗口状态。唯一的窗口完全透明、不接收鼠标，不点击也不输入。

## 文件图标

侧栏文件行、编辑器标签和面包屑的文件图标来自 [vscode-icons](https://github.com/vscode-icons/vscode-icons)，放在 `assets/file-icons/`，编译时嵌入程序。选图标的规则和 VS Code 一样：文件名 → 最长的扩展名 → 文件所属语言 → 默认图标。

`assets/file-icons/` 由 `python3 scripts/file_icons.py` 生成，它读取 `/Applications` 里的 VS Code 和已安装的 vscode-icons 扩展：扩展的图标主题，以及 VS Code 内置扩展声明的语言（哪些扩展名、文件名属于哪种语言），另加只有 Vue 扩展才声明的 `.vue`（脚本里的 `ADDED_LANGUAGES`）。不读其他扩展和用户设置，所以同样版本的 VS Code 和 vscode-icons 在任何机器上都生成同样的结果。两者有更新时重新跑一次即可。图标按 CC BY-SA 4.0 授权，扩展代码按 MIT 授权（见 `assets/file-icons/README.md`），品牌图标的版权归各自所有者。

## 内置的 gpui-component 补丁

`vendor/gpui-component` 是 gpui-component 0.9.1 的副本，通过 `Cargo.toml` 的 `[patch.crates-io]` 替换上游版本，许可证是 Apache 2.0（`vendor/gpui-component/LICENSE-APACHE`）。改动有十四处：

- diff 组件不换行时，左右两栏各占一半宽度、在栏内裁切代码，所有行和两栏共用一个横向偏移同步滚动（和 VS Code 的并排 diff 一样）；上游是让每栏宽度等于最长一行，长行会把右栏挤出窗口。
- 新增 `Diff::change_colors`，可以直接指定增删行和增删词的底色（用来对齐 VS Code 的 `diffEditor.*` 颜色）；上游只能用主题色乘固定透明度。
- 语法高亮不再输出 locals 查询的 `local.*` 捕获：上游只禁用了 injections 段，locals 段的捕获会盖掉 `variable.parameter` 等真正的高亮名，导致 JS/TS/TSX/Ruby/Scala/Lua/Svelte 的参数等不上色。

- 命令面板 `Command` 新增 `search_icon(bool)`（默认开），快速选择框用它去掉搜索框前的放大镜，和 VS Code 一致。
- TSX 用完整的 TypeScript 高亮查询加 JSX 规则，JavaScript 也补上 JSX 规则：上游 TSX 直接用 tree-sitter-typescript 的 `HIGHLIGHTS_QUERY`，它只是 TypeScript 在 JavaScript 之上新增的那几十行（本该和 JS 规则叠加使用），结果 `.tsx` 文件里关键字、字符串、函数名、数字、JSX 标签都不上色。
- 让 diff 看起来和 VS Code 一样：
  - `Diff::line_height_ratio`（行高 = 字号 × 比例，取整）；代码字号直接用主题的 `mono_font.size`（和组件的代码编辑器一致），上游会再乘 rem/16。行号用主题的 `editor.line_number` 颜色。
  - `Diff::guides(DiffGuideColors)`：按 VS Code 的算法画缩进参考线和括号配对参考线（`src/diff/guides.rs`）。括号对来自语法树，所以字符串、注释里的括号不算；「光标」是鼠标最后在代码里按下的位置。
  - `Diff::overview_ruler(true)`：VS Code 的 diff 改动标记条（`src/diff/overview.rs`）。
  - 主题的 `highlight.syntax` 可以写任意捕获名（如 `type.builtin`），找不到时逐级去掉后缀回退（`type.builtin` → `type`）；上游只认固定的 41 个名字，而且只回退到第一段。
  - JS/TS/TSX 高亮规则按 VS Code 的 TextMate 作用域细分：`new` / `typeof` 等是 `keyword.operator`，三元运算符、类型注解的冒号、`...` 是运算符，`number` 这类内置类型是 `type.builtin`，`new X()` 的 X 是 `constructor`，模板字符串 `${ }` 的两个括号都是 `punctuation.special`，JSX 组件标签是 `tag.component`、尖括号是 `tag.delimiter`、`{ }` 是 `punctuation.section.embedded`。
- 菜单、按钮提示和通知按 VS Code 1.117 的尺寸绘制：上游用的是以 rem 计的预设，而主题字号 13 让 rem 也是 13px，预设整体比 VS Code 小。菜单为 13px 文字、24px 行高、6px 圆角、左右 26px 内边距、上下 4px 留白、分隔线 1px 上下各 5px（颜色是前景色的 20%，即 VS Code 的 `menu.separatorBackground`）、最小宽度 160px、外框 8px 圆角；提示为 12px 文字、19px 行高、2px 8px 内边距、5px 圆角；挂在组件上的提示（按钮等）照 VS Code 带指针的悬停框：默认显示在下方、离触发元素 1px、3px 圆角，并画出指向触发元素的小箭头（被窗口边缘推开时箭头仍对准触发元素）；通知为 13px 文字、22px 行高、10px 5px 内边距、18px 图标、4px 圆角（位置和宽度由应用在 `NotificationSettings` 里设）。
- `diff::detected_language` 改为公开，文件编辑器按路径选高亮语言时和 diff 保持一致。
- diff 的未改动行折叠条始终显示 `chevrons-up-down` 图标，Whit 把它画成 VS Code 的 `unfold` codicon（VS Code 在这里不论是否已部分展开都显示 `$(unfold)`）；上游在部分展开之前显示 `chevron-down`。
- 让 diff 的行为和 VS Code 的 diff 编辑器一样（`src/diff/view_state.rs`）：
  - `DiffState::view_state` 和 `show(files, DiffView::Restore(..))` 把一个 diff 的视图状态存起来、再交还，和 VS Code 对每个编辑器输入的做法一样：滚动位置、两侧光标、选中的行和文字、展开的区域、收起的文件；用原来的文件交还时，已经算好的语法高亮也直接复用。文件变了时，每个位置都跟着文字移动：两侧各做一次行级 diff，选区端点落在被改写的行里时再对那几行做字符级 diff，所以视口顶部那一行仍在顶部。`set_files` 就是 `show(files, DiffView::Fresh)`。
  - 两侧各有一个光标，在代码上按下鼠标（总是记录，不再要求打开参考线）或结束一次行号区选择时移动；参考线跟随最后按下的一侧。`go_to_change(forward)` 和 `go_to_first_change` 取代 `next_change` / `previous_change`：照 VS Code 的 `goToDiff`，以右侧光标所在行而不是视口为基准，到头回绕，目标改动居中（放不下时块顶对齐，`revealRangeInCenter`）；视口还没有高度时，等第一次测得高度再居中。`has_changes` 供按钮判断是否禁用。
  - `effective_mode` 是实际显示的方式：`set_inline_breakpoint` 和 `set_inline_when_narrow` 让并排的 diff 在宽度（含改动标记条）不超过断点时改为内联（VS Code 的 `renderSideBySideInlineBreakpoint` 和 `useInlineViewWhenSpaceIsLimited`），`breakpoint_reached` 表示是否到了断点。测量的那次绘制会再请求一帧，因为绘制阶段的 notify 会被丢掉。
  - `DiffFile::parse_with_sources(patch, original, modified)`：hunk 结构和行的配对取自对改写过的副本做的 patch，每行文字从原文取，用于去掉首尾空白比较、两侧仍各自显示原文；`DiffFile::source` 改为公开，用来生成这些副本。
  - `DiffState::reveal_position`：右侧选中的文字、选中的行或光标，以及右侧第一可见行（折叠时取与选区相交的那段），和 VS Code 的 `git.openFile` 读取 diff 一样，用于在同一位置打开文件。
- `Kbd` 显示和弦的每一段按键，段与段之间用空格隔开，和 VS Code 的快捷键标签一样（`⌘K W`），菜单里也是；上游只显示第一段。
- 命令面板里鼠标只给所在行画主题的 `list.hover` 背景（`CommandState::hovered_index`），不再移动高亮：回车确认键盘选中的行，单击确认被点的行，和 VS Code 的快速选择框一样。上游会高亮鼠标所在的行。
- 通知可以带多个按钮：每调用一次 `action()` 加一个，排成一行放在消息下方 10 像素处、靠右，同 VS Code 的按钮行：每个按钮高 24 像素、内边距 `4px 8px`、12 像素文字配 16 像素行高、外边距 `4px 5px`，第一个是主按钮，其余是次要按钮。是否自动消失由通知自己判断，照 VS Code 的 `sticky` 规则：带按钮的错误通知常驻，直到用户回应；其它通知带不带按钮都照常自动消失。上游只能放一个按钮，放在消息右侧，并且只要有按钮就一律常驻。
- 支持 Vue 单文件组件的语法高亮（`src/highlighter/languages/vue/`，语法用 `tree-sitter-vue-next`）：script 和 style 块按各自的 `lang`，插值和指令的值按 TypeScript，规则按 VS Code 的 Vue 扩展的作用域划分。它依赖的两处修改对所有内嵌语言生效：内嵌代码和单独的文件用同一套规则上色，上游会丢掉落在更长捕获之内或之后的捕获，`const f = () => {}` 的函数名、模板字符串里的 `${ }` 都没有自己的颜色；diff 也给内嵌语言上色，和编辑器一致，上游直接跳过，`<script>`、`<style>` 里的代码在 diff 中没有颜色。

前两处存成 `patches/gpui-component-split-scroll.patch`，第三处存成 `patches/gpui-component-highlight-locals.patch`，第四处存成 `patches/gpui-component-command-search-icon.patch`，第五处存成 `patches/gpui-component-jsx-highlights.patch`，第六处存成 `patches/gpui-component-vscode-editor.patch`（要在第五处之后打），第七处存成 `patches/gpui-component-vscode-popups.patch`。最后再打 `patches/gpui-component-modification-notices.patch`：按 Apache 2.0 的要求，在每个改过的文件开头注明已修改。第八处 `patches/gpui-component-language-for-path.patch`、第九处 `patches/gpui-component-unfold-icon.patch` 、第十处 `patches/gpui-component-diff-view-state.patch` 、第十一处 `patches/gpui-component-kbd-chords.patch` 、第十二处 `patches/gpui-component-command-hover.patch` 、第十三处 `patches/gpui-component-notification-actions.patch` 和第十四处 `patches/gpui-component-vue.patch` 最后依次打。升级 gpui-kit 时：把新版 gpui-component 复制到 `vendor/gpui-component`，在该目录依次执行 `patch -p1 < ../../patches/<补丁文件>`，冲突时手动合并，然后跑 `cargo test` 和组件自己的 diff 测试（`cargo test --lib diff::`；组件的单测引用了上游仓库里的图标和主题文件，单独跑时需要按上游仓库的目录结构摆放）。

`vendor/gpui-base` 是 gpui-base 0.9.1 的副本（同为 Apache 2.0，见 `vendor/gpui-base/LICENSE-APACHE`），用同样的方式替换上游，有四处修改。第一处 `patches/gpui-base-undo-version.patch` 照 VS Code 的 `alternativeVersionId` 给编辑器的撤销栈编版本号：每次编辑产生新版本，撤销 / 重做回到那一步的版本，当前版本等于上次保存时的版本就没有未保存修改，编辑后又撤销回去也一样。它新增了 `InputBaseState::version`、`break_undo_coalescing`（保存时调用，之后的输入能撤销回保存时的版本）和 `apply_edits`（重新加载磁盘上被改动的文件时作为一步撤销，并让光标留在原来的文字上；组件自带的批量编辑会在每处编辑放一个光标）。第二处 `patches/gpui-base-line-end-renderer.patch`（在第一处之后打）给 git blame 用：`set_line_end_renderer` 在每个可见、未折叠的行的文字之后画调用方返回的元素（排版方式同折叠占位符，不占文字的位置，点击会落到文字上），`cursor_offsets` 返回每个选区的光标位置。第三处 `patches/gpui-base-diff-editor.patch`（在第二处之后打）给 diff 用：`TextSelectionHandle::remap_content_keys` 改写某个参与者独占的选区的键，让 diff 里选中的文字在文件变化后跟着文字移动；`InputBaseState::set_first_visible_line` 在下次排版时把某一行滚到顶部，不移动光标、不抢焦点，用于在 diff 显示的位置打开文件。第四处 `patches/gpui-base-text-source-position.patch`（最后打）给 Markdown 预览用：`TextViewState` 能告诉调用方视口顶部、指针下方对应源文的哪里，能滚动到源文的某个位置，文字变化时保持阅读位置（`update_text`），能列出全部标题；用 `TextViewStyle::with_document_layout` 设置 `DocumentLayout` 后按浏览器的规则排版（外边距折叠、列表标记悬挂在缩进里、表格按内容定宽并可画列线、加载失败的图片显示替代文字），不设置时和原来一样；`lazily_measured` 让大文档只排版看得到的部分；没有选区时按下鼠标不再遍历全部块；链接可以不画下划线或只在悬停时画；粗体和 `<kbd>` 可以有自己的样式；样式设为横向滚动的代码块不折行；`MarkdownExtensions::line_breaks` 保留段落里的换行。升级时把新版 gpui-base 复制到 `vendor/gpui-base`，在该目录用 `patch -p1` 依次打这四个补丁。它的测试需要上游的目录结构：复制到 `<目录>/crates/base`，新建空的 `<目录>/README.md`，在其中运行 `cargo test --features test-support --lib -- input:: text::`。

## 许可证

MIT，见 `LICENSE`。内含或改编的第三方作品（gpui-component、VS Code、tree-sitter-javascript、vscode-icons）保留各自的许可证，见 `THIRD-PARTY-NOTICES.md`。
