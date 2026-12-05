## Context

动机见 proposal.md 的 Why，要求见 `specs/` 的两份增量。和实现相关的现状如下。

- **搜索**（`src/workbench/settings_editor.rs`）：
  - `SearchEntry::of`（85-111 行）把 ID 按 `.` 和驼峰拆词，再加上标题和说明里的词；`matches` 要求每个搜索词是某个词的前缀，非 ASCII 词才在说明里找子串。
  - `visible()`（175-195 行）在每次 `render` 时重新过滤一遍，`@modified` 也在这时判断。所以在 `@modified` 下重置一项，它会立刻从列表消失。
- **目录**：
  - `pick`（216-222 行）只滚动列表，并用 `picked` 暂时高亮。
  - `current_category`（203-214 行）用 `list_scroll.top_item()` 让目录跟着滚动走。
  - `render_toc`（325-375 行）总是全部展开，父分类画一个固定的 `ChevronDown`，没有计数。
  - 列表在搜索时仍按分类加标题（`render_list`，378-406 行）。没有结果时主体是空的（704 行）。
- **分类**（`src/settings.rs` 78-104 行）：`Category { Appearance, Git }`，父分类只是 `parent()` 返回的字符串。
- **齿轮菜单**（`render_gear`，522-575 行）：「重置此设置」只在已修改时加入，没有分隔线和 URL 项。齿轮在整行悬停或行被点击过时显示。
- **写入**（`src/workbench/user_settings.rs`）：
  - `write_setting` 是同步的。`settings.json` 在编辑器里有未保存修改时，一律走 `refuse_dirty`，设置页和询问框都一样。
  - 两条错误通知用 `.content()` 放按钮。
- **通知组件**（`vendor/gpui-component/src/notification.rs`）：
  - `autohide` 默认 `true`，`push` 时给 5 秒计时（888 行）。
  - 只有 `.action()` 会把它设为 `false`（347-354 行），但 `.action()` 只能放一个按钮，所以要两个按钮的地方只能用 `.content()`，结果就自动消失了。
- **键盘**：设置页只有 ⌘F（`FocusSettingsSearch`）和搜索框里的 Esc。目录和列表都不是焦点区域。
- **链接**：`src/main.rs` 不处理 URL。`Cargo.toml` 的 `[package.metadata.packager]` 没有注册 URL scheme。gpui-pre 0.3.12 有 `Application::on_open_urls`（`app.rs:359`）。
- **窗口**：Whit 现在支持多窗口，每个窗口的 `Workbench` 各自懒创建自己的 `SettingsEditor`。

## Goals / Non-Goals

**Goals:**

- 每个行为都用 VS Code 用的那个信号，不靠渲染时的状态去推：
  - 列表里有哪些项，是对「搜索内容」和「目录选中项」的反馈，不是对设置值或滚动位置的反馈。
  - 通知要不要自动消失，是对「这条通知是错误、而且要用户做选择」的反馈，由通知自己判断。
- 匹配规则写成一个和界面无关的纯函数模块，用单元测试逐条对照 VS Code 的匹配档次。
- 分类做成两级的数据结构，其它提案加设置时只需要加一个分类变体，目录、筛选、计数自动跟上。

**Non-Goals:**

- 不做通用的过滤词解析框架。只识别 `@modified`，其它过滤词见 proposal 的「不做的事」。
- 不做列表虚拟化。设置是几项到十几项，每项高度不同。VS Code 用虚拟树，是因为它有上千项设置。

## Decisions

### 1. 搜索：重写 VS Code 的 `SettingMatches`，放进独立模块

新建 `src/settings_search.rs`，只依赖 `settings::SettingItem`，对外只有一个函数：`search(query, items, is_configured) -> Vec<Match>`。实现照 VS Code 1.117 的本地搜索，按 MIT 许可重写。以下是在 `workbench.desktop.main.js` 里核实的逻辑。压缩后类名丢失，括号里给出可以定位的字符串。

**整理搜索内容**（`SettingsEditor2.triggerSearch`、`parseSettingFromJSON`，以及 `LocalSearchProvider` 构造时的 `mTi`）：

