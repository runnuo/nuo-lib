//! An owner decides whether to keep a draft in this workflow's state.
//! No choice grants authority to publish the draft or call another tool.
use nuo_app_sdk::{Action, Event, HumanOption, json};

const ROLE: &str = "explore";
const KEEP: &str = "Keep";
const DISCARD: &str = "Discard";

pub fn decide(event: &Event) -> Action {
    let Some((author, replies)) = event.results.split_first() else {
        return Action::Run {
            role: ROLE.into(),
            prompt: format!("Draft one short sentence about {}", event.objective),
        };
    };
    let Some(draft) = author.answer.as_deref().filter(|s| !s.trim().is_empty()) else {
        return Action::fail(event, "No draft produced");
    };
    if author.role != ROLE || author.tool.is_some() || author.human_choice.is_some() {
        return Action::fail(event, "Unexpected draft source");
    }
    // Quote the untrusted text, including any embedded line breaks. The
    // reviewer must see the complete draft before choosing whether to keep it.
    let prompt = format!("Keep this draft in workflow state?\n{}", json!(draft));
    if prompt.len() > 1024 {
        return Action::fail(event, "Draft too long for review");
    }
    let choice = match replies {
        [] => {
            return Action::AwaitHuman {
                header: Some("Draft review".into()),
                prompt,
                options: [KEEP, DISCARD]
                    .into_iter()
                    .map(|label| HumanOption {
                        label: label.into(),
                        description: None,
                    })
                    .collect(),
            };
        }
        [reply] if reply.role == "human" && reply.ok == Some(true) && reply.tool.is_none() => {
            reply.human_choice.as_deref()
        }
        _ => None,
    };
    let (report, state) = match choice {
        Some(KEEP) => ("Draft retained", json!({"draft": draft})),
        Some(DISCARD) => ("Draft discarded", event.state.clone()),
        _ => return Action::fail(event, "Missing or invalid review decision"),
    };
    Action::Commit {
        success: true,
        report: report.into(),
        state,
        findings: vec![],
        structured_report: None,
    }
}

nuo_app_sdk::export_app_v4!(decide);
