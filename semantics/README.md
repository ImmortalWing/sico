# semantics/ —— 冻结语义契约

本目录存放冻结的语言语义契约工件。

| 文件 | 内容 |
|---|---|
| `prelude-v0.json` | v0 冻结 prelude 语义 |

## 开发者须知

- 语义工件是**冻结契约**，实现与验证以 Rust oracle 为准；不得仅凭本工件推断实现支持（AGENTS.md §1：检查真实编译器/Runtime/Host 行为）。
