## 1. git 层：blame、版本文本、提交详情、提交 patch（design 第 1、4、5 条）

- [x] 1.1 `BranchStatus` 新增 `head_oid: Option<String>`，由 `parse_status` 从 `# branch.oid` 填入；没有提交时（`(initial)`）为 `None`。验证：`read.rs` 现有的 `status_parsing_handles_renames_and_spaces` 断言 oid，`repository_without_commits` 断言为 `None`
- [x] 1.2 新增 `src/git/blame.rs`：
  - `blame(root, head_oid, path, ignore_whitespace)` 在 `mod.rs` 用 `git_command` 构造 `blame --root --incremental --no-textconv [-w] <oid> -- <path>`。
  - 把输出解析成按 HEAD 行号排序的区间数组和去重后的提交表（哈希、作者、邮箱、作者时间、标题）。
  - 验证：用 `fixtures` 建一个两次提交改不同行的文件，单测断言每行归属；再加一次只改缩进的提交，断言带 `-w` 时归属回到前一次提交
- [x] 1.3 实现 `revisions(root, head_oid, path)`：一次 `git cat-file --batch` 读出 `<oid>:<path>` 和 `:<path>` 的原始字节，缺失的一方返回 `None`；换行和 BOM 的规整放在 workbench 层（复用 `file_buffer::decode`，见 2.1），git 层不依赖编辑器。验证：单测覆盖四种情况：都存在、只在暂存区（新暂存的文件）、CRLF 文件（字节原样）、路径含空格
- [x] 1.4 实现 `commit_details(root, hash)`（`show -s` 加 design 第 4 条的格式和 `--shortstat`），返回：
  - 完整哈希、父提交、作者、邮箱、作者时间。
  - 共同创作者列表、完整提交信息。
  - 改动的文件数、插入行数、删除行数。

  验证：单测覆盖三种提交：带两条 `Co-authored-by` 的提交、只有删除的提交、只改二进制文件的提交（插入和删除都为 0）
- [x] 1.5 实现 `commit_patch(root, hash, first_parent)`：根提交用 `EMPTY_TREE`，加 `-M` 和 `DIFF_ARGS`。验证：单测覆盖三种提交：根提交全为新增文件；合并提交只含相对第一个父提交的改动；重命名提交的 patch 带 `rename from/to`
- [x] 1.6 检查点：`cargo test --lib git::`、`cargo clippy -- -D warnings` 通过

## 2. 行号映射与模板（design 第 1、2 条）

- [x] 2.1 新增行映射模块：给定 HEAD 文本、暂存区文本、当前文本，用 `similar` 在 500ms 超时内算出：
  - 当前行 → HEAD 行的映射。
  - 「未暂存」「已暂存」两组当前行区间。

  验证：单测覆盖五种情况：在上方插入两行后映射平移；只有已暂存的修改；暂存后工作区又改了同一行（算未暂存）；文件不在 HEAD；空文件
- [x] 2.2 实现模板格式化，变量和规则按 spec「模板」：
  - 未知变量原样保留；`subject` 超过 50 个字符截断并加「…」。
  - `authorDate` 格式为 `2026/11/20 19:06:58`；`authorDateAgo` 复用 `relative_time`。
  - 详情卡片里的完整时间格式为 `2026年11月20日 19:06`。

  验证：单测覆盖默认模板、自定义模板、未知变量、长标题、中英文混合标题按字符而不是字节截断
- [x] 2.3 检查点：`cargo test`、`cargo clippy -- -D warnings` 通过

## 3. 组件补丁：行尾渲染回调与读取全部光标（design 第 3 条）

- [x] 3.1 在 `vendor/gpui-base` 的编辑器加 `set_line_end_renderer`：
  - 每次绘制对每个可见、未折叠的行调用回调，返回的元素画在文字末尾，与折叠占位符共用行末坐标的计算。
  - 元素不处理鼠标事件时，点击落到文字上。

  验证：无头测试 `a_line_end_element_follows_the_text_and_lets_clicks_through`：回调被问到每个可见行；长行的元素起点在短行的右边；在第 2 行的元素上点击后，光标在第 2 行行尾、内容不变
- [x] 3.2 加 `cursor_offsets()`，返回每个选区的光标位置。验证：无头测试 `every_cursor_offset_is_reported`：两个光标时返回两个位置
- [x] 3.3 生成 `patches/gpui-base-line-end-renderer.patch`（在 `gpui-base-undo-version.patch` 之后打），更新 `README.md`、`README.zh-CN.md` 的「Bundled gpui-component patches」小节。验证：按 README 的升级步骤，在原版 gpui-base 0.9.1 上依次 `patch -p1` 两个补丁，无冲突，结果与 `vendor/gpui-base` 逐字节一致（`diff -r`）
- [x] 3.4 检查点：`cargo test`、`cargo clippy -- -D warnings` 通过

## 4. 设置（design 第 6 条）