- 内容含有 `/"([a-zA-Z.]+)": /`（冒号后要有空格）时，只取其中的 ID。
- 去掉过滤词（Whit 只有 `@modified`）。整个内容只剩 `@` 时按空处理。
- 把 `›`、`"`、`:` 换成空格，合并连续空格并去掉首尾空格。
- 按单个空格拆词，用集合去重。

**每个设置的匹配**（`_doFindMatchesInSetting`），得到一个位标志 `match_type`，数值沿用 VS Code 的 `SettingMatchType`，排序直接比较这个数：

| 档次 | 值 | 条件 |
|---|---|---|
| `AllWordsInSettingsLabel` | 128 | 每个词都用 `matchesWords(word, keyLabel, contiguous=true)` 命中 |
| `ContiguousWordsInSettingsLabel` | 32 | 不是全部命中，但命中的词不少于 2 个；`keyMatchScore` 记命中的词数 |
| `ContiguousQueryInSettingId` | 64 | `alnum(query)` 是 `alnum(key)` 的子串（`matchesContiguousSubString`，不区分大小写）；可以和上面两档同时成立 |
| `NonContiguousWordsInSettingsLabel` | 16 | 上面都没命中时，改用 `contiguous=false` 再试：命中的词不少于 2 个，或者只有 1 个词且它命中了 |
| `NonContiguousQueryInSettingId` | 4 | 再不中时，`alnum(query)` 是 `alnum(key)` 的不连续子序列（`matchesSubString`） |
| `DescriptionOrValueMatch` | 8 | 前面得分小于 32 时，每个词都是说明文字中某一行的子串（`matchesBaseContiguousSubString`）；或者每个词都是同一个枚举取值的子串 |
| `ExactMatch` | 256 | 整理后的搜索内容与 key 完全相同（不区分大小写）；直接把 `match_type` 设为 256 |

- `keyLabel` 来自 `_keyToLabel`：把 `-._` 换成空格，在小写字母和大写字母之间、字母和数字之间断开，再转小写。`git.enableSmartCommit` 得到 `git enable smart commit`。
- `alnum` 去掉所有非字母、非数字的字符（`/[^\p{L}\p{N}]+/gu`），所以中文也保留。
- `matchesWords` 在 `filters.ts` 里：
  - 起点只能是词的开头。
  - 字符相等，或者两边都是分隔符（空白和 ``()[]{}<>`'"-/;:,.?!``），就算对上。所以搜索词里的 `.` 能对上 label 里的空格。
  - `contiguous=false` 时，对不上的字符可以跳到后面某个词的开头接着匹配。
- 非枚举的字符串设置，VS Code 还会拿当前值做子串匹配。Whit 现在没有这类设置，先不写这条分支，加第一个字符串设置时再补。
- VS Code 对大小写的处理（`normalizeFold`）还会去掉组合附加符号。Whit 设置的 ID 和说明里没有带附加符号的字母，只做小写化。

**取舍**（`LocalSearchProvider.searchModel`）：

- `n = max(match_type & 244)`，其中 244 是 `SettingKeyMatchTypes`（`mao=244`）。
- 结果保留的条件：`match_type & n != 0`，或 `match_type & 9 != 0`（说明、取值或语言），或 `match_type == 256`。
- 没有任何结果命中 key 时，`n` 为 0，只剩靠说明或取值命中的结果。

**排序**（`SearchResultModel.sortResults`）：

- 先按 `match_type` 从大到小。
- 相同时，含 16 或 32 的按 `keyMatchScore` 从大到小，再按目录顺序；其余按目录顺序。
- 「目录顺序」就是 `settingsOrderByTocIndex`，Whit 里等于目录树先序遍历的顺序（第 3 节）。

**高亮**：设置界面的渲染（`renderSettingElement`）只把 `displayLabel` 赋给 `labelElement.text`，`matches` 区间只用于默认设置的 JSON 编辑器。所以 Whit 也不加高亮。

**性能**：

- 每次搜索的开销是 设置数 × 词数 × label 长度。非连续匹配有回溯，但 label 只有几十个字符。十几项设置在微秒级。
- 信号是「搜索内容变了」：只在 `InputEvent::Change` 和 `set_query` 时算一次，渲染时不再算（第 2 节）。
- VS Code 有 200 毫秒防抖（`SEARCH_DEBOUNCE`），还有远程和 TF-IDF 搜索，是因为它有上千项设置。Whit 不需要。
- 每个设置的 `keyLabel`、`alnum(key)`、说明的小写形式、枚举取值，在页面创建时算一次，存成 `Vec<SearchIndex>`，沿用现在 `index` 字段的位置。

**Zed**：`crates/settings_ui/src/settings_ui.rs` 的搜索在窗口创建时建好索引，输入时调用 `update_matches`，匹配用 `fuzzy` 模糊匹配。Whit 只参考「索引建一次、输入时更新」的结构（实现时核对），匹配规则按 VS Code。不复制代码。

**备选**：在现有前缀匹配上加一条子串匹配。否决的理由：

- 它没有档次。`gsc` 会同时出现三项，VS Code 只给两项。
- 它也不会按档次排序。
- 这正是「在共用路径上加判定」的那种征兆。

### 2. 搜索结果在搜索内容变化时算一次

`SettingsEditor` 把 `query: String` 换成 `search: Option<SearchState>`：

- `None` 表示没有搜索内容。
- `SearchState` 记录 `results: Vec<&'static SettingItem>`（已排好序）和 `counts: HashMap<TocNode, usize>`（第 3 节）。
- 只在 `InputEvent::Change` 和 `set_query` 里重新计算。`@modified` 也在这时按 `SettingsStore::is_configured` 判断。
- `observe_global::<SettingsStore>` 的回调仍然只做 `cx.notify()`，所以值和竖线会更新，列表里的项不变。

