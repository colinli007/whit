## Context

动机见 proposal.md 的 Why，行为见 `specs/` 增量。和实现相关的现状：

- **侧栏**：`SideView` 只有 `Explorer`、`SourceControl`（`src/workbench.rs`），图标、快捷键、会话保存各有一处 `match`；`activity_clicked` 切换视图时不移动焦点。
- **打开文件并定位**：`FileBuffer::reveal` 只接受 diff 传来的 `DiffRevealPosition`，把给定的行放在视口顶部，没有「不可见时居中」。
- **编辑器装饰**：vendor 的 `gpui-base` 已有 `create_range_decorations_collection`（填充或描边一段文字）和 `create_overview_ruler_decorations_collection`（滚动条标记），仓库里还没有用过；没有「整行背景」这种装饰。
- **合成 diff**：`save_conflict::conflict_patch(name, 左, 右)` 已能把两段文字合成 diff 组件读得懂的 patch。
- **文件列表**：资源管理器按需读取文件夹，没有全仓库的文件索引。
- **测试约束**（CLAUDE.md）：确定性调度器不允许其它 OS 线程唤醒它。

VS Code 的依据都取自本机 1.117 的 `workbench.desktop.main.js`/`.css` 和 `extensionHostProcess.js`（ripgrep 的参数）。

## Goals / Non-Goals

**Goals:**

- 匹配规则与 VS Code 一致：VS Code 用 ripgrep 搜索，Whit 用 ripgrep 的同一套库。
- 搜索期间界面不卡：遍历和匹配全在后台，界面按固定节奏收结果。
- 结果、高亮、替换预览都从同一份结果推出来，没有第二份状态。

**Non-Goals:**

- 不建全仓库的文件索引或全文索引。
- 不做通用的「工作区编辑」框架，替换只服务于搜索结果。

## Decisions

### 1. 结果是对「搜索条件」的反馈，不是对文件系统的反馈

一次搜索由一个 `SearchQuery` 值（文字、三个开关、包含和排除、两个范围开关）完全确定。条件变了就开始新的一次，结果整体换掉；条件没变，文件系统怎么变都不重新搜索。例外只有两个，各有自己的精确信号：

| 变化 | 信号 | 处理 |
|---|---|---|
| 用户编辑了打开的文件 | 该文件编辑器的 `InputEvent::Change` | 250 毫秒后只对这个文件的文字重新匹配 |
| 文件被删除 | 监听批次 `Effects::files` 里、磁盘上已不存在的路径 | 去掉它的结果 |

这就是 VS Code 的做法（`JW.bindModel` 监听文本模型、`onFilesChanged` 只处理 `gotDeleted`）。不采用「监听到文件变化就重搜」：CLI 在后台改文件时，列表会在用户逐条处理的过程中不断变动。

### 2. 搜索引擎：ripgrep 的库，在进程内运行

新模块 `src/search.rs`（不依赖界面）：

- `SearchQuery::compile() -> Result<CompiledQuery, String>`：编译匹配器和文件模式，错误文字直接给搜索框显示。
- `CompiledQuery::run(root, open_files, cancel, sink)`：阻塞执行，边找边把 `FileMatches` 交给 `sink`。
- `CompiledQuery::search_text(text) -> Vec<Match>`：搜索一段文字，供未保存的文件和编辑后更新使用。

**遍历**用 `ignore::WalkBuilder`，照 VS Code 传给 rg 的参数逐项对应：

| VS Code 的 rg 参数 | `WalkBuilder` |
|---|---|
| `--hidden` | `hidden(false)` |
| `--no-require-git` | `require_git(false)` |
| `--no-ignore-parent` | `parents(false)` |
| `--no-ignore-global` | `git_global(false)` |
| `--follow` | `follow_links(true)` |
| `--no-ignore`（开关关闭时） | `standard_filters(false)` |
| `-g`、`--glob-case-insensitive` | `OverrideBuilder`，`case_insensitive(true)` |
| `.rgignore`（rg 自己加的） | `add_custom_ignore_filename(".rgignore")` |

文件模式的展开照 VS Code 的 `parseSearchPaths`：普通模式 `p` 展开成 `**/p` 和 `**/p/**`，`./`、`../`、绝对路径和 `~/` 变成单独的搜索起点。

