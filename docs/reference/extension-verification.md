# 扩展发布前验证

只需本地的 `nuo-server` 可执行文件。下面的示例使用内置顺序策略，无需安装 SDK、启动服务、配置模型或访问网络。

```sh
nuo-server plugin init nuo-ext-demo --kind extension --id demo
cd nuo-ext-demo
nuo-server plugin check .
nuo-server plugin pack . --out dist
nuo-server plugin verify . --cases cases.json --artifact dist/demo
```

使用 `--kind workflow` 可单独创建工作流，默认委派给内置 `explore`。两种模板均提供暂停的 `example.toml` 计划和两个契约用例。修改提示词或动作后请同步审查用例。打包使用清单 ID 作为输出子目录名，目标已存在时需另选空目录。

## 验证范围

| 命令或选项 | 检查内容 |
| --- | --- |
| `plugin check DIR` | 解析源清单，检查声明、资源、Host 版本及工作流编译，输出包摘要 |
| `plugin verify DIR` | 临时打包并重新检查，核对两份回执，解析包内和外部依赖，校验绑定 |
| `--dependency DIR` | 每个外部工具包或 Agent 使用一次，目录名必须等于清单 ID。依赖 Agent 所需的工具也要提供。内置 Agent 自动解析。重复或未使用的输入视为错误 |
| `--cases FILE` | 使用临时产物中的工作流执行契约用例 |
| `--artifact DIR` | 对比实际待发布目录的文件、目录和字节内容，拒绝符号链接、缺失和额外文件。Unix 平台同时检查文件的可执行位和特殊权限位 |

依赖目录需包含构建好的资源。原生工具的验证只读取清单和资源，不启动进程。
验证命令不会读取已安装包来填补缺失的依赖，不会写入信任或计划。
省略 `--cases` 时不会测试动作，省略 `--artifact` 时不会检查已有的发布目录。
产物一致性依赖本次构建的源码和资源。它不能证明发布者身份，也无法验证在线服务可用性。

## 工作流契约用例

JSON 文件最大 2 MiB，包含 1 到 64 个独立用例，名称唯一。每个声明的工作流至少覆盖一次。
`workflow` 填写清单中的工作流 ID。`event` 和 `expect` 分别按 [应用 ABI](app-v2.md) 的 Event 和 Action 解析。
宿主使用工作流本地 Agent 名称，逐项比较完整的类型化动作，包括提示词、批次顺序和提交状态。
工作流决策在本地执行，动作不会被派发。后续步骤通过 `event.results` 显式提供回执。

```json
[
  {
    "name": "dispatch",
    "workflow": "demo",
    "event": {
      "abi": 2, "instance": "sample", "cycle": 1, "started": 100, "now": 100,
      "objective": "Summarize.", "settings": {}, "state": null,
      "pages": [], "remaining": 1, "results": []
    },
    "expect": {"action": "run", "role": "demo", "prompt": "Summarize."}
  }
]
```

## 在 CI 中验证 Scout

先构建 Scout 的 WASM 和 Web 工具包。从工作区根目录执行以下命令，发布时使用已核对的目录。

```sh
set -eu
src=extensions/nuo-ext-scout
out=$(mktemp -d)
nuo-server plugin pack "$src" --out "$out"
nuo-server plugin verify "$src" \
  --dependency extensions/nuo-ext-web/dist/web \
  --cases "$src/cases.json" --artifact "$out/scout" > "$out/verification.json"
```

CI 以退出码判断成败。有效命令的标准输出为 JSON，包含 `ok`、`host` 和 `errors`。
打包成功后 `package` 包含回执，`resolved` 记录已解析的外部依赖摘要或内置标记。
`cases` 为执行的用例数，`artifact` 为 `matched` 表示目录比对通过。
错误包括阶段 `stage` 和说明 `message`，按需附加成员、工作流或用例名称。
保留回执及外部包，便于以后复现。上线前另行验证授权、真实工具和计划运行。
