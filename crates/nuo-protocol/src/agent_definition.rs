//! An agent definition describes an identity and tool selection for an agent.
//!
//! The same [`AgentDefinition`] can staff a session or be constrained by
//! a [`crate::SpawnTemplate`] for a delegated task. Agent lifetimes, spawning and
//! role changes belong to the runtime. This module only carries data.
use std::borrow::Cow;

use serde::{Deserialize, Serialize};

use crate::BuiltinTool;
use crate::agent_manifest::AgentPermissions;
use crate::{AgentIdentity, ResolvedAgentDefinition, ToolSelection};

/// User-tunable agent runtime behaviour.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AgentRuntimeConfig {
    /// Opt-in hard-stop budget: abort a round after this many ReAct turns.
    pub hard_stop_turns: usize,
    /// Doom-loop guard config. Default disabled.
    pub trajectory_guard: crate::TrajectoryGuardConfig,
    /// Whether the model may supply stdin bytes for an `execute_command` call. Default false.
    pub allow_model_stdin: bool,
    /// Whether an interactive `execute_command` call skips the inline input panel. Default false.
    pub skip_interactive_input: bool,
}

/// An agent definition: an identity, its admitted tools, its
/// instruction sources, and its execution knobs.
#[derive(Debug, Clone)]
pub struct AgentDefinition {
    /// The agent definition's runtime identifier, e.g. `"developer"` or an
    /// opaque activated extension member ID (`"nx-scout-..."`).
    pub name: Cow<'static, str>,
    /// Human-readable display name for UI headers and subagent badges (e.g.
    /// `"Software Developer"`, `"Article scout"`). Falls back to `name`.
    pub display_name: Option<Cow<'static, str>>,
    /// Who this principal is and what it is for.
    pub identity: AgentIdentity,
    /// The tools this role admits from the pool.
    pub tools: ToolSelection,
    /// Package requests only. Delegation also requires a matching host grant.
    pub delegation: crate::agent_manifest::AgentDelegation,
    /// Runtime execution knobs (hard stop, doom guard, model stdin).
    pub config: AgentRuntimeConfig,
    /// Whether this principal runs in unattended execution mode.
    pub unattended: bool,
    /// MCP server subscription patterns (e.g. `["*"]` or `["obsidian", "phil*"]`).
    pub admit_mcp: Vec<String>,
    /// Declared permission posture and host capability requirements.
    pub permissions: AgentPermissions,
}

impl AgentDefinition {
    /// Build an agent definition from an identity with full default scope and attended behaviour.
    pub fn with_identity(name: impl Into<Cow<'static, str>>, identity: AgentIdentity) -> Self {
        Self {
            name: name.into(),
            display_name: None,
            identity,
            tools: ToolSelection::unrestricted(),
            delegation: Default::default(),
            config: AgentRuntimeConfig::default(),
            unattended: false,
            admit_mcp: vec!["*".to_string()],
            permissions: AgentPermissions::default(),
        }
    }

    /// Attach a human-readable display name. Builder-style.
    pub fn with_display_name(mut self, display_name: impl Into<Cow<'static, str>>) -> Self {
        let name = display_name.into();
        if !name.trim().is_empty() {
            self.display_name = Some(name);
        }
        self
    }

    /// Human-readable display label for UI surfaces, falling back to the runtime ID.
    #[must_use]
    pub fn display_label(&self) -> &str {
        self.display_name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or(self.name.as_ref())
    }

    /// Attach declared permission requirements. Builder-style.
    pub fn with_permissions(mut self, permissions: AgentPermissions) -> Self {
        self.permissions = permissions;
        self
    }

    /// Set the admitted MCP server patterns for this role.
    pub fn with_mcp_admission(mut self, patterns: Vec<String>) -> Self {
        self.admit_mcp = patterns;
        self
    }

