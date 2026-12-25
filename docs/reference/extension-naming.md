# Nuo 扩展命名规范

本指南面向仓库维护者和扩展开发者。仓库名用于发现项目，包 ID 用于绑定依赖，展示名告诉用户它能做什么。三者可以独立演进。设计依据见 [ADR-0033](../adr/0033-extension-naming.md)。

## 新项目如何取名

| 对象 | 约定 | 示例 |
| --- | --- | --- |
| 平台核心仓库 | `nuo-<component>`，主发行仓库保留 `nuo` | `nuo-server` |
| 官方扩展仓库 | `nuo-ext-<name>`，第三方可以沿用 | `nuo-ext-web`、`nuo-ext-scout` |
| 共享 Rust SDK | `nuo-<domain>-sdk` | `nuo-tool-sdk` |
| 扩展包 ID | 稳定的短名，使用小写 ASCII 字母、数字和单个内部连字符 | `web`、`code-query` |
| Agent 定义 ID | 同样使用小写短名，在所在目录中保持唯一 | `reviewer` |
| 工具调用名 | 使用小写 snake_case，避免保留前缀 `mcp__` | `read_url`、`search_web` |
| 展示名 | 说明用途，允许本地化 | Web Search & Page Reader、网页搜索与阅读 |

优先用领域或用途命名仓库。扩展从工具发展为工具和 Agent 的组合时，保持原仓库名和包 ID。宿主从清单读取实际贡献。发布者身份和信任状态需要独立验证。

## Web 扩展示例

仓库命名采用 `nuo-ext-web`，Rust 包和可执行文件名为 `nuo-tool-web`，插件 ID 为 `web`。工具清单使用 `Web Search & Page Reader`，中文名称为“网页搜索与阅读”。下列片段展示 Agent 如何复用其中一项能力。

```toml
[dependencies]
tools = ["web"]

[capabilities]
tools = ["read_url"]
```

开发者可以在工作区根目录执行 `nuo-server plugin tools extensions read_url`，查找声明该能力的本地工具包。依赖声明不授予执行权限。

本地工具索引从 `tool.toml` 读取 ID 和展示名。开发区统一使用 `extensions/nuo-ext-<name>/`，例如 `extensions/nuo-ext-web/`。每个扩展独立建仓，所有扩展平铺在同一层。扫描范围内有重复 ID 时会报错。包检查和安装仍要求产物目录名与 ID 一致，例如 `dist/web/`。

改展示名无需改依赖。改包 ID 或工具调用名需要迁移调用方、配置和授权引用，清单内容变更也可能需要重新审核摘要。

## 文档中的短引用

| 写法 | 含义 |
| --- | --- |
| `runnuo/web` | 发布者和包 |
| `scout/reviewer` | 扩展和内部 Agent 定义 |
| `web:read_url` | 扩展和工具能力 |

前两种写法都使用斜杠，必须注明引用对象。这些是文档简写。当前没有从短引用自动推导 Git 地址的约定，清单仍使用各自契约规定的字段。组合包参见[扩展提供的能力](extension-provides.md)，工作流参见[工作流 v1](plugin-bundle-v1.md)。
