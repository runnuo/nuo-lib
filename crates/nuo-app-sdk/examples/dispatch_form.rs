//! Collect a dispatch request in workflow state without sending an order.
use nuo_app_sdk::{ABI_V4, Action, Event, FormField, json, valid_form_values};

fn fields() -> Vec<FormField> {
    vec![
        FormField::Text {
            key: "team".into(),
            label: "Team".into(),
            max_bytes: 64,
        },
        FormField::Integer {
            key: "units".into(),
            label: "Units".into(),
            min: 1,
            max: 100,
        },
        FormField::Choice {
            key: "priority".into(),
            label: "Priority".into(),
            options: vec!["Normal".into(), "Urgent".into()],
        },
    ]
}

pub fn decide(event: &Event) -> Action {
    let fields = fields();
    let values = match event.results.as_slice() {
        [] => {
            return Action::AwaitForm {
                header: Some("Dispatch request".into()),
                prompt: "Enter dispatch details for the shared report.".into(),
                fields,
            };
        }
        [receipt] if event.abi == ABI_V4 && receipt.valid_for_abi(event.abi) => {
            receipt.human_form.as_ref()
        }
        _ => None,
    };
    let Some(values) = values.filter(|values| valid_form_values(&fields, values)) else {
        return Action::fail(event, "Missing or invalid dispatch form");
    };
    let team = &values["team"];
    let priority = &values["priority"];
    let Ok(units) = values["units"].parse::<i64>() else {
        return Action::fail(event, "Missing or invalid dispatch form");
    };
    let unit = if units == 1 { "unit" } else { "units" };
    Action::Commit {
        state: json!({"team":team, "units":units, "priority":priority}),
        report: format!("Dispatch {units} {unit} to {team} ({priority})"),
        success: true,
        findings: vec![],
        structured_report: None,
    }
}

nuo_app_sdk::export_app_v4!(decide);
