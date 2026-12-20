//! Wire-protocol negotiation, compatibility checks, and mismatch diagnostics.

use crate::PROTOCOL_VERSION;

/// Stable machine-readable error codes.
pub const ERR_PROTOCOL_MISMATCH: &str = "protocol_mismatch";

/// The attach target no longer exists: no hosted session holds the id and no
/// durable binding records it. This is a *recoverable, expected* outcome — a
/// client tab can outlive the session behind it (an empty never-persisted
/// session is reclaimed by the idle reaper), so the frontend must
/// retire the stale tab instead of aborting.
pub const ERR_SESSION_GONE: &str = "session_gone";
/// The attach target exists durably but could not be assembled (bootstrap,
/// manifest, or provider failure). The session is *not* gone — retrying may
/// work, and the client should surface the failure without discarding the tab.
pub const ERR_SESSION_UNRESUMABLE: &str = "session_unresumable";
/// The server is still completing local initialization (`ServerPhase::Initializing`)
/// and is not yet admitting thread subscriptions (`[INV-SRVPHASE-03]`).
pub const ERR_SERVER_NOT_READY: &str = "server_not_ready";
/// The server is gracefully draining (`ServerPhase::Draining`) and refuses new
/// thread subscriptions (`[INV-SRVPHASE-03]`).
pub const ERR_SERVER_DRAINING: &str = "server_draining";
/// The server entered a fatal failure state (`ServerPhase::Failed`) and cannot
/// serve requests (`[INV-SRVPHASE-03]`).
pub const ERR_SERVER_FAILED: &str = "server_failed";

/// Check whether the peer's declared wire protocol number matches [`PROTOCOL_VERSION`].
pub const fn protocol_accepts(client: u32) -> bool {
    client == PROTOCOL_VERSION
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn admission_requires_exact_wire_revision() {
        assert!(protocol_accepts(PROTOCOL_VERSION));
        for revision in [0, 48, PROTOCOL_VERSION + 1] {
            assert!(!protocol_accepts(revision));
        }
    }
}
