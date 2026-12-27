//! Reference adapter. Only public contracts are exercised, with no filesystem,
//! credentials, model, clock or application dependencies.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use nuo_app_sdk::{Action, Artifact, Event, validate_action};
use nuo_conformance::{
    CODE_CHANGE, DELEGATED_PACKAGE_PERMISSIONS, DELEGATION_AUTHORITY, REVIEW_COMPATIBILITY, SUITES,
    Suite, WORKFLOW_ACTIONS, WORKFLOW_RECEIPTS,
};
use nuo_protocol::{
    AgentDefinition, AgentDefinitionManifest, CapabilityScope, ResolvedAgentDefinition,
    SpawnCatalog, SpawnTemplate, ToolAccesses, WorkspaceEffect,
    plugin::setup::SetupReview,
    reconciling,
    spawn::{DelegatedToolGrant, is_workflow_tool_name},
};
use nuo_tool_sdk::plugin_protocol::{
    ToolDescriptor, ToolHostResponse, allows_delegated_read_permissions,
};
use serde::Deserialize;
use serde_json::{Value, json};

#[test]
fn vector_integrity() {
    let mut names = std::collections::HashSet::new();
    for suite in SUITES {
        assert!(names.insert(suite.name));
        suite.cases::<Value, Value>().unwrap();
    }
    for json in [
        r#"{"version":2,"suite":"sample","cases":[{"id":"a","input":1,"expected":1}]}"#,
        r#"{"version":1,"suite":"other","cases":[{"id":"a","input":1,"expected":1}]}"#,
        r#"{"version":1,"suite":"sample","cases":[]}"#,
        r#"{"version":1,"suite":"sample","cases":[{"id":"a","input":1}]}"#,
        r#"{"version":1,"suite":"sample","cases":[{"id":"a","input":1,"expected":1},{"id":"a","input":2,"expected":2}]}"#,
    ] {
        let suite = Suite {
            name: "sample",
            json,
        };
        assert!(suite.cases::<Value, Value>().is_err(), "{json}");
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Authority {
    manifest: AgentDefinitionManifest,
    updates: Vec<Vec<String>>,
}

fn scopes(mut input: Authority) -> Value {
    let id = input.manifest.id.clone();
    if input.manifest.validate(&id).is_err() {
        return json!({"rejected":"manifest"});
    }
    let agent = AgentDefinition::from_plugin(&ResolvedAgentDefinition {
        manifest: input.manifest,
        resolved_instructions: None,
        root_dir: Default::default(),
        content_digest: String::new(),
    });
    let mut catalog = SpawnCatalog::default();
    catalog
        .insert(SpawnTemplate::from_definition(agent))
        .unwrap();
    let mut scopes = Vec::new();
    for update in input.updates {
        let grants: Result<Vec<_>, _> = update
            .into_iter()
            .map(DelegatedToolGrant::try_from)
            .collect();
        let Ok(grants) = grants else {
            return json!({"rejected":"grant"});
        };
        catalog.apply_delegated_tools(&grants);
        let profile = catalog.get(&id).unwrap();
        let CapabilityScope::Only(scope) = &profile.definition.tools.scope else {
            panic!("unrestricted delegated scope");
        };
        scopes.push(scope.clone());
    }
    json!({"scopes":scopes})
}

#[test]
fn delegation_authority() {
    for case in DELEGATION_AUTHORITY.cases::<Authority, Value>().unwrap() {
        assert_eq!(scopes(case.input), case.expected, "{}", case.id);
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Package {
    permissions: Value,
    descriptor: ToolDescriptor,
}

#[test]
fn delegated_package_permissions() {
    for case in DELEGATED_PACKAGE_PERMISSIONS
        .cases::<Package, Value>()
        .unwrap()
    {
        let Package {
            permissions,
            descriptor,
        } = case.input;
        let actual = json!({
            "package":allows_delegated_read_permissions(&permissions),
            "descriptor":descriptor.allows_delegated_read(&permissions)
        });
        assert_eq!(actual, case.expected, "{}", case.id);
    }
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum CodeChange {
    Call {
        descriptor: Box<ToolDescriptor>,
        arguments: Value,
        reads: Vec<String>,
    },
    Undo {
        effect: Box<WorkspaceEffect>,
    },
}

#[test]
fn code_change() {
    for case in CODE_CHANGE.cases::<CodeChange, Value>().unwrap() {
        let actual = match case.input {
            CodeChange::Call {
                descriptor,
                arguments,
                reads,
            } => {
                let accesses = descriptor.accesses(&arguments);
                let conflicts: Vec<_> = reads
                    .into_iter()
                    .map(|path| accesses.conflicts(&ToolAccesses::read_file(path)))
                    .collect();
                json!({
                    "target": descriptor.scope_target(&arguments),
                    "file": accesses.single_file_path(),
                    "writes": accesses.declares_write(),
                    "conflicts": conflicts,
                    "effect_class": reconciling(descriptor.effect_class, &accesses),
                })
            }
            CodeChange::Undo { effect } => json!({"undoable": effect.is_undoable()}),
        };
        assert_eq!(actual, case.expected, "{}", case.id);
    }
}

fn event(abi: u32) -> Event {
    Event {
        abi,
        instance: "inventory".into(),
        cycle: 1,
        started: 100,
        now: 100,
        interval_secs: None,
        objective: "Count inventory".into(),
        settings: json!({}),
        state: Value::Null,
        pages: vec![],
        remaining: 1,
        results: vec![],
        change: None,
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    abi: u32,
    roles: Vec<String>,
    remaining: u32,
    pages: Vec<String>,
    action: Action,
}

#[test]
fn workflow_actions() {
    assert!(
        SpawnCatalog::builtins()
            .get("explore")
            .unwrap()
            .supports_schedule()
    );
    assert!(
        !SpawnCatalog::builtins()
            .get("debug")
            .unwrap()
            .supports_schedule()
    );
    for case in WORKFLOW_ACTIONS.cases::<Request, bool>().unwrap() {
        let Request {
            abi,
            roles,
            remaining,
            pages,
            action,
        } = case.input;
        let event = Event {
            remaining,
            pages,
            ..event(abi)
        };
        let allowed = validate_action(&action, &roles, &event, is_workflow_tool_name).is_ok();
        assert_eq!(allowed, case.expected, "{}", case.id);
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Execution {
    abi: u32,
    response: ToolHostResponse,
}

#[test]
fn workflow_receipts() {
    for case in WORKFLOW_RECEIPTS.cases::<Execution, Value>().unwrap() {
        let ToolHostResponse::Execute { output } = case.input.response else {
            panic!("expected Execute frame for {}", case.id);
        };
        let mut event = event(case.input.abi);
        let outcome = output.into_payload();
        let ok = outcome.is_ok();
        let payload = outcome.unwrap_or_else(Into::into);
        event.push_tool_result(
            "auditor".into(),
            "lookup".into(),
            ok,
            payload.text,
            payload.structured,
            None,
        );
        let encoded = serde_json::to_value(&event.results).unwrap();
        assert_eq!(encoded, json!([case.expected]), "{}", case.id);
        let decoded: Event = serde_json::from_slice(&serde_json::to_vec(&event).unwrap()).unwrap();
        assert!(decoded.results[0].valid_for_abi(event.abi));
        assert!(!decoded.results[0].valid_for_abi(2));
        if decoded.results[0].artifact.is_some() {
            assert!(!decoded.results[0].valid_for_abi(3));
        }
    }
    // Independent protocol constants, so an accidental limit change fails.
    let exact = "\n".repeat(8191); // 2 quotes plus 8191 escaped newlines.
    assert_eq!(Artifact::json(json!(exact)).as_json(), Some(&json!(exact)));
    assert_eq!(
        Artifact::json(json!(format!("{exact}x"))),
        Artifact::TooLarge
    );
    let mut nested = Value::Null;
    for _ in 0..32 {
        nested = Value::Array(vec![nested]);
    }
    assert_eq!(Artifact::json(nested.clone()).as_json(), Some(&nested));
    assert_eq!(
        Artifact::json(Value::Array(vec![nested])),
        Artifact::TooLarge
    );
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Presentation {
    abi: Value,
    can_apply: bool,
    lines: Vec<String>,
}

#[test]
fn review_compatibility() {
    for case in REVIEW_COMPATIBILITY.cases::<Value, Presentation>().unwrap() {
        let review: SetupReview = serde_json::from_value(case.input.clone()).unwrap();
        let expected = case.expected;
        assert_eq!(
            serde_json::to_value(&review).unwrap(),
            case.input,
            "{}",
            case.id
        );
        assert_eq!(
            json!(review.execution.map(|e| e.abi)),
            expected.abi,
            "{}",
            case.id
        );
        assert_eq!(
            review.can_apply_at(nuo_protocol::workflow::Timestamp::UNIX_EPOCH),
            expected.can_apply,
            "{}",
            case.id
        );
        let text = review.lines().join("\n");
        assert!(!expected.lines.is_empty());
        for part in expected.lines {
            assert!(
                !part.is_empty() && text.contains(&part),
                "{}: missing {part:?}",
                case.id
            );
        }
    }
}

/// Exercise both independent wire contracts. The import-free guest SDK must
/// accept exactly the same field values that a host forwards after review.
#[test]
fn form_submission() {
    use nuo_protocol::plugin::management::{ChangeReview, WorkflowChange};
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Input {
        now: nuo_protocol::workflow::Timestamp,
        request: WorkflowChange,
        review: Value,
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Expected {
        accepted: bool,
        lines: Vec<String>,
    }
    for case in nuo_conformance::FORM_SUBMISSION
        .cases::<Input, Expected>()
        .unwrap()
    {
        let Input {
            now,
            request,
            review,
        } = case.input;
        let expected = case.expected;
        let parsed = serde_json::from_value::<ChangeReview>(review.clone());
        let accepted = parsed
            .as_ref()
            .is_ok_and(|r| r.matches_wait_reply_at(&request, now));
        assert_eq!(accepted, expected.accepted, "{}", case.id);
        let wait = &review["wait"];
        let action = serde_json::from_value::<Action>(json!({
            "action":"await_form", "prompt":wait["prompt"], "header":wait["header"], "fields":wait["fields"]
        }));
        let valid = action
            .as_ref()
            .is_ok_and(|a| validate_action(a, &[], &event(4), is_workflow_tool_name).is_ok());
        let Ok(review) = parsed else {
            assert!(!valid, "{}", case.id);
            continue;
        };
        let wait = review.wait.as_ref().unwrap();
        assert_eq!(valid, wait.validate().is_ok(), "{}", case.id);
        if let Ok(Action::AwaitForm { fields, .. }) = action {
            assert_eq!(
                serde_json::to_value(&fields).unwrap(),
                serde_json::to_value(&wait.fields).unwrap()
            );
            let values = request
                .values
                .iter()
                .filter(|(k, _)| k.as_str() != "wait")
                .map(|(k, v)| (k.strip_prefix("field.").unwrap_or(k).to_string(), v.clone()))
                .collect();
            let valid_values = nuo_app_sdk::valid_form_values(&fields, &values);
            assert_eq!(
                valid_values,
                wait.validate_submission(&values, wait.issued_at).is_ok(),
                "{}",
                case.id
            );
            if accepted {
                assert!(valid_values);
                let text = format!(
                    "{}\n{}",
                    review.details().join("\n"),
                    review.wait_notice().unwrap()
                );
                for line in expected.lines {
                    assert!(text.contains(&line), "{}: {text}", case.id);
                }
            }
        }
    }
}
