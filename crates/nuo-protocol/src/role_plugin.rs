//! Declarative Role Plugin schemas (`role.toml` v4, closed).
//!
//! A Role Plugin package is pure data: an identity, the Tool Plugins it requires
//! to be installed, the tool names it selects, its permission posture, and its
//! optional declared cognition and presentation metadata. It carries no
//! executable code and no MCP server configuration.
//!
//! Discovery, digesting, and Admission live in `nuo-persistence`; installation
//! and lifecycle live in `nuo-runtime::plugin_host`.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::AgentIdentity;

/// Current `role.toml` manifest schema version. v1–v3 are rejected.
pub const ROLE_PLUGIN_SCHEMA_VERSION: u32 = 4;

/// Validate whether a role or tool id is strict kebab-case:
/// lowercase ASCII letters, digits, and single internal hyphens.
#[must_use]
pub fn is_valid_role_id(id: &str) -> bool {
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
pub enum RoleWorkspace {
    #[default]
    Bound,
    Unbound,
}

/// Tool Plugin packages this role requires to be installed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RoleDependencies {
    /// Tool Plugin package ids (`$XDG_CONFIG_HOME/nuo-server/tools/<id>/`).
    pub tools: Vec<String>,
}

/// Tools this role selects from the mounted tool set.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RoleCapabilities {
    /// Tool allowlist patterns: `"*"`, exact name, or `"prefix*"`.
    pub tools: Vec<String>,
}

/// Permission posture declared by a Role Plugin.
///
/// A role's only elevation is `confined = false`, which requires explicit
/// Admission against the package digest. `deny` is a hard-deny rule list
/// enforced synchronously by `nuo-authorization`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RolePermissions {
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

impl Default for RolePermissions {
    fn default() -> Self {
        Self {
            confined: true,
            deny: Vec::new(),
        }
    }
}

