//! Permission, input, context, and capability registry records.

use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PermissionDecision {
    /// Allow this single invocation (one-off).
    Once,
    /// Allow for the duration of the current session (in-memory).
    Session,
    /// Allow permanently using the generalized rule (e.g. `suggested_scope`
    /// when offered, or `scope` otherwise).
    Always,
    /// Allow permanently for the exact concrete `scope` only, ignoring any
    /// generalized `suggested_scope`.
    AlwaysExact,
    /// Deny / reject this execution.
    Reject,
}

/// Reply sent from the TUI back to the agent after the user answers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserQuestionReply {
    pub request_id: String,
    /// One array of selected option labels per question.
    pub answers: Vec<Vec<String>>,
}

/// Reply sent from the TUI back to the agent carrying the operator's stdin input.
/// An empty `text` signals cancellation (the command runs with closed stdin
/// and fails fast with a non-interactive remedy hint).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StdinReply {
    pub request_id: String,
    pub text: String,
}

/// A complete, render-ready picture of the live thread, sent from the harness
/// to the TUI for the thread-context modal. Every pane in that modal reads
/// from this one snapshot, so opening the modal and any mutation
/// (revoke / toggle) only needs a single request/response round-trip rather
/// than one per pane. Built by the harness from its own state (provider,
/// tools, permissions, skills) plus the MCP load result.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadContextSnapshot {
    pub model: ModelInfo,
    pub tools: Vec<ToolInfo>,
    pub permissions: Vec<PermissionRuleInfo>,
    pub skills: Vec<SkillInfo>,
    pub mcp: Vec<McpServerInfo>,
}

/// Current thread's live model and capability hints.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelInfo {
    pub provider: String,
    pub model: String,
    pub display_name: String,
    pub context_window: usize,
    pub api_key_ready: bool,
    pub description: String,
    pub capabilities: Vec<String>,
    /// Temporary image withholding applies only to this thread's active route.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_pause: Option<ImagePause>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImagePause {
    pub thread_id: String,
    /// Display only. The engine enforces expiry with a monotonic clock.
    pub retry_at_ms: u64,
}

/// One tool in the session, as seen by the modal's Tools pane. `source`
/// classifies origin: `builtin`, `mcp:<server>`, or `plan`. `enabled`
/// reflects the session-level enable/disable flag (toggled via
/// [`AgentRequest::ToggleTool`]); disabled tools stay installed but are hidden
/// from the model and rejected if invoked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolInfo {
    pub name: String,
    pub description: String,
    pub enabled: bool,
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parameters: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub risk: Option<String>,
    #[serde(default)]
    pub requires_user: bool,
    #[serde(default)]
    pub requires_vision: bool,
}

/// One cached "always allow" permission rule, shown in the modal's Permissions
/// pane where it can be revoked individually via [`AgentRequest::RevokePermission`].
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PermissionRuleInfo {
    pub tool: String,
    pub scope: String,
}

/// One skill in the registry, shown in the modal's Skills pane. `source` is the
/// [`SkillScope`](../nuo_skills/enum.SkillScope.html) display string
/// (system / remote / user / extra / repo).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillInfo {
    pub name: String,
    pub description: String,
    pub version: Option<String>,
    pub enabled: bool,
    pub source: String,
    pub tags: Vec<String>,
    #[serde(default)]
    pub quarantined: bool,
    /// Only this live session's override is preventing use.
    pub session_disabled: bool,
    /// Source policy, independent of the effective enabled state.
    pub allow_implicit_invocation: bool,
}

/// Owner-only plain text. Never included in broadcast snapshots.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillPreview {
    pub name: String,
    pub body: String,
    pub truncated: bool,
}

impl std::fmt::Debug for SkillPreview {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SkillPreview")
            .field("truncated", &self.truncated)
            .finish_non_exhaustive()
    }
}

/// A connector can publish one outcome at a time. A failure is a closed
/// category because transport diagnostics can contain credentials.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[serde(rename_all = "snake_case")]
pub enum McpConnectionFailure {
    #[error("MCP server is quarantined or changed. Review its trust settings.")]
    TrustRequired,
    #[error("connection timed out")]
    Timeout,
    #[error("connection failed")]
    Unavailable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum McpServerState {
    Connecting,
    Connected,
    Disabled,
    Failed(McpConnectionFailure),
}

/// The tool names are those admitted to this thread. Use the publisher in
/// ToolInfo.source to associate their descriptions and session settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpServerInfo {
    pub name: String,
    pub state: McpServerState,
    pub tool_names: Vec<String>,
}