- [x] 4.1 先在 VS Code 的 `workbench.desktop.main.js` 查明设置编辑器对未指定 `order` 的扩展设置怎么排序。如果不是按 ID 字母序，就改 spec `settings-editor` 的表格和本 change 的 design。验证：在 design 第 6 条里写明查到的排序规则和出处（函数名）
- [x] 4.2 `settings.rs`：
  - `Kind` 新增 `Text`。
  - 按 4.1 的顺序加入 6 个 `SettingItem`，标题用多级类别，说明取语言包措辞，`hashShort` 一行按 spec 改写。
  - `git.blame.editorDecoration.enabled` 默认为 `true`，并在 `defaults_are_vs_code_s` 测试里注明这一处例外。

  验证：单测覆盖默认值、值类型不对时取默认（`"git.blame.statusBarItem.template": 42`）、字符串值读写往返
- [x] 4.3 设置页：
  - 字符串控件：420px 单行输入框，停止输入 1 秒后写入。
  - 多行说明逐行显示。

  验证：界面测试在输入框中输入后推进模拟时钟 1 秒，断言 `settings.json` 出现该键、已修改标记出现；改回默认值后键被删除
- [x] 4.4 搜索新增「完整设置 ID 前缀」匹配，并给设置页加「打开并填入搜索词」的入口。验证：界面测试输入 `git.blame` 后计数为「找到 6 个设置」，原有的搜索测试全部通过
- [x] 4.5 检查点：`cargo test`、`cargo clippy -- -D warnings` 通过；`cargo test --features visual-tests --test visual` 的设置页截图里 Git 分类显示 9 项，模板输入框宽度与 VS Code 一致

## 5. GitBlame 实体与行尾灰字（design 第 2、4 条）

- [x] 5.1 在 `Repository` 加两个缓存：
  - blame 缓存：按 `(path, head_oid, ignoreWhitespace)`，最多 20 个文件，LRU。
  - 提交详情缓存：100 个，LRU。

  `head_oid` 变化或 `git.blame.ignoreWhitespace` 改变时清空 blame 缓存；同一键正在读取时，新的请求合并到这一次。验证：界面测试在仓库里提交一次后刷新，断言 blame 缓存被清空；连续两次请求同一文件只启动一次读取（用读取计数断言）
- [x] 5.2 新增 `src/workbench/git_blame.rs` 的 `GitBlame`：
  - 创建条件：已跟踪、有提交、两个开关至少开一个。
  - 观察：编辑器（版本号和光标行，design 第 2 条）、快照（`head_oid`，以及这个文件在「暂存的更改」组的 patch）、`SettingsStore`。
  - 行为：
    - 编辑后 200ms 在后台重算行映射。
    - 映射过期期间不显示 blame。
    - 「尚未提交」在编辑后被抑制，到下一次光标移动为止。
    - 单光标位于 1:1 且没有移动过时不显示。

  验证：界面测试逐一覆盖 `git-blame` spec 的以下场景：仓库外的文件、未跟踪的文件、切到 diff 标签、编辑后行号仍然对得上、提交后更新、忽略空白、打字时不显示、已暂存的修改、刚打开文件、多个光标；另加一条：光标移动不启动任何 git 读取（读取计数不变）
- [x] 5.3 通过行尾渲染回调画 blame 灰字（左间距 50px）：颜色 `#969696`（加进 `theme.rs` 的 `colors`），文字按 `git.blame.editorDecoration.template` 格式化；`enabled` 为 `false` 时回调不返回元素。验证：界面测试断言灰字所在的行和文字，覆盖 spec 的「默认显示」「关闭灰字」「自定义模板」场景
- [x] 5.4 在 `tests/visual.rs` 新增场景：fixture 仓库的文件里，光标停在一行上，行尾有灰字。验证：截图写到 `target/visual-shots/39-blame-line-end.png`；场景自动断言文字为 `Answer the question, Li Fei (刚刚)`、灰字前 46px 内与该行背景一致（50px 间距）、文字最亮像素为 `#969696`。间距和颜色的数值取自 VS Code 源码（`margin: 0 0 0 50px`、`editorInlayHint.foreground`），没有另外截 VS Code 的图并排比对
- [x] 5.5 检查点：`cargo test`、`cargo clippy -- -D warnings`、`cargo test --features visual-tests --test visual` 通过

## 6. 提交标签（design 第 5 条）

- [x] 6.1 从 `@vscode/codicons` 拷入 `diff-multiple`、`git-commit`、`account`、`history` 四个 SVG，并在 `Codicon` 加对应项。验证：四个文件与 codicons 包里的原文件逐字节一致；`cargo test` 里的图标加载测试通过
- [x] 6.2 `editor_group.rs` 新增 `TabKey::Commit { hash }`：
  - 标题 `<7 位哈希> - <subject>`，详情读到之前只显示哈希。
  - 图标 `diff-multiple`，悬停提示与标题相同。
  - 同一提交只开一个标签，插在当前标签右侧。
  - 打开另一个文件夹或关闭文件夹时与 diff 标签一起关闭。

  验证：界面测试覆盖 spec 的「提交标签的标题」「文件标签和提交标签并存」「再次打开同一提交」「关闭文件夹」场景