impl RolePermissions {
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
pub enum RoleMemoryScope {
    None,
    Session,
    Project,
    Role,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RoleMemoryWrite {
    Off,
    Turn,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoleMemoryPolicy {
    pub scope: RoleMemoryScope,
    pub write: RoleMemoryWrite,
    #[serde(default = "default_memory_strategy")]
    pub strategy: String,
}

fn default_memory_strategy() -> String {
    "hybrid".to_string()
}

/// Retrieval policy declared by a role. The host executes it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RoleRetrievalPolicy {
    pub auto: bool,
    pub producers: Vec<String>,
    pub top_k: usize,
    pub budget_tokens: usize,
    pub max_latency_ms: u64,
}

impl Default for RoleRetrievalPolicy {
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

/// Presentation metadata for a role entry.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RoleEntry {
    pub tagline: String,
    pub accent: String,
    pub tui: Option<RoleEntryTui>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RoleEntryTui {
    pub wordmark_file: Option<String>,
}

/// Declarative Role Plugin manifest (`role.toml`).
///
/// The schema is closed: unknown keys — including removed
/// `capabilities.wasm`, `admit_mcp`, and bundled `[mcp.*]` tables — are parse
/// errors, never ignored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RolePluginManifest {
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
    pub workspace: RoleWorkspace,
    #[serde(default)]
    pub dependencies: RoleDependencies,
    #[serde(default)]
    pub capabilities: RoleCapabilities,
    #[serde(default)]
    pub permissions: RolePermissions,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory: Option<RoleMemoryPolicy>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retrieval: Option<RoleRetrievalPolicy>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry: Option<RoleEntry>,
}

impl Default for RolePluginManifest {
    fn default() -> Self {
        Self {
            schema_version: ROLE_PLUGIN_SCHEMA_VERSION,
            id: String::new(),
            name: String::new(),
            version: None,
            description: None,
            instructions: None,
            prompt_file: None,
            workspace: RoleWorkspace::Bound,
            dependencies: RoleDependencies::default(),
            capabilities: RoleCapabilities::default(),
            permissions: RolePermissions::default(),
            memory: None,
            retrieval: None,
            entry: None,
        }
    }
}

impl RolePluginManifest {
    /// Validate structural invariants of the manifest against its directory `dir_id`.
    pub fn validate(&mut self, dir_id: &str) -> Result<(), String> {
        if self.schema_version != ROLE_PLUGIN_SCHEMA_VERSION {
            return Err(format!(
                "unsupported role schema_version {} (expected {ROLE_PLUGIN_SCHEMA_VERSION})",
                self.schema_version
            ));
        }
        if self.id.trim().is_empty() {
            self.id = dir_id.to_string();
        }
        if !is_valid_role_id(&self.id) {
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
            if !is_valid_role_id(dep) {
                return Err(format!(
                    "invalid tool dependency id '{dep}': must be strict kebab-case"
                ));
            }
            if !seen_deps.insert(dep.as_str()) {
                return Err(format!("duplicate tool dependency '{dep}'"));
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
            && memory.strategy.trim().is_empty()
        {
            return Err("role [memory].strategy must not be empty".to_string());
        }
        if let Some(retrieval) = &self.retrieval
            && retrieval.producers.iter().any(|p| p.trim().is_empty())
        {
            return Err("role [retrieval].producers must not contain empty names".to_string());
        }
        if let Some(wordmark) = self.wordmark_file() {
            validate_relative_asset_path(wordmark)?;
        }
        Ok(())
    }

    /// Whether this role binds to a project workspace.
    #[must_use]
    pub fn workspace_bound(&self) -> bool {
        matches!(self.workspace, RoleWorkspace::Bound)
    }

    /// The optional TUI wordmark asset relative path.
    #[must_use]
    pub fn wordmark_file(&self) -> Option<&str> {
        self.entry.as_ref()?.tui.as_ref()?.wordmark_file.as_deref()
    }

    /// Whether activating this role requires explicit user Admission
    /// against its content digest (`[INV-ROLEPLUG-04]`).
    #[must_use]
    pub fn requires_admission(&self) -> bool {
        self.permissions.requires_admission()
    }

    /// Build the [`AgentIdentity`] from resolved prompt text or name/description.
    #[must_use]
    pub fn identity_with_instructions(&self, resolved_instructions: Option<&str>) -> AgentIdentity {
        if let Some(inst) = resolved_instructions.filter(|s| !s.trim().is_empty()) {
            AgentIdentity::from_directive(inst.to_string())
        } else if let Some(desc) = self.description.as_deref().filter(|s| !s.trim().is_empty()) {
            AgentIdentity::new(self.name.clone(), desc.to_string())
        } else {
            AgentIdentity::new(self.name.clone(), "")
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

/// A validated, disk-loaded Role Plugin package with its resolved prompt and
/// deterministic SHA-256 digest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedRolePlugin {
    pub manifest: RolePluginManifest,
    pub resolved_instructions: Option<String>,
    pub root_dir: PathBuf,
    pub content_digest: String,
}

impl ResolvedRolePlugin {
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

    fn v4_base() -> String {
        r#"
schema_version = 4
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

[entry]
tagline = "Audit"
accent = "focus"

[entry.tui]
wordmark_file = "wordmark.txt"
"#
        .to_string()
    }

    #[test]
    fn v4_role_parses_all_declarative_fields() {
        let mut manifest: RolePluginManifest = toml::from_str(&v4_base()).expect("parse role.toml");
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
        assert_eq!(manifest.wordmark_file(), Some("wordmark.txt"));
        assert!(manifest.workspace_bound());
        assert!(!manifest.requires_admission());
    }

    #[test]
    fn a_role_cannot_carry_code_or_mcp_servers() {
        let wasm = v4_base().replace(
            "[permissions]",
            "[[capabilities.wasm]]\nname = \"audit\"\nmodule = \"tools/audit.wasm\"\ndescription = \"x\"\n\n[permissions]",
        );
        assert!(toml::from_str::<RolePluginManifest>(&wasm).is_err());

        let mcp = format!("{}\n[mcp.notes]\ncommand = \"npx\"\nargs = []\n", v4_base());
        assert!(toml::from_str::<RolePluginManifest>(&mcp).is_err());

        let admit_mcp = v4_base().replace(
            "tools = [\"read\", \"search_text\", \"mcp__*\"]",
            "tools = [\"read\"]\nadmit_mcp = [\"*\"]",
        );
        assert!(toml::from_str::<RolePluginManifest>(&admit_mcp).is_err());
    }

    #[test]
    fn old_schema_versions_are_rejected() {
        for old in [1, 2, 3] {
            let raw = v4_base().replace("schema_version = 4", &format!("schema_version = {old}"));
            let mut manifest: RolePluginManifest = toml::from_str(&raw).expect("shape parses");
            assert!(manifest.validate("sec-auditor").is_err());
        }
    }

    #[test]
    fn a_data_only_profile_validates_and_needs_no_admission_while_confined() {
        let mut manifest = RolePluginManifest {
            id: "philosophist".into(),
            workspace: RoleWorkspace::Unbound,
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
        let mut traversal = RolePluginManifest {
            id: "bad-plugin".into(),
            prompt_file: Some("../secret.md".into()),
            ..Default::default()
        };
        assert!(traversal.validate("bad-plugin").is_err());

        let bad_pattern = RolePluginManifest {
            id: "bad-pattern".into(),
            capabilities: RoleCapabilities {
                tools: vec!["*read".into()],
            },
            ..Default::default()
        };
        let mut bad_pattern = bad_pattern;
        assert!(bad_pattern.validate("bad-pattern").is_err());

        let mut reserved = RolePluginManifest {
            id: "approve".into(),
            ..Default::default()
        };
        assert!(reserved.validate("approve").is_err());
    }
}
