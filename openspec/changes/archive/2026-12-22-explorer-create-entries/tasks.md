# Tasks

每组最后一项是检查点。

## 1. 输入行（design 第 1 条）

- [x] 1.1 `Explorer` 增加 `new_entry`，`Row` 增加 `is_new`；`push_rows` 按位置插入输入行，合并链在目标段断开。验证：`explorer.rs` 单测覆盖文件和文件夹的插入位置、空文件夹、根目录、合并链断开后恢复、`set_read` 之后输入行仍在、输入行不在 `index` 中
- [x] 1.2 检查点：`cargo test --lib workbench::explorer`、`cargo clippy -- -D warnings` 通过

## 2. 校验与创建（design 第 2、3、5 条）

- [x] 2.1 新建 `src/workbench/explorer_create.rs`，实现纯函数 `validate`。验证：单测覆盖四种错误及其先后顺序、首尾空白警告、末尾斜杠、255 与 256 个字符
- [x] 2.2 实现创建文件和文件夹的函数及错误文字。验证：单测在临时目录覆盖多层路径、末尾斜杠、已有文件报错且内容不变、中间路径是文件、没有写权限
- [x] 2.3 检查点：`cargo test --lib workbench::explorer_create`、`cargo clippy -- -D warnings` 通过

## 3. 输入框与流程（design 第 4、5、7 条）

- [x] 3.1 `Repository.creating` 与 `start_creating`、`finish_creating`；渲染输入行，图标随名称变化，输入期间文件树不处理按键。验证：界面测试「在焦点文件夹中新建」「在焦点文件旁边新建」「没有焦点行时在根目录新建」「图标随名称变化」「输入时不跳转」通过
- [x] 3.2 接上 Enter、Esc、失焦、滚出可见范围四个信号。验证：界面测试「Enter 创建」「Esc 取消」「点击别处时创建」「名称为空时点击别处」「滚出可见范围」通过，并断言失焦与 Enter 不会重复创建；另测窗口失去激活
- [x] 3.3 校验提示浮层，`theme.rs` 补警告色。验证：界面测试覆盖「新建名称的校验」全部场景，断言提示出现时其它行的位置不变
- [x] 3.4 创建后的重读、选中、打开标签，以及失败通知和「重试」。验证：界面测试覆盖「新建之后」「新建失败」全部场景，不喂监听批次也能看到新条目
- [x] 3.5 检查点：`cargo test`、`cargo clippy -- -D warnings` 通过

## 4. 入口（design 第 6 条）

- [x] 4.1 加入 codicon `new-file`、`new-folder`（SVG 原样取自 VS Code 自带的 `@vscode/codicons`），标题栏增加两个按钮。验证：界面测试断言四个按钮的顺序和提示文字，「鼠标在文件树上时显示按钮」「折叠的区域不显示按钮」仍通过
- [x] 4.2 `explorer_menu` 改为按目标生成，文件夹菜单增加两项。验证：更新 `explorer_menu.rs` 中文件夹菜单的断言；界面测试「文件夹的右键菜单」「在合并行的中间一段新建」通过
- [x] 4.3 空白处的单击、双击、右键，以及列表末尾 22 像素空白。验证：界面测试「空白处的右键菜单」「单击空白处后在根目录新建」「双击空白处」「列表很长时仍有空白」通过，点击普通行不触发空白处的处理，PageUp、PageDown 的旧测试仍通过
- [x] 4.4 在 `scripts/vscode_strings.json` 登记新增文字。验证：`python3 scripts/vscode_strings.py` 无报告
- [x] 4.5 更新 `openspec/config.yaml` 的功能边界（新建已提供，重命名和删除仍在下一期）及 `README.md`、`README.zh-CN.md` 的功能列表。验证：三处描述与规格一致
- [x] 4.6 检查点：`cargo test`、`cargo clippy -- -D warnings` 通过

## 5. 集成检查

- [x] 5.1 `tests/visual.rs` 增加场景：四个标题按钮、新建文件的输入框、已存在的错误提示、空格警告。验证：`cargo test --features visual-tests --test visual` 通过，截图写到 `target/visual-shots/`
- [x] 5.2 用隔离的 VS Code 1.117 实例核对输入框位置与尺寸、提示样式、其它行是否变淡、点击编辑器后焦点的去向。验证：逐项记录结果，不一致的改实现或规格
- [x] 5.3 `cargo test`、`cargo test --features visual-tests --test visual`、`cargo clippy --all-targets -- -D warnings`、`openspec validate explorer-create-entries` 全部通过

## Workflow follow-up

- 实施完成后归档 `explorer-create-entries`。
