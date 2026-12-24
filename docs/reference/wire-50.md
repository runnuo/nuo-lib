# Wire 50 接入指南

[协议定义](../../crates/nuo-protocol/src/wire.rs)描述消息结构和版本要求。[服务端验证指南](../../../nuo-server/docs/reference/wire-protocol.md)提供独立 WebSocket 客户端示例。CLI 和 Desktop 分别维护各自的互操作测试。

## 升级边界

Wire 50 与 Wire 49 不能混用。先停止旧守护进程，配套更新服务端、CLI、Desktop 和外部接入程序，再启动服务重新发布发现记录。保留会话数据库，不手工改写旧记录或复制令牌。

Wire 50 只改了一处事实表达：`MonitoredThread` 不再携带 `elapsed_ms`（读一次变一次，无法去重），改为携带 `round_started_at_ms`（本轮开始的 Unix 毫秒），由读取方用自己的时钟计算已用时长；`updated_at` 表示该行上次发生语义变化的时间。流式事件只在事实变化时发布。

| 旧用法 | Wire 50 要求 |
| --- | --- |
| `MonitoredThread.elapsed_ms` | 改为 `round_started_at_ms`，已用时长由本端时钟计算 |
| `Hello.posture` 省略 | 显式发送 Interactive 或 Autonomous |
| 省略 Hello.posture | 按实际交互能力发送 Interactive 或 Autonomous |
| uds_path 和按项目发现 | 从全局记录读取 local_endpoint，项目传给线程操作 |
| 默认线程、零代次响应 | 明确线程 ID，按 Subscribed 返回的正代次匹配响应 |
| Chat、CompleteInput、InputCompletions | Prompt、CompleteComposer、ComposerCompletions，补全文本使用 text |
| Steer.input、FollowUp.input | 统一使用 message |
| InputRequest、InputReply | StdinRequest、StdinReply |
| QueryServerEndpoints、ServerEndpointsStatus | 通过 Control 发送 get_server_endpoints，解析 ControlReply.payload |
| 通过 Wire 关闭、重载服务或切换监听器 | 通过服务器本地管理入口处理，不再接受旧命令 |

Rust 消费者使用 Discovery、ProviderPickerRow 和 ProviderPickerSnapshot。旧类型别名和共享客户端包均已移除。决策依据见 [ADR-0023](../adr/0023-wire-routing.md)。

## 建立连接

- 本地发现路径由 `nuo-server --print-discovery-path` 给出。读取 [Discovery](../../crates/nuo-protocol/src/discovery.rs) 后核对 PID 和可用的进程出生标记。核对 protocol 为 50，使用 local_endpoint 连接本地 IPC。旧格式记录不可用。被动查询不唤醒未发布的监听器，也不清理记录。
- 原生 IPC 每帧为四字节大端无符号长度，后接等长 UTF-8 JSON，长度不含前缀，上限 64 MiB。长度非法或流截断时终止连接。
- WebSocket 每条文本消息包含一个 JSON 对象，接收方也能解码二进制 JSON。保留代理路径。远端使用 WSS，明文只允许回环 IP。认证使用 `Authorization: Bearer <token>` 或子协议 `bearer.<token>`。令牌禁止进入 URL 和日志。长连接应响应 Ping 并检测失活。
- 插件清单和变更要求所有者本地 IPC。经过认证的回环 WebSocket 仍收到 `owner_ipc_required`。

## 最小往返

每一行是一条独立的客户端消息。示例中的线程 ID 要替换成服务端返回值。帧及字段定义见 [Wire](../../crates/nuo-protocol/src/wire.rs)，版本规则见 [version](../../crates/nuo-protocol/src/version.rs)。

1. 第一帧发送 Hello。每条连接独立选择 Interactive 或 Autonomous，必须显式声明。版本号 50 必须精确匹配，产品版本只用于诊断。首帧回复必须是 ServerHello 或 Error，保留错误码，遇到 protocol_mismatch 后结束连接。需要持续监控时附带 monitor 并读取 ServerHello.monitor 快照。

   ```json
   {"type":"Hello","protocol":50,"posture":"Interactive","monitor":{"watch":true,"include_idle":true}}
   ```

2. ServerHello 不保证服务已就绪。初始化期间消费 Monitor.ServerPhaseChanged，直到 Ready 或 Reloading。Failed 和 Draining 结束本次接入。创建线程后等对应 ControlReply 的 ok 和 thread_id。`project` 为可选的**服务端绝对目录路径**：传入时服务端会校验该路径在服务端存在且为目录；省略（或为 `null`）时创建无工作区绑定的线程（unbound），服务端不会猜测守护进程自身的 `cwd`。

   ```json
   {"type":"Control","request_id":1,"request":{"verb":"create_thread","project":"/path/on/server"}}
   ```

3. 使用同一连接发送 Subscribe。Subscribed 只确认订阅。持续读取响应，收到该线程的 ThreadSnapshot 和 ThreadPhase.Ready 后提交输入。Pick 表示需要显式选择线程。ThreadPhase.Failed 是启动失败。

   ```json
   {"type":"Subscribe","request_id":2,"target":{"kind":"attach","id":"THREAD_ID"}}
   ```

4. 示例请求使用无需模型推理的补全。根据 ComposerCompletions.request_id 识别响应。包括单线程在内，每个 Request 和 Response 都必须指定 thread_id。

   ```json
   {"type":"Request","thread_id":"THREAD_ID","request":{"CompleteComposer":{"request_id":7,"text":"/mod","cursor":4}}}
   ```

5. 解除订阅后关闭连接。解除订阅不删除线程。

   ```json
   {"type":"Unsubscribe","thread_id":"THREAD_ID"}
   ```

## 并发与失败

- 从打开连接开始连续读帧。应答、快照和事件可连续到达。Control 和 Subscribe 共享连接内请求 ID 空间。并发期间不要复用 ID，按 request_id 而非顺序匹配 ControlReply、Subscribed、Pick 和带 ID 的 Error。业务请求内的 ID 独立于外层控制 ID。
- 同一连接的每次 Subscribed 都分配严格递增的正整数 [generation](../../crates/nuo-protocol/src/wire/rules.rs)。Response 必须精确匹配活跃订阅的 thread_id 和 generation。ConversationCleared 和 ConversationReplaced 可将旧线程的代次转移到新 ID。解绑、Exit 或 ThreadPhase.Failed 后立即移除路由，重连时重建状态。
- 完整帧无法解码时，握手和一次性请求报告不兼容。已建立的事件流报告该帧并继续读取下一帧。传输错误、心跳超时或 EOF 结束连接。
- 区分主动关闭、服务排空和异常断线。结束所有未完成请求，重新连接后重新订阅并接收快照。操作超时后先查询结果，禁止自动重放有副作用的请求。
