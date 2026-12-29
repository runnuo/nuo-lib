# Nuo 共享库（`nuo-lib`）

[English](README.md) | [简体中文](README.zh.md)

Runnuo 生态的纯共享 Rust 库工作区：没有二进制、没有 UI、没有部署清单。各宿主与插件仓库通过路径依赖或发布版本消费本工作区；共享契约只在这里维护一份。

Rust 版本由 `rust-toolchain.toml` 指定。架构决策记录位于 `docs/adr/`。

[分层测试与本地验证](docs/dev/guides/local-verification.md) · [AI 场景验收与跨平台报告](conformance/README.md)

## 分层与 crate

共享智能体业务归同级的 `nuo-agent` 工作区。应用按需选择模型适配器，直接依赖协议不会引入模型客户端。

### 对外通用库

| 层 | crate | 职责 |
| --- | --- | --- |
| 领域与线协议 | `nuo-protocol` | 不依赖其他 `nuo-*` 包的底层领域模型、事件、策略词汇、模型 wire 词汇（`::inference`）与可选 Wire 54 编解码（`wire` feature） |
| 工具 SDK | `nuo-tool-sdk` | `Tool` trait、参数派生宏（`#[derive(ToolArgs)]`，由伴生 `nuo-tool-macros` 提供）、JSON Schema 校验、stdio v2 协议与可选 `plugin-runtime`、工具注册表 |
| 模型协议 | `nuo-model-wire` | OpenAI、Anthropic、Google 请求编码、响应解析及 HTTP 流式传输 |
| 应用 SDK | `nuo-app-sdk` | [应用事件、动作与 WASM 导出契约](docs/reference/app-v2.md) |
| Provider SDK | `nuo-provider-sdk` | Provider WASM ABI（`::abi`）、guest 调用约定与导出宏（`no_std` 友好） |
| 文件遍历 | `nuo-file-walk` | 目录遍历、忽略规则及路径模式匹配 |
| OS 原语 | `nuo-host` | 路径、进程、IPC、锁、安全文件等轻量 OS 原语、只读实例发现与可选 WebSocket 拨号（`websocket` / `clipboard` / `image` / `fs-watcher` 按 feature 按需启用） |

新前端接入见 [Wire 54](docs/reference/wire-54.md)。客户端的连接与调度由各应用维护，见 [ADR-0022](docs/adr/0022-wire-consumers.md) 和 [ADR-0023](docs/adr/0023-wire-routing.md)。

### 编译期支持

`nuo-tool-macros` 为工具 SDK 提供独立的 proc-macro。工具执行决策由实际执行宿主负责，项目资产清单及准入由服务端负责。协议只表达跨边界共享的状态和请求。

宿主仓库：`../nuo-server-local`（无头 daemon）、`../nuo-cli-local`（终端客户端）、`../nuo-desktop-local`（桌面宿主）。每个插件独立建仓，详见[插件构建与验证](https://github.com/runnuo/nuo-server/blob/main/docs/dev/internals/plugins.md)。

新建扩展仓库或选择包 ID 时，请参阅[扩展命名规范](docs/reference/extension-naming.md)。

要让自定义工具同时供子 Agent、交互工作流和后台计划使用，请从[只读委派与 ABI 4 回执](docs/reference/delegated-tools.md)开始。[库存示例](examples/stock/)包含原生工具、Agent 清单、WASM 工作流和离线契约用例。

工作流可以[持久等待操作员答复并核对写操作结果](docs/reference/durable-workflows.md)。
[草稿审核示例](examples/human-review/)演示如何跨重启保留原任务和费用记录。
[调度申请示例](examples/application-ui/README.md)演示如何让本机用户在 CLI 或 Desktop 中填写并确认一组字段。
[多轮对话示例](examples/conversation/README.md)用本机流式服务演示会话续聊、重启恢复、取消回复和撤销提供方权限。
[定时巡检示例](examples/monitoring/README.md)演示如何安装只读观察员与复核员、设置巡检计划、检查跨轮证据并撤销派发权限。
[深度研究示例](examples/research/README.md)演示如何并行调查有分歧的来源，用读取回执核对引文，并在问题变化后重新调查。
[多 Agent 协作示例](examples/collaboration/README.md)演示如何把只读查询委派给规划员，仅向复核员转交日期，以及如何在排队期间撤销派发权限。
[自动化工作流示例](examples/workflow/README.md)演示如何根据结构化库存回执生成补货建议，按需或定时执行规划和复核，并核对预算与权限。
[订单审批示例](examples/business/README.md)演示如何先保存订单草稿，再由本地所有者单独确认提交，并在回执丢失后向模拟订单系统查询原订单。
[长时间自主任务示例](examples/autonomy/README.md)演示如何在守护进程重启后继续两轮人工复核，保留原任务的截止时间和已结算费用，并拒绝过期或撤权后的确认。
[事件驱动任务示例](examples/events/README.md)演示两个独立安装的工作流如何按变更键触发复查、跨重启去重，并分别记录各订阅者的消费进度和收件箱已读状态。
[本地文档检索示例](examples/local-search/README.md)同时查询双语手册、术语表和已授权的私有文档。某个来源超时或失败时，其他来源已返回的有效引用仍可使用。
[双模型复核示例](examples/multi-model/README.md)演示所有者如何为各步骤授权模型、限制费用并验证限流回退。
[异步媒体示例](examples/media/README.md)演示如何提交图片或视频任务、重启后继续查询、取消任务和撤销下载权限。
[实时语音示例](examples/voice/README.md)用合成音频验证采集同意、双向传输、打断和断线后的重新授权。
[受控操作示例](examples/computer-use/README.md)演示如何只分享指定表单控件、逐项批准修改，或中途接管并手动完成。

[第三方插件隔离示例](examples/marketplace/README.md)演示如何在 Linux x86_64 安装、批准和升级静态计算工具，并验证文件访问、网络和派生进程均被拒绝。

## 测试

开发者可复用 [`nuo-conformance` 契约用例](crates/nuo-conformance/README.md)，
通过[场景目录](conformance/catalog.json)把共享契约、宿主执行和独立插件的验证结果关联起来。

```bash
cargo test --locked --workspace
cargo clippy --workspace --all-targets --locked -- -D warnings
```

运行时组装、SQLite、插件宿主和 Provider 测试夹具由 `../nuo-server-local` 管理。引擎通过端口访问宿主能力。真实持久化测试见 Server 的 `nuo-runtime` 和 `nuo-persistence`。

[项目治理](docs/governance.md)
