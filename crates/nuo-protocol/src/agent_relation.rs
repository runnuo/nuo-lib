//! An instance's position in the delegation tree is derived from execution policy.
//! The same definition can be used at either depth.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentRelation {
    /// Root agent: full cognitive loop, intent driver, conversation & tool authority.
    Root,
    /// Subagent: mission-scoped worker, isolated/sandboxed, single-task lifecycle.
    #[serde(rename = "subagent", alias = "delegated")]
    Delegated,
}

impl AgentRelation {
    pub const ALL: &'static [AgentRelation] = &[AgentRelation::Root, AgentRelation::Delegated];

    pub fn is_root(self) -> bool {
        matches!(self, Self::Root)
    }

    pub fn is_subagent(self) -> bool {
        matches!(self, Self::Delegated)
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Root => "root",
            Self::Delegated => "subagent",
        }
    }
}

impl std::fmt::Display for AgentRelation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agent_relation_serde() {
        for kind in AgentRelation::ALL {
            let s = serde_json::to_string(kind).unwrap();
            let back: AgentRelation = serde_json::from_str(&s).unwrap();
            assert_eq!(back, *kind);
        }
    }
}
