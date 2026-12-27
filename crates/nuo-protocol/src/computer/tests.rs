use super::*;
use crate::ProviderPluginManifest;
use serde_json::json;

const TICKET: &str = "82f99b4f-e676-4563-804b-aa255c664321";

fn form() -> Surface {
    Surface {
        id: "draft".into(),
        controls: vec![
            Control {
                id: "private".into(),
                row: 0,
                label: "Internal".into(),
                state: State::Text("Owner only".into()),
            },
            Control {
                id: "ship".into(),
                row: 15,
                label: "Enable shipping".into(),
                state: State::Checkbox(false),
            },
        ],
    }
}

fn click(x: u16, y: u16) -> Action {
    Action::Click {
        target: "ship".into(),
        x,
        y,
    }
}

fn open() -> serde_json::Value {
    json!({
        "action":"open","provider":"studio-computer","consent":true,"surface":form(),
        "observe":["ship"],"operate":["ship"]
    })
}

#[test]
fn manifest_requires_an_exact_computer_model() {
    let manifest = "id='studio-computer'\nroot_url='https://studio.example/v1'\n";
    let parse =
        |extra: &str| toml::from_str::<ProviderPluginManifest>(&format!("{manifest}{extra}"));
    let mut original = parse("").unwrap();
    original.validate("studio-computer").unwrap();
    assert!(
        serde_json::to_value(&original)
            .unwrap()
            .get("computer")
            .is_none()
    );
    let mut valid = parse("[computer]\nmodel='form-1'").unwrap();
    valid.validate("studio-computer").unwrap();
    assert_eq!(valid.computer.unwrap().model, "form-1");
    for model in ["", "form-*", "model/../demo", " a", &"x".repeat(257)] {
        let mut provider = parse(&format!("[computer]\nmodel='{model}'")).unwrap();
        assert!(provider.validate("studio-computer").is_err());
    }
    for extra in ["[computer]", "[computer]\nmodel='form-1'\noperate=['*']"] {
        assert!(parse(extra).is_err());
    }
}

#[test]
fn opening_requires_consent_and_narrow_permissions() {
    let mut value = open();
    let request = serde_json::from_value::<Request>(value.clone()).unwrap();
    request.validate().unwrap();
    assert_eq!(serde_json::to_value(request).unwrap(), value);
    value["operate"] = json!([]);
    serde_json::from_value::<Request>(value)
        .unwrap()
        .validate()
        .unwrap();
    for (key, field) in [
        ("consent", json!(false)),
        ("provider", json!("Bad ID")),
        ("provider", json!("x".repeat(65))),
        ("observe", json!([])),
        ("observe", json!(["missing"])),
        ("observe", json!(["ship", "ship"])),
        ("operate", json!(["private"])),
        ("operate", json!(["ship", "ship"])),
        ("operate", json!(["*"])),
    ] {
        let mut invalid = open();
        invalid[key] = field;
        assert!(
            serde_json::from_value::<Request>(invalid)
                .unwrap()
                .validate()
                .is_err()
        );
    }
    for key in ["observe", "operate", "consent"] {
        let mut invalid = open();
        invalid.as_object_mut().unwrap().remove(key);
        assert!(serde_json::from_value::<Request>(invalid).is_err());
    }
    let mut invalid = open();
    invalid["root_url"] = json!("http://127.0.0.1");
    assert!(serde_json::from_value::<Request>(invalid).is_err());
}

#[test]
fn surface_bounds_and_projection_hide_other_controls() {
    let form = form();
    let view = form.project(&["ship".into()]).unwrap();
    assert_eq!(view.controls, [form.controls[1].clone()]);
    assert_eq!(view.id, form.id);
    let payload = serde_json::to_string(&view).unwrap();
    for hidden in ["private", "Internal", "Owner only"] {
        assert!(!payload.contains(hidden));
    }
    for invalid in [
        vec![],
        vec!["private".into(), "private".into()],
        vec!["unknown".into()],
    ] {
        assert!(form.project(&invalid).is_err());
    }
    for (key, value) in [
        ("id", json!("ship")),
        ("id", json!("x".repeat(65))),
        ("row", json!(15)),
        ("row", json!(16)),
        ("label", json!(" ")),
        ("label", json!("\u{1b}[0m")),
        ("label", json!("x".repeat(25))),
        ("state", json!({"kind":"text","value":"x".repeat(41)})),
        ("state", json!({"kind":"text","value":"\u{202e}"})),
    ] {
        let mut invalid = serde_json::to_value(&form).unwrap();
        invalid["controls"][0][key] = value;
        let mut invalid: Surface = serde_json::from_value(invalid).unwrap();
        let old = invalid.clone();
        assert!(invalid.apply(&click(0, 15)).is_err());
        assert_eq!(invalid, old);
        assert!(invalid.project(&["ship".into()]).is_err());
    }
    let mut full = Surface {
        id: "x".repeat(64),
        controls: Vec::new(),
    };
    assert!(full.validate().is_err());
    for i in 0..HEIGHT {
        full.controls.push(Control {
            id: format!("row-{i}"),
            row: i,
            label: "x".repeat(24),
            state: State::Text(" ".repeat(40)),
        });
    }
    full.validate().unwrap();
    full.controls.push(form.controls[0].clone());
    assert!(full.validate().is_err());
}

