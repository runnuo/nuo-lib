# Extension metadata contract

When publishing a Provider, Tool, Agent, or orchestration extension, declare the following five fields at the top level of the manifest. The example shows only the shared fields; each manifest kind still declares its own capabilities and configuration.

```toml
schema_version = 1
id = "web"
name = "Web Search & Page Reader"
version = "0.0.1"
description = "Search the web and read the contents of public web pages."
```

| Field | Publishing requirement |
| --- | --- |
| `schema_version` | Positive integer. Currently `1` for Provider, Tool, and standalone workflow manifests, `5` for Agent manifests, and `2` for [extension bundles](extension-provides.md) |
| `id` | Stable [package ID](extension-naming.md) using lowercase ASCII letters, digits, and single internal hyphens. Orchestration packages are capped at 48 bytes |
| `name` | User-visible display name, up to 96 bytes |
| `version` | SemVer, up to 64 bytes, such as `1.0.0-rc.1` |
| `description` | One-sentence user-facing summary of what the extension does, up to 1024 bytes. Descriptions of individual tool calls are still supplied by their descriptors |

Names, descriptions, and list items must be UTF-8, non-empty, free of control characters, and have no leading or trailing whitespace. Never put secrets in any public field.

## Optional fields

| Field | Format |
| --- | --- |
| `license` | SPDX expression, up to 256 bytes, such as `MIT OR Apache-2.0` |
| `repository`, `homepage`, `documentation` | HTTPS URLs without username or password, up to 2048 bytes each |
| `keywords` | Up to 32 distinct keywords, up to 64 bytes each |
| `authors` | Up to 32 distinct author entries, up to 128 bytes each |
| `icon` | Optional package-local `icon.png`. See [Extension icons](#extension-icons) for the separate package and catalog rules |

Existing manifest size limits for each package kind still apply. Links and authors are self-declared by the publisher. The host does not automatically fetch linked content or grant permissions based on it. Installation paths, runtime state, admission results, and content digests are managed by the host.

## Extension icons

Extension maintainers own the artwork. Clients must be able to display a new extension without adding assets, recognizing its name or changing a package ID map in client code. The following optional declarations have different scopes.

| Use | Maintainer edits | Verification and updates |
| --- | --- | --- |
| Marketplace listing, review and setup | The extension’s distribution repository, in `metainfo.toml` beside `icon.png` | The registry reviews the image hash and signs the image pack for the exact catalog revision. A listing-only change requires a new catalog revision and leaves package digests and grants intact. |
| Icon shipped inside an installable package | The package manifest beside `icon.png` in the extension’s source tree | The package host includes the raw bytes in the package digest. Repack and review a new package revision when these bytes change. |

In either file, place the declaration at the top level before any TOML table. Omit it if the corresponding asset is absent.

```toml
icon = "icon.png"
```

The path is fixed and relative to the declaring file. Only regular files are allowed. Reject URLs, absolute paths, subdirectories and symlinks. An icon grants no permissions and carries no evidence of publisher identity.

### Hub listings

The [Hub submission specification](https://github.com/runnuo-hub/hub#listing-icon) applies to every kind of listing, including standalone workflows and composite extensions. Use one non-interlaced 128 × 128, 8-bit RGBA PNG of at most 64 KiB. Only IHDR, IDAT and IEND chunks are allowed. Keep editable sources and provenance in the extension’s distribution repository. A listing needs no additional field in its runtime manifest.

The registry maps the distribution to its runtime package ID. Clients use that ID to select verified images from the current catalog’s optional `icons.pack`. Shortcuts use the target package’s identity. Clients must ignore stale or unverified artwork and keep browsing and installation usable with a generic category symbol. Clients must never fetch images from the provider or execute extension code to obtain artwork.

### Package icons

The host accepts a file of at most 256 KiB and checks the PNG signature. This check allows the host to preserve the exact bytes without decoding publisher content. A display client may require the stricter Hub image format described above. An offline catalog that supports package icons must pin both the manifest and the declared file before displaying an image. The [Hub package file allowlist](https://github.com/runnuo-hub/hub#example-recipe) depends on package kind and is independent of the listing icon.

## Validation and migration

Run `nuo-server plugin check DIR` to validate a directory before release. The `metadata` field in check and pack receipts exposes a uniform schema. `nuo-server plugin list --json` returns manifest info for installed packages: regular packages under `entries[]`, workflows under `bundles[].manifest`, and composite extensions under `extensions[].metadata`. Older installations may omit newer fields; clients should tolerate their absence.

Checking, packing, and fresh installations require all five fields explicitly, including Agent templates inside orchestration bundles. Existing installations and pinned orchestration revisions continue to load as stored. When updating an older package, add the required metadata first, then pack and re-verify digests and grants. Older strict parsers may reject newly added fields, so upgrade hosts and clients first during deployment.

See [ExtensionMetadata](../../crates/nuo-protocol/src/extension.rs) and [ADR-0034](../adr/0034-extension-metadata.md) for the implementation and rationale.
