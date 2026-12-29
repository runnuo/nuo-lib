//! Workspace trust states shared by hosts and clients.
use serde::{Deserialize, Serialize};

/// Trust state for one project-authored asset domain.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkspaceTrustState {
    /// The workspace declares no project-level contributions (skills, MCP, hooks, instructions).
    #[default]
    Absent,
    /// Contributions exist in the workspace, but have not been explicitly trusted by the user.
    Quarantined,
    /// The exact current content digest of contributions was explicitly trusted by the user.
    Trusted,
    /// Contributions were explicitly rejected/denied by human review.
    Denied,
    /// Contributions were previously trusted or denied, but their content/digest has changed.
    Changed,
    /// Asset 30-day lease has expired and requires routine human re-attestation.
    Expired,
}

impl WorkspaceTrustState {
    pub fn is_trusted(self) -> bool {
        matches!(self, Self::Trusted)
    }

    pub fn is_denied(self) -> bool {
        matches!(self, Self::Denied)
    }

    pub fn is_expired(self) -> bool {
        matches!(self, Self::Expired)
    }

    /// Whether this state is waiting on a human decision before the domain's
    /// content may be loaded.
    ///
    /// This is the **single** definition of "needs review", and it is total on
    /// purpose: the server (which decides what to push on attach), the
    /// presentation gate (which decides whether to mount the interstitial), and
    /// the slash-command layer (which decides what a grant has to cover) all
    /// read it instead of re-deriving their own list. Two lists is how
    /// `Changed` came to be excluded from the gate while still being escalated
    /// as a warning — the highest-risk state with the weakest affordance.
    ///
    /// - `Quarantined` — contributions exist, never decided.
    /// - `Changed` — a decision was made for *different content*; the decision
    ///   does not transfer, so the new bytes are exactly as unauthorized as
    ///   never-trusted ones.
    /// - `Expired` — the lease lapsed; re-attestation is the remedy.
    ///
    /// `Absent` (nothing to decide), `Trusted` (decided, content matches) and
    /// `Denied` (decided, refused) are all settled — re-prompting on `Denied`
    /// would be the nagging loop the explicit refusal exists to prevent.
    pub fn needs_review(self) -> bool {
        matches!(self, Self::Quarantined | Self::Changed | Self::Expired)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Absent => "absent",
            Self::Quarantined => "quarantined",
            Self::Trusted => "trusted",
            Self::Denied => "denied",
            Self::Changed => "changed",
            Self::Expired => "expired",
        }
    }
}

/// Concrete domains for project asset trust.
///
/// `all` is deliberately not a domain. It is a command-layer selection that
/// expands to [`TrustDomain::ALL`]. Persisting an aggregate grant would create
/// a second source of truth and make a concrete domain impossible to revoke.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrustDomain {
    /// Trust project-level Model Context Protocol (MCP) server definitions.
    Mcp,
    /// Trust project-level custom skills.
    Skills,
    /// Trust project-level lifecycle hook definitions and hook assets.
    Hooks,
    /// Trust project-authored instructions and rules (`AGENTS.md`, rules, `.nuo/instructions/`).
    Instructions,
    /// Trust project-level external workspace roots (`[workspace].additional_roots`).
    #[serde(rename = "ex_workspace", alias = "ex-workspace")]
    ExWorkspace,
    /// Trust user-level MCP and global executable assets.
    #[serde(rename = "user_assets", alias = "user-assets")]
    UserAssets,
}

