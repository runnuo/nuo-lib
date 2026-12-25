//! Local owner review of a new workflow. The server reconstructs the plan on apply.
use super::{
    bundle::{BundleManifest, Operation},
    readiness::WorkflowReadiness,
};
use serde::{Deserialize, Serialize};

impl BundleManifest {
    pub fn setup_trigger(&self) -> Option<&str> {
        self.actions
            .iter()
            .find(|a| self.preset && a.operation == Operation::Trigger)
            .map(|a| a.id.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkflowSetup {
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub values: super::inputs::Values,
    pub digest: String,
    pub schedule: String,
    pub session: String,
    pub prompt: Option<String>,
    pub confirm: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetupReview {
    pub request: WorkflowSetup,
    pub trigger: String,
    pub max_runs: u32,
    pub max_tasks: u32,
    pub max_cost_nano_usd: Option<u64>,
    pub plan: String,
    pub added_grants: Vec<String>,
    pub readiness: WorkflowReadiness,
    pub decision: String,
    pub confirm: Option<String>,
    pub applied: bool,
}
impl SetupReview {
    pub fn lines(&self) -> Vec<String> {
        let mut lines = vec![
            format!(
                "Manual trigger · {} {} EVENT_ID",
                self.request.schedule, self.trigger
            ),
            format!(
                "Limits · {} runs · {} tasks per cycle · {}",
                self.max_runs,
                self.max_tasks,
                self.max_cost_nano_usd.map_or_else(
                    || "no lifetime spending cap".to_owned(),
                    |n| format!("{n} nano-USD lifetime cap")
                )
            ),
            format!("First decision · {} (simulation only)", self.decision),
            format!(
                "New server-wide spawn grants · {}",
                if self.added_grants.is_empty() {
                    "none".into()
                } else {
                    self.added_grants.join(", ")
                }
            ),
        ];
        lines.extend(self.readiness.details());
        if !self.applied && self.confirm.is_none() {
            lines.push("Resolve dependencies and preview again.".into());
        }
        lines.extend(self.plan.lines().map(String::from));
        lines
    }
}