#[test]
fn operations_bind_hit_tests_and_text_to_one_target() {
    let mut surface = form();
    for x in 0..=2 {
        surface.apply(&click(x, 15)).unwrap();
        assert_eq!(surface.controls[1].state, State::Checkbox(x % 2 == 0));
    }
    let text = |target: &str, value: &str| Action::SetText {
        target: target.into(),
        text: value.into(),
    };
    for value in ["", &"~".repeat(40)] {
        surface.apply(&text("private", value)).unwrap();
        assert_eq!(surface.controls[0].state, State::Text(value.into()));
    }
    let old = surface.clone();
    for invalid in [
        click(3, 15),
        click(0, 0),
        click(0, 16),
        click(WIDTH, 15),
        Action::Click {
            target: "private".into(),
            x: 1,
            y: 0,
        },
        text("ship", "yes"),
        text("unknown", "a"),
        text("private", &"x".repeat(41)),
        text("private", "a\nb"),
        text("private", "\u{7f}"),
    ] {
        assert!(surface.apply(&invalid).is_err());
        assert_eq!(surface, old);
    }
}

#[test]
fn approvals_and_manual_commands_are_closed() {
    for ticket in [
        "",
        "bad",
        &TICKET.to_uppercase(),
        &TICKET.replace("4563", "7563"),
        &TICKET.replace("804b", "f04b"),
    ] {
        assert!(
            Request::Approve {
                ticket: ticket.into()
            }
            .validate()
            .is_err()
        );
    }
    for request in [
        Request::Approve {
            ticket: TICKET.into(),
        },
        Request::Takeover,
        Request::Manual {
            operation: click(1, 15),
        },
        Request::Finish,
    ] {
        request.validate().unwrap();
        let mut value = serde_json::to_value(&request).unwrap();
        assert_eq!(
            serde_json::from_value::<Request>(value.clone()).unwrap(),
            request
        );
        value["target"] = json!("private");
        assert!(serde_json::from_value::<Request>(value).is_err());
    }
    for invalid in [
        json!({"action":"approve","ticket":TICKET,"operation":click(1,15)}),
        json!({"action":"manual","operation":["click","ship",1,15]}),
        json!({"action":"manual","operation":{"kind":"click","target":"ship","x":1,"y":15,"extra":"x"}}),
        json!({"action":"manual","operation":{"kind":"key","text":"enter"}}),
    ] {
        assert!(serde_json::from_value::<Request>(invalid).is_err());
    }
    let mut positional = open();
    positional["surface"]["controls"][0] = json!(["a",0,"Hidden",{"kind":"text","value":"x"}]);
    assert!(serde_json::from_value::<Request>(positional).is_err());
}

#[cfg(feature = "wire")]
#[test]
fn computer_envelopes_require_named_payloads_and_redact_decode_errors() {
    use crate::wire::{WireFrame, decode_wire_payload};
    for value in [
        json!({"type":"Computer","request":open()}),
        json!({"type":"ComputerEvent","event":{"event":"review","ticket":TICKET,"operation":click(1,15),"ttl_ms":30000}}),
        json!({"type":"ComputerEvent","event":{"event":"taken_over","surface":form()}}),
    ] {
        let WireFrame::Wire(wire) = decode_wire_payload(&serde_json::to_vec(&value).unwrap())
        else {
            panic!("rejected valid computer payload")
        };
        assert_eq!(serde_json::to_value(wire).unwrap(), value);
    }
    for invalid in [
        r#"{"type":"Computer","request":["approve","private-value"]}"#,
        r#"{"type":"ComputerEvent","event":["error","private-value"]}"#,
        r#"{"type":"Computer","request":{"action":"private-value"}}"#,
        r#"{"type":"Computer","request":{"action":"takeover","action":"finish"}}"#,
        r#"{"type":"ComputerEvent","event":{"event":"error","code":"x","code":"private-value"}}"#,
    ] {
        let WireFrame::Undecodable { detail, .. } = decode_wire_payload(invalid.as_bytes()) else {
            panic!("expected rejection")
        };
        assert!(!detail.contains("private-value"));
    }
}