VS Code 的出处：设置变化时，`onConfigUpdate(keys)` 走 `updateElementsByKey`，只重绘这几个元素（`refreshSingleElement`），不重新搜索。

偏差：VS Code 在 `@modified` 下改完设置后会调用 `refreshTOCTree`，目录计数会立刻变化，而列表和搜索框计数不变。Whit 让目录计数也来自同一个 `SearchState`，三处保持一致。这是有意的小偏差，不影响列表内容。

**备选**：继续每帧过滤。否决的理由：用户刚重置的项会在鼠标下消失，而且每帧都要重算。

### 3. 目录：两级分类、筛选、展开和计数

**数据**（`src/settings.rs`）：

- `Category` 改为只表示叶子分类，增加 `group() -> Group` 和 `label()`。
- 新增 `Group` 枚举，表示 VS Code `settingsLayout`（`tocData`）的第一级：文本编辑器、工作台、窗口、聊天、功能、应用程序、安全性、扩展。现在只定义用得上的变体 `Workbench`、`Extensions`，避免未使用变体的 `dead_code` 警告。
- `Group::ALL`、`Category::ALL` 的顺序照 VS Code：
  - `Group` 按 `tocData` 的顺序，扩展排最后。
  - 同一 `Group` 下的 `Category` 按 `tocData.children` 的顺序。
  - 扩展下的分类按名称排序（VS Code 用 `localeCompare`）。
- 其它提案要加的分类和中文名（取自本机 `nls.messages.json` 和中文语言包的 `settingsLayout`）：
  - `diffEditor.*` → 文本编辑器（`textEditor`）> 差异编辑器（`diffEditor`）。注意语言包里是「差异编辑器」，不是「Diff 编辑器」。
  - `workbench.editor.*` → 工作台（`workbench`）> 编辑管理（`editorManagement`）。

**状态**（`SettingsEditor`）：

- `filter: Option<TocNode>`，其中 `TocNode = Group(Group) | Category(Category)`。
- `expanded: BTreeSet<Group>`。
- `toc_focus: Option<TocNode>`。
- 删掉 `picked`、`headings`、`current_category`。

**状态怎么变**：

