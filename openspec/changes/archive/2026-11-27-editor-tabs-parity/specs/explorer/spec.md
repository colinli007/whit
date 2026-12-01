## MODIFIED Requirements

### Requirement: 单击、双击与键盘

在资源管理器中：
- 单击文件夹 SHALL 展开或折叠它。
- 单击文件 SHALL 以预览方式打开该文件（见 `file-editor` 的「预览标签」）：`workbench.editor.enablePreview` 为 `true` 时得到预览标签，为 `false`（默认）时得到普通标签。两种情况下键盘焦点都留在资源管理器。
- 双击文件 SHALL 以普通标签打开它，并把键盘焦点移到编辑器。

资源管理器获得焦点时 SHALL 支持以下按键：↑ / ↓ 移动选中行；→ 展开选中的文件夹，已展开时移到第一个子条目；← 折叠选中的文件夹，已折叠或选中的是文件时移到父文件夹；空格以预览方式打开选中的文件（规则同单击）；⌘↓ 以普通标签打开选中的文件，并聚焦编辑器。

#### Scenario: 单击文件

- **WHEN** 设置为默认值，用户单击 `README.md`
- **THEN** 编辑区出现标题为正常字体的 `README.md` 标签，`README.md` 行处于选中状态，键盘焦点仍在资源管理器

#### Scenario: 开启预览时单击文件

- **WHEN** `workbench.editor.enablePreview` 为 `true`，用户单击 `README.md`
- **THEN** 编辑区出现标题为斜体的 `README.md` 标签，键盘焦点仍在资源管理器

#### Scenario: 双击文件

- **WHEN** 用户双击 `Cargo.toml`
- **THEN** 编辑区出现标题为正常字体的 `Cargo.toml` 标签，光标在编辑器中闪烁，可以直接输入

#### Scenario: 键盘折叠

- **WHEN** 选中行是已展开文件夹 `src` 中的 `main.rs`，用户按 ←
- **THEN** 选中行移到 `src`；再按一次 ←，`src` 折叠
