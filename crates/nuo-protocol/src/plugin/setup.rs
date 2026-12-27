//! Local owner review of a new workflow. The server reconstructs the plan on apply.
use super::management::valid_review_id;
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
    /// Expiry of the one-use owner approval, when supplied by the host.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirm_expires_at: Option<jiff::Timestamp>,
    /// Optional for compatibility with owner reviews from older servers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub execution: Option<super::execution::WorkflowExecution>,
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
// Earlier servers used the same hex format as management reviews. Current
// approvals are journal IDs, serialized in canonical UUID form.
fn valid_approval(token: &str) -> bool {
    valid_review_id(token)
        || uuid::Uuid::parse_str(token).is_ok_and(|id| !id.is_nil() && id.to_string() == token)
}

impl SetupReview {
    /// A preview can authorize an apply request only while it is still live.
    /// The server independently verifies the journal entry and current plan.
    pub fn can_apply_at(&self, now: jiff::Timestamp) -> bool {
        !self.applied
            && self.request.confirm.is_none()
            && valid_review_id(&self.request.digest)
            && self.readiness.permits_setup()
            && self.confirm.as_deref().is_some_and(|token| {
                valid_approval(token)
                    && self
                        .confirm_expires_at
                        .map_or_else(|| valid_review_id(token), |end| now < end)
            })
    }

    /// Check the full request and phase before showing an approval or acting
    /// on an acknowledgement. Hosts never echo the submitted token.
    pub fn matches_reply_at(&self, request: &WorkflowSetup, now: jiff::Timestamp) -> bool {
        let mut expected = request.clone();
        let submitted = expected.confirm.take();
        if self.request != expected || !valid_review_id(&self.request.digest) {
            return false;
        }
        match submitted {
            Some(token) => {
                valid_approval(&token)
                    && self.applied
                    && self.confirm.is_none()
                    && self.confirm_expires_at.is_none()
                    && self.readiness.permits_setup()
            }
            None if self.confirm.is_some() => self.can_apply_at(now),
            None => !self.applied && self.confirm_expires_at.is_none(),
        }
    }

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
        if let Some(deadline) = self.confirm_expires_at {
            lines.push(format!("Approval expires {deadline}"));
        }
        lines.extend(self.readiness.details());
        if !self.applied && self.confirm.is_none() {
            lines.push("Resolve dependencies and preview again.".into());
        }
        lines.extend(self.plan.lines().map(String::from));
        lines
    }
}

#[cfg(test)]
mod tests {
    use super::super::readiness::{DefaultRoute, DependencyIssue, ParentCheck};
    use super::*;
    use serde_json::json;

    fn preview() -> SetupReview {
        serde_json::from_value(json!({
            "request":{"digest":"a".repeat(64), "schedule":"draft", "session":"s"},
            "trigger":"run", "max_runs":1, "max_tasks":1, "plan":"draft",
            "added_grants":["explore"], "decision":"task", "applied":false,
            "confirm":"00000000-0000-4000-8000-000000000001",
            "confirm_expires_at":"2026-12-01T00:05:00Z",
            "readiness":{"parent":"saved","default_route":"configured","issues":[],"truncated":false}
        })).unwrap()
    }

    #[test]
    fn setup_approval_binds_inputs_deadline_and_reply_phase() {
        let mut review = preview();
        let now = "2026-12-01T00:00:00Z".parse().unwrap();
        let request = review.request.clone();
        assert!(review.matches_reply_at(&request, now));
        let expires = review.confirm_expires_at.unwrap();
        assert!(!review.matches_reply_at(&request, expires));
        let mut edited = request.clone();
        edited
            .values
            .insert("plan.human_wait_secs".into(), "15".into());
        assert!(!review.matches_reply_at(&edited, now));
        let mut apply = request.clone();
        apply.confirm = review.confirm.clone();
        assert!(!review.matches_reply_at(&apply, now));
        review.confirm_expires_at = None;
        assert!(!review.can_apply_at(now));
        review.confirm = Some("b".repeat(64));
        assert!(review.matches_reply_at(&request, now));
        review.applied = true;
        assert!(!review.matches_reply_at(&apply, now));
        review.confirm = None;
        assert!(!review.matches_reply_at(&request, now));
        assert!(review.matches_reply_at(&apply, expires));
        review.request.confirm = apply.confirm.clone();
        assert!(!review.matches_reply_at(&apply, now));
    }

    #[test]
    fn setup_token_never_overrides_incomplete_readiness() {
        let now = jiff::Timestamp::UNIX_EPOCH;
        let review = preview();
        for parent in [
            ParentCheck::Missing,
            ParentCheck::NoSpawn,
            ParentCheck::NotUserThread,
            ParentCheck::Unavailable,
        ] {
            let mut blocked = review.clone();
            blocked.readiness.parent = parent;
            assert!(!blocked.can_apply_at(now));
        }
        let mut blocked = review.clone();
        blocked.readiness.truncated = true;
        assert!(!blocked.can_apply_at(now));
        let mut blocked = review.clone();
        blocked.readiness.default_route = DefaultRoute::MissingCredential;
        assert!(!blocked.can_apply_at(now));
        let mut pending = review.clone();
        pending
            .readiness
            .issues
            .push(DependencyIssue::SessionAgent {
                agent: "explore".into(),
            });
        assert!(pending.can_apply_at(now));
        for state in [
            json!({"state":"pending"}),
            json!({"state":"missing","package":"reader"}),
        ] {
            let mut blocked = review.clone();
            blocked.readiness.issues.push(
                serde_json::from_value(json!({
                    "code":"session_tool","agent":"explore","tool":"read","delegation":state
                }))
                .unwrap(),
            );
            assert!(!blocked.matches_reply_at(&review.request, now));
            blocked.confirm = None;
            blocked.confirm_expires_at = None;
            assert!(blocked.matches_reply_at(&review.request, now));
            assert!(!blocked.can_apply_at(now));
        }
    }
}
