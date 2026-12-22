---
id: ADR-0002
title: "The local control plane is supervisor-owned: systemd and launchd socket activation"
status: accepted
date: 2026-12-04
scope: [nuo-server, nuo-host, transport, deploy, lifecycle, documentation]
superseded_by: null
negative_knowledge: true
---

# 0002. The local control plane is supervisor-owned: systemd socket activation

- Status: Accepted
- Date: 2026-12-04
- Amends: the retired client-spawn / detached-daemon launch path
- Amended by: [ADR-0025](0025-deployment-lifecycle-belongs-to-installation-scripts.md) (unit rendering and installation belong to deployment scripts)

---

## Context and Problem Statement

`nuo-server` is a singleton, stateful agent runtime: one process owns the durable
thread table, the exclusive database writer, background services, and the local
control plane. Clients are ephemeral and may come and go; sessions must not.

Earlier the client could spawn the server and detach it, which made the terminal
the de-facto supervisor. That produced a class of failures no amount of client
cleanup could fix: an orphaned server with no restart policy, a second client
racing the listen address, a stale executable serving a new client, and an
"idle exit then respawn" story that only worked when a client happened to run
again. The server also carried a `--detach`/`--fg` vocabulary it never
implemented, and discovery carried executable-image identity used only by the
client's old spawn logic.

## Architectural Decisions

**The server is a foreground process. A supervisor owns it. On Linux the default
local posture is systemd socket activation.**

- `deploy/systemd/nuo-server.socket` owns two listeners:
  `127.0.0.1:9800` (the activation trigger clients can find without a discovery
  record) and `%t/nuo-server/server.sock` (`0600`, owner-only local IPC).
- `deploy/systemd/nuo-server.service` is `Type=notify`, `Restart=on-failure`,
  `TimeoutStopSec=30`, `Requires=nuo-server.socket`.
- The server adopts `LISTEN_FDS` when `LISTEN_PID` matches its own pid. Activation
  is a **complete transport declaration**: the server serves exactly the passed
  descriptors and binds nothing. A unit that wants UDS + TCP passes both; one
  that wants UDS only passes one. Anything that is not a stream TCP/Unix socket
  is a startup error.
- The activation environment is cleared before the Tokio runtime and any tool
  subprocess, so a child cannot mistake itself for the activated service.
- Inherited Unix listeners are **not** unlinked on exit; the socket unit owns
  their lifetime (`RemoveOnStop=yes`).
- The server publishes discovery once listeners are bound, reports `STATUS=…`
  while storage/runtime initialize (clients observe the honest `Initializing`
  phase), sends `READY=1` only when the server admits work, and sends
  `STOPPING=1` on drain.
- Without activation (foreground development, container, other supervisor) the
  server binds normally. It never forks or daemonizes.
- Socket activation and `--port`, `--public`, or a TCP descriptor combined with
  `--zero-tcp` are refused: those flags describe a bind the supervisor has
  already made.
- The server repository's deployment scripts render the shipped templates under
  `deploy/systemd/` with the installed executable's absolute `ExecStart` and
  install them under the user's systemd unit directory. The server binary does
  not render or install units. See [ADR-0025](0025-deployment-lifecycle-belongs-to-installation-scripts.md).
- `[server] idle_exit_minutes` is honored by default; `--idle-exit` overrides it.
