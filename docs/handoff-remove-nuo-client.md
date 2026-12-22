# 方案 2 交接｜删除 nuo-client，按职责回迁

2026-12-20 · 已实施，以下为历史交接任务。当前职责、兼容性与测试入口见 [ADR-0022](adr/0022-wire-consumers.md)、[ADR-0023](adr/0023-wire-routing.md) 和 [Wire 50](wire-50.md)。旧包已删除，以下旧命令仅供理解迁移基线。

## 给接手 AI 的任务

独立评估删除 `nuo-client` 的可行性。若现有边界能够承接，直接实施跨仓库迁移并验证。用户已选定方案 2，希望以协议作为互操作契约，让 CLI、Desktop 和管理命令各自决定怎样连接、调度和展示。保留现有产品行为。无需为命名单独立项。

完成后应删除 `nuo-lib/crates/nuo-client` 及所有活跃依赖。不要改名为 `nuo-server-client`、保留空壳，或把整个目录搬到 `nuo-protocol::client`、`nuo-host::client`。允许复用小而明确的已有基础能力。若评估发现无法在这些约束下保持正确性，请先给出具体反例、受影响调用点和最小替代方案，再决定是否调整边界。

**首要验收问题**：只依赖公开协议定义、通用网络库和必要的 OS 能力，一个新的前端能否独立完成一次连接、订阅、请求和断开？它是否必须模仿 CLI 的 Tokio 通道结构、全局状态或 UI 生命周期？

## 现状与证据

路径相对共同工作区根目录。执行前检查各仓库的本地指引、工作区状态和未提交改动。不要覆盖已经完成的模型目录与视觉能力改造。

| 入口 | 当前行为与迁移风险 |
|---|---|
| [库入口](../../nuo-cli/crates/nuo-cli/src/lib.rs) 和 [transport](../../nuo-cli/crates/nuo-cli/src/transport/mod.rs) | 根模块与 transport 逐层通配导出，混合 Wire 类型、日志、连接与通道。只搜索包名会漏掉间接使用。 |
| [协议定义](../crates/nuo-protocol/src/wire.rs) | Wire 48 已定义帧、握手、版本和原生编解码。Cargo 的 `wire` 是可选 feature，目前由客户端库启用。 |
| [连接实现](../../nuo-cli/crates/nuo-cli/src/transport/attach.rs) | 分配请求 ID、关联并发控制响应、按线程过滤旧 generation、区分服务排空与异常断开、结束等待中的请求。这些行为需要逐项保留。 |
| [远程目标](../../nuo-cli/crates/nuo-cli/src/transport/remote.rs) | `POSTURE_OVERRIDE` 是进程全局状态。按各连接的 Hello 参数传递交互模式，避免同进程的两条连接互相影响。 |
| [客户端发现](../crates/nuo-host/src/discovery.rs) 与 [服务端发现](../../nuo-server/crates/nuo-runtime/src/transport/serve_discovery.rs) | 交接时两份文件逐字相同。客户端只需读取，发布、租约和有条件清理属于服务端。 |
| [CLI](../../nuo-cli/crates/nuo-cli/src/lib.rs) | 经 `pub use nuo_client::transport` 再导出，调用方大量使用 `client::` 和 `transport::` 别名。检查交互会话、非交互执行、状态监控与诊断。 |
| [Desktop](../../nuo-desktop/src/backend/mod.rs) | 直接解构 `ServerLink`，使用 `ClientTarget`、`ClientOutbound`、订阅事件与控制回复。保留本地和远程连接，不能将 Desktop 改成依赖 CLI。 |
| [Server 管理命令](../../nuo-server/src/product/plugin.rs) | 通过发现与 `control_with_reply` 操作运行中的实例。迁移后仍走所有者本地 IPC，禁止直接改运行实例的插件状态。 |

## 评估门槛

