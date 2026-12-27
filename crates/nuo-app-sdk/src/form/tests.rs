use super::*;
use crate::{
    ABI, ABI_V3, ABI_V4, Action, Event, Receipt, Value, dispatch_v3, dispatch_v4, json,
    validate_action,
};

fn event(abi: u32) -> Event {
    serde_json::from_value(json!({
        "abi":abi, "instance":"test", "cycle":1, "started":0, "now":1,
        "objective":"test", "settings":{}, "state":null, "pages":[], "remaining":0, "results":[]
    }))
    .unwrap()
}

fn request() -> Value {
    json!({
        "action":"await_form", "prompt":"First line\nSecond line", "header":"Order",
        "fields":[
            {"kind":"text","key":"name","label":"Name","max_bytes":6},
            {"kind":"integer","key":"qty_2","label":"Quantity","min":-1,"max":3},
            {"kind":"choice","key":"speed","label":"Speed","options":["Normal","Urgent"]}
        ]
    })
}

#[test]
fn abi4_form_declarations_are_bounded_and_unambiguous() {
    let action: Action = serde_json::from_value(request()).unwrap();
    assert_eq!(serde_json::to_value(&action).unwrap(), request());
    for abi in [1, ABI, ABI_V3, ABI_V4, ABI_V4 + 1] {
        assert_eq!(
            validate_action(&action, &[], &event(abi), |_| false).is_ok(),
            abi == ABI_V4
        );
    }
    let mut bytes = serde_json::to_vec(&event(ABI_V3)).unwrap();
    assert!(dispatch_v3(&mut bytes, |_| serde_json::from_value(request()).unwrap()).is_none());

    let valid = |raw| {
        serde_json::from_value::<Action>(raw)
            .is_ok_and(|a| validate_action(&a, &[], &event(ABI_V4), |_| false).is_ok())
    };
    let mut max = request();
    max["fields"] = Value::Array((0..8).map(|i| json!({
        "kind":"text", "key":format!("a{i:031}"), "label":format!("A{i:095}"), "max_bytes":512
    })).collect());
    assert!(valid(max));
    for (path, value) in [
        ("/header", json!("x".repeat(65))),
        ("/header", json!("left\u{2066}right")),
        ("/prompt", json!(" ")),
        ("/prompt", json!("x".repeat(1025))),
        ("/prompt", json!("left\u{202e}right")),
        ("/fields", json!([])),
        ("/fields", json!(vec![request()["fields"][0].clone(); 9])),
        ("/fields/0/max_bytes", json!(0)),
        ("/fields/0/max_bytes", json!(513)),
        ("/fields/0/key", json!("qty_2")),
        ("/fields/0/key", json!("a".repeat(33))),
        ("/fields/0/key", json!("1name")),
        ("/fields/0/key", json!("bad-Key")),
        ("/fields/0/label", json!("Quantity")),
        ("/fields/0/label", json!(" Team")),
        ("/fields/0/label", json!("界".repeat(33))),
        ("/fields/1/min", json!(4)),
        ("/fields/2/options", json!(["One"])),
        ("/fields/2/options", json!(["One", "One"])),
        ("/fields/2/options/0", json!("First\nsecond")),
        ("/fields/2/options/0", json!("a\u{2029}b")),
        ("/fields/2/options/0", json!("")),
        ("/fields/2/options/0", json!("x".repeat(97))),
    ] {
        let mut raw = request();
        *raw.pointer_mut(path).unwrap() = value;
        assert!(!valid(raw), "{path}");
    }
    let mut unknown = request();
    unknown["fields"][0]["command"] = json!("execute");
    assert!(serde_json::from_value::<Action>(unknown).is_err());
}

#[test]
fn only_successful_abi4_human_receipts_can_carry_forms() {
    let good = json!({"role":"human","ok":true,"observed_at":101,"human_form":{"team":"Orchid"}});
    let receipt: Receipt = serde_json::from_value(good.clone()).unwrap();
    for abi in [1, ABI, ABI_V3, ABI_V4, ABI_V4 + 1] {
        assert_eq!(receipt.valid_for_abi(abi), abi == ABI_V4);
    }
    for (field, value) in [
        ("role", json!("explore")),
        ("ok", json!(false)),
        ("ok", Value::Null),
        ("human_choice", json!("Keep")),
        ("tool", json!("lookup")),
        ("answer", json!("fake")),
        ("artifact", json!({"kind":"json","value":false})),
        (
            "observation",
            json!({"url":"x","digest":"x","quoted_fields":[]}),
        ),
        ("read_status", json!("confirmed")),
        ("human_form", json!({})),
        ("human_form", json!({"Bad":"value"})),
        ("human_form", json!({"team":"x".repeat(513)})),
        ("human_form", json!({"team":"x\u{202e}y"})),
    ] {
        let mut raw = good.clone();
        raw[field] = value;
        let mut e = event(ABI_V4);
        e.results.push(serde_json::from_value(raw).unwrap());
        assert!(!e.results[0].valid_for_abi(ABI_V4), "{field}");
        let mut bytes = serde_json::to_vec(&e).unwrap();
        assert!(dispatch_v4(&mut bytes, |_| panic!("invalid receipt reached the guest")).is_none());
    }
    for raw in [
        r#"{"role":"human","ok":true,"human_form":null}"#,
        r#"{"role":"human","ok":true,"human_form":{"units":3}}"#,
        r#"{"role":"human","ok":true,"human_form":{"team":"A","team":"B"}}"#,
    ] {
        assert!(serde_json::from_str::<Receipt>(raw).is_err());
    }
}

#[test]
fn form_answers_match_every_declared_field_exactly() {
    let fields: Vec<FormField> = serde_json::from_value(request()["fields"].clone()).unwrap();
    let good = BTreeMap::from([
        ("name".into(), "白兰".into()),
        ("qty_2".into(), "-1".into()),
        ("speed".into(), "Urgent".into()),
    ]);
    assert!(valid_form_values(&fields, &good));
    for (key, value) in [
        ("name", "白兰花"),
        ("name", " Name"),
        ("name", "A\u{061c}B"),
        ("name", "A\u{2028}B"),
        ("name", "A\u{200e}B"),
        ("name", "A\tB"),
        ("qty_2", "4"),
        ("qty_2", "-2"),
        ("qty_2", "+3"),
        ("qty_2", "03"),
        ("qty_2", "-0"),
        ("qty_2", "9223372036854775808"),
        ("speed", "urgent"),
        ("extra", "forged"),
    ] {
        let mut values = good.clone();
        values.insert(key.into(), value.into());
        assert!(!valid_form_values(&fields, &values), "{key}={value:?}");
    }
    let mut missing = good;
    missing.remove("name");
    assert!(!valid_form_values(&fields, &missing));
    missing.insert("wrong".into(), "value".into());
    assert!(!valid_form_values(&fields, &missing));
}
