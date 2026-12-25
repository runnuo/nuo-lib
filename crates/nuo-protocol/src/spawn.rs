//! Per-session spawn grants. A catalog lists templates for creating new
//! agents. It contains neither the set of installed roles nor live peers.
//!
//! The host constructs a snapshot from admitted roles and restricts it for
//! the parent. Both schema discovery and execution must use that snapshot.

use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::sync::Arc;

use crate::subagent::READ_ONLY_TOOLS;
use crate::{
    AgentDefinition, AgentIdentity, CapabilityScope, ReasoningEffortControl, SubAgentProfile,
    ToolPolicy, is_valid_agent_definition_id,
};

/// A role and the constraints imposed by its task execution environment.
/// The parent tool pool and model restrictions are applied at dispatch.
#[derive(Debug, Clone)]
pub struct SpawnTemplate {
    pub definition: AgentDefinition,
    pub tool_policy: ToolPolicy,
    pub reasoning_effort: Option<ReasoningEffortControl>,
}

impl SpawnTemplate {
    /// Derive a non-interactive, read-only task from an admitted role.
    /// No role plugin can opt into automatic approval, interactive stdin,
    /// or the parent's dynamic connectors. Expand patterns against the
    /// finite set of read-only capabilities before consulting the tool pool.
    pub fn from_definition(mut role: AgentDefinition) -> Self {
        role.tools.scope = CapabilityScope::from_builtin(
            READ_ONLY_TOOLS
                .iter()
                .copied()
                .filter(|tool| role.tools.scope.admits_builtin(*tool)),
        );
        role.tools
            .variants
            .retain(|cap, _| role.tools.scope.admits(cap));
        role.unattended = false;
        role.config.allow_model_stdin = false;
        role.admit_mcp.clear();
        Self {
            definition: role,
            tool_policy: SubAgentProfile::EXPLORE.tool_policy,
            reasoning_effort: None,
        }
    }
}

impl From<&SubAgentProfile> for SpawnTemplate {
    fn from(preset: &SubAgentProfile) -> Self {
        let display = match preset.name {
            "explore" => "Explore",
            "debug" => "Debug",
            "skill" => "Skill",
            "title" => "Title",
            other => other,
        };
        let mut role = AgentDefinition::with_identity(
            preset.name,
            AgentIdentity::from_directive(preset.system_prompt),
        )
        .with_display_name(display)
        .with_tools(preset.selection())
        .with_mcp_admission(Vec::new())
        .with_unattended(preset.unattended);
        role.config.allow_model_stdin = preset.allow_model_stdin;
        Self {
            definition: role,
            tool_policy: preset.tool_policy,
            reasoning_effort: preset.reasoning_effort,
        }
    }
}

/// A deterministic set of templates granted by the host. Empty by default.
/// Each dispatch retains its own immutable template across asynchronous work.
#[derive(Clone, Debug, Default)]
pub struct SpawnCatalog {
    templates: BTreeMap<String, Arc<SpawnTemplate>>,
}

impl SpawnCatalog {
    /// Explicitly grant the standard public presets.
    pub fn builtins() -> Self {
        let templates = SubAgentProfile::DISPATCHABLE
            .iter()
            .map(|&preset| (preset.name.to_owned(), Arc::new(preset.into())))
            .collect();
        Self { templates }
    }

    /// Register an admitted role. Reserved names stay reserved even when
    /// a caller has no grant for the corresponding built-in task.
    pub fn insert(&mut self, template: SpawnTemplate) -> Result<(), String> {
        let name = template.definition.name.as_ref();
        if !is_valid_agent_definition_id(name) {
            return Err(format!("invalid spawn role id '{name}'"));
        }
        if SubAgentProfile::find(name).is_some() {
            return Err(format!("reserved spawn role id '{name}'"));
        }
        match self.templates.entry(name.to_owned()) {
            Entry::Vacant(entry) => {
                entry.insert(Arc::new(template));
                Ok(())
            }
            Entry::Occupied(_) => Err(format!("duplicate spawn role id '{name}'")),
        }
    }

    /// Restrict the grant set before exposing the catalog.
    pub fn retain(&mut self, mut admit: impl FnMut(&str) -> bool) {
        self.templates.retain(|name, _| admit(name));
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.templates.keys().map(String::as_str)
    }

    pub fn get(&self, name: &str) -> Option<Arc<SpawnTemplate>> {
        self.templates.get(name).cloned()
    }

    pub fn is_empty(&self) -> bool {
        self.templates.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AgentDefinitionManifest, ResolvedAgentDefinition, ToolSelection};

