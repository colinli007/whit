## Context

动机见 proposal.md。行为见本 change 的 specs（`git-blame`、`commit-diff` 及四份增量）。这里只交代现状里会左右做法的部分：

- **编辑器**：文件标签用 vendor 的 gpui-base `EditorState`。它有三样相近的东西，但都不能直接拿来画行尾灰字：
  - `GutterDecoration`：画在行号旁。
  - `HoverProvider`：LSP 式悬停，结果按 markdown 渲染，链接点了调不到 Whit 的动作。
  - inline completion 幽灵字：只在聚焦时出现、插在光标处、会把后面的文字挤开。
- **编辑器事件**：只有 `InputEvent::Change / PressEnter / Focus / Blur`，没有「光标移动」事件。但 `gpui-base-undo-version.patch` 让每次编辑都换一个 `version()`，`FileBuffer` 已经用它判断未保存修改。
- **HEAD**：每次刷新的 `git status --porcelain=v2 --branch` 输出里有 `# branch.oid`，`parse_status` 读到了，但 `BranchStatus` 没有保存它。
- **diff**：
  - 所有 diff 标签共用一个 `DiffState`，渲染时 `header_visible(false)`。
  - `DiffState::set_files` 本来就能放多个文件，也有 `scroll_to_file`。
  - `show_active_diff` 只在 patch 文本变化时才调用 `set_files`。
- **git 命令**：一律在 `src/git/mod.rs` 构造，只读命令走 `git_command`（`--no-optional-locks`、关 fsmonitor），diff 类命令共用 `DIFF_ARGS`。
- **相对时间**：`relative_time.rs` 已按 VS Code `fromNow` 的阈值实现，分支选择框在用。
- **行 diff**：`similar` 已经是依赖，`file_buffer.rs` 重新加载文件时用它算行 diff，并设了 500ms 的超时。

## Goals / Non-Goals

**Goals：**

- 光标移动时只查内存，不起 git 进程。
- 打字时也不起 git 进程。git 只在「这个文件 + 这个 HEAD」第一次需要时，或暂存区里这个文件变了时才跑。
- 所有 git 调用和行 diff 都在后台执行。新的请求替换旧任务，只有最新一次的结果会写回界面。
- 提交标签复用现有 `Diff` 组件和共用的 `DiffState`，不新起一套多文件 diff。

**Non-Goals：**

- 不中途杀掉已经启动的 git 进程。任务被替换后，进程跑完、结果丢掉。
- 不做 blame 的增量刷新（逐段流式显示 `--incremental` 的输出）。等整份结果出来再显示。

## Decisions

### 1. blame 数据：只对 HEAD 版本做一次 blame，再按行 diff 映射（照 VS Code），不对当前内容反复 blame（Zed 的做法）

**本质**：blame 回答的是「编辑器里这一行的内容，最后是哪次提交引入的」。最精确的信号有两部分：

- 已提交内容的归属：`git blame <HEAD oid> -- <path>`。只取决于 HEAD 和文件，不随打字变化。
- 当前内容和 HEAD / 暂存区的差异：行 diff。

只有对不上 HEAD 的行才是「尚未提交」。按「对得上暂存区与否」，再分成「尚未提交」和「尚未提交(暂存)」。

**做法**：

- `git blame --root --incremental --no-textconv [-w] <HEAD oid> -- <path>` 的结果按 `(path, HEAD oid, ignoreWhitespace)` 缓存。
  - 用 oid 而不是 `HEAD`：命令执行过程中 HEAD 被移动，结果也和缓存键一致。
  - `--no-textconv`：遵守「只读命令不执行仓库配置里的外部程序」。
- HEAD 版本和暂存区版本的文本用一次 `git cat-file --batch` 读出（`<oid>:<path>` 和 `:<path>`）。换行和 BOM 按 `file_buffer` 的读法规整，和编辑器里的文本可比。
- 用 `similar` 在后台算「HEAD 文本 → 当前内容」「暂存区文本 → 当前内容」两份行 diff，超时 500ms（沿用 `file_buffer`），得到：
  - 当前行号 → HEAD 行号的映射。
  - 两组「对不上」的当前行区间：对不上暂存区的行 = 未暂存 / 未保存；对得上暂存区但对不上 HEAD 的行 = 已暂存。

**备选**：Zed 的 `git blame --contents -`，把编辑器内容通过 stdin 交给 git（`crates/git/src/blame.rs`、`crates/editor/src/git/blame.rs`）。

