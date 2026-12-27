use super::*;
use crate::provider_plugin::ProviderPluginManifest;
use serde_json::json;

#[test]
fn manifest_requires_exact_model_and_distinct_formats() {
    let manifest = r#"
        id = "studio"
        root_url = "https://studio.example/v1"
        catalog = { source = "none" }
    "#;
    let parse =
        |section: &str| toml::from_str::<ProviderPluginManifest>(&format!("{manifest}\n{section}"));
    let mut old = parse("").unwrap();
    old.validate("studio").unwrap();
    assert!(old.voice.is_none());
    assert!(serde_json::to_value(&old).unwrap().get("voice").is_none());

    let both = "[voice]\nmodel = 'echo-1'\nformats = ['pcm16_16000', 'pcm16_24000']";
    let mut provider = parse(both).unwrap();
    provider.validate("studio").unwrap();
    let voice = provider.voice.unwrap();
    assert_eq!(voice.model, "echo-1");
    assert_eq!(voice.formats, [Format::Pcm16Khz, Format::Pcm24Khz]);
    assert!(parse(&format!("{both}\nendpoint = 'https://other.example'")).is_err());
    assert!(parse("[voice]\nmodel = 'echo-1'").is_err());
    assert!(parse("[voice]\nformats = ['pcm16_16000']").is_err());
    assert!(parse(&both.replace("pcm16_16000", "mp3")).is_err());
    for model in ["", "x ", "x*", "x?", "x//y", "a/../b", &"x".repeat(257)] {
        assert!(
            parse(&both.replace("echo-1", model))
                .unwrap()
                .validate("studio")
                .is_err()
        );
    }
    for formats in ["[]", "['pcm16_16000', 'pcm16_16000']"] {
        assert!(
            parse(&format!("[voice]\nmodel = 'echo'\nformats = {formats}"))
                .unwrap()
                .validate("studio")
                .is_err()
        );
    }
}

#[test]
fn opening_requires_explicit_consent_and_format_offer() {
    let open = json!({"action":"open","provider":"studio","consent":true,"formats":["pcm16_24000","pcm16_16000"]});
    let request: Request = serde_json::from_value(open.clone()).unwrap();
    request.validate().unwrap();
    assert_eq!(serde_json::to_value(request).unwrap(), open);
    let mut missing = open.clone();
    missing.as_object_mut().unwrap().remove("consent");
    assert!(serde_json::from_value::<Request>(missing).is_err());
    for (key, value) in [
        ("provider", json!("Bad ID")),
        ("provider", json!("x".repeat(129))),
        ("consent", json!(false)),
        ("formats", json!([])),
        ("formats", json!(["pcm16_24000", "pcm16_24000"])),
    ] {
        let mut invalid = open.clone();
        invalid[key] = value;
        assert!(
            serde_json::from_value::<Request>(invalid)
                .unwrap()
                .validate()
                .is_err()
        );
    }
    for (key, value) in [
        ("consent", json!(1)),
        ("formats", json!(["pcm16_44100"])),
        ("endpoint", json!("https://other.example")),
        ("model", json!("other-model")),
        ("device", json!("mic-0")),
    ] {
        let mut invalid = open.clone();
        invalid[key] = value;
        assert!(serde_json::from_value::<Request>(invalid).is_err());
    }
}

#[test]
fn audio_requires_one_canonical_negotiated_frame() {
    for (format, expected, wrong) in [
        (Format::Pcm16Khz, 640, Format::Pcm24Khz),
        (Format::Pcm24Khz, 960, Format::Pcm16Khz),
    ] {
        assert_eq!(format.frame_bytes(), expected);
        let bytes = vec![255; expected];
        let pcm = encode(&bytes);
        let request = Request::Audio {
            seq: 0,
            pcm: pcm.clone(),
        };
        let event = Event::Audio {
            seq: 0,
            pcm: pcm.clone(),
        };
        request.validate().unwrap();
        assert_eq!(decode(format, &pcm).unwrap(), bytes);
        assert!(decode(wrong, &pcm).is_err());
        assert!(!format!("{request:?} {event:?}").contains(&pcm));
        assert_eq!(
            serde_json::to_value(&event).unwrap(),
            json!({"event":"audio","seq":0,"pcm":pcm})
        );
        assert_eq!(
            serde_json::to_value(&request).unwrap(),
            json!({"action":"audio","seq":0,"pcm":pcm})
        );
        for invalid in [
            String::new(),
            encode(&bytes[..expected - 1]),
            encode(&vec![0; expected + 1]),
            encode(&bytes.repeat(2)),
            pcm.replace('/', "_"),
            pcm.replacen('/', " ", 1),
        ] {
            assert!(decode(format, &invalid).is_err());
            assert!(
                Request::Audio {
                    seq: 0,
                    pcm: invalid
                }
                .validate()
                .is_err()
            );
        }
    }
    // Nonzero trailing bits and missing padding can describe the same bytes.
    let pcm = encode(&[0; 640]);
    assert!(decode(Format::Pcm16Khz, &pcm.replace("A==", "B==")).is_err());
    assert!(decode(Format::Pcm16Khz, pcm.trim_end_matches('=')).is_err());
}