| 时机 | 变化 | VS Code 出处 |
|---|---|---|
| 页面创建，且没有搜索内容 | `filter` 设为第一个有设置的 `Group`，`expanded` 清空 | `onConfigUpdate` 首次建模型时 `categoryFilter=S[0]`、`tocTree.collapseAll()` |
| 点击目录项，或键盘移动目录焦点 | `filter = node`；`node` 是 `Group` 时，点击会切换它的展开状态；列表滚到顶部 | `tocTree.onDidChangeFocus`：`categoryFilter=o`、`renderTree`、`scrollTop=0`。点击时切换展开，是因为 `workbench.tree.expandMode` 默认 `singleClick`，`expandOnlyOnTwistieClick` 为 `false` |
| 搜索内容变化，且非空 | `filter = None`，`expanded` 设为全部，列表滚到顶部 | `onDidFinishSearch(true)` |
| 搜索内容变为空 | `filter = None`，`expanded` 清空 | `triggerSearch` 的空分支：`categoryFilter=void 0`、`tocTree.collapseAll()` |
| 编辑区宽度小于 700 像素 | 只不画目录，`filter` 不变 | `layoutSplitView` 只调用 `setViewVisible(0, …)` |
| 滚动列表 | 不变 | 1.117 的 `updateTreeScrollSync` 只调用 `cancelSuggesters` |

**列表内容**：

- 取「搜索结果」或「全部设置（表格顺序）」，再按 `filter` 过滤。`Group` 包含它下面的全部 `Category`。对应 `lhe.filter` 的 `settingContainedInGroup`。
- 不搜索时画分类标题：`Group` 标题在它与 `filter` 有祖先或后代关系时画，`Category` 标题在它有设置时画。对应 `groupIsRelatedToCategory`。
- 搜索时不画标题。VS Code 搜索结果模型的根节点直接挂设置（`update({id:"searchResultModel", settings})`）。

**目录内容**：

- 只列出有设置的节点（`Bho` 会过滤掉空分类）。
- 搜索时再隐藏计数为 0 的节点。对应 TOC 树的 `lhe(…, false)`，判断条件是 `count > 0`。
- 计数在 `SearchState` 里随结果一起算好，`Group` 的计数等于它的子分类之和（`IPe.updateGroupCount`）。
- 只在搜索时画「 (N)」：`.search-mode … .settings-toc-count{display:block}`，`opacity:.8`，`margin-left:3px`。
- 箭头用 codicon `chevron-right` / `chevron-down`，只画在 `Group` 上（`hideTwistiesOfChildlessElements`）。
- 选中项是 `filter`，画粗体（`.monaco-list-row.selected .settings-toc-entry{font-weight:700}`）。

**Zed**：`crates/settings_ui/src/settings_ui.rs` 的导航栏，点击一项只显示那一页，也是「选中即筛选」，不是滚动定位（实现时核对 navbar 相关函数）。只参考这个交互模型，不复制代码。

**备选**：保留滚动定位，只在搜索时筛选。否决的理由：和 VS Code 的打开状态、点击行为都不一致，而且仍然要靠滚动位置去推目录高亮。

### 4. 齿轮菜单由页面持有，`whit://` 链接

**菜单**：

- 条目固定：`重置此设置`、分隔线、`复制设置 id`、`将设置复制为 JSON 文本`、`将设置复制为 URL`。对应 `bPe.settingActions`。
- 「重置此设置」没有启用条件。VS Code 的 action 只在 `isUntrusted` 时跳过，Whit 没有这种情况。重置时调用 `write(id, default)`，`SettingsStore::update` 在键不存在时不改动文件（`edit` 的 `(None, None)` 分支）。
- 「将设置复制为 URL」复制 `format!("whit://settings/{id}")`。VS Code 用的是 `URI.from({scheme: productService.urlProtocol, authority: "settings", path: "/" + key})`。

**菜单的打开状态放进页面**：

- 齿轮要在「菜单打开时」保持可见，⇧F9 也要能打开菜单。这两件事都需要页面知道菜单是否打开。
- 做法：页面持有 `gear_menu: Option<(&'static str, Entity<PopupMenu>)>`，用 `deferred(anchored(...))` 画在齿轮下方。点击齿轮或按 ⇧F9 时创建菜单，收到菜单的 `DismissEvent` 时清空。
- 不再用 `Button::dropdown_menu`，因为它把打开状态藏在元素内部。
- Zed 的 `PopoverMenuHandle`（`crates/ui/src/components/popover_menu.rs`）也是为了从外部切换菜单而存在，结构上参考它，代码重写（实现时核对）。

**齿轮的可见条件**：

- 满足任一条件时 `opacity(1)`，否则 `opacity(0)`：
  - `title_hovered == Some(id)`：用标题元素的 `on_hover` 记录。VS Code 只在 `.setting-item-title` 的 `mouseenter` 时加 `mouseover` 类。
  - `focused_row == Some(id)`。
  - 鼠标在齿轮上。
  - `gear_menu` 的 id 是这一项。
