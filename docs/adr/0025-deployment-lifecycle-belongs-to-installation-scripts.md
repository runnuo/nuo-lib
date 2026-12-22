---
id: ADR-0025
title: "Deployment lifecycle belongs to installation scripts and the OS supervisor"
status: accepted
date: 2026-12-20
scope: [nuo-server, nuo-cli, deploy, lifecycle]
superseded_by: null
negative_knowledge: true
---

# 0025. Deployment lifecycle belongs to installation scripts and the OS supervisor

- Status: Accepted
- Date: 2026-12-20
- Amends: [ADR-0002](0002-systemd-socket-activation.md) (unit rendering) and [ADR-0017](0017-host-lifecycle-and-client-diagnostics.md) (service registration/verbs)

## Context

`nuo-server` previously carried a `service` subcommand with `install`, `uninstall`,
`start`, `stop`, `restart` and `status`, and embedded the systemd unit templates
with `include_str!` plus `--print-systemd-unit`. The same repository already owns
deployment scripts and static unit templates. Two implementations of one
deployment contract drift, and an application binary that rewrites
`~/.config/systemd/user` mixes runtime authority with packaging authority.

## Decision

- **The server executable is a foreground runtime only.** It owns no service
  management verb, no unit renderer, no embedded deployment template, and no
  `systemctl` invocation.
- **Deployment scripts own registration and removal.** The component repository's
  installation/upgrade/uninstall scripts render the static templates under
  `deploy/systemd/`, validate unit ownership, replace binaries atomically,
  coordinate backup and rollback, and reload the user manager.
- **The OS supervisor owns process lifecycle.** Operators use the supervisor's
  native commands (`systemctl --user start|stop|restart|status nuo-server.service`
  and the socket unit where needed). No application command wraps those verbs.
- **Clients never install units.** `nuo-cli` points users at the server
  deployment scripts or the supervisor; it has no install or lifecycle command.

## Consequences

- The deployment contract lives in one place per repository: static templates and
  the scripts that consume them. It is available to release packagers without
  executing the server binary.
- Unit template changes are handled explicitly by installer preflight; the
  installer refuses to silently replace a foreign or stale registration.
- A non-systemd deployment uses its own supervisor directly; the binary remains
  portable and has no Linux-only service-management surface.
- Removing or migrating units no longer requires the installed server binary to
  be present, because unit files carry all ownership evidence.

## Discarded alternatives

- **Keep `service install|uninstall` in the binary for convenience** — still
  mixes packaging authority into runtime and duplicates scripts/templates.
- **Keep thin `service start|stop|restart|status` wrappers** — adds a second,
  drifty synonym for supervisor verbs without policy or portability.
- **Create a separate installer repository** — over-splits a two-file deployment
  contract that already belongs to the server repository.
