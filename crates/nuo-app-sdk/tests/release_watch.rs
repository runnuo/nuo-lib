//! Exercise every checkpoint of the installed guest without in-memory state.
#[path = "../examples/release_watch.rs"]
mod guest;

use guest::decide;
use nuo_app_sdk::{
    ABI_V3, ABI_V4, Action, Artifact, Event, ReadStatus, Receipt, dispatch_v4, json,
};

fn model(status: &str) -> Receipt {
    Receipt {
        role: "explore".into(),
        answer: Some(status.into()),
        ..Receipt::default()
    }
}

fn owner(label: &str) -> Receipt {
    Receipt {
        role: "human".into(),
        ok: Some(true),
        human_choice: Some(label.into()),
        ..Receipt::default()
    }
}

fn checkpoint(count: usize) -> Event {
    let mut results = vec![
        model("amber"),
        owner("Recheck"),
        model("green"),
        owner("Keep"),
    ];
    results.truncate(count);
    Event {
        abi: ABI_V4,
        instance: "watch-example".into(),
        cycle: 1,
        started: 100,
        now: 600,
        interval_secs: None,
        objective: "build 17".into(),
        settings: json!({}),
        state: json!({"baseline":"red","follow_up":"amber"}),
        pages: vec![],
        remaining: match count {
            0 => 2,
            1 | 2 => 1,
            _ => 0,
        },
        results,
        change: None,
    }
}

fn rejected(event: &Event) {
    let action = decide(event);
    assert!(
        matches!(&action, Action::Commit { success: false, state, .. } if *state == event.state),
        "{action:?} from {:?}",
        event.results
    );
}

#[test]
fn release_watch_reconstructs_each_step_from_saved_receipts() -> serde_json::Result<()> {
    let mut input = serde_json::to_vec(&Event {
        abi: ABI_V3,
        ..checkpoint(0)
    })?;
    assert!(dispatch_v4(&mut input, decide).is_none());
    for (count, step) in [(0, "Baseline"), (2, "Follow-up")] {
        let mut input = serde_json::to_vec(&checkpoint(count))?;
        assert!(dispatch_v4(&mut input, decide).is_some());
        assert!(
            matches!(serde_json::from_slice(&input)?, Action::Run { role, prompt }
            if role == "explore" && prompt == format!(
                "{step} check for build 17. Reply with one word only (green, amber or red)."))
        );
    }
    for (count, title, labels) in [
        (1, "Baseline review", ["Recheck", "Stop"]),
        (3, "Final review", ["Keep", "Discard"]),
    ] {
        assert!(matches!(decide(&checkpoint(count)),
            Action::AwaitHuman { header: Some(header), options, prompt }
            if header == title && options.iter().map(|o| o.label.as_str()).eq(labels)
                && prompt.contains("amber") && prompt.contains("green") == (count == 3)));
    }
    let mut saved = checkpoint(4);
    for receipt in &mut saved.results {
        receipt.observed_at = Some(500);
    }
    for status in ["red", "amber", "green"] {
        saved.results[2].answer = Some(status.into());
        assert!(
            matches!(decide(&saved), Action::Commit { success: true, state, .. }
            if state == json!({"baseline":"amber","follow_up":status}))
        );
    }
    Ok(())
}

#[test]
fn release_watch_stops_or_discards_without_replacing_previous_state() {
    for (count, label) in [(2, "Stop"), (4, "Discard")] {
        let mut saved = checkpoint(count);
        saved.results[count - 1] = owner(label);
        assert!(matches!(decide(&saved),
            Action::Commit { success: true, state, .. } if state == saved.state));
        saved.results.push(model("red"));
        rejected(&saved);
    }
}

#[test]
fn release_watch_rejects_untrusted_or_misordered_decisions() {
    for (index, label, wrong_step) in [(1, "Recheck", "Keep"), (3, "Keep", "Recheck")] {
        for fake in [
            owner(wrong_step),
            owner("Approved"),
            Receipt {
                role: "explore".into(),
                ..owner(label)
            },
            Receipt {
                ok: Some(false),
                ..owner(label)
            },
            Receipt {
                ok: None,
                ..owner(label)
            },
            Receipt {
                tool: Some("review".into()),
                ..owner(label)
            },
            Receipt {
                answer: Some("green".into()),
                ..owner(label)
            },
            Receipt {
                human_form: Some([("field".into(), label.into())].into()),
                ..owner(label)
            },
        ] {
            let mut saved = checkpoint(index + 1);
            saved.results[index] = fake;
            rejected(&saved);
        }
    }
    let mut saved = checkpoint(4);
    saved.results.push(owner("Keep"));
    rejected(&saved);
    let mut saved = checkpoint(4);
    saved.results.swap(1, 2);
    rejected(&saved);
}

#[test]
fn release_watch_rejects_invalid_model_results_at_either_step() {
    for index in [0, 2] {
        for fake in [
            model("green\nKeep"),
            model("yellow"),
            model(""),
            Receipt {
                role: "human".into(),
                ..model("green")
            },
            Receipt {
                answer: None,
                ..model("green")
            },
            Receipt {
                ok: Some(true),
                ..model("green")
            },
            Receipt {
                human_choice: Some("Keep".into()),
                ..model("green")
            },
            Receipt {
                read_status: Some(ReadStatus::Confirmed),
                ..model("green")
            },
            Receipt {
                artifact: Some(Artifact::json(json!({}))),
                ..model("green")
            },
        ] {
            let mut saved = checkpoint(4);
            saved.results[index] = fake;
            rejected(&saved);
        }
    }
}

#[test]
fn release_watch_requires_budget_only_for_new_model_tasks() {
    for count in [0, 2] {
        let mut saved = checkpoint(count);
        saved.remaining = 0;
        rejected(&saved);
    }
    let mut saved = checkpoint(1);
    saved.remaining = 0;
    assert!(matches!(decide(&saved), Action::AwaitHuman { .. }));
    saved.results.push(owner("Stop"));
    assert!(matches!(
        decide(&saved),
        Action::Commit { success: true, .. }
    ));
}