- CSS 出处：`.monaco-list-row .mouseover .setting-toolbar-container … .codicon` 等四个选择器的 `opacity:1`。
- 不用 `group_hover`，原因见 CLAUDE.md。

**悬停提示**：

- 标题：`<id>` 或 `<id> - Modified`。`renderSettingElement` 里的 `l=s.key+(n.isConfigured?" - Modified":"")`，这个后缀写死在源码里，没走翻译，照样是英文（`ui-text`「写死的英文」）。
- 竖线：「该设置已在当前作用域中配置。」（`settingsTree` 的 `modified` 字符串）。
- 都用现有按钮 tooltip 的样式，也就是 `vscode-popups` 补丁里的样式。

**链接**：

- 打包：在 `[package.metadata.packager]` 注册 `whit` scheme，cargo-packager 会把它写进 `Info.plist` 的 `CFBundleURLTypes`。字段名用 cargo-packager 的 `deep-link-protocols`，实现时按当前版本的文档核对。
- 接收：
  - `main.rs` 在 `run` 之前调用 `on_open_urls`。回调不在 gpui 上下文里，所以把 URL 发进一个 `async_channel`，在 `run` 里起一个前台任务读它，交给 `whit::open_url(url, cx)`。
  - 这和 `watcher.rs` 把批次交给窗口的方式相同。
  - Zed 的结构一样：`crates/zed/src/main.rs` 调用 `app.on_open_urls`，交给 `crates/zed/src/zed/open_listener.rs` 的 `OpenListener`（实现时核对）。代码重写。
- `open_url` 的步骤：
  1. 只认 `whit://settings/...`，取路径的第一段作为 ID。
  2. 窗口选 `cx.active_window()`；没有就取最后一个 Workbench 窗口；还没有就 `Workbench::open_window(None, cx)`。
  3. 调用 `Workbench::open_settings_with(query: Option<&str>)`：ID 在 `SETTINGS` 里时传 `Some(id)`，否则传 `None`。对应 VS Code `handleURL`：找到设置才设 `query`。
  4. 激活应用。
- `open_settings` 现有的「懒创建 + `open_tab` + 聚焦搜索」逻辑提成 `open_settings_with`，⌘, 调用它并传 `None`。

**备选**：

- 不做「将设置复制为 URL」。否决的理由：菜单和 VS Code 不一致。
- 复制 `vscode://settings/...`。否决的理由：会打开 VS Code，不是 Whit。

### 5. 设置页面写入时先保存

VS Code 的出处：

- 设置页面调用 `configurationService.updateValue(key, value, overrides, target, {handleDirtyFile: "save"})`（`updateChangedSetting`）。
- `ConfigurationEditing.doWriteConfiguration` 把 `checkDirty` 设为 `!handleDirtyFile`。
- `updateConfiguration` 的顺序：
  1. 先用编辑器模型的当前文本检查语法错误（`hasParseErrors(e.getValue())`），有错就抛错误码 11。
  2. 模型有未保存修改时，按 `handleDirtyFile` 保存（`save`）或还原（`revert`）。
  3. 应用修改后再保存。
- 保存遇到 `FILE_MODIFIED_SINCE`（错误码 10）时，`onError` 用 `handleDirtyFile: "revert"` 重做一次。
- git 扩展的写入经过 `MainThreadConfiguration._updateValue`，带的是 `{donotNotifyError: true}`，没有 `handleDirtyFile`。所以询问框那条路径保持「拒绝」，提示由调用方决定（见下）。

Whit 的做法：`write_setting` 增加一个参数 `dirty: DirtyFile { Save, Refuse }`，对应 VS Code 由调用方传入的 `handleDirtyFile`。设置页传 `Save`，询问框传 `Refuse`。

