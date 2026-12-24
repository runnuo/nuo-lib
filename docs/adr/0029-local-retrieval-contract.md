---
id: ADR-0029
title: "Local retrieval through admitted tool plugins"
status: accepted
date: 2026-12-24
scope: [nuo-protocol, nuo-tool-sdk]
---

# 0029. Local retrieval through admitted tool plugins

This amends the placement and terminology in ADR-0003 and retains the plugin kinds of ADR-0007. Roles declare sources. The host decides which sources may see a prompt. The agent owns the point in the round at which evidence can affect model input.

## Contract

A role selects a producer by the reserved name `memory` or by `package/tool`. The latter requires the package in dependencies and the exact tool name in capabilities. Wildcards alone cannot opt into background forwarding. ThreadRoleManifest snapshots both optional policies. An old snapshot without them cannot initiate retrieval or memory writes. Reselecting the role captures a new declaration. Source selection is frozen, while package admission remains live.

The stdio v2 descriptor tag `retrieval.local.v1` opts a local reader into a second caller. The SDK defines RetrievalQuery and RetrievalPassage. The existing Execute operation receives a JSON object with a nonblank query up to 16 KiB and a limit from 1 to 20. A manual caller may omit the limit. Return a successful Structured result. Its value is an array in descending relevance order, capped at the requested limit.

```json
[{"citation":"Edition, work, section","text":"Passage body"}]
```

Both fields must be nonblank. Maximum UTF-8 lengths are 512 and 8192 bytes respectively. A malformed batch fails as a unit. The host supplies source identity. The provider of the corpus is responsible for attribution, edition, rights and distinction between primary text and commentary. A citation is a claim to verify.

## Alternatives and evolution

A single shared index would couple deployment to specific chunking, storage and ranking choices. Executable roles would duplicate admission and process management. A separate retrieval plugin kind would duplicate package lifecycles. Reusing an ordinary search tool without the tag would implicitly forward prompts to tools such as web search. The explicit local contract lets a trusted native process implement its own index in any language that speaks the protocol.

The first contract returns complete, bounded passages. A separate passage fetch becomes useful for larger documents with stable addresses. Remote automatic retrieval would need an explicit data disclosure policy. It cannot be enabled by declaring a network tool as local.
