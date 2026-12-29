# Nuo extension naming conventions

This guide is for repository maintainers and extension developers. Repository names aid project discovery, package IDs bind dependencies, and display names tell users what an extension does. The three can evolve independently. See [ADR-0033](../adr/0033-extension-naming.md) for the design rationale.

## Naming new projects

| Target | Convention | Examples |
| --- | --- | --- |
| Core platform repository | `nuo-<component>`, with `nuo` reserved for the main distribution repository | `nuo-server` |
| Official extension repository | `nuo-ext-<name>`; third parties may follow the same convention | `nuo-ext-web`, `nuo-ext-scout` |
| Shared Rust SDK | `nuo-<domain>-sdk` | `nuo-tool-sdk` |
| Extension package ID | Stable short name using lowercase ASCII letters, digits, and single internal hyphens | `web`, `philosophy-corpus` |
| Agent definition ID | Same lowercase short name, unique within its directory | `reviewer` |
| Tool call name | Lowercase `snake_case`, avoiding the reserved `mcp__` prefix | `read_url`, `search_web` |
| Display name | Describes purpose; may be localized | `Web Search & Page Reader` |

Prefer naming repositories by domain or purpose. When an extension grows from a tool into a combination of tools and agents, keep its original repository name and package ID. Hosts read actual contributions from the manifest. Publisher identity and trust status must be verified independently.

## Web extension example

The repository is named `nuo-ext-web`, the Rust crate and binary are named `nuo-tool-web`, and the plugin ID is `web`. The tool manifest uses `Web Search & Page Reader` as its display name (localized equivalents are allowed in user-facing surfaces). The snippet below shows how an Agent reuses one of its capabilities.

```toml
[dependencies]
tools = ["web"]

[capabilities]
tools = ["read_url"]
```

From the workspace root, developers can run `nuo-server plugin tools . read_url` to find local tool packages declaring that capability. Declaring a dependency does not grant execution permission.

The local tool index reads IDs and display names from `tool.toml`. Each extension is an independent Git checkout under the workspace root. For example, `nuo-ext-web/` sits beside `nuo-server-local/` and `nuo-lib/`. Duplicate IDs within the scan scope fail with an error. Package checking and installation still require the artifact directory name to match the ID, such as `dist/web/`.

Changing a display name requires no dependency updates. Changing a package ID or tool call name requires migrating callers, configuration, and grant references, and manifest changes may also require re-reviewing digests.

## Short references in documentation

| Form | Meaning |
| --- | --- |
| `runnuo/web` | Publisher and package |
| `scout/reviewer` | Extension and internal Agent definition |
| `web:read_url` | Extension and tool capability |

Because the first two forms both use a slash, always state what is being referenced. These are documentation shorthands only. There is no convention for deriving Git URLs from short references, and manifests still use the fields defined by their respective contracts. See [extension capabilities](extension-provides.md) for composite packages and [workflow v1](plugin-bundle-v1.md) for workflows.
