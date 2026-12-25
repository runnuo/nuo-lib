# 扩展提供的能力

扩展是用户获取和分发功能的单位。一个扩展可以提供多种能力。宿主从实际成员推导分类，清单没有唯一的 `type` 字段。

| 问题 | 在哪里声明 |
| --- | --- |
| 这是什么扩展 | [公共元数据](extension-metadata.md) |
| 它提供什么 | 组合包的 `[provides]` 或单独发布的成员清单 |
| 它还需要什么 | `[dependencies]` 引用外部成员 ID |
| 它请求哪些权限 | 每个成员的 `[permissions]`，宿主按成员汇总 |

## 创建组合包

```sh
nuo-server plugin init nuo-ext-demo --kind extension --id demo
nuo-server plugin check nuo-ext-demo
```

模板包含一个 Agent、一个顺序工作流、暂停计划及[发布前验证用例](extension-verification.md)。默认 Agent 仅处理输入文本，无需安装外部工具。目录名、扩展 ID 与成员 ID 独立。

## 组合包

Scout 的根目录包含以下 `plugin.toml`。

```toml
schema_version = 2
requires_host = ">=0.0.2, <1"
id = "scout"
name = "Scout"
version = "0.4.0"
description = "Monitor public sources and report changes with supporting evidence."

[provides]
agents = ["scout", "reviewer"]
workflows = ["scout"]

[dependencies]
tools = ["web"]
```

宿主从组名和 ID 推导固定目录。成员使用各自已有的协议和版本，允许独立发布。声明用 ID，禁止任意路径、空组合包和同组重复 ID。一个组合包最多 64 个成员，成员 ID 最多 96 字节，仍须满足各自更严格的限制。不同组可以使用相同 ID。

| 组 | 成员入口 | 用途 |
| --- | --- | --- |
| `agents` | `agents/<id>/agent.toml`，兼容 `role.toml` | Agent 定义 |
| `tools` | `tools/<id>/tool.toml` | 可复用的工具包 |
| `providers` | `providers/<id>/provider.toml` | 模型服务 |
| `workflows` | `workflows/<id>/plugin.toml` | [工作流 v1](plugin-bundle-v1.md)，包含动作和运行策略 |

组合包只允许一层。工作流引用 Agent ID，配套定义在组合包的 agents 组声明。独立工作流 v1 继续支持原有模板。工具包中的 `provides.tools` 列举调用名，例如 `read_url`。组合包中的 `provides.tools` 列举工具包 ID，例如 `web`。

根清单的依赖必须等于所有 Agent 依赖的工具包和工作流依赖的 Agent 的并集，扣除包内成员。宿主校验声明一致性，不自动联网安装依赖。运行前仍须安装所需成员并核对授权。权限声明留在拥有权限的成员中，避免重复维护。根清单不接受 `permissions`、`trusted` 或其他未知字段。

## 检查与启用

```sh
nuo-server plugin check .
nuo-server plugin pack . --out dist
nuo-server plugin install dist/scout
nuo-server plugin list --json
```

检查和打包回执包含 `metadata`、`provides`、`dependencies`、`permissions` 与 `digest`。权限按 `agents/scout` 等限定名列出。根清单、图标和所有已声明成员的内容摘要共同确定组合包修订。

安装会将组合包暂存为不可变修订。使用本机所有者连接，从 `extensions[]` 选择修订，将其摘要作为下列命令的 `REV`。也可以在 Desktop 的 Server plugins 中逐项启用。

```sh
nuo-server plugin activate "$REV" agents scout
nuo-server plugin activate "$REV" agents reviewer
nuo-server plugin activate "$REV" workflows scout
nuo-server plugin list --json
```

启用前先安装外部工具包，如 Scout 所需的 Web。宿主再次验证整包，从私有副本调用普通安装流程。不同扩展或修订的同名成员可以共存。独立运行包位于 `entries[]`，工作流修订位于 `bundles[]`。创建计划时使用工作流修订的摘要。启用不会自动批准工具、创建会话或启动计划。

`nuo-server plugin uninstall revision "$REV"` 移除暂存副本，保留已经独立安装的成员。按普通包或工作流的卸载流程分别管理它们。替换已授权的包仍需按内容摘要重新审核。

## 兼容性与绑定

根清单可声明 `requires_host = ">=0.0.2, <1"`。宿主按 SemVer 校验自身版本。
Agent 可在 agent.toml 中绑定具体工具实现。

```toml
[dependencies]
tools = ["web"]

[capabilities]
tools = ["read_url"]

[bindings.tools]
read_url = { package = "web", version = ">=0.0.1, <1" }
```

绑定必须同时声明精确调用名与包依赖。启用时检查包、版本和导出的调用名。
执行时只从获准且模型可用的实现中选择。绑定失效时禁用该调用。
多个已挂载包提供同名调用且未指定绑定时，也禁用该调用。
开发者运行 `plugin tools DIR read_url` 时，组合包工具以 `扩展ID/tools/成员ID` 为索引，独立包使用包 ID。

每个组内的成员由 `origin.extension`、`origin.revision` 和 `origin.member` 标识。
工作流的 `manifest.agent_bindings` 将包内名称映射到宿主分配的运行时 ID。
计划草稿和授权使用运行时 ID，WASM 客体使用包内名称。
禁止原地覆盖已激活成员。先移除工作流，再移除其 Agent，最后移除不再共享的工具。
显式强制卸载会跳过依赖检查，可能使保留的计划无法执行。

升级时并排启用新修订，使用新计划 ID 验证。保留原工作流、计划、授权和外部依赖。
回退时暂停新计划，再恢复原计划。宿主不会自动迁移状态或回滚共享的外部工具。