    /// Preset for the standard developer role.
    ///
    /// The default developer is a policy, not a persona: its tools, workspace,
    /// and permissions define it. It emits no identity preamble, so a bare
    /// developer session carries no role prose.
    pub fn developer() -> Self {
        Self::with_identity("developer", AgentIdentity::default())
            .with_display_name("Developer")
            .with_tools(AgentSelection::Developer.tool_selection())
    }

    /// Narrow the capability scope. Builder-style.
    pub fn with_tools(mut self, selection: ToolSelection) -> Self {
        self.tools = selection;
        self
    }

    /// Attach the runtime knobs. Builder-style.
    pub fn with_runtime_config(mut self, config: AgentRuntimeConfig) -> Self {
        self.config = config;
        self
    }

    /// Run attended (`false`, the default) or in unattended execution mode (`true`).
    pub fn with_unattended(mut self, unattended: bool) -> Self {
        self.unattended = unattended;
        self
    }

    /// Materialize a [`AgentSelection`] onto a product's base [`AgentIdentity`].
    pub fn from_selection(role: AgentSelection, base: &AgentIdentity) -> Self {
        match role {
            AgentSelection::Developer => {
                let id = if base.preamble().is_empty() {
                    Self::developer().identity
                } else {
                    base.clone()
                };
                Self::with_identity("developer", id)
                    .with_display_name("Developer")
                    .with_tools(role.tool_selection())
            }
        }
    }

    /// Use the same resolved identity, permission rules and tool declaration
    /// for a session role and a role constrained by a spawn template.
    pub fn from_plugin(plugin: &ResolvedAgentDefinition) -> Self {
        let mut role = Self::with_identity(plugin.manifest.id.clone(), plugin.identity())
            .with_display_name(plugin.manifest.name.clone())
            .with_tools(
                ToolSelection::from_allowlist(&plugin.manifest.capabilities.tools)
                    .with_bindings(plugin.manifest.bindings.clone()),
            )
            .with_permissions(plugin.manifest.permissions.clone());
        role.delegation = plugin.manifest.delegation.clone();
        role
    }

    /// Rehydrate a session's frozen role without consulting an installed
    /// package or re-applying current role defaults to its grants.
    pub fn from_manifest(manifest: &ThreadAgentSnapshot) -> Self {
        Self::with_identity(manifest.role_id.clone(), manifest.identity.clone())
            .with_display_name(manifest.display_label().to_string())
            .with_tools(
                ToolSelection::from_allowlist(&manifest.tools)
                    .with_bindings(manifest.bindings.clone()),
            )
            .with_mcp_admission(manifest.admit_mcp.clone())
            .with_permissions(manifest.permissions.clone())
    }
}

/// An immutable, self-contained snapshot of a session's governing role manifest.
/// Captured at session birth to guarantee hermetic restoration and deterministic prompt caching,
/// completely decoupled from external mutable agent definition packages on disk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadAgentSnapshot {
    pub role_id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instructions: Option<String>,
    pub identity: AgentIdentity,
    #[serde(default)]
    pub tools: Vec<String>,
    #[serde(
        default,
        skip_serializing_if = "crate::extension_contract::Bindings::is_empty"
    )]
    pub bindings: crate::extension_contract::Bindings,
    #[serde(default)]
    pub admit_mcp: Vec<String>,
    #[serde(default)]
    pub permissions: AgentPermissions,
    #[serde(default)]
    pub created_at_s: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory: Option<crate::AgentMemoryPolicy>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retrieval: Option<crate::AgentRetrievalPolicy>,
}

impl ThreadAgentSnapshot {
    pub fn new(
        role_id: impl Into<String>,
        name: impl Into<String>,
        identity: AgentIdentity,
    ) -> Self {
        Self {
            role_id: role_id.into(),
            name: name.into(),
            description: None,
            instructions: None,
            identity,
            tools: vec!["*".to_string()],
            admit_mcp: vec!["*".to_string()],
            permissions: AgentPermissions::default(),
            bindings: Default::default(),
            created_at_s: 0,
            memory: None,
            retrieval: None,
        }
    }