- 优点：git 直接给出未提交行（全零哈希），不用自己映射。
- 缺点：每次打字停下来都要重跑一次 git，大文件、长历史时每次几百毫秒到几秒；也分不出「已暂存」。

不选它。

**出处**：VS Code `extensions/git` 的 blame 控制器（打包在 `dist/main.js`：`_getBlameInformation` 按提交缓存，`_updateTextEditorBlameInformation` 用 diffInformation 映射行号并区分 Not Committed Yet / (Staged)）。照其思路重写。

### 2. 什么时候重算：每类变化对应一个信号，不靠前后状态比对猜

| 变化 | 信号 | 重算什么 |
|---|---|---|
| HEAD 移动 | 刷新后 `BranchStatus` 里新增的 `head_oid` 变了 | 丢掉整个 blame 缓存，当前文件重跑 blame，重读两份文本 |
| 暂存区里这个文件变了 | 快照里这个文件在「暂存的更改」组的 patch 文本变了（HEAD 不变时，暂存区版本只随它变） | 重读暂存区文本，重算行 diff |
| 编辑器内容变了 | `InputEvent::Change` | 标记映射过期（过期期间不显示 blame），停止编辑 200ms 后重算行 diff |
| 用户移动光标 | 编辑器通知时，`version()` 没变而光标所在行变了（见下） | 只重新查表，不碰 git 和 diff |
| `git.blame.ignoreWhitespace` 改变 | `SettingsStore` 通知 | 丢缓存，重跑 blame |

**「光标移动」的判定**：spec 里的「光标移动」指的就是「光标所在行变了，但内容没变」。内容变没变有准确的信号：`gpui-base-undo-version.patch` 让每次编辑（含撤销、重做、重新加载）都换一个 `version()`。所以 `GitBlame` 在 `cx.observe(&editor)` 里比较「上次看到的版本号和光标行」：

- 版本号变了：是编辑，按上一行「编辑器内容变了」处理。
- 版本号没变、光标行变了：就是光标移动。

这是按定义比较，不是从前后状态猜用户意图。

「尚未提交」只在光标移动后显示（spec「未提交的行」）。实现上是一个标志：

- 编辑时置为「抑制」。
- 光标移动时清除抑制。

这和 VS Code 的效果一致：打字引起的选区变化发生在 diff 过期期间，不会显示；只有 trigger 为 `selection` 时才显示 Not Committed Yet。

**适用范围**（spec「适用范围」）也直接用快照判断：

- 路径在 `untracked` 里，或被 `is_ignored` 判定为忽略 → 不做 blame。
- `has_commits == false` → 不做 blame。

### 3. 编辑器补丁：行尾渲染回调和读取全部光标

在 `vendor/gpui-base` 新增 `patches/gpui-base-line-end-renderer.patch`，加两样东西。

**行尾渲染回调**

- `EditorState::set_line_end_renderer(Fn(buffer_line, &mut Window, &mut App) -> Option<AnyElement>)`：每次绘制时，对每个可见且未折叠的行调用一次，返回的元素画在该行排版后的文字末尾。
- 写法照搬同一文件里的折叠占位符（`layout_folded_lines`）：两者共用「每个可见行的末尾坐标」这一段计算（`line_ends`），元素用 `prepaint_as_root` 单独排版，不占文字的位置。
- 元素本身没有处理鼠标事件时，点击会落到下面的文字上，光标落在行尾（spec「点击灰字右侧」）。
- 出处：Zed `crates/editor/src/element.rs` 的 inline blame 布局（行尾坐标加内边距，只画光标行）。照其思路重写。

**读取全部光标**

- `EditorState::cursor_offsets()`：每个选区的光标位置。多光标时每个光标行各显示一个 blame（spec「跟随光标」），现有公开接口只有主光标的 `cursor()`。

**备选**：组件只接收「行号 + 文字」并自己画，再发出「鼠标进出附注」的事件，由 Workbench 记下附注边界，在弹出层里画卡片。

不选：Whit 要自己记边界、自己对齐弹出层，还要给组件加一种事件类型。渲染回调让附注由 Whit 渲染，悬停由 gpui 元素自己判断，卡片挂在附注元素的可悬停 tooltip 上（见第 4 条）。

**备选**：在组件里所有移动光标的入口（二十多处 `selections` 的改写）发出「光标移动」事件。

不选：补丁大，以后组件新增一个移动动作就会漏掉。按第 2 条的定义，用版本号判断就足够准确。

