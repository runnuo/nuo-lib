//! Owner-only observations. None of these grant permission to run.
use super::PluginAdmission;
use crate::spawn::DelegatedToolGrant;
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
        /// Distinguish policy changes from effective parent limits. Earlier
        /// clients still understand the session_tool issue and its two IDs.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        delegation: Option<DelegationIssue>,
    },
    ChangeTrigger,
    SharedAction {
        action: String,
    },
    TaskBudget,
    SpendLimit,
    IncompleteSpend,
}

/// Configuration changes are asynchronous. Never describe a pending
/// revocation as already applied to a loaded session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "state")]
pub enum DelegationIssue {
    Pending,
    Missing { package: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkflowReadiness {
    pub parent: ParentCheck,
    pub default_route: DefaultRoute,
    pub issues: Vec<DependencyIssue>,
    pub truncated: bool,
}

impl WorkflowReadiness {
    /// Setup may grant agents that are not loaded yet. A delegated tool
    /// grant, however, must already be settled before issuing an approval.
    pub fn permits_setup(&self) -> bool {
        matches!(self.parent, ParentCheck::Hosted | ParentCheck::Saved)
            && self.default_route == DefaultRoute::Configured
            && !self.truncated
            && self.issues.iter().all(|issue| {
                matches!(
                    issue,
                    DependencyIssue::SessionAgent { .. }
                        | DependencyIssue::SessionTool {
                            delegation: None,
                            ..
                        }
                )
            })
    }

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
    /// This is an observation of a requested binding, never an authorization.
    /// A missing owner grant can be diagnosed even for a dormant parent.
    /// With no live snapshot, a configured grant alone cannot prove availability.
    pub fn delegated_tool(
        agent: &crate::agent_manifest::AgentDefinitionManifest,
        package: &str,
        tool: &str,
        configured: &[DelegatedToolGrant],
        active: &[DelegatedToolGrant],
        session: Option<&crate::SpawnTemplate>,
        available: Option<&[String]>,
    ) -> Option<Self> {
        let requested = agent.delegation.tools.iter().any(|t| t == tool);
        let authorized = |grants: &[DelegatedToolGrant]| {
            grants.iter().any(|g| g.matches(&agent.id, package, tool))
        };
        let expected = authorized(configured);
        let delegation = if !requested {
            None
        } else if expected != authorized(active)
            || session.is_some_and(|s| s.definition.tools.scope.admits(tool) != expected)
        {
            Some(DelegationIssue::Pending)
        } else if !expected {
            Some(DelegationIssue::Missing {
                package: package.to_owned(),
            })
        } else {
            None
        };
        let absent = available.is_some_and(|tools| !tools.iter().any(|name| name == tool));
        (delegation.is_some() || absent).then(|| Self::SessionTool {
            agent: agent.id.clone(),
            tool: tool.to_owned(),
            delegation,
        })
    }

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
            } => format!(
                "Check the {package} version, {tool} export and delegation permissions required by {agent}."
            ),
            SessionTool {
                agent,
                tool,
                delegation: Some(DelegationIssue::Pending),
            } => format!(
                "Delegated tool grant for {agent}/{tool} is changing. Refresh to confirm the effective policy."
            ),
            SessionTool {
                agent,
                tool,
                delegation: Some(DelegationIssue::Missing { package }),
            } => format!(
                "Missing delegated tool grant {agent}/{package}/{tool}. Review collaboration.delegated_tools."
            ),
            SessionTool { agent, tool, .. } => format!(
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
    fn missing_grants_are_distinct_from_live_parent_restrictions() {
        use crate::agent_manifest::{AgentDefinitionManifest, AgentDelegation};
        let agent = AgentDefinitionManifest {
            id: "reader".into(),
            delegation: AgentDelegation {
                tools: vec!["lookup".into()],
            },
            ..Default::default()
        };
        let inspect = |grants: &[crate::spawn::DelegatedToolGrant], live: Option<&[String]>| {
            DependencyIssue::delegated_tool(&agent, "db", "lookup", grants, grants, None, live)
        };
        let wrong = ["reader/other/lookup".to_string().try_into().unwrap()];
        assert!(
            inspect(&wrong, None)
                .unwrap()
                .guidance()
                .contains("reader/db/lookup")
        );
        let grants = ["reader/db/lookup".to_string().try_into().unwrap()];
        for (configured, active) in [(&grants, &wrong), (&wrong, &grants)] {
            assert!(matches!(
                DependencyIssue::delegated_tool(
                    &agent, "db", "lookup", configured, active, None, None
                ),
                Some(DependencyIssue::SessionTool {
                    delegation: Some(DelegationIssue::Pending),
                    ..
                })
            ));
        }
        assert!(inspect(&grants, None).is_none());
        assert!(
            inspect(&grants, Some(&[]))
                .unwrap()
                .guidance()
                .contains("parent permissions")
        );
        assert!(inspect(&grants, Some(&["lookup".into()])).is_none());
    }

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
            delegation: None,
        });
        let json = serde_json::to_value(&result).unwrap();
        assert_eq!(
            json["issues"][0],
            serde_json::json!({
                "code":"session_tool", "agent":"reader", "tool":"read_url"
            })
        );
        assert_eq!(
            serde_json::from_value::<WorkflowReadiness>(json).unwrap(),
            result
        );
    }
}
