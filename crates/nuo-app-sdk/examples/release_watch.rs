//! Reconstruct each step from the host's saved receipts. The owner first
//! decides whether to run an independent check and then whether to keep both.
use nuo_app_sdk::{ABI_V4, Action, Event, HumanOption, Receipt, Value, json};

fn check(event: &Event, step: &str) -> Action {
    if event.remaining == 0 {
        return Action::fail(event, "Release check budget exhausted");
    }
    Action::Run {
        role: "explore".into(),
        prompt: format!(
            "{step} check for {}. Reply with one word only (green, amber or red).",
            event.objective
        ),
    }
}

fn review(header: &str, prompt: String, labels: [&str; 2]) -> Action {
    Action::AwaitHuman {
        header: Some(header.into()),
        prompt,
        options: labels
            .into_iter()
            .map(|label| HumanOption {
                label: label.into(),
                description: None,
            })
            .collect(),
    }
}

fn finish(report: &str, state: Value) -> Action {
    Action::Commit {
        state,
        success: true,
        report: report.into(),
        findings: vec![],
        structured_report: None,
    }
}

fn status(receipt: &Receipt) -> Option<&str> {
    if receipt.role != "explore" || receipt.ok.is_some() || receipt.human_choice.is_some() {
        return None;
    }
    receipt
        .answer
        .as_deref()
        .filter(|s| matches!(*s, "green" | "amber" | "red"))
}

fn choice(receipt: &Receipt) -> Option<&str> {
    if receipt.role != "human" || receipt.ok != Some(true) || receipt.answer.is_some() {
        return None;
    }
    receipt.human_choice.as_deref()
}

pub fn decide(event: &Event) -> Action {
    let invalid = || Action::fail(event, "Invalid release check history");
    if event.abi != ABI_V4
        || event.results.iter().any(|r| {
            r.tool.is_some()
                || r.artifact.is_some()
                || r.human_form.is_some()
                || r.observation.is_some()
                || r.read_status.is_some()
        })
    {
        return invalid();
    }
    let Some((first, rest)) = event.results.split_first() else {
        return check(event, "Baseline");
    };
    let Some(baseline) = status(first) else {
        return invalid();
    };
    let Some((decision, rest)) = rest.split_first() else {
        return review(
            "Baseline review",
            format!("Baseline was {baseline}. Run a follow-up check?"),
            ["Recheck", "Stop"],
        );
    };
    match choice(decision) {
        Some("Stop") if rest.is_empty() => return finish("Follow-up skipped", event.state.clone()),
        Some("Recheck") => {}
        _ => return invalid(),
    }
    let Some((second, rest)) = rest.split_first() else {
        return check(event, "Follow-up");
    };
    let Some(follow_up) = status(second) else {
        return invalid();
    };
    match rest {
        [] => review(
            "Final review",
            format!("Baseline was {baseline}. Follow-up was {follow_up}. Keep both results?"),
            ["Keep", "Discard"],
        ),
        [reply] => match choice(reply) {
            Some("Keep") => finish(
                "Release checks retained",
                json!({"baseline":baseline,"follow_up":follow_up}),
            ),
            Some("Discard") => finish("Release checks discarded", event.state.clone()),
            _ => invalid(),
        },
        _ => invalid(),
    }
}

nuo_app_sdk::export_app_v4!(decide);