**备选**：用现有 `HoverProvider` 在行尾位置返回 markdown。

不选：卡片里的按钮要调 Whit 的动作（打开提交标签、打开设置页），markdown 链接做不到；状态栏也要显示同一张卡片。

### 4. 结构：当前文件标签一个 `GitBlame`，每个仓库一个 `BlameStore`，卡片是 gpui 的可悬停 tooltip

- `GitBlame`（`src/workbench/git_blame.rs`）：只为**当前**文件标签建一个，由 `Workbench::sync_blame` 统一创建、更新、销毁。
  - 创建条件：当前标签是仓库内已跟踪、能显示为文本的文件，仓库有提交，且 blame 两个开关至少开了一个。
  - 调用时机：切换标签（`show_active_tab`）、套用快照、文件读完变成文本（缓冲区通知）、设置变化。
  - 为什么不每个 `FileBuffer` 一个：后台标签不显示 blame，却会在 HEAD 变化时各自重读一遍。切回某个文件时，blame 从缓存里取，只需重读两份版本文本、重算一次行映射。
  - 负责：观察编辑器（版本号和光标行，见第 2 条），观察 `BlameStore` 和 `SettingsStore`；快照的变化由 `sync_blame` 通过 `set_repository(head, staged)` 交给它。
  - 持有：blame、行映射、当前光标行、「是否移动过光标」「是否暂时隐藏『尚未提交』」两个标志。
  - 输出：
    - 给编辑器设置行尾渲染回调，回调按当前光标行返回灰字元素。
    - 对外提供「主光标行的 blame」，状态栏读它。
  - 出处：Zed `crates/editor/src/git/blame.rs` 的 `GitBlame` 同样跟随一个编辑器，订阅缓冲区和仓库变化。照其思路重写。
- `BlameStore`：每个仓库一个 gpui 实体，`Repository` 持有，`GitBlame` 和卡片都观察它。
  - blame 缓存：键是文件路径，最多 20 个文件，LRU。HEAD 或 `ignoreWhitespace` 变化时整体丢弃。
  - 提交详情缓存：100 个，LRU，与 VS Code `_commitInformationCache` 相同。
  - 同一个键正在读取时，新的请求直接拿到「读取中」，读完后由实体通知，不会重复起 git。
  - 做成实体而不是 `Repository` 的普通字段：读取结果异步回来时要通知 `GitBlame` 和卡片，观察实体是 gpui 的现成机制。
- 查表：
  - blame 结果存成按 HEAD 行号排序的区间数组 `(start, len, commit_ix)`，提交信息去重后存在旁边。
  - 当前行先经行 diff 映射到 HEAD 行，再二分查找，O(log n)。
- 详情卡片（`src/workbench/blame_hover.rs`）：灰字元素和状态栏项都挂 gpui 的 `hoverable_tooltip`，卡片是一个视图（`BlameHover`）。
  - gpui 负责定位，以及「鼠标移进卡片时保持打开、离开后关闭」，不用自己记边界和悬停状态。
  - 灰字用 `tooltip_show_delay` 设成 300ms（VS Code `editor.hover.delay` 的默认值）；状态栏项用 gpui 默认的延迟。
  - 卡片里的「打开提交」「打开设置」通过 `WeakEntity<Workbench>` 直接调用 Workbench 的方法。不做成带参数的 gpui action：仓库里还没有带数据的 action，gpui 的 derive 宏经 `gpui_kit` 重导出后能否正确展开也没验证过。
  - 卡片打开时才读提交详情：

    ```
    git log -1 --format=%H%x00%P%x00%an%x00%ae%x00%at%x00%(trailers:key=Co-authored-by,valueonly,separator=%x01)%x00%B%x00 --shortstat --diff-merges=first-parent <hash>
    ```

    `--diff-merges=first-parent` 让合并提交的统计与提交标签显示的改动一致（都相对第一个父提交）。读到前先显示 blame 里已有的作者、时间和标题。
  - 提交信息每行一段（VS Code 把 `\n` 换成 `\n\n` 再按 markdown 渲染）。Whit 不渲染 markdown，`- ` 开头的行原样显示。

### 5. 提交标签：新的 `TabKey::Commit { hash }`，继续用共用的 `DiffState`

- 打开时先读提交详情（标题要用 subject）和 patch：

  ```
  git diff <第一个父提交|EMPTY_TREE> <hash> -M + DIFF_ARGS
  ```

  - 父提交从详情里的 `%P` 取。
  - 结果存在 `Editors.commits`（按哈希，和文件标签的 `buffers` 一样跟着标签走），提交不可变，标签关闭时移除。