    pub fn with_description(mut self, desc: Option<String>) -> Self {
        self.description = desc;
        self
    }

    pub fn with_instructions(mut self, inst: Option<String>) -> Self {
        self.instructions = inst;
        self
    }

    pub fn with_tools(mut self, tools: Vec<String>) -> Self {
        self.tools = tools;
        self
    }

    pub fn with_admit_mcp(mut self, admit: Vec<String>) -> Self {
        self.admit_mcp = admit;
        self
    }

    pub fn with_created_at(mut self, created_at_s: u64) -> Self {
        self.created_at_s = created_at_s;
        self
    }

    /// Human-readable agent display label for UI surfaces.
    ///
    /// Normalizes legacy built-in `"developer"` snapshots where `name` mirrored
    /// the lowercase ID, while preserving custom manifest names verbatim.
    #[must_use]
    pub fn display_label(&self) -> &str {
        let trimmed = self.name.trim();
        if self.role_id == "developer" && (trimmed.is_empty() || trimmed == "developer") {
            "Developer"
        } else if !trimmed.is_empty() {
            trimmed
        } else {
            self.role_id.as_str()
        }
    }

    /// Build a manifest for standard developer role.
    pub fn developer() -> Self {
        let profile = AgentDefinition::developer();
        Self {
            role_id: "developer".to_string(),
            name: "Developer".to_string(),
            description: Some(
                "the default developer role (full native capabilities with workspace)".to_string(),
            ),
            instructions: profile.identity.directive.clone(),
            identity: profile.identity,
            tools: AgentSelection::developer_tools()
                .map(str::to_owned)
                .collect(),
            admit_mcp: vec!["*".to_string()],
            permissions: AgentPermissions::default(),
            bindings: Default::default(),
            created_at_s: 0,
            memory: None,
            retrieval: None,
        }
    }

    /// Return typed built-in tools admitted by this manifest.
    pub fn builtin_tools(&self) -> Vec<BuiltinTool> {
        self.tools
            .iter()
            .filter_map(|s| BuiltinTool::from_name(s))
            .collect()
    }
}

/// Built-in role for an interactive MainAgent.
///
/// Nuo ships only `developer` as a compiled-in default; domain roles such as
/// `philosophist` and `ops` live as standalone agent definition packages.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AgentSelection {
    /// The default developer role (full native capabilities with workspace).
    #[default]
    Developer,
}

impl AgentSelection {
    /// Every built-in main role in its canonical display order.
    pub const ALL: &[AgentSelection] = &[AgentSelection::Developer];

