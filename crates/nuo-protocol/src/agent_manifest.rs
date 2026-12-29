//! Declarative agent definition schemas (`agent.toml` v5, closed).
//!
//! An agent package is pure data: an identity, the Tool Plugins it requires
//! to be installed, the tool names it selects, its permission posture, and its
//! optional declared cognition. It carries no
//! executable code and no MCP server configuration.
//!
//! The server owns package discovery, digesting, admission and lifecycle.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::AgentIdentity;

/// Current `agent.toml` manifest schema version. v1–v4 are rejected.
pub const AGENT_DEFINITION_SCHEMA_VERSION: u32 = 5;

/// Validate whether a role or tool id is strict kebab-case:
/// lowercase ASCII letters, digits, and single internal hyphens.
#[must_use]
pub fn is_valid_agent_definition_id(id: &str) -> bool {
    !id.is_empty()
        && !id.starts_with('-')
        && !id.ends_with('-')
        && !id.contains("--")
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// Validate whether a tool name is a clean snake_case identifier.
#[must_use]
pub fn is_valid_tool_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('_')
        && !name.ends_with('_')
        && !name.starts_with("mcp__")
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// Validate that a relative asset path inside a role package cannot escape
/// its package directory (`..`, absolute paths, null bytes, backslashes).
pub fn validate_relative_asset_path(raw: &str) -> Result<(), String> {
    if raw.is_empty() || raw.contains('\0') || raw.contains('\\') {
        return Err(format!("invalid plugin asset path '{raw}'"));
    }
    let path = std::path::Path::new(raw);
    if path.is_absolute() {
        return Err(format!("plugin asset path '{raw}' must be relative"));
    }
    for component in path.components() {
        match component {
            std::path::Component::Normal(_) | std::path::Component::CurDir => {}
            _ => {
                return Err(format!(
                    "plugin asset path '{raw}' must not traverse outside the plugin directory"
                ));
            }
        }
    }
    Ok(())
}

/// Whether this role binds to a project workspace (`bound`) or runs
/// workspace-free across directories (`unbound`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AgentWorkspace {
    #[default]
    Bound,
    Unbound,
}

/// Tool Plugin packages this role requires to be installed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AgentDependencies {
    /// Tool Plugin package ids (`$XDG_CONFIG_HOME/nuo-server/tools/<id>/`).
    pub tools: Vec<String>,
}

/// Tools this role selects from the mounted tool set.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AgentCapabilities {
    /// Tool allowlist patterns: `"*"`, exact name, or `"prefix*"`.
    pub tools: Vec<String>,
}

/// Requests for additional tools when this agent is delegated. Each request
/// also requires an independent host grant for the exact package and name.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AgentDelegation {
    pub tools: Vec<String>,
}

impl AgentDelegation {
    fn is_empty(&self) -> bool {
        self.tools.is_empty()
    }
}

/// Permission posture declared by an agent definition.
///
/// A role's only elevation is `confined = false`, which requires explicit
/// Admission against the package digest. `deny` is a hard-deny rule list
/// enforced synchronously by `nuo-authorization`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AgentPermissions {
    /// Default workspace confinement posture (default: `true`).
    #[serde(default = "default_true")]
    pub confined: bool,
    /// Hard-deny tool rules: `"tool_name"` (scope `"*"`) or
    /// `"tool_name:scope_pattern"`.
    pub deny: Vec<String>,
}

fn default_true() -> bool {
    true
}

impl Default for AgentPermissions {
    fn default() -> Self {
        Self {
            confined: true,
            deny: Vec::new(),
        }
    }
}

impl AgentPermissions {
    /// Validate permission declarations.
    pub fn validate(&self) -> Result<(), String> {
        for raw in &self.deny {
            let trimmed = raw.trim();
            if trimmed.is_empty() || trimmed.contains('\0') {
                return Err(format!("invalid deny rule '{raw}'"));
            }
            if let Some((tool, _)) = trimmed.split_once(':')
                && tool.trim().is_empty()
            {
                return Err(format!("invalid deny rule '{raw}'"));
            }
        }
        Ok(())
    }

