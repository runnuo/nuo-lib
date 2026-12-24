---
id: ADR-0022
title: "Application-owned Wire consumers and host primitives"
status: accepted
date: 2026-12-20
scope: [nuo-protocol, nuo-host, nuo-wire-server, nuo-server, nuo-cli, nuo-desktop]
superseded_by: null
negative_knowledge: true
---

# 0022. Wire 客户端的职责划分

第三方能用 JavaScript 独立接入 Wire 48。移除共享 Rust 客户端的直接原因是三种调用方的生命周期已经分化。CLI 需要多视图和无交互执行，Desktop 需要按接收顺序更新界面，插件管理只需要一次本地请求。共用同一个通道集合会让各端处理自己用不到的队列、默认值和结束条件。

## 决策与替代方案

| 关注点 | 归属和取舍 |
| --- | --- |
| 帧、拒绝码、握手、订阅代次 | [协议](../../crates/nuo-protocol/src/wire/rules.rs)维护纯规则。调用方显式启用 wire。协议无需拨号、文件、日志初始化或任务调度。 |
| 地址、身份与端点 | [宿主](../../crates/nuo-host/src/discovery.rs)区分读取、验证和显式唤醒。可选 websocket 功能共享地址约束、认证拨号和网络配置。令牌来源与连接时机由应用选择。 |
| 发布与清理 | [运行时](../../../nuo-server/crates/nuo-wire-server/src/serve_discovery.rs)持有租约，在单实例锁保护下核对 PID 和已知出生标记。无法确认归属时保留记录。 |
| 管理权限 | [插件命令](../../../nuo-server/src/commands/plugin.rs)只连接本地 IPC。服务端独立校验所有者通道，禁止用回环或已认证 WS 替代。 |
| 终端 | [CLI](../../../nuo-cli/src/transport/attach.rs)拥有握手等待、请求关联和多路队列。日志、监控行、诊断和重连均属于 CLI。每条 Hello 单独声明交互模式。 |
| 桌面 | [Desktop](../../../nuo-desktop/src/backend/wire.rs)用一个任务串行处理 socket、控制回复和 UI 投递。独立的 LocalOrchestrator 继续支持离线引擎和本地存储。 |

保留统一 SDK 能少写部分 I/O 代码，但会让后台任务和 CLI 的分流策略进入公共 API。移动整个 SDK 到协议或宿主会把相同耦合转移给更多使用者。因此删除包，保留两端不同的事件处理方式。两端仍需分别维护 I/O 适配、控制等待者与关闭逻辑。通过共享纯规则、相同 Wire 实例和独立 JS 消费者检查差异。无新增运行时 crate。

## 失败与容量

> 队列满的语义已由 [ADR-0027](0027-flow-control-is-backpressure.md) 修订：无损路径满即等待（背压），不再拒绝、丢帧或报告会话失效。

CLI 的四类队列各 256 帧，WebSocket 适配器双向各约 32 帧。Desktop 使用 128 项命令队列和 1024 项 UI 事件队列。容量按条目计算，不保证固定内存上限。队列满时拒绝新请求或显式报告会话失效，避免无提示地跳过状态变化。桌面 UI 通过独立的溢出标志提示重新连接。控制回复按连接内 ID 关联，断开使等待者失败，重连创建全新状态。超时可能发生在服务端已执行操作之后，禁止自动重放。

## 兼容性与验证

本决策取代 ADR-0012 的共享客户端要求，沿用 ADR-0014 的协议归属和 ADR-0017 的生命周期、权限边界，更新 ADR-0020 的公开库清单。Desktop 的内嵌模式直接使用引擎和 Provider，外部连接只使用公开协议和宿主能力。

删除 `nuo-client` 是 Rust 源码不兼容变更。原有引用应分别迁移到 `nuo_protocol::wire`、`nuo_host::discovery` 和 `nuo_host::websocket`，调用方自行管理任务与通道。这一步保留了 Wire 48。后续 [ADR-0023](0023-wire-routing.md) 已废止该版本。已检查当前工作区，未核实不可见的外部消费者。各仓库应配套更新，不修改历史标签。

原发现租约和写入测试由 runtime 保留。原客户端握手、未知帧、拒绝码、发现、远端地址、WS 心跳和启动进度测试迁入 CLI。协议层验证握手版本与代次，Desktop 覆盖断开、过期订阅和真实跨端连接。参见 [Wire 接入指南](../reference/wire-50.md)。
