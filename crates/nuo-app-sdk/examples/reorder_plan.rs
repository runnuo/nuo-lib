//! Read the stock count, check an exact replenishment proposal and obtain
//! an independent review. No action places an order.
use nuo_app_sdk::{Action, Event, Receipt, Value, json};

const MAX_UNITS: u64 = 1_000_000;
const COUNTER: &str = "counter";
const LOOKUP: &str = "lookup_stock";

fn target(settings: &Value) -> Option<u64> {
    match settings {
        Value::Null => Some(20),
        Value::Object(fields) if fields.is_empty() => Some(20),
        Value::Object(fields) if fields.len() == 1 => fields
            .get("target")?
            .as_u64()
            .filter(|n| (1..=MAX_UNITS).contains(n)),
        _ => None,
    }
}

fn stock(receipt: &Receipt) -> Option<u64> {
    if receipt.role != COUNTER
        || receipt.tool.as_deref() != Some(LOOKUP)
        || receipt.ok != Some(true)
        || !receipt.valid_for_abi(nuo_app_sdk::ABI_V4)
    {
        return None;
    }
    let fields = receipt.artifact.as_ref()?.as_json()?.as_object()?;
    if fields.len() != 1 {
        return None;
    }
    fields
        .get("available")?
        .as_u64()
        .filter(|n| *n <= MAX_UNITS)
}

fn replied(receipt: &Receipt, role: &str, expected: &str) -> bool {
    receipt.role == role
        && receipt.tool.is_none()
        && receipt.ok.is_none()
        && receipt.artifact.is_none()
        && receipt.human_choice.is_none()
        && receipt.human_form.is_none()
        && receipt.answer.as_deref() == Some(expected)
}

pub fn decide(event: &Event) -> Action {
    let Some(target) = target(&event.settings) else {
        return Action::fail(event, "Invalid reorder settings");
    };
    let Some((lookup, replies)) = event.results.split_first() else {
        return Action::Tool {
            role: COUNTER.into(),
            tool: LOOKUP.into(),
            arguments: json!({"sku":"A1"}),
        };
    };
    let Some(available) = stock(lookup) else {
        return Action::fail(event, "Stock lookup unavailable");
    };

    // Recompute the only permitted quantity from the host receipt every
    // time. No tool display text or model-supplied text enters a prompt.
    let reorder = target.saturating_sub(available);
    let proposal = format!("reorder {reorder}");
    let report = match (reorder, replies) {
        (0, []) => "A1: no reorder needed".into(),
        (0, _) | (_, [_, _, _, ..]) => return Action::fail(event, "Unexpected reorder receipts"),
        (_, [plan, ..]) if !replied(plan, "planner", &proposal) => {
            return Action::fail(event, "Invalid reorder proposal");
        }
        (_, [_, review]) => {
            if !replied(review, "reviewer", "approved") {
                return Action::fail(event, "Reorder not approved");
            }
            format!("A1: {proposal} units")
        }
        (_, _) if event.remaining == 0 => {
            return Action::fail(event, "Reorder task budget exhausted");
        }
        (_, []) => {
            return Action::Run {
                role: "planner".into(),
                prompt: format!("A1 available={available} target={target}. Propose the shortfall."),
            };
        }
        (_, [_]) => {
            return Action::Run {
                role: "reviewer".into(),
                prompt: format!("A1 available={available} target={target}. Check: {proposal}"),
            };
        }
    };
    Action::Commit {
        state: json!({"available":available, "target":target, "reorder":reorder}),
        report,
        success: true,
        findings: vec![],
        structured_report: None,
    }
}

nuo_app_sdk::export_app_v4!(decide);