1. **协议是否自足**。列出每条跨实现必须一致的规则及其定义位置。重点看握手顺序、版本拒绝、请求 ID、订阅代次、未知帧与关闭。只存在于 Rust 客户端实现里的互操作规则，先补协议说明和可执行测试。
2. **删除后实际消失了什么**。按删除、下沉共享、回迁应用三类列出符号及消费者。若 CLI 与 Desktop 各自复制整套读写循环和握手状态机，说明职责划分仍需调整。优先抽取少量纯状态转换或已有传输原语。
3. **新增依赖与维护成本**。比较迁移前后各工作区 Cargo 图。检查协议层有没有引入网络连接、文件系统、日志订阅器或任务调度，宿主层有没有开始理解线程订阅、控制请求或 UI。用真实构建验证 feature 独立性。
4. **外部兼容性**。核查发布标签、清单、CI、示例、下游仓库与可见消费者。删除 crate 会破坏依赖它的 Rust 源码，网络兼容性需要单独验证。未知外部使用面要在交付中说明，保留既有发布和历史标签。
5. **失败语义**。逐项验证慢消费者、连接取消、控制响应乱序、服务排空、断线与重连。队列容量、超时和重连由应用明确选择。不得静默丢失终态事件或自动重放有副作用的请求。

## 目标归属

| 现有内容 | 目标位置与边界 |
|---|---|
| Wire、版本、发现记录格式、错误码、原生帧编解码 | 复用 `nuo-protocol`。跨实现一致的纯规则可放在协议层，能够独立测试，无需启动网络或 OS 服务。 |
| 发现文件路径、安全读取、进程身份、平台 IPC | 优先复用 `nuo-host` 的 `paths`、`ipc`、`process`、`secure_file`。只补缺失的通用能力。 |
| `write_global`、`DiscoveryLease`、按进程身份清理 | 保留在 `nuo-runtime` 服务端。读取过期或损坏记录的客户端不删除文件。 |
| `attach`、`control`、`monitor`、`remote`、`ready`、`lifecycle` | 分解后分配。应用持有连接、任务、队列、订阅、取消和重连。网络传输复用现有 netune、原生 IPC 与 codec。仅在两个调用方确实需要相同规则时提取共享逻辑。 |
| `ServerLink`、`ClientOutbound`、`LinkEvent`、`LinkLostMarker` | 逐个判断是否仍需要。它们描述当前进程内实现，不应成为协议消息或要求第三方实现的接口。 |
| 状态输出、启动进度文案、诊断建议、日志初始化 | 对应应用入口。先核查调用方，无消费者的辅助函数直接删除。日志目录、订阅器与进程角色由宿主应用选择。 |
| `rows.rs` 的更新与排序 | 仅 CLI 使用时放 CLI 的监控状态模块。已有跨视图复用需求时再进 `nuo-view`。 |

## 建议实施次序

### 1. 固定基线

在共同工作区根目录运行。以下命令是接手后的验证清单，本次文档交付没有运行这些迁移测试。

```sh
rg -n --hidden -g '!target' -g '!.git' 'nuo-client|nuo_client|ClientOutbound|ServerLink|ClientTarget|pub use .*transport' nuo-lib nuo-server nuo-cli nuo-desktop
for repo in nuo-lib nuo-server nuo-cli nuo-desktop; do
  (cd "$repo" && cargo metadata --locked --format-version 1 --no-deps > "/tmp/$repo-before.json")
done
(cd nuo-lib && cargo test --locked -p nuo-client)
python3 nuo-lib/scripts/check_architecture.py
```

盘点 [原测试](../../nuo-cli/crates/nuo-cli/src/transport/tests.rs)，为每个测试记录迁移目标。保留与未知帧、拒绝码、发现记录、WebSocket 往返和存活相关的断言。先建立行为基线再动实现，记录已有失败。

### 2. 拆出协议规则和发现职责

先复用已有的 `nuo_protocol::wire`。对必须共享的握手与帧处理规则补充最小往返示例。迁移发现读写职责，消除重复文件。同步清理日志和视图辅助函数。保持这一步可独立编译。

### 3. 按消费者迁移

