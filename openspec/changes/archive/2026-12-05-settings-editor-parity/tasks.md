## 1. 通知组件：多个按钮，带按钮的错误通知常驻（design 第 6 条）

- [x] 1.1 在 `vendor/gpui-component/src/notification.rs` 把 `action_builder` 改为 `actions: Vec<…>`，`action()` 可以多次调用，按钮排成一行放在消息下方、靠右；`action()` 不再改 `autohide`。`NotificationList::push` 只在 `autohide && !(Error && 有按钮)` 时计时。同步改组件自带的测试（原来断言「有 action 就不自动隐藏」的那条）。验证：`cargo check` 通过；组件的 notification 测试按 README 的方法在上游目录结构下通过
- [x] 1.2 生成 `patches/gpui-component-notification-actions.patch`，README（中英文两份）的「Bundled gpui-component patches」改为十处修改，并写明应用顺序。确认 `notification.rs` 文件头已有修改声明。验证：在干净的 gpui-component 0.9.1 副本上按 README 的顺序逐个 `patch -p1`，结果与 `vendor/gpui-component` 一致（`diff -r` 无输出）
- [x] 1.3 `user_settings.rs` 的 `INVALID`、`DIRTY`、`UNREADABLE` 三条通知改用 `.action()`，删掉 `open_button` 和 `.content()` 里的按钮行，以及 `UNREADABLE` 上多余的 `.autohide(false)`。验证：在 `src/workbench/tests/settings.rs` 新增界面测试，弹出「无法写入用户设置」通知后把时钟推进 30 秒，通知仍在；点「打开设置」后通知关闭并打开 `settings.json` 标签
- [x] 1.4 检查点：`cargo test`、`cargo clippy -- -D warnings` 通过；`tests/visual.rs` 增加「带两个按钮的错误通知」截图场景，`cargo test --features visual-tests --test visual` 通过，并人工对照 VS Code 的通知按钮行

## 2. 搜索规则：`settings_search.rs`（design 第 1 条）

- [x] 2.1 新建 `src/settings_search.rs`：整理搜索内容（JSON 行取 ID、去掉 `@modified`、标点换空格、去重）、`key_to_label`、`alnum`、`matches_words`（连续和不连续两种）、连续子串、不连续子序列；匹配档次的数值沿用 VS Code 的 `SettingMatchType`。文件头注明是按 MIT 许可从 VS Code `preferencesSearch.ts`、`filters.ts` 重写。验证：单元测试覆盖 `key_to_label("git.enableSmartCommit") == "git enable smart commit"`，以及 `matches_words` 里 `.` 对上空格、跳到词首、拒绝词中间起点三种情况
- [x] 2.2 实现每个设置的 `match_type` 计算、按最好档次取舍（`& 244`、`& 9`、`== 256`）和排序（档次、`keyMatchScore`、目录顺序）。验证：单元测试用规格的场景逐条断言命中的项和顺序：`smart`、`git.enableSmartCommit`、`git.confirm`、`smartcommit`、`提交`、`hidden`、`gsc`、`o`、`"git.confirmSync": false`、`font`；每条在测试注释里写明在 VS Code 1.117 里用同一搜索词得到的结果
- [x] 2.3 检查点：`cargo test --lib settings_search`、`cargo clippy -- -D warnings` 通过

## 3. 两级分类、目录筛选、搜索结果（design 第 2、3、8 条）