impl TrustDomain {
    pub const ALL: [Self; 6] = [
        Self::Mcp,
        Self::Skills,
        Self::Hooks,
        Self::Instructions,
        Self::ExWorkspace,
        Self::UserAssets,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Mcp => "mcp",
            Self::Skills => "skills",
            Self::Hooks => "hooks",
            Self::Instructions => "instructions",
            Self::ExWorkspace => "ex-workspace",
            Self::UserAssets => "user-assets",
        }
    }

    /// The path(s) a user recognizes this domain by, for a human-facing prompt
    /// or escalation.
    ///
    /// Domain knowledge, so it lives with the domain rather than in a frontend:
    /// the server composes the same wording an autonomous attach reads, and it
    /// cannot depend on the presentation crate to do it (server purity). One
    /// label per domain keeps the gate, the attach banner, and `/trust status`
    /// from naming the same asset three different ways.
    pub fn label(self) -> &'static str {
        match self {
            Self::UserAssets => "~/.config/nuo-server/agent.toml",
            Self::ExWorkspace => ".nuo/config.toml",
            Self::Mcp => ".nuo/mcp.json",
            Self::Skills => ".nuo/skills/ and .agents/skills/",
            Self::Hooks => ".nuo/hooks/",
            Self::Instructions => "Project instructions",
        }
    }
}

/// First-class security state attached to every harness snapshot.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceSecuritySnapshot {
    /// Canonical exact workspace root used for persisted decisions.
    pub root: String,
    /// Trust status for MCP domain.
    #[serde(default)]
    pub mcp: WorkspaceTrustState,
    /// Trust status for Skills domain.
    #[serde(default)]
    pub skills: WorkspaceTrustState,
    /// Trust status for lifecycle hooks.
    #[serde(default)]
    pub hooks: WorkspaceTrustState,
    /// Trust status for project instructions (rules and `.nuo/instructions/`).
    #[serde(default)]
    pub instructions: WorkspaceTrustState,
    /// Trust status for project-declared external workspace roots.
    #[serde(default)]
    pub ex_workspace: WorkspaceTrustState,
    /// Trust status for user-level MCP and global executable assets.
    #[serde(default)]
    pub user_assets: WorkspaceTrustState,
}

impl WorkspaceSecuritySnapshot {
    pub fn new(root: impl Into<String>) -> Self {
        Self {
            root: root.into(),
            mcp: WorkspaceTrustState::Absent,
            skills: WorkspaceTrustState::Absent,
            hooks: WorkspaceTrustState::Absent,
            instructions: WorkspaceTrustState::Absent,
            ex_workspace: WorkspaceTrustState::Absent,
            user_assets: WorkspaceTrustState::Absent,
        }
    }

    pub fn state(&self, domain: TrustDomain) -> WorkspaceTrustState {
        match domain {
            TrustDomain::Mcp => self.mcp,
            TrustDomain::Skills => self.skills,
            TrustDomain::Hooks => self.hooks,
            TrustDomain::Instructions => self.instructions,
            TrustDomain::ExWorkspace => self.ex_workspace,
            TrustDomain::UserAssets => self.user_assets,
        }
    }

    pub fn is_trusted(&self, domain: TrustDomain) -> bool {
        self.state(domain).is_trusted()
    }

    /// Every present domain awaiting a human decision, in display order.
    ///
    /// The one enumeration both the gate and the server's escalation fallback
    /// consume, so "what needs review" cannot be answered two different ways.
    /// `Absent` is skipped because there is nothing to decide about a domain the
    /// workspace does not use.
    pub fn domains_needing_review(&self) -> Vec<TrustDomain> {
        TrustDomain::ALL
            .into_iter()
            .filter(|domain| self.state(*domain).needs_review())
            .collect()
    }

    /// Whether any present domain is waiting on a human decision.
    pub fn needs_review(&self) -> bool {
        TrustDomain::ALL
            .into_iter()
            .any(|domain| self.state(domain).needs_review())
    }