    fn task(name: &str) -> SpawnTemplate {
        SpawnTemplate::from_definition(AgentDefinition::with_identity(
            name.to_owned(),
            AgentIdentity::from_mission("a scout"),
        ))
    }

    #[test]
    fn dispatch_is_opt_in_and_deterministic() {
        assert!(SpawnCatalog::default().is_empty());
        let mut catalog = SpawnCatalog::builtins();
        assert_eq!(
            catalog.names().collect::<Vec<_>>(),
            ["debug", "explore", "skill"]
        );
        assert!(catalog.get("title").is_none());
        catalog.insert(task("web-scout")).unwrap();
        let granted = catalog.get("web-scout").unwrap();
        catalog.retain(|id| id == "explore");
        assert_eq!(catalog.names().collect::<Vec<_>>(), ["explore"]);
        assert!(catalog.get("web-scout").is_none());
        assert_eq!(granted.definition.name, "web-scout");
        assert_eq!(granted.definition.identity.mission, "a scout");
    }

    #[test]
    fn invalid_reserved_and_duplicate_templates_never_replace_a_grant() {
        let mut catalog = SpawnCatalog::default();
        for name in [
            "",
            "UPPER",
            "a--b",
            "../escape",
            "debug",
            "title",
            "skill",
            "explore",
        ] {
            assert!(catalog.insert(task(name)).is_err());
        }
        assert!(catalog.is_empty());
        catalog.insert(task("scout")).unwrap();
        let original = catalog.get("scout").unwrap();
        assert!(catalog.insert(task("scout")).is_err());
        assert!(Arc::ptr_eq(&original, &catalog.get("scout").unwrap()));
    }

    #[test]
    fn preset_keeps_execution_constraints_and_identity() {
        for &preset in SubAgentProfile::DISPATCHABLE {
            let template = SpawnCatalog::builtins().get(preset.name).unwrap();
            assert_eq!(
                template.definition.identity.preamble(),
                preset.system_prompt
            );
            assert_eq!(template.definition.tools.scope, preset.selection().scope);
            assert_eq!(template.definition.unattended, preset.unattended);
            assert_eq!(
                template.definition.config.allow_model_stdin,
                preset.allow_model_stdin
            );
            assert_eq!(template.reasoning_effort, preset.reasoning_effort);
            assert_eq!(template.tool_policy, preset.tool_policy);
        }
    }

    #[test]
    fn role_plugin_identity_and_denials_survive_task_constraints() {
        let mut manifest = AgentDefinitionManifest {
            id: "web-scout".into(),
            name: "Web Scout".into(),
            ..Default::default()
        };
        manifest.capabilities.tools = vec!["search_*".into(), "fetch".into(), "write_file".into()];
        manifest.permissions.deny = vec!["read_url:internal".into()];
        let plugin = ResolvedAgentDefinition {
            manifest,
            resolved_instructions: Some("Find primary sources.".into()),
            root_dir: "web-scout".into(),
            content_digest: "test".into(),
        };
        let role = AgentDefinition::from_plugin(&plugin);
        assert!(role.tools.scope.admits("write_file"));
        let template = SpawnTemplate::from_definition(role);
        assert_eq!(template.definition.identity, plugin.identity());
        assert_eq!(template.definition.permissions, plugin.manifest.permissions);
        assert_eq!(
            template.definition.tools.scope,
            CapabilityScope::only(["search_text", "search_web", "read_url"]),
        );
    }

    #[test]
    fn plugin_cannot_delegate_command_execution_or_approval() {
        let mut role = AgentDefinition::developer().with_unattended(true);
        role.config.allow_model_stdin = true;
        role.tools = ToolSelection::from_allowlist(["*"]).with_variants(
            [
                ("read".to_owned(), "fast".to_owned()),
                ("execute_command".to_owned(), "terminal".to_owned()),
            ]
            .into(),
        );
        let template = SpawnTemplate::from_definition(role);
        assert!(!template.definition.unattended);
        assert!(!template.definition.config.allow_model_stdin);
        assert!(template.definition.admit_mcp.is_empty());
        assert!(!template.tool_policy.allow_user_interaction);
        assert_eq!(
            template.definition.tools.scope,
            template.tool_policy.scope()
        );
        assert!(!template.definition.tools.scope.admits("execute_command"));
        assert_eq!(template.definition.tools.variants.len(), 1);
        assert_eq!(template.definition.tools.variants["read"], "fast");
    }
}