- [x] 3.1 `src/settings.rs`：`Category` 增加 `group()`、`label()`，新增 `Group { Workbench, Extensions }`，`ALL` 的顺序照 VS Code `settingsLayout`；删掉 `parent()`。在 `Category` 的文档注释里写明其它提案加分类的方法（变体、所属 `Group`、语言包里的中文名、在 `ALL` 里的位置）。验证：`cargo check` 通过；单元测试断言目录先序遍历的顺序是「工作台、外观、扩展、Git」
- [x] 3.2 `SettingsEditor` 改用 `search: Option<SearchState>`（结果和每个目录节点的计数），只在 `InputEvent::Change` 和 `set_query` 里重新计算；删掉 `visible()`、`picked`、`headings`、`current_category`。验证：界面测试「已修改筛选下重置」：在 `@modified` 下重置后，该项仍在列表中、计数不变，修改搜索内容后消失
- [x] 3.3 实现 `filter`、`expanded` 和第 3 节表格里的全部状态变化：打开时选中第一个分类并全部折叠，点击时筛选并切换展开，搜索时全部展开并清除筛选，清空时全部折叠；列表按 `filter` 过滤，只在不搜索时画分类标题；目录画箭头、粗体和搜索时的「 (N)」，隐藏计数为 0 的节点；窄编辑区只隐藏目录。验证：改写 `the_table_of_contents_follows_the_pick_and_the_width`，新增界面测试「打开时的目录」「点击父分类」「目录跳转」「变窄时保留筛选」「搜索时的计数」「在搜索结果中筛选」「清空搜索」「滚动不改变目录选中」
- [x] 3.4 搜索时的平铺列表；没有结果时在主体显示「未找到设置」，有 `@modified` 时带「 - 清除筛选」链接；「已更改」把 `@modified` 追加在末尾并把焦点还给搜索框。验证：改写 `searching_narrows_the_list`，新增界面测试「按词搜索」（断言没有分类标题）「没有结果」「清除筛选」「只看已修改」（断言搜索框内容为 `sync @modified`）
- [x] 3.5 检查点：`cargo test`、`cargo clippy -- -D warnings` 通过；`tests/visual.rs` 的 `settings_page` 场景改为新的目录外观（打开时折叠、选中「工作台」），并补「搜索 git 时的目录计数」和「未找到设置 - 清除筛选」两张截图；`cargo test --features visual-tests --test visual` 通过，并人工对照 VS Code

## 4. 齿轮菜单与悬停提示（design 第 4 条前半）

- [x] 4.1 齿轮菜单改由页面持有（`gear_menu`，`deferred(anchored(...))`，收到 `DismissEvent` 时清空），条目固定为五项加分隔线，「重置此设置」始终可用，新增「将设置复制为 URL」（`whit://settings/<id>`）。验证：改写 `the_gear_menu_resets_and_copies`，新增界面测试「未修改时的菜单」（断言条目、顺序，以及重置后 `settings.json` 仍不存在）和「将设置复制为 URL」（断言剪贴板内容）
- [x] 4.2 齿轮的可见条件改为：鼠标在标题上、焦点行、鼠标在齿轮上、菜单打开中；标题加设置 ID 的悬停提示（已修改时带 ` - Modified`），竖线加「该设置已在当前作用域中配置。」提示。验证：界面测试「齿轮只跟着标题出现」「标题的提示」「竖线的提示」通过（提示用 `Visual::wait` 或测试时钟推进到出现）
- [x] 4.3 检查点：`cargo test`、`cargo clippy -- -D warnings` 通过；截图测试新增「齿轮菜单展开」场景，人工对照 VS Code 的菜单分隔线和条目

## 5. 键盘（design 第 7 条）

- [x] 5.1 新增 `toc_focus`、`list_focus` 焦点句柄和 `ListFocus { Row, Control }`；在 `lib.rs` 的 `init` 里绑定 `FocusSettingsList`（`down`，上下文 `SettingsSearch`）和 `ShowSettingMenu`（`shift-f9`，上下文 `SettingsEditor`）。验证：`cargo check` 通过；`init` 注册的绑定在测试里可以通过 `dispatch_action` 触发
- [x] 5.2 列表和目录的 `on_key_down`：列表的 ↑↓、Enter、←、Esc，控件上的 Space、Enter、Esc，目录的 ↑↓（同时设置筛选）、←→、Enter、Esc；目录隐藏时，从行按 Esc 直接回到搜索框。写法同 `explorer_key_down`。验证：界面测试覆盖规格的「从搜索框进入列表」「在列表中移动和编辑」「下拉框」「逐级退回」「去目录」「在目录中移动」「目录的展开和折叠」「打开齿轮菜单」八个场景
- [x] 5.3 检查点：`cargo test`、`cargo clippy -- -D warnings` 通过

## 6. 设置页面写入时先保存（design 第 5 条）