**匹配**用 `grep-searcher`，开 `line_number`、`multi_line`（按需）、`BinaryDetection::quit(0)`；匹配器先用 `grep-regex`（`crlf(true)`），编译不过再用 `grep-pcre2`，对应 rg 的 `--engine auto`。编译前照 VS Code 改写：`\uXXXX` → `\x{XXXX}`，`\n` → `\r?\n`，全字匹配按首尾字符加 `\b`（首尾是中文时不加，所以搜「你的」能匹配到）。

**取舍**：

- 附带 `rg` 可执行文件（VS Code 的做法）：两种架构各要打包、签名一个 5 MB 左右的程序，还要解析 JSON；库就是 rg 自己用的代码，结果相同。
- `git grep`：默认不含未跟踪的文件，不认 `.ignore`，正则语法与 ripgrep 不同，是否支持 PCRE 取决于本机 git 的编译方式。
- Zed 的做法（`crates/project/src/project_search.rs`）：遍历工作树快照，先确认文件里有没有匹配，再打开缓冲区找全部。Whit 没有工作树快照，也不需要为每个匹配文件打开缓冲区，所以不照搬流程。借鉴的是结构：一个生产者、多个后台工作者、有上限的结果流，打开着的文件用内存里的文字代替磁盘（它的 `open_entries`）。重写，不复制代码（GPL）。

### 3. 性能：瓶颈和对策

- **读文件和匹配**：占绝大部分时间。`WalkParallel` 按 CPU 核数并行；`grep-regex` 会从正则中提取字面量先做快速过滤。这两点和 rg 完全相同。
- **过期的搜索**：替换 `Task` 只会丢掉 future，`WalkParallel` 的线程不知道。所以每次搜索带一个 `Arc<AtomicBool>`，由随 `Task` 一起 drop 的守卫置位，遍历的每个条目和每处匹配前检查它。
- **输入时的频率**：停止输入 300 毫秒后搜索。正则会匹配大量单个字符时（如 `.`），照 VS Code 的 `onSearchInputChanged`，用可打印字符试匹配，命中 50 个以上延长到 5 倍，100 个以上 10 倍。
- **界面更新**：结果进一个缓冲区，界面每 80 毫秒取一次（VS Code 的 `_refreshResultsScheduler`），新搜索的前 150 毫秒先不清旧结果，避免每输入一个字就闪一下。Zed 也是成批收取（`project_search.rs` 的分批发送）。
- **列表**：上限 20000 处匹配，最多约 4 万行。行是一个扁平的 `Vec`，用 `uniform_list` 只画可见的行；插入一批后重建一次，线性时间。
- **内存**：压缩过的 JS 一行可能有几 MB、上千处匹配。每行文字只存一份 `Arc<str>` 由各匹配共用，并截到 1000 个字符（正则 10000），与 VS Code 的 `charsPerLine` 相同。
- **遍历线程与测试**：遍历线程只活在 `run` 这次阻塞调用里，结果写进共享的缓冲区，不唤醒调度器，所以测试里也能照常并行，不需要固定线程数。

### 4. 视图：独立的 `SearchPanel` 实体，通过事件请工作台开标签

`Repository.search: Entity<SearchPanel>`，随仓库创建和丢弃。它持有四个输入框、`SearchQuery`、`SearchResults`、正在进行的搜索，自己渲染、自己处理按键。需要动编辑区的操作发事件，由 `Workbench` 订阅，写法与 `SettingsEditor` / `SettingsEditorEvent` 相同：

- `Open { path, range, open_as, focus, preview }`
- `Changed`（结果或替换文字变了）、`Cleared`（新的搜索开始）：替换预览据此重算或关闭
- `SaveFailed { path, error }`、`RevealInExplorer(path)`

不把这些字段摊进 `Workbench`：它们有二十来个，只有搜索用得到；搜索进行中每 80 毫秒一次的更新，也只需要动这一个实体的状态。

文件分工：`search_field.rs`（一个输入框和它的历史）、`search_panel.rs`（消息、标题栏按钮、查询的触发）、`search_results.rs`（结果模型、排序）、`search_list.rs`（行的渲染、键盘、菜单）、`search_replace.rs`（替换的执行和确认）、`replace_preview.rs`（预览标签）、`search_view.rs`（工作台一侧的命令和事件）。

### 5. 结果模型

```
SearchResults {
    files: BTreeMap<PathKey, FileMatches>,   // PathKey 的顺序就是显示顺序
    removed: HashSet<MatchId>,               // 去掉的匹配，本次搜索内有效
    collapsed: HashSet<RowId>,
    rows: Vec<Row>,                          // 由上面几项和「列表/树」推出
}
```

