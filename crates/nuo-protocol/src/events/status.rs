//! Loop-status and harness-snapshot types.

use super::*;

/// Coarse, display-level status of a session's round lifecycle, mirrored to
/// the TUI activity bar. This is a badge, not the protocol state: the round
/// lifecycle itself (`RoundLifecycle` in `nuo-agent`) is binary — no active
/// round, or an active round identified by a generation.
/// Awaiting-permission / awaiting-input are overlays derived from the
/// parked-request tables, not values here: they carry
/// no lifecycle meaning (interrupt behaves identically) and there is no
/// user-level pause/resume for them to describe.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LoopStatus {
    Idle,
    Running,
}

impl LoopStatus {
    pub fn is_idle(self) -> bool {
        matches!(self, Self::Idle)
    }

    /// The wire string, also used directly by the TUI's activity bar.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Running => "running",
        }
    }
}

impl std::fmt::Display for LoopStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HarnessSnapshot {
    pub loop_status: LoopStatus,
    /// Monotonic session round counter. For a running snapshot this is the
    /// admitted active round; for an idle snapshot it is the most recently
    /// admitted round. Frontends must use this instead of counting visible
    /// transcript messages, which may have been compacted.
    #[serde(default)]
    pub round_counter: u64,
    /// Whether the agent runs in unattended execution mode
    /// (`--unattended` / `/unattended on`). The TUI surfaces this as the `auto`
    /// posture token ( `[INV-HEAD-07]`); frontends may present it however
    /// their own vocabulary dictates.
    #[serde(default)]
    pub unattended: bool,
    /// Whether workspace filesystem confinement is enforced this session (default true).
    /// (`--no-confinement` / `/confinement off`). The TUI surfaces `false` as the
    /// `open` posture token ( `[INV-HEAD-07]`).
    #[serde(default = "default_confined")]
    pub confined: bool,
    /// Workspace authority is independent from the attended/unattended posture.
    /// Frontends surface this state continuously so authority is never implicit.
    #[serde(default)]
    pub workspace_security: crate::WorkspaceSecuritySnapshot,
    /// Whether a stopped round is parked for `/retry`: the previous round
    /// ended before completing (terminal provider error or an interrupt that
    /// left committed content) and its durable resume point is still armed.
    /// A round that completed naturally leaves this `false` forever — `/retry`
    /// is a no-op for it. Frontends use this to offer the `/retry` affordance
    /// instead of scanning the transcript for error notices.
    #[serde(default)]
    pub retry_pending: bool,
    /// Active agent definition/runtime ID for this session (e.g. `"developer"`,
    /// `"philosophist"`, or an opaque activated member ID `"nx-scout-..."`).
    #[serde(default)]
    pub role: Option<String>,
    /// Human-readable display name for the active agent (e.g. `"Software Developer"`,
    /// `"Article scout"`). Omitted on legacy servers; clients fall back to `role`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_name: Option<String>,
    /// Bound workspace path for this session, or None for workspace-free sessions.
    #[serde(default)]
    pub workspace: Option<String>,
    /// Active multi-agent group chat room roster, when this thread is a room ([ADR-0050]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub room: Option<crate::RoomConfig>,
}

impl HarnessSnapshot {
    /// Human-readable display label for the active agent, preferring `agent_name`
    /// and falling back to the runtime ID `role` when omitted.
    #[must_use]
    pub fn active_agent_label(&self) -> Option<&str> {
        self.agent_name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or_else(|| {
                self.role
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
            })
    }
}

const fn default_confined() -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn harness_snapshot_prefers_agent_name_and_decodes_legacy_wire_without_it() {
        let legacy_json = r#"{
            "loop_status": "idle",
            "round_counter": 2,
            "unattended": false,
            "confined": true,
            "role": "developer",
            "workspace": "/tmp/ws"
        }"#;
        let legacy: HarnessSnapshot = serde_json::from_str(legacy_json).expect("decode legacy");
        assert_eq!(legacy.agent_name, None);
        assert_eq!(legacy.active_agent_label(), Some("developer"));
        let reencoded = serde_json::to_string(&legacy).expect("encode legacy");
        assert!(!reencoded.contains("agent_name"));

        let modern = HarnessSnapshot {
            role: Some("nx-scout-7b80d0fa0688679ddd8281f8b45c21bd".into()),
            agent_name: Some("Article scout".into()),
            ..legacy
        };
        assert_eq!(modern.active_agent_label(), Some("Article scout"));
    }
}
