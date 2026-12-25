# 扩展元数据契约

发布 Provider、Tool、Agent 或编排扩展时，在清单顶层声明以下五个字段。示例只展示公共部分，各类清单仍需声明自己的能力和配置。

```toml
schema_version = 1
id = "web"
name = "Web Search & Page Reader"
version = "0.0.1"
description = "Search the web and read the contents of public web pages."
```

| 字段 | 发布要求 |
| --- | --- |
| `schema_version` | 正整数。当前 Provider、Tool 和独立工作流为 1，Agent 为 5，[组合包](extension-provides.md)为 2 |
| `id` | 稳定的[包标识](extension-naming.md)，使用小写 ASCII 字母、数字和单个内部连字符。编排包上限 48 字节 |
| `name` | 用户可见名称，最多 96 字节 |
| `version` | SemVer，最多 64 字节，例如 `1.0.0-rc.1` |
| `description` | 面向用户的一句话功能简介，最多 1024 字节。工具调用的说明仍由各自的 descriptor 提供 |

名称、描述及列表项使用 UTF-8，不能为空、含控制字符或首尾空白。不要把密钥放入任何公开字段。

## 可选字段

| 字段 | 格式 |
| --- | --- |
| `license` | SPDX 表达式，最多 256 字节，例如 `MIT OR Apache-2.0` |
| `repository`、`homepage`、`documentation` | 无用户名和密码的 HTTPS URL，每个最多 2048 字节 |
| `keywords` | 最多 32 个互不重复的关键词，每个最多 64 字节 |
| `authors` | 最多 32 个互不重复的作者条目，每个最多 128 字节 |
| `icon` | 仅支持包根目录下的 `icon.png` 普通文件，禁止符号链接，最大 256 KiB。宿主检查 PNG 文件头，按原始字节打包和计算摘要 |

各类型原有的清单大小上限仍然生效。链接和作者均由发布者声明。宿主不会自动获取链接内容，也不会据此授予权限。安装路径、运行状态、准入结果及内容摘要由宿主管理。

## 校验和迁移

运行 `nuo-server plugin check DIR` 检查待发布目录。检查和打包回执中的 `metadata` 提供统一字段。`nuo-server plugin list --json` 返回已安装包的清单信息，普通包位于 `entries[]`，工作流位于 `bundles[].manifest`，组合包位于 `extensions[].metadata`。旧安装可能缺少新字段，客户端应允许缺省。

检查、打包与新安装要求显式声明五个字段，编排包内的 Agent 模板也遵循此要求。历史安装和已固定的编排修订继续按原内容读取。更新旧包时先补齐元数据，再打包并复核摘要与授权。旧版严格解析器可能拒绝新增字段，部署时先更新宿主和客户端。

实现见 [ExtensionMetadata](../../crates/nuo-protocol/src/extension.rs) 和 [ADR-0034](../adr/0034-extension-metadata.md)。