    /// The stable string name used in `/agent <name>`.
    pub fn as_str(self) -> &'static str {
        match self {
            AgentSelection::Developer => "developer",
        }
    }

    /// Parse a built-in role name (case-insensitive). Returns `None` for an unknown name.
    pub fn parse(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "developer" | "dev" | "code" | "coder" | "default" => Some(AgentSelection::Developer),
            _ => None,
        }
    }

    /// A short human description of what this role does, for confirmations.
    pub fn description(self) -> &'static str {
        match self {
            AgentSelection::Developer => "the default developer role (full native capabilities)",
        }
    }

    /// Default confinement posture for this role when starting without an explicit override.
    pub fn default_confined(self) -> bool {
        match self {
            AgentSelection::Developer => true,
        }
    }

    /// Built-in tools admitted for standard developer sessions.
    ///
    /// AST queries require an installed role that explicitly selects
    /// `code_query`. A child cannot recover a tool excluded here.
    /// Cross-session episodic dialogue memory (`recall_memory`) is excluded: the
    /// repository workspace, git history, and tests are the authoritative ground truth.
    pub const DEVELOPER_TOOLS: &'static [BuiltinTool] = &[
        BuiltinTool::ExecuteCommand,
        BuiltinTool::Read,
        BuiltinTool::EditText,
        BuiltinTool::WriteFile,
        BuiltinTool::FindFiles,
        BuiltinTool::SearchText,
        BuiltinTool::ReadUrl,
        BuiltinTool::SearchWeb,
        BuiltinTool::SpawnAgent,
    ];

    // Include configured MCP servers in the built-in role's explicit tool list.
    // Restoring a snapshot must never infer grants from the role name alone.
    fn developer_tools() -> impl Iterator<Item = &'static str> {
        Self::DEVELOPER_TOOLS
            .iter()
            .map(|tool| tool.as_str())
            .chain(["mcp__*"])
    }

    pub fn tool_selection(self) -> ToolSelection {
        match self {
            AgentSelection::Developer => ToolSelection::from_allowlist(Self::developer_tools()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::AgentIdentity;

    #[test]
    fn with_identity_is_unrestricted_and_attended() {
        let p = AgentDefinition::with_identity("developer", AgentIdentity::new("n", "m"));
        assert_eq!(p.name, "developer");
        assert!(!p.unattended);
        assert_eq!(p.tools.scope, crate::CapabilityScope::All);
        assert!(p.tools.variants.is_empty());
        assert_eq!(p.config.hard_stop_turns, 0);
        assert!(!p.config.allow_model_stdin);
        assert!(!p.config.skip_interactive_input);
        assert_eq!(
            p.config.trajectory_guard,
            crate::TrajectoryGuardConfig::default()
        );
    }

    #[test]
    fn builders_override_defaults() {
        let p = AgentDefinition::with_identity("ops", AgentIdentity::default())
            .with_unattended(true)
            .with_runtime_config(AgentRuntimeConfig {
                hard_stop_turns: 7,
                ..Default::default()
            });
        assert!(p.unattended);
        assert_eq!(p.config.hard_stop_turns, 7);
    }

    #[test]
    fn runtime_config_is_copy() {
        let c = AgentRuntimeConfig::default();
        let _copy = c;
        let _again = c;
    }

    #[test]
    fn role_round_trips_through_parse() {
        for role in AgentSelection::ALL {
            let parsed = AgentSelection::parse(role.as_str());
            assert_eq!(parsed, Some(*role), "{} should parse back", role.as_str());
        }
        assert_eq!(
            AgentSelection::parse("Coder"),
            Some(AgentSelection::Developer)
        );
        assert_eq!(
            AgentSelection::parse("dev"),
            Some(AgentSelection::Developer)
        );
        // Domain roles are external plugins, not built-in presets.
        assert!(AgentSelection::parse("philosophist").is_none());
        assert!(AgentSelection::parse("ops").is_none());
        assert!(AgentSelection::parse("wizard").is_none());
    }

    #[test]
    fn developer_role_preserves_base_identity_and_default_is_preamble_free() {
        let base = AgentIdentity::from_mission("an expert AI coding assistant");
        let dev = AgentDefinition::from_selection(AgentSelection::Developer, &base);
        assert_eq!(dev.identity.preamble(), base.preamble());
        assert_eq!(dev.name, "developer");
        assert!(AgentSelection::Developer.default_confined());

        let default_dev = AgentDefinition::developer();
        assert!(
            default_dev.identity.preamble().is_empty(),
            "the default developer role must not emit a persona directive"
        );
    }

    #[test]
    fn developer_role_excludes_ast_code_query_and_recall_memory() {
        let base = AgentIdentity::from_mission("coding assistant");
        let dev = AgentDefinition::from_selection(AgentSelection::Developer, &base);
        let crate::CapabilityScope::Only(names) = &dev.tools.scope else {
            panic!("developer must be scoped with explicit tools");
        };
        assert!(names.contains(BuiltinTool::ExecuteCommand.as_str()));
        assert!(names.contains(BuiltinTool::Read.as_str()));
        assert!(names.contains(BuiltinTool::EditText.as_str()));
        assert!(names.contains(BuiltinTool::WriteFile.as_str()));
        assert!(names.contains(BuiltinTool::SpawnAgent.as_str()));
        assert!(!names.contains(BuiltinTool::RecallMemory.as_str()));
        assert!(dev.tools.scope.admits_builtin(BuiltinTool::ExecuteCommand));
        assert!(
            !dev.tools.scope.admits_builtin(BuiltinTool::CodeQuery),
            "code_query requires an explicit role grant"
        );
        assert!(
            !dev.tools.scope.admits_builtin(BuiltinTool::RecallMemory),
            "recall_memory is reserved for conversational/philosophical roles"
        );
    }

    #[test]
    fn developer_mcp_access_is_explicit_in_the_frozen_tool_list() {
        let snapshot = ThreadAgentSnapshot::developer();
        let live = AgentDefinition::developer();
        let restored = AgentDefinition::from_manifest(&snapshot);
        assert_eq!(live.tools.scope, restored.tools.scope);
        assert!(restored.tools.scope.admits("mcp__docs__read_resource"));
        assert!(!restored.tools.scope.admits("custom_plugin"));

        let narrowed = snapshot.with_tools(vec!["read".into()]);
        let restored = AgentDefinition::from_manifest(&narrowed);
        assert!(!restored.tools.scope.admits("mcp__docs__read_resource"));
    }

    #[test]
    fn frozen_role_keeps_its_empty_grants_and_deny_rules() {
        let mut snapshot = ThreadAgentSnapshot::new(
            "reviewer",
            "Review",
            AgentIdentity::from_directive("Inspect the supplied text."),
        )
        .with_tools(Vec::new())
        .with_admit_mcp(Vec::new());
        snapshot.permissions.deny.push("read".into());
        let role = AgentDefinition::from_manifest(&snapshot);
        assert_eq!(role.name, snapshot.role_id);
        assert_eq!(role.identity, snapshot.identity);
        assert_eq!(role.permissions, snapshot.permissions);
        assert!(role.admit_mcp.is_empty());
        assert!(!role.tools.scope.admits("read"));
    }

    #[test]
    fn session_role_manifest_defaults_and_serde() {
        let dev_manifest = ThreadAgentSnapshot::developer();
        assert_eq!(dev_manifest.role_id, "developer");
        assert_eq!(dev_manifest.display_label(), "Developer");
        assert_eq!(AgentDefinition::developer().display_label(), "Developer");

        let mut legacy = dev_manifest.clone();
        legacy.name = "developer".to_string();
        assert_eq!(legacy.display_label(), "Developer");
        assert_eq!(
            AgentDefinition::from_manifest(&legacy).display_label(),
            "Developer"
        );

        let ext_snapshot = ThreadAgentSnapshot::new(
            "nx-scout-7b80d0fa0688679ddd8281f8b45c21bd",
            "Article scout",
            AgentIdentity::from_directive("Read assigned pages."),
        );
        let ext_def = AgentDefinition::from_manifest(&ext_snapshot);
        assert_eq!(ext_def.name, "nx-scout-7b80d0fa0688679ddd8281f8b45c21bd");
        assert_eq!(ext_def.display_label(), "Article scout");
        assert_eq!(
            dev_manifest.builtin_tools(),
            AgentSelection::DEVELOPER_TOOLS
        );
        assert!(
            !dev_manifest
                .tools
                .contains(&BuiltinTool::CodeQuery.as_str().to_string())
        );
        assert!(
            dev_manifest.identity.preamble().is_empty(),
            "the default developer manifest must not emit a persona directive"
        );

        let serialized = serde_json::to_string(&dev_manifest).expect("serialize manifest");
        let deserialized: ThreadAgentSnapshot =
            serde_json::from_str(&serialized).expect("deserialize manifest");
        assert_eq!(dev_manifest, deserialized);
    }
}
