---
id: ADR-0017
title: "Host lifecycle and client diagnostics"
status: accepted
date: 2026-12-12
scope: [nuo-server, nuo-wire, nuo-runtime, nuo-client, nuo-cli, nuo-desktop]
superseded_by: null
negative_knowledge: true
amended_by: ADR-0025
---

# 0017. Host lifecycle and client diagnostics

## Context

A developer needs to know which image is serving requests and whether a particular client can use it. Registering a service, replacing an executable and admitting a connection each require different evidence and authority. A remote session token can be shared with another client. Treating that token as host administration authority lets an ordinary connection disrupt every other session.

## Decision

- The host operator installs, upgrades and removes the per-user service with the server repository deployment scripts, and uses the OS supervisor for `start|stop|restart|status`. The `nuo-server` binary exposes no service-management subcommand. The OS supervisor owns process lifetime and the activation sockets. Foreground and embedded hosts manage their own instance directly. Amended by [ADR-0025](0025-deployment-lifecycle-belongs-to-installation-scripts.md).
- Wire 48 removes process shutdown, runtime reload, listener changes and endpoint disclosure. No administrative transport variant, token grant or compatibility handler exists for those operations. The host sets listener policy at launch. Server-owned shutdown still drains work on a supervisor signal.
- `nuo status [--ping|--info|--check]` observes an already discovered local instance or exactly the supplied remote. An explicit network connection can itself trigger a socket-activating supervisor. An active local session may request activation by connecting to the supervisor's socket. A passive local probe never does that deliberately.
- Inventory is readable. Plugin installation, removal, digest approval, revocation and rescan require owner-only local IPC. WebSocket clients, including authenticated loopback clients, receive `owner_ipc_required`. Thread slash commands can inspect plugins and select roles. They cannot grant admission.
- The server and CLI repositories own their respective development scripts. They reuse the existing artifact installer and compose through exit status. The server verifies the installed image and readiness. The CLI starts a new process and connection in the caller's working directory. Neither script clears thread history or credentials.

## Consequences

Deploy Wire 48 clients (`nuo-cli`, `nuo-desktop`) and `nuo-server` together. An older peer gets a protocol mismatch. User service replacement disconnects attached clients. Use a private foreground instance for isolation. *(The earlier browser SPA `nuo-web` has been retired.)*

This boundary applies to lifecycle operations and plugin admission. It does not restrict every application operation available to a session. A principal with shell access as the service owner already has the operator's OS privileges. Separate accounts or process isolation are required for mutually untrusted users.

## Alternatives considered

A third development repository or a new portal command adds another version and release dependency for two sequential commands. A client wrapper around the supervisor conflates local deployment with remote selection. A hidden Wire admin verb still needs an independent authorization policy and would put that authority in the network service. Shell composition keeps failures visible and allows the client-only loop to preserve the running host.
