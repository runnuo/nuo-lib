//! ABI 4 workflow consuming the stock_reader example. The structured field
//! is ordinary untrusted input. Check its provenance, shape and domain.
use nuo_app_sdk::{Action, Artifact, Event, json};

const ROLE: &str = "auditor";
const TOOL: &str = "lookup_stock";

pub fn decide(event: &Event) -> Action {
    let Some(receipt) = event.results.first() else {
        return Action::Tool {
            role: ROLE.into(),
            tool: TOOL.into(),
            arguments: json!({"sku":"A1"}),
        };
    };
    if receipt.role != ROLE || receipt.tool.as_deref() != Some(TOOL) || receipt.ok != Some(true) {
        return Action::fail(event, "Stock lookup unavailable");
    }
    let Some(count) = receipt
        .artifact
        .as_ref()
        .and_then(Artifact::as_json)
        .and_then(|value| value["available"].as_u64())
    else {
        return Action::fail(event, "Missing or invalid quantity");
    };
    Action::Commit {
        success: true,
        report: format!("A1 has {count} units available"),
        state: json!({"units":count}),
        findings: vec![],
        structured_report: None,
    }
}

nuo_app_sdk::export_app_v4!(decide);