    /// A role requires Admission iff it requests the one elevation it can ask
    /// for: running unconfined.
    #[must_use]
    pub fn requires_admission(&self) -> bool {
        !self.confined
    }

    /// Parse `deny` strings into `(tool, scope)` pairs for `PermissionRuleConfig`.
    #[must_use]
    pub fn parsed_deny_rules(&self) -> Vec<(String, String)> {
        self.deny
            .iter()
            .filter_map(|raw| {
                let trimmed = raw.trim();
                if trimmed.is_empty() {
                    return None;
                }
                if let Some((tool, scope)) = trimmed.split_once(':') {
                    let tool = tool.trim();
                    let scope = scope.trim();
                    if tool.is_empty() {
                        None
                    } else {
                        Some((
                            tool.to_string(),
                            if scope.is_empty() {
                                "*".to_string()
                            } else {
                                scope.to_string()
                            },
                        ))
                    }
                } else {
                    Some((trimmed.to_string(), "*".to_string()))
                }
            })
            .collect()
    }
}

/// Memory policy declared by a role. The host executes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AgentMemoryScope {
    None,
    Session,
    Project,
    Role,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AgentMemoryWrite {
    Off,
    Turn,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgentMemoryPolicy {
    pub scope: AgentMemoryScope,
    pub write: AgentMemoryWrite,
    #[serde(default = "default_memory_strategy")]
    pub strategy: String,
    /// Maintain a profile from direct user assertions and explicit settings.
    #[serde(default)]
    pub profile: bool,
}

fn default_memory_strategy() -> String {
    "hybrid".to_string()
}

/// Retrieval policy declared by a role. The host executes it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AgentRetrievalPolicy {
    pub auto: bool,
    pub producers: Vec<String>,
    pub top_k: usize,
    pub budget_tokens: usize,
    pub max_latency_ms: u64,
}

impl AgentRetrievalPolicy {
    pub fn validate(&self) -> Result<(), String> {
        if !(1..=8).contains(&self.producers.len())
            || !(1..=20).contains(&self.top_k)
            || !(1..=8192).contains(&self.budget_tokens)
            || !(1..=5000).contains(&self.max_latency_ms)
        {
            return Err("retrieval requires 1..8 producers, top_k 1..20, budget_tokens 1..8192 and max_latency_ms 1..5000".into());
        }
        let mut seen = std::collections::HashSet::new();
        for source in &self.producers {
            if !seen.insert(source)
                || (source != "memory"
                    && source != "artifacts"
                    && !source
                        .strip_prefix("knowledge:")
                        .is_some_and(|id| crate::knowledge::retrieval::validate_scope(id).is_ok())
                    && !source.split_once('/').is_some_and(|(id, name)| {
                        is_valid_agent_definition_id(id) && is_valid_tool_name(name)
                    }))
            {
                return Err(format!(
                    "invalid or duplicate retrieval producer '{source}' (expected memory, knowledge:collection, artifacts or package/tool)"
                ));
            }
        }
        Ok(())
    }
}

impl Default for AgentRetrievalPolicy {
    fn default() -> Self {
        Self {
            auto: false,
            producers: vec!["memory".to_string()],
            top_k: 6,
            budget_tokens: 800,
            max_latency_ms: 800,
        }
    }
}

/// Declarative agent definition manifest (`agent.toml`).
///
/// The schema is closed: unknown keys — including removed
/// `capabilities.wasm`, `admit_mcp`, and bundled `[mcp.*]` tables — are parse
/// errors, never ignored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgentDefinitionManifest {
    #[serde(flatten)]
    pub metadata: crate::extension::ExtensionDetails,
    pub schema_version: u32,
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instructions: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt_file: Option<String>,
    #[serde(default)]
    pub workspace: AgentWorkspace,
    #[serde(default)]
    pub dependencies: AgentDependencies,
    #[serde(
        default,
        skip_serializing_if = "crate::extension_contract::Bindings::is_empty"
    )]
    pub bindings: crate::extension_contract::Bindings,
    #[serde(default)]
    pub capabilities: AgentCapabilities,
    #[serde(default, skip_serializing_if = "AgentDelegation::is_empty")]
    pub delegation: AgentDelegation,
    #[serde(default)]
    pub permissions: AgentPermissions,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory: Option<AgentMemoryPolicy>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retrieval: Option<AgentRetrievalPolicy>,
}

