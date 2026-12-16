# Design

## 1. 在什么时候决定显示方式

默认显示方式回答的是「用户没有表态时，一个刚打开的文件显示成什么」。最精确的信号是**文件标签的内容第一次被创建**：`open_tab_with_suffix` 里 `FileBuffer::open` 那一刻。VS Code 也在同一时机决定（编辑器解析服务在打开编辑器时查 `workbench.editorAssociations`）。

不选的信号：

- 点击（资源管理器、源代码管理各自处理）：入口很多，容易漏，而且再次点击已打开的文件会把用户切到源码的标签又改成预览。
- 监听设置变化去切换标签：会覆盖用户对单个标签的选择。

文件还没读完，所以只是登记一个 `PreviewRequest`，走现有的 `pending_preview`。之后的明确要求覆盖它，都用现有路径，不需要新状态：

| 情况 | 结果 | 依据 |
|---|---|---|
| 定位到某处（`FileBuffer::reveal`） | 源码 | 现有行为，`reveal` 会清掉 `pending_preview` |
| 预览链接带 `#标题` | 预览，停在标题 | 后一个请求替换前一个 |
| 恢复工作状态 | 标签原来的样子 | `SavedTab::markdown_preview` 两个方向都应用 |
| 另存为 | 沿用原标签的样子 | 用户在编辑时另存，不应突然变成预览 |
| 从源代码管理打开冲突文件 | 源码 | 见第 2 节 |
| 从「解决保存冲突」回到文件 | 缓冲区原来的样子 | 用的是已有的缓冲区，不是新打开 |

## 2. 冲突文件

VS Code 的 git 扩展打开 `BOTH_MODIFIED` 的文件时传 `override: false`，即不管编辑器关联，一律用文本编辑器（`extensions/git/dist/main.js` 的 `resolveChangeCommand` 和 `git.openFile`）。Whit 照做：从源代码管理的行或「打开文件」打开「合并更改」中的文件时显示源码。Whit 的状态不区分 `BOTH_MODIFIED` 和其他未合并的情况，所以整个「合并更改」分组都这样处理。从资源管理器打开时按设置，与 VS Code 相同。

## 3. 设置项

`Values::markdown_default_view: MarkdownView`（`Preview` / `Source`），写法照 `ActivityBarLocation`。分类新增 `Category::Markdown`，在「扩展」下排在 Git 之后（VS Code 按名称排序）。

## 性能

打开 Markdown 文件多一次解析，和点「打开预览」时完全相同：解析在后台，大文档只排版可见部分（`markdown-preview` 设计）。恢复多个标签时，预览的解析量由保存的状态决定，与之前相同。没有新的瓶颈。
