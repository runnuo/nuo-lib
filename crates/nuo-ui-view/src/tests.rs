use crate::{UI_VIEW_SCHEMA_VERSION, UiKeyValue, UiNode, UiView};

#[test]
fn ui_view_roundtrips_through_json() {
    let view = UiView::new(
        UiNode::column(
            "root",
            vec![
                UiNode::key_value("meta", vec![UiKeyValue::new("Query", "fn main").mono()]),
                UiNode::table(
                    "hits",
                    vec!["File".into(), "Line".into()],
                    vec![vec!["src/main.rs".into(), "1".into()]],
                ),
            ],
        ),
        "src/main.rs:1 fn main",
    )
    .with_summary("1 match in src/main.rs")
    .with_default_expanded(true);

    let json = serde_json::to_string(&view).unwrap();
    let restored: UiView = serde_json::from_str(&json).unwrap();
    assert_eq!(restored, view);
    assert_eq!(restored.version, UI_VIEW_SCHEMA_VERSION);
}

#[test]
fn unknown_node_deserializes_cleanly_for_forward_compatibility() {
    let future_json = r#"{
        "version": 99,
        "summary": "future chart",
        "fallback": "fallback plain text",
        "root": {
            "type": "future_flamegraph",
            "id": "fg1",
            "samples": [1, 2, 3]
        }
    }"#;

    let parsed: UiView = serde_json::from_str(future_json).unwrap();
    assert_eq!(parsed.version, 99);
    assert_eq!(parsed.fallback, "fallback plain text");
    assert_eq!(parsed.root, UiNode::Unknown);
}

#[test]
fn conformance_fixtures_parse_and_validate() {
    use crate::CONFORMANCE_FIXTURES;
    for raw in CONFORMANCE_FIXTURES {
        let view: UiView = serde_json::from_str(raw).expect("fixture parses");
        assert!(view.is_valid(), "fixture must satisfy the bounded contract");
    }
}

#[test]
fn validation_rejects_deep_trees_without_recursing() {
    use crate::{UI_VIEW_MAX_DEPTH, UiViewViolation};
    let mut node = UiNode::text("leaf", "x");
    for i in 0..(UI_VIEW_MAX_DEPTH + 2) {
        node = UiNode::Stack {
            id: format!("s{i}"),
            direction: Default::default(),
            children: vec![node],
        };
    }
    let view = UiView::new(node, "fallback");
    assert!(matches!(
        view.validate(),
        Err(UiViewViolation::TooDeep { .. })
    ));
}

#[test]
fn validation_rejects_oversized_node_counts_and_text() {
    use crate::{UI_VIEW_MAX_NODES, UI_VIEW_MAX_TEXT_BYTES, UiViewViolation};
    let children = (0..=UI_VIEW_MAX_NODES)
        .map(|i| UiNode::text(format!("n{i}"), "x"))
        .collect();
    let too_many = UiView::new(UiNode::column("root", children), "fallback");
    assert!(matches!(
        too_many.validate(),
        Err(UiViewViolation::TooManyNodes { .. })
    ));

    let huge = UiView::new(
        UiNode::text("t", "x".repeat(UI_VIEW_MAX_TEXT_BYTES + 1)),
        "fallback",
    );
    assert!(matches!(
        huge.validate(),
        Err(UiViewViolation::TooMuchText { .. })
    ));
    assert!(huge.into_valid().is_none());
}

#[test]
fn text_visiting_is_depth_bounded() {
    use crate::UI_VIEW_MAX_DEPTH;
    let mut node = UiNode::text("leaf", "deep");
    for i in 0..(UI_VIEW_MAX_DEPTH + 10) {
        node = UiNode::Stack {
            id: format!("s{i}"),
            direction: Default::default(),
            children: vec![node],
        };
    }
    let mut view = UiView::new(node, "fallback");
    let mut seen = 0usize;
    view.visit_text_mut(&mut |s| {
        if s == "deep" {
            seen += 1;
        }
        s.clear();
    });
    assert_eq!(seen, 0, "nodes past the depth limit must not be visited");
}