- 渲染：
  - 当前标签是提交标签时，`show_active_tab` 调用 `Repository::show_commit`：patch 不同才把所有文件交给 `set_files`，有待定位的文件就 `scroll_to_file` 过去。
  - `Diff` 的 `header_visible` 改为按当前标签决定：提交标签显示节头，diff 标签不显示。
  - `Diff` 继续始终挂载。
- 刷新不重置：提交标签的 patch 文本不变，`show_active_diff` 已有的「patch 没变不重新 set_files」规则自然满足 spec「刷新不重置」。
- **备选**：提交标签单独一个 `DiffState`。好处是在 diff 标签和提交标签之间来回切换时，各自保留滚动位置。代价是要挂载第二个始终存在的 `Diff`，并处理两者的显隐。现有 diff 标签之间切换本来也会重置，所以先保持一致，不选。

### 6. 设置

- `settings.rs`：
  - `Kind` 新增 `Text`。
  - 6 个 `SettingItem` 按设置 ID 字母序插入 Git 分类。已查证：VS Code 设置树解析目录时，对每组设置先按 `experimental` / `preview` 标签、再按 `order`、最后按 `key.localeCompare` 排序（`workbench.desktop.main.js` 里 TOC 解析的排序函数，即源码 `settingsTreeModels.ts` 的 `_resolveSettingsTree` 一带）；git 扩展的这 9 项都没有标签和 `order`，所以就是按 ID 字母序。
  - 标题的类别部分写成 `Git › Blame › Editor Decoration` 这样的多级形式。
  - 模板说明用 `\n` 分行，设置页按行渲染。
- 字符串控件：420px 单行输入框，输入停止 1 秒后写入（VS Code `SETTING_UPDATE_SLOW_DEBOUNCE`）。写入仍走 `SettingsStore::update`，等于默认值时删除键的规则不变。
- 搜索新增「整个设置 ID 的前缀」匹配，卡片上的齿轮按钮打开设置页时填入 `git.blame`。设置页需要一个「打开并填入搜索词」的入口。

### 7. 状态栏

`status_bar.rs` 右侧在「行 x，列 y」左边加 blame 项，对应 VS Code 的优先级 200 高于光标位置项。

- 文字是 `git-commit` codicon 加模板结果。
- 点击打开提交标签，并定位到当前文件。
- 悬停时用同一个卡片组件，锚点是状态栏项。

缺的 codicon（`git-commit`、`diff-multiple`、`account`、`history`）照项目规则从 `@vscode/codicons` 拷进 `assets/codicons/icons`，并在 `Codicon` 里各加一项。

## Risks / Trade-offs

- [大文件、长历史时 `git blame` 很慢（几秒）] → 后台执行，结果按 `(path, HEAD)` 缓存，切换标签不会重跑。在结果出来之前不显示任何 blame，不阻塞编辑。
- [超大文件（如 spec 里的 50MB JSON）的两份行 diff 很贵] → 只在停止编辑 200ms 后、在后台算，沿用 500ms 超时。超时后 `similar` 给出较粗的结果，个别本来对得上的行可能显示为「尚未提交」。可以接受，以后需要时再按文件大小跳过。
- [被替换的 git 进程不会被杀，旧任务的进程仍会跑完] → 一个文件同时最多一个 blame 进程，因为同一 `(path, HEAD)` 的请求会合并。可以接受。
- [同一次通知里先编辑后移动光标（如粘贴后立即程序化跳转），会被当成编辑] → 后果只是「尚未提交」要再移动一次光标才显示，不会显示错误内容。
- [与在途的 `scm-vscode-parity` 同时改 `TabKey`、`editor_group.rs`、`show_active_diff`] → 先合入的一方定下写法，后一方 rebase 时照着改。本 change 不改 `scm_panel.rs`。
- [ `similar` 的行 diff 与 git 的 diff 算法不同，个别行的「已暂存 / 未暂存」划分可能和 `git diff` 的显示不完全一致] → VS Code 也是用编辑器自己的 diff 算 diffInformation，接受这一差异。

## Migration Plan

没有数据迁移。已经在 `settings.json` 里写了 blame 设置的用户（从 VS Code 复制过来的）直接生效。没写的用户升级后默认看到行尾灰字，可以在设置页关掉。