**拒绝之后谁来提示**：`donotNotifyError` 的意思是写入失败时工作台不弹通知，错误交还给调用方。git 扩展里的调用方各自处理（`extensions/git/dist/main.js`，已核对）：
- 智能提交的「始终」「从不」：`n.update("enableSmartCommit",!0,!0)` / `n.update("suggestSmartCommit",!1,!0)` 没有 `await`，失败被丢弃，不提示；这次的提交照常进行（「始终」）或结束（「从不」）。
- 同步确认的「确定，不再显示」：`await s.update("confirmSync",!1,!0)`，失败时抛到 `createCommand` 的 `catch`，走默认分支，弹模态框「Git: <错误消息的第一行>」，按钮「打开 GIT 日志」（没有 stderr，所以没有「显示命令输出」），`e.sync` 不执行。

Whit 对应：`write_setting` 返回 `Result<(), WriteRefusal>`，只有设置页这条入口自己弹通知；询问框的调用方照 VS Code 各自处理，智能提交丢弃结果，同步确认把错误交给 `branches-statusbar-parity` 的「git 操作失败的提示」（它归档在本提案之前）。原来的「保存并重试」按钮随之去掉。

这不是靠状态猜调用方，而是两个入口本来就带着不同的选项，和 VS Code 一样。

`Save` 分支在 `settings.json` 的 buffer 有未保存修改时，按下面的顺序走一个 async 流程：

1. 用 `settings::parse` 检查 buffer 文本。失败时弹 `INVALID` 通知，结束，不保存。
2. 保存 buffer。需要一个把 `SaveError` 交还给调用方的保存函数，不能直接弹「文件内容较新」的通知，所以从 `save_file` 拆出 `save_buffer(path, overwrite) -> Task<Result<(), SaveError>>`，`save_file` 改为调用它再报告错误。
   - 保存成功后，调用 `SettingsStore::update`。
   - 遇到 `SaveError::Conflict` 时，从磁盘重新读取 buffer（复用 `FileBuffer::disk_changed` 的重载逻辑，放弃未保存的修改），再调用 `SettingsStore::update`。
   - 遇到 `SaveError::Io` 时，按现有的保存失败通知处理，不写入。

控件的显示一直从 store 读，所以在保存完成之前，控件显示旧值，写入后变成新值，不需要回滚逻辑。

### 6. 通知：带按钮的错误通知不自动消失（改 vendor）

VS Code 的规则（`NotificationViewItem.get sticky()`）：

- 显式设为 sticky 的通知，不自动消失。
- `hasActions && severity === Error` 的通知，不自动消失。
- 有进度条或已展开的通知，也不自动消失。

所以「要不要自动消失」是通知自己根据「级别」和「有没有按钮」得出的。Whit 现在的问题有两个：

- 通知组件只在 `.action()` 时才知道有按钮。
- `.action()` 只能放一个按钮，而且不分级别一律常驻。

改法：

- `Notification` 的 `action_builder: Option<…>` 改为 `actions: Vec<…>`，`action()` 每调用一次追加一个按钮。按钮排成一行，放在消息下方，靠右对齐，间距 8 像素。这个布局沿用 `user_settings.rs` 现在 `.content()` 里的写法，它本来就是照 VS Code 通知的按钮行做的。
- `action()` 不再改 `autohide`。`NotificationList::push` 计时前判断：`autohide && !(type == Error && !actions.is_empty())` 才计时。显式的 `.autohide(false)` 照旧表示 sticky。
- 调用方：`user_settings.rs` 的三条通知（`INVALID`、`DIRTY`、`UNREADABLE`）改用 `.action()`，删掉 `open_button` 和 `.content()` 里的按钮行。`UNREADABLE` 原来的 `.autohide(false)` 变成多余的，删掉。
- 影响面：
  - 仓库里其它 `.action()` 只有 `report_save_error` 的「覆盖」。它是错误级别，仍然常驻，按钮位置从消息右侧移到消息下方，和 VS Code 一致。
  - `scm-vscode-parity` 计划中的「没有要提交的更改。」是信息级别，带「创建空提交」按钮，按 VS Code 规则会自动消失，和 VS Code 一致。
- 补丁：
  - 新增 `patches/gpui-component-notification-actions.patch`，放在现有补丁之后应用。
  - README「Bundled gpui-component patches」改为十处修改，并写明顺序。
  - `notification.rs` 已经被 `vscode-popups` 补丁改过，文件头的修改声明已经有了（实现时核对）。