impl Default for AgentDefinitionManifest {
    fn default() -> Self {
        Self {
            metadata: Default::default(),
            schema_version: AGENT_DEFINITION_SCHEMA_VERSION,
            id: String::new(),
            name: String::new(),
            version: None,
            description: None,
            instructions: None,
            prompt_file: None,
            workspace: AgentWorkspace::Bound,
            dependencies: AgentDependencies::default(),
            bindings: Default::default(),
            capabilities: AgentCapabilities::default(),
            delegation: AgentDelegation::default(),
            permissions: AgentPermissions::default(),
            memory: None,
            retrieval: None,
        }
    }
}

impl AgentDefinitionManifest {
    /// Validate structural invariants of the manifest against its directory `dir_id`.
    pub fn validate(&mut self, dir_id: &str) -> Result<(), String> {
        self.metadata.validate()?;
        if self.schema_version != AGENT_DEFINITION_SCHEMA_VERSION {
            return Err(format!(
                "unsupported role schema_version {} (expected {AGENT_DEFINITION_SCHEMA_VERSION})",
                self.schema_version
            ));
        }
        if self.id.trim().is_empty() {
            self.id = dir_id.to_string();
        }
        if !is_valid_agent_definition_id(&self.id) {
            return Err(format!(
                "invalid role id '{}': must be strict kebab-case",
                self.id
            ));
        }
        if self.id != dir_id {
            return Err(format!(
                "manifest id '{}' does not match plugin directory '{}'",
                self.id, dir_id
            ));
        }
        if matches!(self.id.as_str(), "approve" | "revoke" | "list" | "inspect") {
            return Err(format!(
                "role id '{}' is reserved by a /role subcommand",
                self.id
            ));
        }
        if self.name.trim().is_empty() {
            self.name = self.id.clone();
        }
        if self
            .instructions
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty())
            && self
                .prompt_file
                .as_deref()
                .is_some_and(|s| !s.trim().is_empty())
        {
            return Err("declare either `instructions` or `prompt_file`, not both".to_string());
        }
        if let Some(prompt_file) = self.prompt_file.as_deref() {
            validate_relative_asset_path(prompt_file)?;
        }
        let mut seen_deps = std::collections::HashSet::new();
        for dep in &self.dependencies.tools {
            if !is_valid_agent_definition_id(dep) {
                return Err(format!(
                    "invalid tool dependency id '{dep}': must be strict kebab-case"
                ));
            }
            if !seen_deps.insert(dep.as_str()) {
                return Err(format!("duplicate tool dependency '{dep}'"));
            }
        }
        for (name, binding) in &self.bindings.tools {
            if !is_valid_tool_name(name)
                || !self.capabilities.tools.contains(name)
                || !self.dependencies.tools.contains(&binding.package)
                || binding
                    .version
                    .as_deref()
                    .is_some_and(|v| semver::VersionReq::parse(v).is_err())
            {
                return Err(format!(
                    "invalid tool binding {name}: declare an exact capability, package dependency and valid version requirement"
                ));
            }
        }
        let mut delegated = std::collections::HashSet::new();
        for name in &self.delegation.tools {
            // Binding validation above requires an exact capability, declared
            // package dependency and valid semver requirement.
            if !crate::spawn::valid_delegated_tool(name)
                || !delegated.insert(name)
                || self
                    .bindings
                    .tools
                    .get(name)
                    .is_none_or(|binding| binding.version.is_none())
            {
                return Err(format!(
                    "invalid delegated tool {name}: use a unique custom name and a versioned [bindings.tools.{name}] entry"
                ));
            }
        }
        let mut seen_tools = std::collections::HashSet::new();
        for pattern in &self.capabilities.tools {
            validate_tool_pattern(pattern)?;
            if !seen_tools.insert(pattern.as_str()) {
                return Err(format!("duplicate tool capability '{pattern}'"));
            }
        }
        self.permissions.validate()?;
        if let Some(memory) = &self.memory
            && (memory.strategy != "hybrid"
                || (memory.scope == AgentMemoryScope::None
                    && (memory.profile || memory.write == AgentMemoryWrite::Turn)))
        {
            return Err(
                "memory requires strategy hybrid and an enabled scope for profiles or turn writes"
                    .to_string(),
            );
        }
        if let Some(retrieval) = &self.retrieval {
            retrieval.validate()?;
            for producer in &retrieval.producers {
                if let Some((package, tool)) = producer.split_once('/') {
                    if !self.dependencies.tools.iter().any(|id| id == package)
                        || !self.capabilities.tools.iter().any(|name| name == tool)
                    {
                        return Err(format!(
                            "retrieval producer {producer} requires an explicit package dependency and tool capability"
                        ));
                    }
                } else if producer == "memory"
                    && retrieval.auto
                    && self
                        .memory
                        .as_ref()
                        .is_none_or(|m| m.scope == AgentMemoryScope::None)
                {
                    return Err(
                        "automatic memory retrieval requires an enabled memory scope".into(),
                    );
                }
            }
        }
        Ok(())
    }

    /// Whether this role binds to a project workspace.
    #[must_use]
    pub fn workspace_bound(&self) -> bool {
        matches!(self.workspace, AgentWorkspace::Bound)
    }

    /// Whether activating this role requires explicit user Admission
    /// against its content digest (`[INV-ROLEPLUG-04]`).
    #[must_use]
    pub fn requires_admission(&self) -> bool {
        self.permissions.requires_admission()
    }

    /// Preserve both the public identity and the resolved instructions.
    #[must_use]
    pub fn identity_with_instructions(&self, resolved_instructions: Option<&str>) -> AgentIdentity {
        AgentIdentity {
            name: self.name.clone(),
            mission: self.description.clone().unwrap_or_default(),
            directive: resolved_instructions
                .filter(|s| !s.trim().is_empty())
                .map(str::to_owned),
        }
    }
}