#[test]
fn lifecycle_frames_do_not_accept_undeclared_audio() {
    for request in [
        Request::Finish,
        Request::Cancel,
        Request::Interrupt,
        Request::Played { seq: 1 },
    ] {
        let mut wire = serde_json::to_value(&request).unwrap();
        assert_eq!(
            serde_json::from_value::<Request>(wire.clone()).unwrap(),
            request
        );
        wire["pcm"] = json!("extra");
        assert!(serde_json::from_value::<Request>(wire).is_err());
    }
    for event in [
        Event::Ready {
            format: Format::Pcm16Khz,
        },
        Event::Ack { seq: 1 },
        Event::Ended,
        Event::Cancelled,
        Event::Interrupted,
        Event::Error {
            code: "closed".into(),
        },
    ] {
        let mut wire = serde_json::to_value(&event).unwrap();
        assert_eq!(
            serde_json::from_value::<Event>(wire.clone()).unwrap(),
            event
        );
        wire["pcm"] = json!("extra");
        assert!(serde_json::from_value::<Event>(wire).is_err());
    }
}

#[cfg(feature = "wire")]
#[test]
fn dedicated_voice_envelopes_round_trip_without_a_thread_address() {
    use crate::wire::{Wire, WireFrame, decode_wire_payload};
    let input = Wire::Voice {
        request: Request::Interrupt,
    };
    let output = Wire::VoiceEvent {
        event: Event::Interrupted,
    };
    for (wire, expected) in [
        (
            input,
            json!({"type":"Voice","request":{"action":"interrupt"}}),
        ),
        (
            output,
            json!({"type":"VoiceEvent","event":{"event":"interrupted"}}),
        ),
    ] {
        assert_eq!(serde_json::to_value(wire).unwrap(), expected);
        let WireFrame::Wire(decoded) = decode_wire_payload(&serde_json::to_vec(&expected).unwrap())
        else {
            panic!("voice frame rejected")
        };
        assert_eq!(serde_json::to_value(decoded).unwrap(), expected);
    }
}

#[cfg(feature = "wire")]
#[test]
fn voice_envelopes_require_named_fields_in_both_directions() {
    use crate::wire::{Wire, WireFrame, decode_wire_payload};
    for invalid in [
        r#"{"type":"Voice","request":["open","studio",true,["pcm16_16000"]]}"#,
        r#"{"type":"Voice","request":["cancel"]}"#,
        r#"{"type":"Voice","request":{"action":"audio","seq":"private-pcm","pcm":""}}"#,
        r#"{"type":"VoiceEvent","event":{"event":"private-pcm"}}"#,
        r#"{"type":"VoiceEvent","event":["ack",0]}"#,
        r#"{"type":"VoiceEvent","event":["ended"]}"#,
        r#"{"type":"Voice","request":{"action":"open","provider":"studio","consent":false,"consent":true,"formats":["pcm16_16000"]}}"#,
        r#"{"type":"VoiceEvent","event":{"event":"ack","seq":0,"seq":0}}"#,
    ] {
        let WireFrame::Undecodable { detail, .. } = decode_wire_payload(invalid.as_bytes()) else {
            panic!("expected a rejected voice envelope")
        };
        assert!(!detail.contains("private-pcm"));
    }
    let open = br#"{"type":"Voice","request":{"action":"open","provider":"studio-voice","consent":true,"formats":["pcm16_16000","pcm16_24000"]}}"#;
    let ready = br#"{"type":"VoiceEvent","event":{"event":"ready","format":"pcm16_16000"}}"#;
    assert!(matches!(
        decode_wire_payload(open),
        WireFrame::Wire(Wire::Voice {
            request: Request::Open { consent: true, .. }
        })
    ));
    assert!(matches!(
        decode_wire_payload(ready),
        WireFrame::Wire(Wire::VoiceEvent {
            event: Event::Ready {
                format: Format::Pcm16Khz
            }
        })
    ));
}