**Zed**：`crates/workspace/src/notifications.rs` 的 `MessageNotification` 可以带主、次两个操作，不会自动关闭；会自动关闭的是另一种 toast（`crates/workspace/src/toast_layer.rs`）。Zed 也是用「有没有操作」区分两种通知（实现时核对）。代码重写。

**备选**：

- 在每个调用点加 `.autohide(false)`。否决的理由：
  - 每处都要记得加。
  - 通知自己并不知道它有按钮，这是信号选错了。
  - 以后再加带按钮的错误通知，还会犯同样的错。
- 让 `.content()` 也算作有按钮。否决的理由：`content` 可以是任意元素，组件判断不了里面有没有按钮。

### 7. 键盘：三个焦点区域

**焦点句柄**：

- 搜索框沿用 `InputState` 的焦点。
- 新增 `toc_focus: FocusHandle` 和 `list_focus: FocusHandle`。
- 列表内部用 `ListFocus { Row(id), Control(id) }` 区分「行」和「控件」，不给每个控件单独建焦点句柄。
- `Control` 状态下，在控件外画 1 像素 `focusBorder` 边框，Space 和 Enter 交给控件：复选框切换，下拉框打开菜单。

**按键**（都来自 `registerSettingsEditorActions`，KeyCode 数值已换算）：

| 位置 | 按键 | 行为 | VS Code 命令 |
|---|---|---|---|
| 搜索框 | ↓ | 焦点到列表，没有焦点行时取第一行 | `settings.action.focusSettingsFile`（`primary:18`） |
| 搜索框 | Esc | 清空搜索（现有） | `settings.action.clearSearchResults`（`primary:9`） |
| 设置页任意处 | ⌘F | 焦点到搜索框并全选（现有） | `settings.action.search`（`primary:2084`） |
| 列表行 | ↑ ↓ | 移动焦点行，并滚动到可见范围 | 列表默认 |
| 列表行 | Enter | 焦点进入该行的控件 | `settings.action.focusSettingControl`（`primary:3`） |
| 列表行 | ← | 焦点到目录 | `settings.action.focusTOC`（`primary:15`） |
| 列表行 | ⇧F9 | 打开该行的齿轮菜单 | `settings.action.showContextMenu`（`primary:1091`） |
| 目录 | ↑ ↓ | 移动焦点，并同时设置 `filter` | 树默认，加上 `onDidChangeFocus` |
| 目录 | ← → | 折叠或展开；在子分类上按 ← 时，焦点到父分类 | 树默认 |
| 目录 | Enter | 焦点到列表 | `settings.action.focusSettingsList`（`primary:3`） |
| 搜索框以外 | Esc | 逐级退回：控件 → 行 → 目录 → 搜索框 | `settings.action.focusLevelUp`（`primary:9`） |

**实现**：

- 写法沿用资源管理器的 `explorer_key_down`（`explorer_panel.rs:439`），在 `toc_focus`、`list_focus` 的元素上用 `on_key_down` 处理。
- 搜索框里的 ↓ 和全局的 ⇧F9，在 `lib.rs` 的 `init` 里绑定为动作：
  - `FocusSettingsList`，上下文是 `SettingsSearch`。
  - `ShowSettingMenu`，上下文是 `SettingsEditor`。
  - 这样测试也能调用。
- 目录隐藏时，从行按 Esc 直接到搜索框。VS Code 这时会去聚焦一个看不见的目录，效果不明确，所以 Whit 跳过这一级。
- 下拉框：VS Code 的枚举控件是 `SelectBox`，传入 `useCustomDrawn: !hI(config) || !(Ic && pointerEvents)`。在 macOS 上画原生 `<select>` 还是自绘列表，取决于窗口菜单样式等条件，未核实。Whit 用自己的菜单近似：Space、Enter 展开，↑↓ 选择，Enter 确认。

### 8. 无结果提示和「清除筛选」

- 主体的提示文字是 `.no-results-message`：`margin: 20px auto auto`、左右内边距 24 像素、最大宽度 1400 像素，颜色是 `editor.foreground`（`noResultsMessage.style.color=kt(Ld)`，`Ld` 就是 `editor.foreground`）。
- 只有在 `tagFilters` 非空时才显示 `clearFilterLinkContainer`：` - ` 加一个带下划线的链接「清除筛选」（`a.prominent{text-decoration:underline}`）。
- 点击后调用 `clearSearchFilters`：去掉以过滤词前缀开头的词，Whit 里就是去掉 `@modified`。
- 筛选菜单的「已更改」照 `createToggleAction`：
  - 没勾选时，`trimEnd()` 后追加 ` @modified`。
  - 已勾选时，去掉这个词。
  - 最后 `searchWidget.focus()`。

