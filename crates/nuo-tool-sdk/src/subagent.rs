//! Runtime tool-admission helpers for [`nuo_protocol::ToolPolicy`] and
//! [`nuo_protocol::SubAgentProfile`].

use std::sync::Arc;

use nuo_protocol::ToolSelection;
use nuo_protocol::model::Model;
pub use nuo_protocol::subagent::{SubAgentProfile, ToolPolicy};

use crate::Tool;
use crate::tool_registry::{CapabilityScopeExt, ToolSet};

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
        self.admits_runtime(tool) && self.scope().admits_tool(tool)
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

/// Runtime toolset resolution on [`SubAgentProfile`].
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
        toolset
            .resolve_for(model, &self.selection(), model_sel)
            .into_iter()
            .filter(|tool| self.tool_policy.admits_runtime(tool.as_ref()))
            .collect()
    }
}

#[cfg(test)]
mod tests;