- `PathKey` 实现 VS Code `lee` 的比较：逐级比较，文件先于子文件夹，用 `natord` 比较名称（与资源管理器同一个函数）。用有序结构，所以边搜边插入不需要重排。
- `MatchId` 是「路径 + 范围 + 匹配文字」，与 VS Code `_jt.id()` 相同。
- 树形式的合并单子文件夹，规则与资源管理器相同，在 `search_results.rs` 里单独实现：资源管理器从逐层读取的文件夹组行，这里从一组完整路径组行，数据来源不同，没有能共用的函数。树形式下文件夹排在文件之前（VS Code `searchMatchComparer`）。
- 选择用 `scm_selection.rs` 的 `ScmSelection`。它除了 `Row::group()` 之外与行的类型无关，把它改成泛型 `ListSelection<R>` 放进 `list_selection.rs`，源代码管理和搜索共用。
- 「去掉」和「替换」之后选中哪一行，照 VS Code `XDo`/`JDo`：先找后面第一个同类且不在被处理之列的行，没有就取列表最后一行。

### 6. 打开结果与高亮

- `FileBuffer::reveal` 的参数改为枚举：`Diff(DiffRevealPosition)`（现有行为）和 `Match(Range)`（匹配处已可见则不滚动，否则居中）。
- 每个 `FileBuffer` 在第一次需要时建两个装饰集合：匹配的填充和滚动条标记。`SearchPanel` 由 `Workbench` 告知有哪些文件标签（`set_tabs`），结果或可见性变化时直接对这些文件重设一次；视图不可见时设为空。颜色是 VS Code 默认值：`#EA5C0055`（匹配）、`#515C6A`（当前）、`#FFFFFF0B`（所在行）。
- 所在行的淡色背景用同一种范围填充，只覆盖到这一行文字的末尾；VS Code 是整个编辑器宽度。见 Risks。
- 行号和列号按「行 + 行内 UTF-8 字节偏移」记录，不用全文偏移：编辑器里的文字没有 BOM 和 `\r`，全文偏移在 CRLF 文件里对不上。

### 7. 替换

- **替换文字**：照 VS Code 的 `Qlt` 解析 `$n`、`$&`、`\n`、`\u\l\U\L`，「保留大小写」照 `X3e`（含 `-`、`_` 分段的规则）。分组的内容用匹配器在**原来那一行**上取（`Matcher::captures_at`），不像 VS Code 那样拿匹配文字再匹配一次，所以环视也能得到正确的分组。列表里只对可见的行计算。
- **写入**：按文件分组。
  - 没有文件标签：后台读文件原始字节，按行定位，从后往前替换，`fs::write` 写回。直接改字节，所以换行符、BOM 和其它行都不变；`fs::write` 保留权限和 inode（与 `FileBuffer::save` 相同）。
  - 有文件标签：在主线程用 `apply_edits` 作为一步撤销写进编辑器，再走 `FileBuffer::save`，冲突、只读等失败沿用现有的处理。
  - 不是 UTF-8 的文件（例如 UTF-16，ripgrep 能搜到）：编辑器本来就打不开，按失败处理。
- **不核对文件是否在搜索后改变**（用户 2026-12-15 定）：照 VS Code，`createEdit` 直接用搜索时的范围和 `replaceString`，超出内容的位置由 `validateRange` 收进有效范围。Whit 同样收到有效位置，另外保证落在 UTF-8 字符边界上，避免写出损坏的文字。
- **确认框**走 `confirm`；替换文字超过 10 行时只显示前 10 行加 `...`（VS Code `buildReplaceAllConfirmationMessage`）。

### 8. 替换预览

`TabKey::ReplacePreview(Arc<Path>)`，显示方式照 `SaveConflict`：左边是当前内容（有未保存修改时取编辑器里的），右边是在内存里替换之后的内容，用 `text_patch`（原来的 `conflict_patch`，移到 `text_patch.rs` 供两边使用）合成 patch，交给共用的 `DiffState`。重算的信号是「该文件的结果变了」或「替换文字变了」，用替换 Task 的方式只采用最新一次。该文件的结果没有了，标签就关闭（VS Code 在 `onDispose` 时关闭编辑器）。预览标签不写进会话。

### 9. 入口、快捷键和会话