#[test]
fn tool_display_spec_formats_templates_and_fallbacks() {
    use crate::{ToolDisplaySpec, prettify_tool_name};
    use std::path::Path;

    let read_spec = ToolDisplaySpec {
        category: Some("read".into()),
        verb: Some("Read".into()),
        summary_template: Some("Read {path}".into()),
        primary_arg: Some("path".into()),
        ..Default::default()
    };

    assert_eq!(
        read_spec.format_summary(
            "read",
            |k| (k == "path").then(|| "/repo/src/main.rs".into()),
            Some(Path::new("/repo")),
        ),
        "Read src/main.rs"
    );
    assert_eq!(read_spec.format_summary("read", |_| None, None), "Read");

    let search_spec = ToolDisplaySpec {
        verb: Some("Search".into()),
        summary_template: Some("Search \"{query}\" in {path}".into()),
        ..Default::default()
    };
    assert_eq!(
        search_spec.format_summary(
            "search_text",
            |k| match k {
                "query" => Some("UiView".into()),
                "path" => Some("crates".into()),
                _ => None,
            },
            None,
        ),
        "Search \"UiView\" in crates"
    );
    assert_eq!(
        search_spec.format_summary(
            "search_text",
            |k| (k == "query").then(|| "UiView".into()),
            None,
        ),
        "Search \"UiView\""
    );

    let cmd_spec = ToolDisplaySpec {
        verb: Some("Run".into()),
        summary_template: Some("Run {command}".into()),
        ..Default::default()
    };
    assert_eq!(
        cmd_spec.format_summary(
            "execute_command",
            |k| (k == "command").then(|| "cargo test\necho done".into()),
            None,
        ),
        "Run cargo test"
    );

    assert_eq!(prettify_tool_name("mcp__github__list_issues"), "⚡ github list_issues");
    assert_eq!(prettify_tool_name("default_api:read"), "read");
}

#[test]
fn image_progress_and_intent_roundtrip_and_validate() {
    use crate::{UI_VIEW_MAX_IMAGE_DATA_BYTES, UiIntent, UiListItem, UiViewViolation};

    let view = UiView::new(
        UiNode::column(
            "root",
            vec![
                UiNode::Image {
                    id: "img".into(),
                    mime: "image/png".into(),
                    alt: Some("capture".into()),
                    bytes_len: Some(4),
                    data: Some("AAAA".into()),
                },
                UiNode::progress("p", "Scanning", Some(2), Some(5)),
                UiNode::list(
                    "l",
                    vec![
                        UiListItem::new("Result")
                            .with_intent(UiIntent::OpenUrl {
                                url: "https://example.com".into(),
                            }),
                    ],
                ),
            ],
        ),
        "fallback",
    );
    assert!(view.is_valid());
    let json = serde_json::to_string(&view).unwrap();
    let parsed: UiView = serde_json::from_str(&json).unwrap();
    assert_eq!(parsed, view);

    let oversized_image = UiView::new(
        UiNode::Image {
            id: "big".into(),
            mime: "image/png".into(),
            alt: None,
            bytes_len: None,
            data: Some("A".repeat(UI_VIEW_MAX_IMAGE_DATA_BYTES + 1)),
        },
        "fallback",
    );
    assert!(matches!(
        oversized_image.validate(),
        Err(UiViewViolation::TooMuchText { .. })
    ));
}

#[test]
fn tree_text_visiting_is_depth_bounded_and_strip_image_data_clears_pixels() {
    use crate::{UI_VIEW_MAX_DEPTH, UiTreeNode};

    let mut leaf = UiTreeNode::new("deep", "secret");
    for i in 0..(UI_VIEW_MAX_DEPTH + 10) {
        leaf = UiTreeNode::new(format!("t{i}"), "branch").with_children(vec![leaf]);
    }
    let mut tree_view = UiView::new(
        UiNode::Tree {
            id: "tree".into(),
            nodes: vec![leaf],
            caption: None,
            truncated: false,
        },
        "fallback",
    );
    let mut saw_deep = false;
    tree_view.visit_text_mut(&mut |s| {
        if s == "secret" {
            saw_deep = true;
        }
    });
    assert!(!saw_deep, "tree nodes past UI_VIEW_MAX_DEPTH must not be visited");

    let mut img_view = UiView::new(
        UiNode::column(
            "root",
            vec![UiNode::Image {
                id: "img".into(),
                mime: "image/png".into(),
                alt: Some("shot".into()),
                bytes_len: Some(12),
                data: Some("BASE64DATA".into()),
            }],
        ),
        "fallback",
    );
    img_view.strip_image_data();
    if let UiNode::Stack { children, .. } = &img_view.root
        && let UiNode::Image {
            mime,
            alt,
            bytes_len,
            data,
            ..
        } = &children[0]
    {
        assert_eq!(mime, "image/png");
        assert_eq!(alt.as_deref(), Some("shot"));
        assert_eq!(*bytes_len, Some(12));
        assert!(data.is_none(), "strip_image_data must clear base64 payload");
    } else {
        panic!("expected Image node inside Stack");
    }
}
