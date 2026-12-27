//! Runtime tool-admission helpers for [`nuo_protocol::ToolPolicy`] and
//! [`nuo_protocol::SubAgentProfile`].

use std::sync::Arc;

use nuo_protocol::model::Model;
pub use nuo_protocol::subagent::{SubAgentProfile, ToolPolicy};
use nuo_protocol::{SpawnTemplate, ToolSelection};

use crate::Tool;
use crate::tool_registry::ToolSet;

/// Runtime tool-admission methods on [`ToolPolicy`].
pub trait ToolPolicyExt {
    /// Returns `true` if a tool may be handed to a subagent under this policy.
    fn admits(&self, tool: &dyn Tool) -> bool;

    /// The subagent hard rules that are independent of the name whitelist:
    /// recursion, control-flow teardown, and human-blocking tools.
    fn admits_runtime(&self, tool: &dyn Tool) -> bool;
}

impl ToolPolicyExt for ToolPolicy {
    fn admits(&self, tool: &dyn Tool) -> bool {
        self.admits_runtime(tool)
            && self
                .allowed_tools
                .is_none_or(|allowed| allowed.iter().any(|cap| cap.as_str() == tool.name()))
    }

    fn admits_runtime(&self, tool: &dyn Tool) -> bool {
        if tool.spawns_subagent() {
            return false;
        }
        if tool.affects_control_flow() {
            return false;
        }
        if tool.requires_user() && !self.allow_user_interaction {
            return false;
        }
        true
    }
}

/// Resolve tools from any dispatch template, including compiled presets.
pub trait SubAgentProfileExt {
    /// Resolve the pool down to the toolset a spawned subagent on `model` actually gets.
    fn resolve_tools(
        &self,
        toolset: &ToolSet,
        model: &Model,
        model_sel: &ToolSelection,
    ) -> Vec<Arc<dyn Tool>>;
}

impl SubAgentProfileExt for SubAgentProfile {
    fn resolve_tools(
        &self,
        toolset: &ToolSet,
        model: &Model,
        model_sel: &ToolSelection,
    ) -> Vec<Arc<dyn Tool>> {
        SpawnTemplate::from(self).resolve_tools(toolset, model, model_sel)
    }
}

impl SubAgentProfileExt for SpawnTemplate {
    fn resolve_tools(
        &self,
        toolset: &ToolSet,
        model: &Model,
        model_sel: &ToolSelection,
    ) -> Vec<Arc<dyn Tool>> {
        toolset
            .resolve_for(model, &self.definition.tools, model_sel)
            .into_iter()
            .filter(|tool| {
                // Alias lookup supports user-facing tool selection, but a tool
                // cannot obtain a task grant just by advertising a read alias.
                self.definition.tools.scope.admits(tool.name())
                    && (self.tool_policy.admits(tool.as_ref())
                        || (self.definition.delegation.tools.iter().any(|n| n == tool.name())
                            // resolve_for selected the versioned package binding. Require
                            // host admission as well as the tool's read-only contract.
                            && tool.allows_delegated_read()
                            && tool.aliases().is_empty()
                            && tool.risk_profile().is_read_only()
                            && tool.effect_class() == nuo_protocol::EffectClass::None
                            && !tool.requires_user()
                            && !tool.uses_child_admission()
                            && self.tool_policy.admits_runtime(tool.as_ref())))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests;
