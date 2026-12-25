//! Owner-only observations. None of these grant permission to run.
use super::PluginAdmission;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ParentCheck {
    Missing,
    NotUserThread,
    Unavailable,
    Saved,
    NoSpawn,
    Hosted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DefaultRoute {
    NoConnection,
    NoModel,
    MissingCredential,
    Unavailable,
    Configured,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "code", rename_all = "snake_case")]
pub enum DependencyIssue {
    AgentPolicy {
        agent: String,
    },
    PlanAgent {
        agent: String,
    },
    SpawnGrant {
        agent: String,
    },
    AgentMissing {
        agent: String,
    },
    AgentAdmission {
        agent: String,
        admission: PluginAdmission,
    },
    AgentOrigin {
        agent: String,
    },
    Workspace {
        agent: String,
    },
    SessionAgent {
        agent: String,
    },
    ToolMissing {
        package: String,
    },
    ToolAdmission {
        package: String,
        admission: PluginAdmission,
    },
    ToolBinding {
        agent: String,
        package: String,
        tool: String,
    },
    SessionTool {
        agent: String,
        tool: String,
    },
    ChangeTrigger,
    SharedAction {
        action: String,
    },
    TaskBudget,
    SpendLimit,
    IncompleteSpend,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkflowReadiness {
    pub parent: ParentCheck,
    pub default_route: DefaultRoute,
    pub issues: Vec<DependencyIssue>,
    pub truncated: bool,
}

impl WorkflowReadiness {
    pub fn needs_attention(&self) -> bool {
        !self.issues.is_empty()
            || self.truncated
            || self.default_route != DefaultRoute::Configured
            || !matches!(self.parent, ParentCheck::Saved | ParentCheck::Hosted)
    }
    pub fn details(&self) -> Vec<String> {
        let parent = match self.parent {
            ParentCheck::Missing => "Parent thread missing. Select a saved user thread.",
            ParentCheck::NotUserThread => "Select a user thread as the parent.",
            ParentCheck::Unavailable => "Parent check unavailable. Refresh the catalog.",
            ParentCheck::Saved => {
                "Parent saved. Open the thread and refresh to check live tools and permissions."
            }
            ParentCheck::NoSpawn => {
                "Parent has no spawn runtime. Review its agent and session configuration."
            }
            ParentCheck::Hosted => "Parent loaded. Agent and tool checks use the current session.",
        };
        let route = match self.default_route {
            DefaultRoute::NoConnection => "Configure a default model connection on the server.",
            DefaultRoute::NoModel => "Select an available model on the default connection.",
            DefaultRoute::MissingCredential => {
                "Check credentials for the default model connection."
            }
            DefaultRoute::Unavailable => {
                "Default model unavailable. Check model access and route settings."
            }
            DefaultRoute::Configured => {
                "Default model configured. Connectivity and quota unchecked."
            }
        };
        let mut lines = vec![parent.to_owned(), route.to_owned()];
        lines.extend(self.issues.iter().map(DependencyIssue::guidance));
        if self.truncated {
            lines.push("More findings omitted. Resolve these and refresh.".into());
        }
        lines
    }
}

impl DependencyIssue {
    fn guidance(&self) -> String {
        use DependencyIssue::*;
        match self {
            AgentPolicy { agent } => {
                format!("Use a read-only, non-interactive agent in place of {agent}.")
            }
            PlanAgent { agent } => format!("Check the primary agent and delegates for {agent}."),
            SpawnGrant { agent } => format!("Review the collaboration.spawn grant for {agent}."),
            AgentMissing { agent } => format!("Install or repair agent {agent}."),
            AgentAdmission { agent, admission } => {
                format!("Review agent {agent} admission ({}).", admission.as_str())
            }
            AgentOrigin { agent } => {
                format!("Reactivate {agent} from the pinned extension revision.")
            }
            Workspace { agent } => format!("Check the parent workspace required by {agent}."),
            SessionAgent { agent } => {
                format!("Refresh the parent session to load the current {agent} definition.")
            }
            ToolMissing { package } => format!("Install or repair tool package {package}."),
            ToolAdmission { package, admission } => format!(
                "Review tool package {package} admission ({}).",
                admission.as_str()
            ),
            ToolBinding {
                agent,
                package,
                tool,
            } => format!("Check the {package} version and its {tool} export required by {agent}."),
            SessionTool { agent, tool } => format!(
                "{tool} unavailable to {agent}. Check tool settings, model support and parent permissions."
            ),
            ChangeTrigger => "Choose a workflow that accepts upstream changes.".into(),
            SharedAction { action } => {
                format!("Remove undeclared action {action} from remote_actions.")
            }
            TaskBudget => "Increase max_tasks to cover the declared orchestration steps.".into(),
            SpendLimit => "Lifetime cost limit reached. Review the schedule budget.".into(),
            IncompleteSpend => {
                "Incomplete accounting blocks budgeted tasks. Check pricing and charges.".into()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn saved_parent_is_not_a_live_tool_check() {
        let mut result = WorkflowReadiness {
            parent: ParentCheck::Saved,
            default_route: DefaultRoute::Configured,
            issues: vec![],
            truncated: false,
        };
        assert!(result.details()[0].contains("Open the thread"));
        result.default_route = DefaultRoute::MissingCredential;
        assert!(result.needs_attention());
        result.issues.push(DependencyIssue::SessionTool {
            agent: "reader".into(),
            tool: "read_url".into(),
        });
        let json = serde_json::to_value(&result).unwrap();
        assert_eq!(json["issues"][0]["code"], "session_tool");
        assert_eq!(
            serde_json::from_value::<WorkflowReadiness>(json).unwrap(),
            result
        );
    }
}