- action 分两类：`FindInFiles`（⇧⌘F）、`ReplaceInFiles`（⇧⌘H）会带上选中的文字、改变替换框；`ShowSearch`（「查看 → 搜索」）只显示和聚焦。VS Code 的「查看」菜单上仍显示 ⇧⌘F，做法是给它绑一个条件永不成立的键位；gpui 的 macOS 菜单用 `find_or_first` 取键位（`gpui-pre-macos` `src/platform.rs`），同样的写法有效。
- 视图内的快捷键放在 `Search`、`SearchInput`、`SearchResults` 三个 key context 下，覆盖全局的 ⌥⌘C、⌥⌘R。F4、⇧F4 不限焦点，只在有结果时监听。
- 输入框用 `TextareaState::auto_grow`，三个开关叠在右上角，占位和内边距取自 CSS：输入框最低 26 像素，开关 20×20 像素、间距 2 像素、距上 3 像素、距右 2 像素。
- `SavedWorkspace` 增加 `search: SavedSearch`（`#[serde(default)]`），旧的会话文件照常读取；`SavedView` 增加 `Search`。
- 新增 codicon：`search-large`、`search-stop`、`clear-all`、`expand-all`、`list-tree`、`list-flat`、`replace-all`、`whole-word`、`regex`、`preserve-case`、`book`、`exclude`，直接取自 VS Code 安装目录里的 `@vscode/codicons`；`search`、`replace`、`case-sensitive` 已经有了。

## Risks / Trade-offs

- [所在行的淡色背景不到编辑器右边缘] → 差别是极淡的一条（白色 4%）。补齐要改 vendor 的 `gpui-base` 并多一个补丁；按「需要打补丁的先问」，本期不改，截图对照后由用户决定。
- [PCRE2 让编译变慢、安装包变大] → 实测整个功能（含界面）让 release 可执行文件从 88.1 MB 变为 90.9 MB。不接受时去掉 `grep-pcre2`，失去的只是环视和反向引用，那时要改规格的「正则表达式」。
- [跟随符号链接可能走出仓库或成环] → `ignore` 会检测环；走出仓库与 VS Code 相同。
- [巨大的单个文件] → 搜索按块读，不整个读入内存；取消只在处理完当前文件的当前匹配后生效。
- [一次替换大量文件后无法整体撤销] → 与 VS Code 不同（它可以撤销整个工作区编辑）。确认框之外，改动都会出现在「更改」组里，可以逐个放弃；没有跟踪的文件不行，README 里写明。
- [搜索后文件被 CLI 改过，替换会落在错误的位置，没有提示] → 与 VS Code 相同，用户已知并选择照做；改动会出现在「更改」组里，可以检查和放弃。
- [替换触发大量监听事件] → 已有的批次合并和替换 `refresh_task` 就能处理，不另加抑制。

## Migration Plan

- 会话文件只增加可选字段，旧版本读到会忽略，没有数据迁移。
- 回滚就是还原代码和依赖。

## 实施中的调整

- **`multi_line` 与 `crlf` 同开时的 `$`**（原 Open Question）：与 rg 命令行完全一致。对照写成按需运行的测试 `search::tests::same_as_rg`，用 VS Code 自带的 rg 和它传的参数，逐文件比较匹配数；本仓库、CRLF 副本和 5.7 万个文件的 `~/.cargo/registry/src` 三处全部一致，用时与 rg 相当。
- **没有直接依赖 `globset`**：`ignore` 的 `OverrideBuilder` 已经够用。
- **打开的文件只受用户写的模式约束**：照 VS Code 的 `pathIncludedInQuery`，有文件标签的文件即使被 `.gitignore` 忽略也会被搜到。
- **`[^\n]` 的改写**：VS Code 把它改成 `.` 或一个不占字符的断言（`a[^\n]b` 因此搜不到 `axb`），Whit 改成 `[^\r\n]`，按字面意思工作。
- **替换文字为空时不显示删除线**：原规格写的是「替换框展开就显示」，实测 VS Code 要替换文字不为空才显示，规格已改。
- **排序**：列表形式下文件夹名按字母比较（`a10dir` 在 `a2dir` 前），只有文件名按数字比较；树形式下文件夹在文件前。规格已按 VS Code 改写。
- **与 VS Code 的逐项对照**（隔离的 1.117 实例，同一份仓库，19 步操作）：结果的行、顺序、截断、计数、提示、去掉后的选中、替换文字、确认框和替换后的全部文件都相同。仅有的差异是 VS Code 默认用预览标签，Whit 的 `enablePreview` 默认关闭（已定）。
- **界面更新的耗时**（release，1 万个文件、约 2.6 万行）：一次收进全部结果 7.5 毫秒，画一帧 1.4 毫秒，点亮打开的文件里 8000 处匹配 0.4 毫秒，都在 16 毫秒以内。
