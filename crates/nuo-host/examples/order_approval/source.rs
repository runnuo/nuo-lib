//! Reconstruct the request from local owner views. Never parse the report
//! prose or accept a guest-supplied destination, actor, price or operation.
use super::*;
use nuo_protocol::plugin::{
    management::ChangeReview,
    runtime::{WorkflowOutcome, WorkflowState},
};
use serde::de::DeserializeOwned;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Order {
    pub reference: String,
    pub sku: String,
    pub units: u32,
}

impl Order {
    pub fn validate(&self) -> Result<()> {
        if self
            .reference
            .strip_prefix("PO-")
            .is_some_and(|digits| digits.len() == 6 && digits.bytes().all(|b| b.is_ascii_digit()))
            && matches!(self.sku.as_str(), "A1" | "B2")
            && (1..=100).contains(&self.units)
        {
            return Ok(());
        }
        Err("invalid order".into())
    }
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Draft {
    pub plan: String,
    pub session: String,
    pub revision: String,
    pub attempt: u64,
    pub finished: Timestamp,
    pub order: Order,
}

fn read_owner<T: DeserializeOwned>(env: &str, bin: &str, args: &[&str]) -> Result<T> {
    let mut cmd = Command::new(std::env::var_os(env).unwrap_or_else(|| bin.into()));
    read_reply(cmd.args(args), None, 1024 * 1024)
        .map_err(|err| format!("{bin} could not read the local order plan: {err}").into())
}

pub fn current(plan: &str, pin: &str) -> Result<(Draft, String)> {
    if plan.is_empty()
        || plan.starts_with('-')
        || plan.len() > 64
        || !plan
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        || pin.len() != 64
        || !pin
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    {
        return Err("expected a plan name and the installed workflow digest".into());
    }
    let row: Value = read_owner(
        "NUO_ORDER_SERVER",
        "nuo-server",
        &["schedule", "show", plan],
    )?;
    let app = &row["app"];
    let last = &row["history"][0];
    if row["id"] != plan
        || row["state"] != "finished"
        || row["role"] != "explore"
        || row["last_outcome"] != "succeeded"
        || !row["active"].is_null()
        || row["max_runs"] != 1
        || row["attempts"] != 1
        || last["attempt"]["number"] != 1
        || last["outcome"] != "succeeded"
        || app["id"] != "order-draft"
        || app["revision"] != pin
        || app["state_version"] != 1
        || app["incomplete"] != false
        || !app["pending"].is_null()
        || !app["wait"].is_null()
    {
        return Err("expected a completed single-run draft at the reviewed revision".into());
    }
    let order: Order = serde_json::from_value(app["state"].clone())?;
    order.validate()?;
    let finished = serde_json::from_value(last["finished"].clone())?;
    let session = row["session"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or("missing draft session")?;
    // The latest checkpoint can still belong to an older revision after
    // a compatible plan upgrade. Check the live pin and installed package.
    let review: ChangeReview = read_owner(
        "NUO_ORDER_CLI",
        "nuo",
        &["action", "--manage", plan, "--json"],
    )?;
    if review.request.schedule != plan
        || review.digest != pin
        || !review
            .execution
            .is_some_and(|e| e.abi == 4 && e.strategy.is_wasm())
        || review.wait.is_some()
        || review.runtime.state != WorkflowState::Finished
        || review.runtime.attempts != 1
        || review.runtime.last_finished != Some(finished)
        || review.runtime.last_outcome != Some(WorkflowOutcome::Succeeded)
    {
        return Err("the current plan or installed revision no longer matches the draft".into());
    }
    Ok((
        Draft {
            plan: plan.into(),
            session: session.into(),
            revision: pin.into(),
            attempt: 1,
            finished,
            order,
        },
        review.current,
    ))
}