先处理仅需要本地控制请求的 Server 管理命令，再处理 CLI 和 Desktop 的长连接。迁移第二个长连接消费者时复核第一次切分，避免复制整套状态机。每迁完一端就移除其旧依赖并单独构建。需要编解码的消费者直接声明 `nuo-protocol` 的 `wire` feature，不依赖其他包偶然启用。

### 4. 删除包和清理约束

- 清理 `nuo-lib/Cargo.toml` 的 `default-members` 及实际成员声明，检查各工作区的 Cargo.toml、Cargo.lock 和构建脚本。用 Cargo 更新受影响锁文件，避免无关依赖升级。
- 移除 CLI 的旧通配重导出及兼容别名。确认无消费者后删除 crate。
- 各工作区独立检查自己的依赖边界，防止引入反向依赖。
- 更新 README、示例、发布清单与当前架构说明。新增决策记录说明对 ADR-0012、0014、0017、0020 的影响，保留历史背景。本文中的旧源码链接是迁移前定位信息，收尾时补上替代位置。

## 验收矩阵

| 场景 | 通过标准 |
|---|---|
| 独立协议实现 | 最小测试客户端直接使用协议和基础传输完成 Hello、订阅、请求、接收事件及断开。无需导入任一应用的内部模块。 |
| 本地发现 | 缺失、损坏、过期记录可诊断。被动查询不主动激活服务，不清理他人记录。旧进程退出不会误删新实例记录。 |
| 本地与远程 | CLI 和 Desktop 都能使用本地 IPC 和远程 WebSocket。保留自定义路径、认证、版本拒绝码、未知帧容忍及连接关闭行为。日志不输出令牌。 |
| 并发与隔离 | 并发控制请求乱序返回仍对应正确等待者。旧订阅代次的迟到事件不污染新会话。不同连接可采用不同交互模式。 |
| 失败与资源回收 | 断开后所有等待者得到终态，后台任务可退出。区分主动关闭、服务排空与网络故障。无重复提交或无界重试。 |
| 权限 | 插件管理保留所有者本地 IPC 限制，远程连接及回环 WebSocket 都不能获得同等权限。 |
| 迁移完整性 | 四个工作区独立构建，依赖图无旧包，代码与当前构建约束无旧入口。历史 ADR、变更记录和本交接文档可保留旧名称。 |

建议收尾命令如下。按实际平台补齐跨进程测试，无法运行的项目说明原因。

```sh
(cd nuo-lib && cargo test --locked -p nuo-protocol --features wire && cargo test --locked -p nuo-host)
(cd nuo-server && cargo test --locked -p nuo-runtime --lib && cargo test --locked -p nuo-server)
(cd nuo-cli && cargo test --locked -p nuo-cli -p nuo-view --lib)
(cd nuo-desktop && cargo test --locked)
for repo in nuo-lib nuo-server nuo-cli nuo-desktop; do
  (cd "$repo" && cargo check --locked --workspace --all-targets)
done
python3 nuo-lib/scripts/check_architecture.py
rg -n --hidden -g '!target' -g '!.git' -g '!*.md' 'nuo-client|nuo_client' nuo-lib nuo-server nuo-cli nuo-desktop
```

最后一条搜索无匹配时退出码为 1。另行检查活跃 Markdown 与锁文件。不要为了通过检查而删除测试、放宽权限或扩大依赖白名单。

## 接手后的交付

提交评估结论、迁移前后职责表、实际代码与测试、四个工作区的验证结果、兼容性说明和剩余风险。特别说明删除公共库后哪些规则仍然共享、如何防止两个应用产生协议差异，以及第三方如何仅凭协议连接。

参考 [ADR-0012](adr/0012-pure-library-workspace-and-runtime-client-boundaries.md)、[ADR-0014](adr/0014-client-wire-and-model-adapter-ownership.md)、[ADR-0017](adr/0017-host-lifecycle-and-client-diagnostics.md)、[ADR-0020](adr/0020-public-surface-and-protocol-tool-inversion.md)。
