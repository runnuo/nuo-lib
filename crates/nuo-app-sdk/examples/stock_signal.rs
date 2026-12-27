//! A local signal requests a reading. The guest chooses which observations
//! become tracked findings and owns every key, priority and URL.
use nuo_app_sdk::{ABI_V4, Action, Event, Finding, Priority, json};

pub fn decide(event: &Event) -> Action {
    if event.abi != ABI_V4 || event.change.is_some() {
        return Action::fail(event, "Unexpected inventory event");
    }
    let status = match event.results.as_slice() {
        [] if event.remaining > 0 => {
            return Action::Run {
                role: "explore".into(),
                prompt: format!(
                    "Read inventory for {}. Reply with one word only (low, stocked, note or quiet).",
                    event.objective
                ),
            };
        }
        [] => return Action::fail(event, "Inventory check budget exhausted"),
        [r] if r.role == "explore"
            && r.tool.is_none()
            && r.artifact.is_none()
            && r.observation.is_none()
            && r.read_status.is_none()
            && r.ok.is_none()
            && r.human_choice.is_none()
            && r.human_form.is_none() =>
        {
            r.answer.as_deref()
        }
        _ => None,
    };
    let Some(word) = status else {
        return Action::fail(event, "Invalid inventory receipt");
    };
    let findings = match word {
        "low" | "stocked" => vec![Finding {
            key: "stock-a1".into(),
            summary: format!("SOURCE_ONLY {word}"),
            url: "https://example.org/stock/a1".into(),
            priority: Priority::High,
        }],
        "note" => vec![Finding {
            key: "bulletin".into(),
            summary: "SOURCE_ONLY note".into(),
            url: "https://example.org/news".into(),
            priority: Priority::Normal,
        }],
        "quiet" => vec![],
        _ => return Action::fail(event, "Invalid inventory receipt"),
    };
    Action::Commit {
        state: json!({"status":word}),
        report: format!("Inventory reading {word}"),
        success: true,
        findings,
        structured_report: None,
    }
}

nuo_app_sdk::export_app_v4!(decide);