- [x] 6.1 从 `save_file` 拆出 `save_buffer(path, overwrite) -> Task<Result<(), SaveError>>`，`save_file` 改为调用它再报告错误。验证：现有的保存、保存冲突、保存失败测试全部通过，行为不变
- [x] 6.2 `write_setting` 增加 `DirtyFile { Save, Refuse }` 参数，设置页传 `Save`，询问框传 `Refuse`。`Save` 分支依次：检查 buffer 文本的语法 → 保存 → 写入；遇到 `Conflict` 时从磁盘重载 buffer 再写入；遇到 `Io` 时报告保存失败、不写入。验证：把 `unsaved_edits_to_the_file_refuse_a_write` 改写为规格的「编辑器里有未保存的修改」（断言文件里两个键都在、圆点消失、不弹通知），新增「询问框写入时有未保存的修改」「编辑器里的内容有语法错误」「保存时磁盘上的文件较新」三个界面测试
- [x] 6.2a `write_setting` 返回 `Result<(), WriteRefusal>`，通知只在设置页这条入口弹；智能提交的「始终」「从不」丢弃结果；同步确认的「确定，不再显示」写入失败时，把错误交给「git 操作失败的提示」并且不执行同步；去掉「保存并重试」。验证：界面测试「询问框写入时有未保存的修改」「智能提交询问框写入失败」通过
- [x] 6.3 检查点：`cargo test`、`cargo clippy -- -D warnings` 通过

## 7. `whit://settings/` 链接（design 第 4 条后半）

- [x] 7.1 把 `open_settings` 里的「懒创建 + `open_tab` + 聚焦搜索」提成 `Workbench::open_settings_with(query: Option<&str>)`，⌘, 调用它并传 `None`；实现 `whit::open_url(url, cx)`：解析 `whit://settings/<id>`，选窗口（当前活动窗口 → 最后一个窗口 → 新开窗口），ID 是已知设置时传 `Some(id)`。验证：界面测试直接调用 `open_url`，覆盖「用链接打开」「链接里的 ID 不存在」，以及没有窗口时新开窗口（`src/workbench/tests/windows.rs` 的写法）
- [x] 7.2 `main.rs` 在 `run` 之前注册 `on_open_urls`，经 `async_channel` 交给 `open_url`；`Cargo.toml` 的 `[package.metadata.packager]` 注册 `whit` scheme（按 cargo-packager 当前版本核对字段名）。验证：`cargo packager --release` 后，`plutil -p target/packager/Whit.app/Contents/Info.plist` 里有 `CFBundleURLSchemes = ["whit"]`；安装后运行 `open 'whit://settings/git.confirmSync'`，Whit 打开设置页并只显示 Git: Confirm Sync
- [x] 7.3 检查点：`cargo test`、`cargo clippy --all-targets -- -D warnings` 通过

## 8. 集成检查

- [x] 8.1 `cargo test`、`cargo test --features visual-tests --test visual`、`cargo clippy --all-targets -- -D warnings` 全部通过；`openspec validate settings-editor-parity` 通过；`--strict` 只剩「页面结构」「设置项的显示」两条描述过长的警告（这两条现行规格的原文就超过 500 字，按 OpenSpec 规则不拆）
- [x] 8.2 用 `cargo run --release` 对照 VS Code 1.117 走一遍：搜索 `git.enableSmartCommit`、`smartcommit`、`gsc`、`提交`；点击目录各项；搜索后清空；在 `@modified` 下重置；键盘从搜索框一路走到控件再 Esc 退回；在 `settings.json` 有未保存修改时从设置页改一项；让写入失败，确认通知不会自动消失
- [x] 8.3 确认 `diff-editor-parity`、`editor-tabs-parity` 新增的分类按 3.1 的结构加入（本提案在它们之后实施和归档），目录顺序是「文本编辑器 > 差异编辑器、工作台 > 外观 / 编辑管理、扩展 > Git」，打开时选中「文本编辑器」
- [x] 8.4 `python3 scripts/vscode_strings.py` 无报告：本提案新增或改动的界面文字都已在 `scripts/vscode_strings.json` 登记来源，与 VS Code 中文版逐字相同（`ui-text`）

## Workflow follow-up

- proposal「已定的取舍」四项都已定，实施时照规格。
- 实施完成后执行 `/openspec-archive-change settings-editor-parity`，把增量规格合并进 `openspec/specs/`。和 `diff-editor-parity`、`editor-tabs-parity` 同时修改「设置项的显示」，归档时按本提案的场景、它们的表格行合并。
