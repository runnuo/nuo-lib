//! Collect a draft for an independent, host-approved order submission.
use nuo_app_sdk::{ABI_V4, Action, Event, FormField, json, valid_form_values};

fn fields() -> Vec<FormField> {
    vec![
        FormField::Text {
            key: "reference".into(),
            label: "Order reference (PO- and six digits)".into(),
            max_bytes: 9,
        },
        FormField::Choice {
            key: "sku".into(),
            label: "SKU".into(),
            options: vec!["A1".into(), "B2".into()],
        },
        FormField::Integer {
            key: "units".into(),
            label: "Units".into(),
            min: 1,
            max: 100,
        },
    ]
}

pub fn decide(event: &Event) -> Action {
    let reject = || Action::fail(event, "Invalid order draft. No order placed.");
    if event.abi != ABI_V4 {
        return reject();
    }
    let fields = fields();
    let values = match event.results.as_slice() {
        [] => {
            return Action::AwaitForm {
                header: Some("Order draft".into()),
                prompt: "Save a draft for separate approval. No order will be placed.".into(),
                fields,
            };
        }
        [receipt] if receipt.valid_for_abi(event.abi) => receipt.human_form.as_ref(),
        _ => None,
    };
    let Some(values) = values.filter(|values| valid_form_values(&fields, values)) else {
        return reject();
    };
    let reference = &values["reference"];
    if !reference
        .strip_prefix("PO-")
        .is_some_and(|digits| digits.len() == 6 && digits.bytes().all(|b| b.is_ascii_digit()))
    {
        return reject();
    }
    let sku = &values["sku"];
    let Ok(units) = values["units"].parse::<u32>() else {
        return reject();
    };
    let noun = if units == 1 { "unit" } else { "units" };
    Action::Commit {
        state: json!({"reference":reference, "sku":sku, "units":units}),
        report: format!("Draft {reference} for {units} {noun} of {sku}. No order placed."),
        success: true,
        findings: vec![],
        structured_report: None,
    }
}

nuo_app_sdk::export_app_v4!(decide);