## Risks / Trade-offs

- [窄编辑区里只能看到当前分类，用户可能以为设置不全] → 照 VS Code 做，用户已定（proposal「已定的取舍」）。
- [开发时 `cargo run` 的二进制没有注册 URL scheme] → 单测直接调用 `open_url`。scheme 的注册在打包后用 `plutil -p Whit.app/Contents/Info.plist` 检查 `CFBundleURLTypes`，再用 `open whit://settings/git.confirmSync` 手动验证一次。
- [保存冲突时会放弃 `settings.json` 里未保存的修改] → 这是 VS Code 的行为（错误码 10 走 `revert`），用户已定照做（proposal「已定的取舍」）。
- [齿轮菜单改由页面持有，可能和 gpui-component 的菜单焦点、关闭逻辑冲突] → 先写界面测试，覆盖「点击齿轮打开、点击外部关闭、⇧F9 打开、Esc 关闭后焦点回到行」。不行就在 vendor 里给 `PopupMenu` 补一个外部打开的入口，并同步 `patches/`。
- [`Category` 结构变化会和 `diff-editor-parity`、`editor-tabs-parity` 同时修改 `settings.rs`] → 这两份只需要在 `Category`、`Group` 里各加变体。合并时以本提案的结构为准，任务里写明。
- [搜索规则的边界情况很多] → `settings_search.rs` 的单元测试逐条覆盖第 1 节表格的每一档，并用 VS Code 的实际结果做对照：在 VS Code 里用同样的搜索词搜这几个设置 ID，把命中的项和顺序记进测试注释。
- [VS Code 的目录计数在 `@modified` 下会立刻变化，Whit 不会] → 见第 2 节，是有意的偏差。

## Migration Plan

没有数据迁移，`settings.json` 的格式和位置都不变。回滚就是还原代码。`Info.plist` 里多出的 URL scheme 会随旧版本的 `.app` 一起消失。

## 实施中的调整

- **通知按钮行**（第 6 条）：1.4 用隔离的 VS Code 1.117（Monokai Dimmed）复现同一条保存冲突通知，经 CDP 读出按钮行的盒子，和第 6 条原写的「间距 8 像素、沿用 `.content()` 的写法」不同，改为照实测：
  - 按钮行在消息下方 10 像素：VS Code 的 `NotificationsListDelegate` 把按钮行按 42 像素计入通知高度，实际只占 32 像素（24 像素按钮加上下各 4 像素外边距）。
  - 每个按钮高 24 像素、内边距 `4px 8px`、12 像素文字配 16 像素行高、外边距 `4px 5px`，相邻按钮间隔 10 像素。组件的 `.small()` 预设按 13 像素的 rem 算，偏小，改由通知组件按这些数值给按钮定样式（`Button::content_style`）。
  - 第一个按钮是主按钮，其余是次要按钮（VS Code 的 `secondary` 类）。次要按钮的颜色取 VS Code 1.117 的 `button.secondaryBackground`：它默认等于 `list.hoverBackground`，在 Monokai Dimmed 下是 `#444444`，悬停色是它提亮 0.2 后的 `#525252`，文字是 `#CCCCCC`。这三个值写进主题的 `button.secondary.*`，不改通用的 `secondary.*`（组件库别处也用它）。
  - 补丁 `patches/gpui-component-notification-actions.patch` 和 README 中英文两份随之更新。
- **规格文字**：「修改与重置」的描述在本提案里加长到刚好超过 500 字，`--strict` 报过长。删掉几处多余的措辞（意思不变），回到 500 字以内；`--strict` 只剩「页面结构」一条，它的现行规格原文就超过 500 字。
- **发现但未处理**：VS Code 1.117 源代码管理视图的「同步更改」按钮是主按钮（Monokai Dimmed 下 `#565656` 底、白字），Whit 的「发布分支」「同步更改」用的是次要按钮。这不属于本提案，留给后续处理。
