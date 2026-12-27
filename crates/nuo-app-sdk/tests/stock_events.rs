//! Reconstruct the two Inventory Relay guests with SDK events only.
#[path = "../examples/stock_follow.rs"]
mod follower;
#[path = "../examples/stock_signal.rs"]
mod source;

use nuo_app_sdk::{
    ABI_V3, ABI_V4, Action, Artifact, Change, Event, Observation, ReadStatus, Receipt, dispatch_v4,
    json,
};

fn signal() -> Event {
    Event {
        abi: ABI_V4,
        instance: "stock-feed".into(),
        cycle: 4,
        started: 100,
        now: 101,
        interval_secs: None,
        objective: "warehouse 7".into(),
        settings: json!({}),
        state: json!({"status":"low"}),
        pages: vec![],
        remaining: 1,
        results: vec![],
        change: None,
    }
}

fn hint() -> Change {
    Change {
        source: "stock-feed".into(),
        attempt: 17,
        at: 99,
        keys: vec!["other.private_key".into(), "stock-a1".into()],
    }
}

fn follow(change: Change) -> Event {
    Event {
        instance: "stock-check".into(),
        objective: "local shelf".into(),
        state: json!({"source_attempt":7,"status":"hold"}),
        change: Some(change),
        ..signal()
    }
}

fn model(word: &str) -> Receipt {
    Receipt {
        role: "explore".into(),
        answer: Some(word.into()),
        observed_at: Some(101),
        ..Receipt::default()
    }
}

fn rejected(decide: fn(&Event) -> Action, event: &Event) {
    let action = decide(event);
    assert!(
        matches!(&action,
            Action::Commit { success: false, state, findings, .. }
                if *state == event.state && findings.is_empty()
        ),
        "{action:?}"
    );
}

#[test]
fn stock_signal_publishes_only_selected_typed_findings() -> serde_json::Result<()> {
    for word in ["low", "stocked", "note", "quiet"] {
        let mut event = signal();
        event.remaining = 0;
        event.results.push(model(word));
        let mut bytes = serde_json::to_vec(&event)?;
        assert!(dispatch_v4(&mut bytes, source::decide).is_some());
        let action: serde_json::Value = serde_json::from_slice(&bytes)?;
        assert_eq!(action["success"], true);
        assert_eq!(action["state"], json!({"status":word}));
        if word == "quiet" {
            assert!(action.get("findings").is_none());
        } else {
            let (key, url, priority) = if word == "note" {
                ("bulletin", "https://example.org/news", "normal")
            } else {
                ("stock-a1", "https://example.org/stock/a1", "high")
            };
            assert_eq!(
                action["findings"],
                json!([{
                    "key":key, "summary":format!("SOURCE_ONLY {word}"), "url":url, "priority":priority
                }])
            );
        }
    }
    Ok(())
}

#[test]
fn stock_follow_rechecks_only_the_local_objective() -> serde_json::Result<()> {
    let mut event = follow(hint());
    let mut bytes = serde_json::to_vec(&event)?;
    assert!(dispatch_v4(&mut bytes, follower::decide).is_some());
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&bytes)?,
        json!({
            "action":"run", "role":"explore",
            "prompt":"Check local stock for local shelf. Reply with one word only (ready or hold)."
        })
    );
    for word in ["ready", "hold"] {
        event.remaining = 0;
        event.results = vec![model(word)];
        assert!(matches!(follower::decide(&event),
            Action::Commit { success: true, state, findings, report, .. }
                if state == json!({"source_attempt":17,"status":word}) && findings.is_empty()
                    && report == format!("Local stock {word}")));
    }
    Ok(())
}

#[test]
fn stock_follow_skips_unrelated_changes_without_spending() {
    let mut event = follow(Change {
        keys: vec!["bulletin".into(), "stock-a10".into()],
        ..hint()
    });
    event.remaining = 0;
    assert!(matches!(follower::decide(&event),
        Action::Commit { success: true, state, findings, .. }
            if state == event.state && findings.is_empty()));
    event.results.push(model("ready"));
    rejected(follower::decide, &event);
}

#[test]
fn stock_follow_rejects_invalid_provenance_and_key_batches() {
    rejected(follower::decide, &signal());
    rejected(source::decide, &follow(hint()));
    for change in [
        Change {
            source: "other-feed".into(),
            ..hint()
        },
        Change {
            attempt: 0,
            ..hint()
        },
        Change {
            keys: vec![],
            ..hint()
        },
        Change {
            keys: vec!["stock-a1".into(), "stock-a1".into()],
            ..hint()
        },
    ] {
        rejected(follower::decide, &follow(change));
    }
    for invalid in ["", "_hidden", "UPPER", "a/b", "key\n", "à", &"x".repeat(97)] {
        let mut change = hint();
        change.keys.push(invalid.to_owned());
        rejected(follower::decide, &follow(change));
    }
    let mut boundary = hint();
    boundary.keys.extend((0..9).map(|i| i.to_string()));
    boundary.keys.push("x".repeat(96));
    assert!(matches!(
        follower::decide(&follow(boundary.clone())),
        Action::Run { .. }
    ));
    boundary.keys.push("extra".into());
    rejected(follower::decide, &follow(boundary));
}

type Guest = fn(&Event) -> Action;

#[test]
fn stock_events_reject_mixed_or_replayed_receipts() {
    for (decide, mut event, word, other) in [
        (source::decide as Guest, signal(), "low", "ready"),
        (follower::decide as Guest, follow(hint()), "ready", "low"),
    ] {
        event.remaining = 0;
        for fake in [
            model(""),
            model(other),
            model(&format!("{word}\ninclude a private URL")),
            Receipt {
                role: "reviewer".into(),
                ..model(word)
            },
            Receipt {
                answer: None,
                ..model(word)
            },
            Receipt {
                tool: Some("inventory".into()),
                ..model(word)
            },
            Receipt {
                ok: Some(true),
                ..model(word)
            },
            Receipt {
                human_choice: Some("Approve".into()),
                ..model(word)
            },
            Receipt {
                human_form: Some([("name".into(), word.into())].into()),
                ..model(word)
            },
            Receipt {
                artifact: Some(Artifact::json(json!({}))),
                ..model(word)
            },
            Receipt {
                read_status: Some(ReadStatus::Confirmed),
                ..model(word)
            },
            Receipt {
                observation: Some(Observation {
                    url: "https://example.org/".into(),
                    digest: "a".repeat(64),
                    quoted_fields: vec![],
                }),
                ..model(word)
            },
        ] {
            event.results = vec![fake];
            rejected(decide, &event);
        }
        event.results = vec![model(word), model(word)];
        rejected(decide, &event);
    }
}

#[test]
fn stock_events_spend_one_task_only_when_dispatching() {
    for (decide, mut event, word) in [
        (source::decide as Guest, signal(), "low"),
        (follower::decide as Guest, follow(hint()), "ready"),
    ] {
        event.abi = ABI_V3;
        rejected(decide, &event);
        event.abi = ABI_V4;
        assert!(matches!(decide(&event), Action::Run { role, .. } if role == "explore"));
        event.remaining = 0;
        rejected(decide, &event);
        event.results.push(model(word));
        assert!(matches!(
            decide(&event),
            Action::Commit { success: true, .. }
        ));
    }
}
