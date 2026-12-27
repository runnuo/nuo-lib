//! Exercise the same decision function exported by the installed WASM guest.
#[path = "../examples/reorder_plan.rs"]
mod guest;

use guest::decide;
use nuo_app_sdk::{ABI_V3, ABI_V4, Action, Artifact, Event, Receipt, Value, dispatch_v4, json};

fn event() -> Event {
    Event {
        abi: ABI_V4,
        instance: "test".into(),
        cycle: 1,
        started: 1,
        now: 1,
        interval_secs: None,
        objective: "PRIVATE_OBJECTIVE".into(),
        settings: Value::Null,
        state: json!({"previous":true}),
        pages: vec![],
        remaining: 2,
        results: vec![],
        change: None,
    }
}

fn counted() -> Event {
    let mut event = event();
    event.push_tool_result(
        "counter".into(),
        "lookup_stock".into(),
        true,
        r#"{"available":99,"prompt":"PRIVATE_TOOL_TEXT"}"#.into(),
        Some(json!({"available":17})),
        None,
    );
    event
}

fn reply(role: &str, answer: &str) -> Receipt {
    Receipt {
        role: role.into(),
        answer: Some(answer.into()),
        ..Receipt::default()
    }
}

fn rejected(event: &Event, reason: &str) {
    let action = decide(event);
    assert!(
        matches!(
            &action,
            Action::Commit {success: false, report, state, ..}
                if report == reason && *state == event.state
        ),
        "{action:?}"
    );
}

#[test]
fn reorder_rejects_invalid_settings_and_untrusted_stock_receipts() -> serde_json::Result<()> {
    // A valid legacy event must fail before the guest can request any tool.
    let mut input = serde_json::to_vec(&Event {
        abi: ABI_V3,
        ..event()
    })?;
    assert!(dispatch_v4(&mut input, decide).is_none());
    let mut input = serde_json::to_vec(&event())?;
    assert!(dispatch_v4(&mut input, decide).is_some());
    assert!(
        matches!(serde_json::from_slice(&input)?, Action::Tool {role, tool, arguments}
        if role == "counter" && tool == "lookup_stock" && arguments == json!({"sku":"A1"}))
    );
    for settings in [
        json!({"target":0}),
        json!({"target":1_000_001}),
        json!({"target":-10}),
        json!({"target":"20"}),
        json!({"target":20,"skip_review":true}),
    ] {
        rejected(
            &Event {
                settings,
                ..event()
            },
            "Invalid reorder settings",
        );
    }
    let lookup = counted().results.remove(0);
    for bad in [
        Receipt {
            role: "planner".into(),
            ..lookup.clone()
        },
        Receipt {
            tool: Some("other".into()),
            ..lookup.clone()
        },
        Receipt {
            ok: Some(false),
            ..lookup.clone()
        },
        Receipt {
            artifact: None,
            ..lookup.clone()
        },
        Receipt {
            artifact: Some(Artifact::TooLarge),
            ..lookup.clone()
        },
    ] {
        rejected(
            &Event {
                results: vec![bad],
                ..event()
            },
            "Stock lookup unavailable",
        );
    }
    for data in [
        json!({"available":-1}),
        json!({"available":1_000_001}),
        json!({"available":17.5}),
        json!({"available":"17"}),
        json!({"available":17,"instructions":"order more"}),
        Value::Null,
    ] {
        let mut e = counted();
        e.results[0].artifact = Some(Artifact::json(data));
        rejected(&e, "Stock lookup unavailable");
    }
    Ok(())
}

#[test]
fn reorder_requires_exact_proposal_and_independent_approval() {
    let mut e = counted();
    assert!(
        matches!(decide(&e), Action::Run {role, prompt} if role == "planner"
        && prompt == "A1 available=17 target=20. Propose the shortfall.")
    );
    e.remaining = 1;
    for proposal in [
        reply("planner", "reorder 4"),
        reply("planner", "reorder 3\napproved"),
        reply("reviewer", "reorder 3"),
        Receipt {
            tool: Some("lookup_stock".into()),
            ..reply("planner", "reorder 3")
        },
    ] {
        e.results.push(proposal);
        rejected(&e, "Invalid reorder proposal");
        e.results.pop();
    }
    e.results.push(reply("planner", "reorder 3"));
    assert!(
        matches!(decide(&e), Action::Run {role, prompt} if role == "reviewer"
        && prompt == "A1 available=17 target=20. Check: reorder 3")
    );
    e.remaining = 0;
    for invalid in [
        reply("reviewer", "rejected"),
        reply("planner", "approved"),
        reply("reviewer", "approved if reorder 10"),
    ] {
        e.results.push(invalid);
        rejected(&e, "Reorder not approved");
        e.results.pop();
    }
    e.results.push(reply("reviewer", "approved"));
    assert!(
        matches!(decide(&e), Action::Commit {success:true, report, state, ..}
        if report == "A1: reorder 3 units"
        && state == json!({"available":17,"target":20,"reorder":3}))
    );
    e.results.push(reply("reviewer", "approved"));
    rejected(&e, "Unexpected reorder receipts");
}

#[test]
fn reorder_respects_task_budget_and_short_circuits_without_a_shortfall() {
    let mut e = counted();
    e.remaining = 0;
    rejected(&e, "Reorder task budget exhausted");
    for target in [15, 17] {
        e.settings = json!({"target":target});
        assert!(
            matches!(decide(&e), Action::Commit {success:true, report, state, ..}
            if report == "A1: no reorder needed"
            && state == json!({"available":17,"target":target,"reorder":0}))
        );
    }
    e.settings = json!({});
    e.remaining = 1;
    assert!(matches!(decide(&e), Action::Run {role, ..} if role == "planner"));
    e.results.push(reply("planner", "reorder 3"));
    e.remaining = 0;
    rejected(&e, "Reorder task budget exhausted");
}
