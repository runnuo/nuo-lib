# Nuo 共享库（`nuo-lib`）

Runnuo 生态的纯共享 Rust 库工作区：没有二进制、没有 UI、没有部署清单。各宿主与插件仓库通过路径依赖或发布版本消费本工作区；共享契约只在这里维护一份。

Rust 版本由 `rust-toolchain.toml` 指定。架构决策记录位于 `docs/adr/`。

[分层测试与本地验证](docs/dev/guides/local-verification.md)

## 分层与 crate

共享智能体业务归同级的 `nuo-agent` 工作区。应用按需选择模型适配器，直接依赖协议不会引入模型客户端。

### 对外通用库

| 层 | crate | 职责 |
| --- | --- | --- |
| 领域与线协议 | `nuo-protocol` | 不依赖其他 `nuo-*` 包的底层领域模型、事件、策略词汇、模型 wire 词汇（`::inference`）与可选 Wire 50 编解码（`wire` feature） |
| 工具 SDK | `nuo-tool-sdk` | `Tool` trait、参数派生宏（`#[derive(ToolArgs)]`，由伴生 `nuo-tool-macros` 提供）、JSON Schema 校验、stdio v2 协议与可选 `plugin-runtime`、工具注册表 |
| 模型协议 | `nuo-model-wire` | OpenAI、Anthropic、Google 请求编码、响应解析及 HTTP 流式传输 |
| 应用 SDK | `nuo-app-sdk` | [应用事件、动作与 WASM 导出契约](docs/reference/app-v2.md) |
| Provider SDK | `nuo-provider-sdk` | Provider WASM ABI（`::abi`）、guest 调用约定与导出宏（`no_std` 友好） |
| 文件遍历 | `nuo-file-walk` | 目录遍历、忽略规则及路径模式匹配 |
| OS 原语 | `nuo-host` | 路径、进程、IPC、锁、安全文件等轻量 OS 原语、只读实例发现与可选 WebSocket 拨号（`websocket` / `clipboard` / `image` / `fs-watcher` 按 feature 按需启用） |

新前端接入见 [Wire 50](docs/reference/wire-50.md)。客户端的连接与调度由各应用维护，见 [ADR-0022](docs/adr/0022-wire-consumers.md) 和 [ADR-0023](docs/adr/0023-wire-routing.md)。

### 编译期支持

`nuo-tool-macros` 为工具 SDK 提供独立的 proc-macro。工具执行决策由实际执行宿主负责，项目资产清单及准入由服务端负责。协议只表达跨边界共享的状态和请求。

宿主仓库：`../nuo-server`（无头 daemon）、`../nuo-cli`（终端客户端）、`../nuo-desktop`（桌面宿主）。每个插件独立建仓，详见[插件构建与验证](https://github.com/runnuo/nuo-server/blob/main/docs/dev/internals/plugins.md)。

新建扩展仓库或选择包 ID 时，请参阅[扩展命名规范](docs/reference/extension-naming.md)。

## 测试

```bash
cargo test --locked --workspace
cargo clippy --workspace --all-targets --locked -- -D warnings
```

运行时组装、SQLite、插件宿主和 Provider 测试夹具由 `../nuo-server` 管理。引擎通过端口访问宿主能力。真实持久化测试见 Server 的 `nuo-runtime` 和 `nuo-persistence`。

[项目治理](docs/governance.md)