    /// Aggregate state for display only. It never participates in admission.
    ///
    /// Reads as one sentence: *if anything needs review, say which; otherwise if
    /// anything was refused, say so; otherwise everything present was trusted.*
    /// The first version of this function was four branches with a nested
    /// `all()` inside an `all()` arm — correct, and impossible to check by
    /// reading. This is the same total function in the order of escalation.
    pub fn aggregate(&self) -> WorkspaceTrustState {
        let present: Vec<WorkspaceTrustState> = [
            self.mcp,
            self.skills,
            self.hooks,
            self.instructions,
            self.ex_workspace,
            self.user_assets,
        ]
        .into_iter()
        .filter(|state| *state != WorkspaceTrustState::Absent)
        .collect();

        if present.is_empty() {
            return WorkspaceTrustState::Absent;
        }
        if present.contains(&WorkspaceTrustState::Changed) {
            return WorkspaceTrustState::Changed;
        }
        if present.contains(&WorkspaceTrustState::Expired) {
            return WorkspaceTrustState::Expired;
        }
        if present.contains(&WorkspaceTrustState::Quarantined) {
            return WorkspaceTrustState::Quarantined;
        }
        if present.contains(&WorkspaceTrustState::Denied) {
            return WorkspaceTrustState::Denied;
        }
        WorkspaceTrustState::Trusted
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot(states: [WorkspaceTrustState; 6]) -> WorkspaceSecuritySnapshot {
        WorkspaceSecuritySnapshot {
            root: "/tmp/proj".to_string(),
            mcp: states[0],
            skills: states[1],
            hooks: states[2],
            instructions: states[3],
            ex_workspace: states[4],
            user_assets: states[5],
        }
    }

    #[test]
    fn needs_review_is_the_single_total_definition() {
        // Exhaustive on purpose: a new state cannot compile until its review
        // obligation is chosen deliberately.
        for (state, expected) in [
            (WorkspaceTrustState::Absent, false),
            (WorkspaceTrustState::Quarantined, true),
            (WorkspaceTrustState::Trusted, false),
            (WorkspaceTrustState::Denied, false),
            (WorkspaceTrustState::Changed, true),
            (WorkspaceTrustState::Expired, true),
        ] {
            assert_eq!(
                state.needs_review(),
                expected,
                "{} must{} need review",
                state.as_str(),
                if expected { "" } else { " not" }
            );
        }
    }

    #[test]
    fn changed_content_needs_review_exactly_like_never_trusted_content() {
        // The regression this pins: `Changed` used to be excluded from the gate
        // (it escalated to a transient banner instead), so the one state that
        // means "the bytes you approved are not the bytes on disk" got the
        // weakest affordance. A decision for different content does not
        // transfer.
        assert_eq!(
            WorkspaceTrustState::Changed.needs_review(),
            WorkspaceTrustState::Quarantined.needs_review()
        );
    }

    #[test]
    fn denied_is_settled_so_the_gate_cannot_nag() {
        // `Denied` records a human refusal; re-prompting would be the loop the
        // refusal exists to stop.
        assert!(!WorkspaceTrustState::Denied.needs_review());
    }

    #[test]
    fn domains_needing_review_skips_absent_and_lists_in_display_order() {
        let snap = snapshot([
            WorkspaceTrustState::Absent,
            WorkspaceTrustState::Quarantined,
            WorkspaceTrustState::Trusted,
            WorkspaceTrustState::Changed,
            WorkspaceTrustState::Absent,
            WorkspaceTrustState::Expired,
        ]);
        assert_eq!(
            snap.domains_needing_review(),
            vec![
                TrustDomain::Skills,
                TrustDomain::Instructions,
                TrustDomain::UserAssets,
            ]
        );
        assert!(snap.needs_review());
    }

    #[test]
    fn a_fully_settled_workspace_needs_no_review() {
        for settled in [
            WorkspaceTrustState::Absent,
            WorkspaceTrustState::Trusted,
            WorkspaceTrustState::Denied,
        ] {
            let snap = snapshot([settled; 6]);
            assert!(
                !snap.needs_review(),
                "a workspace of all-{} must not gate",
                settled.as_str()
            );
            assert!(snap.domains_needing_review().is_empty());
        }
    }
}