- [x] 6.3 `show_active_diff` 支持提交标签：整份 patch 交给 `set_files`，`header_visible` 按当前标签决定，打开时 `scroll_to_file` 到发起文件；读取失败时居中显示错误；标签栏右侧只有三个 diff 按钮、没有面包屑。验证：界面测试覆盖 `commit-diff` spec 的以下场景：多个文件、根提交、合并提交、从 blame 打开（滚动到文件）、刷新不重置；再覆盖 `workbench-layout` 的「提交标签的按钮和面包屑」「提交标签跳到下一个文件的改动」
- [x] 6.4 在 `tests/visual.rs` 新增提交标签场景（三个文件，其中一个是重命名）。验证：截图里每个文件有节头，标签标题和图标正确
- [x] 6.5 检查点：`cargo test`、`cargo clippy -- -D warnings`、`cargo test --features visual-tests --test visual` 通过

## 7. 状态栏 blame 项与详情卡片（design 第 4、7 条）

- [x] 7.1 `status_bar.rs` 在「行 x，列 y」左边加 blame 项：
  - 显示 `git-commit` 图标加模板文字。
  - 未提交的行显示「尚未提交」或「尚未提交(暂存)」，悬停提示「Git 责任信息」，点击无效。
  - 普通的行点击后打开提交标签，并定位到当前文件。
  - `enabled` 为 `false` 时不显示。

  验证：界面测试覆盖 spec 的「状态栏显示」「点击打开提交」「未提交的行」「blame 项的位置」场景
- [x] 7.2 新增 `src/workbench/blame_hover.rs` 详情卡片，内容按 spec「详情卡片」：
  - 统计行用 `#81B88B` / `#C74E39`，只有 1 行时用单数措辞。
  - 打开时读提交详情，读到前先显示 blame 里已有的信息。

  验证：界面测试断言卡片文字（作者、时间、两行提交信息、统计、共同创作者）；单测覆盖统计措辞的单复数
- [x] 7.3 卡片按钮：
  - 短哈希：打开提交。
  - 复制：把完整哈希写入剪贴板。
  - 齿轮：打开设置页并填入 `git.blame`。

  验证：界面测试点击三个按钮，分别断言打开了提交标签、测试平台剪贴板里是 40 位哈希、设置页搜索框为 `git.blame` 且计数为 6
- [x] 7.4 卡片的触发与关闭：
  - 悬停附注 300ms 后弹出；鼠标移入卡片保持打开，离开附注和卡片后关闭。
  - 未提交的行不弹出；`disableHover` 时附注不弹出，状态栏项仍弹出。

  验证：界面测试用模拟时钟覆盖 spec 的「悬停弹出」「禁用悬停」场景，以及 299ms 时尚未弹出
- [x] 7.5 在 `tests/visual.rs` 新增卡片场景（附注上悬停弹出的卡片）。验证：`target/visual-shots/40-blame-hover.png`，场景断言卡片在 VS Code 的悬停延迟后出现、统计为「已更改 3 个文件, 4 行插入(+), 2 行删除(-)」；结构、尺寸和颜色按 VS Code 源码（`getBlameInformationHover`、`.monaco-hover` 样式）核对过截图，没有另外截 VS Code 的图并排比对（头像位置是账户图标）
- [x] 7.6 检查点：`cargo test`、`cargo clippy -- -D warnings`、`cargo test --features visual-tests --test visual` 通过

## 8. 文档与整体检查

- [x] 8.1 `README.md`、`README.zh-CN.md`：
  - 功能列表加入 Git blame（行尾灰字、状态栏、卡片）和提交标签，并在 blame 条目里说明缓存和触发方式（Performance 小节是内存基准测试的数据表，不放机制说明）。
  - 设置条目列出 6 个 `git.blame.*` 设置和默认值的不同；「Notes on write operations」里只读命令一条补上 blame 也关 textconv。

  验证：两份 README 的对应段落内容一致
- [x] 8.2 用 `cargo run --release -- .` 在 Whit 自己的仓库里检查：
  - 打开 `src/workbench.rs`，移动光标看到行尾灰字和状态栏项。
  - 悬停弹出卡片，点击短哈希打开提交标签。
  - 编辑一行后再移动光标，显示「尚未提交」。

  验证：在屏幕外截图测试里对 Whit 自己的仓库跑同一流程，截图符合上述描述
- [x] 8.3 `openspec validate git-blame` 通过（`--strict` 只剩五条 MODIFIED 要求描述超过 500 字的警告：这些原有要求本来就长，按规则不在本 change 里拆分）

## Workflow follow-up

- 实现完成并通过评审后归档本 change，把 `git-blame`、`commit-diff` 两份新规格和四份增量同步进 `openspec/specs/`。
- 下一个 change `scm-graph` 复用这里的提交标签和提交详情读取。
