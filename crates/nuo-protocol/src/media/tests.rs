use super::*;
use crate::{knowledge, provider_plugin::ProviderPluginManifest};
use serde_json::{Value, json};

#[test]
fn provider_manifest_requires_exact_generation_models() {
    let manifest = r#"
        id = "studio"
        root_url = "https://studio.example/v1"
        models = ["chat"]
    "#;
    let mut parsed: ProviderPluginManifest = toml::from_str(manifest).unwrap();
    parsed.validate("studio").unwrap();
    assert!(parsed.media.is_none());
    assert!(
        serde_json::to_value(&parsed)
            .unwrap()
            .get("media")
            .is_none()
    );
    let with_media = |section: &str| {
        toml::from_str::<ProviderPluginManifest>(&format!("{manifest}\n[media]\n{section}"))
    };
    let mut parsed = with_media("image = 'gallery/paint-2'\nvideo = 'motion:1'").unwrap();
    parsed.validate("studio").unwrap();
    assert_eq!(parsed.models, ["chat"]);
    let media = parsed.media.unwrap();
    assert_eq!(media.model(Kind::Image), Some("gallery/paint-2"));
    assert_eq!(media.model(Kind::Video), Some("motion:1"));
    assert_eq!(Kind::Image.media_type(), "image/png");
    assert_eq!(Kind::Video.media_type(), "video/mp4");

    let mut single = with_media("video = 'motion-1'").unwrap();
    single.validate("studio").unwrap();
    assert_eq!(single.media.unwrap().model(Kind::Image), None);
    assert!(with_media("image = 'paint'\nendpoint = 'https://other.example'").is_err());
    assert!(with_media("").unwrap().validate("studio").is_err());
    for model in [
        "",
        " ",
        "x ",
        "x*",
        "x?",
        "[ab]",
        "x//y",
        "a/../b",
        &"x".repeat(257),
    ] {
        assert!(
            with_media(&format!("image = 'paint'\nvideo = '{model}'"))
                .unwrap()
                .validate("studio")
                .is_err()
        );
    }
}

#[test]
fn owner_requests_require_canonical_jobs_and_bounded_reads() {
    let id = "2f055482-1383-4c69-9da9-ffbf47ceeaba";
    let submit = json!({"action":"submit", "id":id, "provider":"studio", "kind":"image", "prompt":"界".repeat(2730) + "ab"});
    let frame = json!({"kind":"media", "request":submit});
    let request = serde_json::from_value::<knowledge::Request>(frame.clone()).unwrap();
    assert_eq!(serde_json::to_value(&request).unwrap(), frame);
    let knowledge::Request::Media(request) = request else {
        panic!()
    };
    request.validate().unwrap();

    for (key, value) in [
        ("id", id.to_uppercase()),
        ("id", id.replace('-', "")),
        ("id", id.replace("-4c69", "-1c69")),
        ("id", id.replace("-9da9", "-0da9")),
        ("prompt", "\n\t ".into()),
        ("prompt", "x\0y".into()),
        ("prompt", "界".repeat(2731)),
        ("provider", "any*".into()),
        ("provider", "Studio".into()),
        ("provider", "x".repeat(129)),
    ] {
        let mut invalid = submit.clone();
        invalid[key] = Value::String(value);
        assert!(
            serde_json::from_value::<Request>(invalid)
                .unwrap()
                .validate()
                .is_err()
        );
    }
    for key in ["model", "url", "artifact", "output", "kind"] {
        let mut invalid = submit.clone();
        invalid[key] = json!("other");
        assert!(serde_json::from_value::<Request>(invalid).is_err());
    }
    for action in ["status", "cancel", "revoke"] {
        let parse = |id: &str| {
            serde_json::from_value::<Request>(json!({"action":action, "id":id})).unwrap()
        };
        parse(id).validate().unwrap();
        assert!(parse("other").validate().is_err());
        assert!(
            serde_json::from_value::<Request>(json!({"action":action, "id":id, "prompt":"x"}))
                .is_err()
        );
    }
    let read = |offset, limit| Request::Read {
        id: id.into(),
        offset,
        limit,
    };
    assert!(read(0, MAX_PAGE_BYTES).validate().is_ok());
    assert!(read(MAX_ARTIFACT_BYTES, 1).validate().is_ok());
    for request in [read(0, 0), read(0, MAX_PAGE_BYTES + 1), read(u64::MAX, 1)] {
        assert!(request.validate().is_err());
    }
}
