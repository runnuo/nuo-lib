//! Use a matching key only as a reason to recheck locally. No producer
//! text, identifiers, or other keys enter the model prompt.
use nuo_app_sdk::{ABI_V4, Action, Event, json};

fn valid_keys(keys: &[String]) -> bool {
    (1..=12).contains(&keys.len())
        && keys.iter().enumerate().all(|(i, key)| {
            key.len() <= 96
                && key.starts_with(|c: char| c.is_ascii_alphanumeric())
                && key.bytes().all(|b| {
                    b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'-' | b'_')
                })
                && !keys[..i].contains(key)
        })
}

pub fn decide(event: &Event) -> Action {
    let Some(change) = event.change.as_ref().filter(|c| {
        event.abi == ABI_V4 && c.source == "stock-feed" && c.attempt > 0 && valid_keys(&c.keys)
    }) else {
        return Action::fail(event, "Invalid inventory change");
    };
    if !change.keys.iter().any(|key| key == "stock-a1") {
        if !event.results.is_empty() {
            return Action::fail(event, "Unexpected local receipt");
        }
        return Action::Commit {
            state: event.state.clone(),
            report: "No A1 stock change".into(),
            success: true,
            findings: vec![],
            structured_report: None,
        };
    }
    let status = match event.results.as_slice() {
        [] if event.remaining > 0 => {
            return Action::Run {
                role: "explore".into(),
                prompt: format!(
                    "Check local stock for {}. Reply with one word only (ready or hold).",
                    event.objective
                ),
            };
        }
        [] => return Action::fail(event, "Local check budget exhausted"),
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
    let Some(word @ ("ready" | "hold")) = status else {
        return Action::fail(event, "Invalid local stock receipt");
    };
    Action::Commit {
        state: json!({"source_attempt":change.attempt,"status":word}),
        report: format!("Local stock {word}"),
        success: true,
        findings: vec![],
        structured_report: None,
    }
}

nuo_app_sdk::export_app_v4!(decide);