fn validate_tool_pattern(pattern: &str) -> Result<(), String> {
    let trimmed = pattern.trim();
    if trimmed.is_empty()
        || trimmed != pattern
        || trimmed.chars().any(char::is_whitespace)
        || trimmed.contains('\0')
    {
        return Err(format!("invalid tool capability pattern '{pattern}'"));
    }
    let star = trimmed.matches('*').count();
    if star > 1 || (star == 1 && !trimmed.ends_with('*')) {
        return Err(format!(
            "invalid tool capability pattern '{pattern}': '*' is only allowed as a trailing wildcard"
        ));
    }
    Ok(())
}

/// A validated, disk-loaded agent definition package with its resolved prompt and
/// deterministic SHA-256 digest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedAgentDefinition {
    pub manifest: AgentDefinitionManifest,
    pub resolved_instructions: Option<String>,
    pub root_dir: PathBuf,
    pub content_digest: String,
}

impl ResolvedAgentDefinition {
    /// Materialize the [`AgentIdentity`] for this plugin.
    #[must_use]
    pub fn identity(&self) -> AgentIdentity {
        self.manifest
            .identity_with_instructions(self.resolved_instructions.as_deref())
    }

    /// Whether this plugin requires Admission approval for its elevated posture.
    #[must_use]
    pub fn requires_admission(&self) -> bool {
        self.manifest.requires_admission()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v5_base() -> String {
        r#"
schema_version = 5
id = "sec-auditor"
name = "Security Auditor"
description = "Audits code for vulnerabilities"
instructions = "You are a strict security auditor."
workspace = "bound"

[dependencies]
tools = ["filesystem"]

[capabilities]
tools = ["read", "search_text", "mcp__*"]

[permissions]
confined = true
deny = ["execute_command", "write_file:src/**"]

[memory]
scope = "project"
write = "turn"
strategy = "hybrid"

[retrieval]
auto = true
producers = ["memory"]
top_k = 6
budget_tokens = 800
max_latency_ms = 800
"#
        .to_string()
    }

    #[test]
    fn profiles_are_opt_in_and_need_a_scope() {
        let mut m: AgentDefinitionManifest = toml::from_str(&v5_base()).unwrap();
        let policy = m.memory.as_mut().unwrap();
        assert!(!policy.profile);
        policy.profile = true;
        policy.write = AgentMemoryWrite::Off;
        policy.scope = AgentMemoryScope::None;
        m.retrieval = None;
        assert!(m.validate("sec-auditor").is_err());
    }

    #[test]
    fn delegation_requires_exact_custom_capabilities_and_versioned_bindings() {
        let source = r#"
schema_version = 5
[dependencies]
tools = ["corpus"]
[capabilities]
tools = ["lookup"]
[bindings.tools.lookup]
package = "corpus"
version = "^1"
[delegation]
tools = ["lookup"]
"#;
        let validate = |src: &str| {
            toml::from_str::<AgentDefinitionManifest>(src)
                .unwrap()
                .validate("researcher")
        };
        validate(source).unwrap();
        for invalid in [
            source.replace("version = \"^1\"", ""),
            source.replace("version = \"^1\"", "version = \"broken\""),
            source.replace("package = \"corpus\"", "package = \"another\""),
            source.replacen("[\"lookup\"]", "[\"look*\"]", 1),
            source.replace(
                "[delegation]\ntools = [\"lookup\"]",
                "[delegation]\ntools = [\"lookup\",\"lookup\"]",
            ),
            source.replace("lookup", "execute_command"),
            source.replace("lookup", "bash"),
            source.replace("lookup", "mcp__lookup"),
            source.replace("lookup", "run_workflow"),
        ] {
            assert!(validate(&invalid).is_err(), "{invalid}");
        }
    }

    #[test]
    fn data_producers_share_collection_validation_and_need_no_memory() {
        let mut m: AgentDefinitionManifest = toml::from_str(&v5_base()).unwrap();
        m.memory = None;
        for scope in [
            "manual",
            "team-1",
            "../private",
            "A B",
            "a/b",
            "",
            &"a".repeat(97),
        ] {
            m.retrieval.as_mut().unwrap().producers =
                vec![format!("knowledge:{scope}"), "artifacts".into()];
            assert_eq!(
                m.validate("sec-auditor").is_ok(),
                crate::knowledge::retrieval::validate_scope(scope).is_ok()
            );
        }
        m.retrieval.as_mut().unwrap().producers = vec!["memory".into()];
        assert!(m.validate("sec-auditor").is_err());
    }

    #[test]
    fn retrieval_is_bounded_and_requires_explicit_dependencies() {
        for value in [
            "top_k = 0",
            "budget_tokens = 8193",
            "max_latency_ms = 5001",
            r#"producers = ["memory","memory"]"#,
            r#"producers = ["web/search_web"]"#,
            r#"producers = ["search_text"]"#,
        ] {
            let key = value.split_once(" = ").unwrap().0;
            let base = v5_base();
            let old = base.lines().find(|l| l.starts_with(key)).unwrap();
            let mut m: AgentDefinitionManifest = toml::from_str(&base.replace(old, value)).unwrap();
            assert!(m.validate("sec-auditor").is_err(), "{value}");
        }
    }

    #[test]
    fn role_instructions_preserve_the_identity_and_resume_from_the_frozen_prompt() {
        let manifest: AgentDefinitionManifest = toml::from_str(&v5_base()).unwrap();
        let identity = manifest.identity_with_instructions(manifest.instructions.as_deref());
        assert_eq!(identity.name, manifest.name);
        assert_eq!(identity.mission, manifest.description.unwrap());
        assert_eq!(identity.directive, manifest.instructions);
        let snapshot = crate::ThreadAgentSnapshot::new(manifest.id, manifest.name, identity)
            .with_instructions(Some("Frozen role prompt".into()));
        let role = crate::AgentDefinition::from_manifest(&snapshot);
        assert_eq!(
            role.identity.directive.as_deref(),
            Some("Frozen role prompt")
        );
        assert_eq!(
            role.identity.identity_line(),
            snapshot.identity.identity_line()
        );
    }

    #[test]
    fn v5_role_parses_all_declarative_fields() {
        let mut manifest: AgentDefinitionManifest =
            toml::from_str(&v5_base()).expect("parse role.toml");
        manifest.validate("sec-auditor").expect("valid manifest");
        assert_eq!(manifest.dependencies.tools, vec!["filesystem"]);
        assert_eq!(manifest.capabilities.tools.len(), 3);
        assert_eq!(
            manifest.permissions.parsed_deny_rules(),
            vec![
                ("execute_command".to_string(), "*".to_string()),
                ("write_file".to_string(), "src/**".to_string()),
            ]
        );
        assert!(manifest.workspace_bound());
        assert!(!manifest.requires_admission());
    }

    #[test]
    fn a_role_cannot_carry_code_or_mcp_servers() {
        let wasm = v5_base().replace(
            "[permissions]",
            "[[capabilities.wasm]]\nname = \"audit\"\nmodule = \"tools/audit.wasm\"\ndescription = \"x\"\n\n[permissions]",
        );
        assert!(toml::from_str::<AgentDefinitionManifest>(&wasm).is_err());

        let mcp = format!("{}\n[mcp.notes]\ncommand = \"npx\"\nargs = []\n", v5_base());
        assert!(toml::from_str::<AgentDefinitionManifest>(&mcp).is_err());

        let admit_mcp = v5_base().replace(
            "tools = [\"read\", \"search_text\", \"mcp__*\"]",
            "tools = [\"read\"]\nadmit_mcp = [\"*\"]",
        );
        assert!(toml::from_str::<AgentDefinitionManifest>(&admit_mcp).is_err());
    }

    #[test]
    fn role_rejects_client_presentation() {
        for extra in [
            "[entry]\naccent = 'focus'",
            "[entry.tui]\nwordmark_file = 'logo.txt'",
            "[entry.desktop]\nwidget = 'graph'",
        ] {
            let raw = format!("{}\n{extra}", v5_base());
            assert!(toml::from_str::<AgentDefinitionManifest>(&raw).is_err());
        }
    }

    #[test]
    fn old_schema_versions_are_rejected() {
        for old in [1, 2, 3, 4] {
            let raw = v5_base().replace("schema_version = 5", &format!("schema_version = {old}"));
            let mut manifest: AgentDefinitionManifest = toml::from_str(&raw).expect("shape parses");
            assert!(manifest.validate("sec-auditor").is_err());
        }
    }

    #[test]
    fn a_data_only_profile_validates_and_needs_no_admission_while_confined() {
        let mut manifest = AgentDefinitionManifest {
            id: "philosophist".into(),
            workspace: AgentWorkspace::Unbound,
            ..Default::default()
        };
        manifest.validate("philosophist").expect("valid");
        assert!(!manifest.workspace_bound());
        assert!(!manifest.requires_admission());

        let mut unconfined = manifest.clone();
        unconfined.permissions.confined = false;
        assert!(unconfined.requires_admission());
    }

    #[test]
    fn refuses_invalid_ids_paths_and_patterns() {
        let mut traversal = AgentDefinitionManifest {
            id: "bad-plugin".into(),
            prompt_file: Some("../secret.md".into()),
            ..Default::default()
        };
        assert!(traversal.validate("bad-plugin").is_err());

        let bad_pattern = AgentDefinitionManifest {
            id: "bad-pattern".into(),
            capabilities: AgentCapabilities {
                tools: vec!["*read".into()],
            },
            ..Default::default()
        };
        let mut bad_pattern = bad_pattern;
        assert!(bad_pattern.validate("bad-pattern").is_err());

        let mut reserved = AgentDefinitionManifest {
            id: "approve".into(),
            ..Default::default()
        };
        assert!(reserved.validate("approve").is_err());
    }
}
