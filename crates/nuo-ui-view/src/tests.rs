use crate::{UI_VIEW_SCHEMA_VERSION, UiKeyValue, UiNode, UiView};

#[test]
fn ui_view_roundtrips_through_json() -> serde_json::Result<()> {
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

    let json = serde_json::to_string(&view)?;
    let restored: UiView = serde_json::from_str(&json)?;
    assert_eq!(restored, view);
    assert_eq!(restored.version, UI_VIEW_SCHEMA_VERSION);
    Ok(())
}

#[test]
fn unknown_node_deserializes_cleanly_for_forward_compatibility() -> serde_json::Result<()> {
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

    let parsed: UiView = serde_json::from_str(future_json)?;
    assert_eq!(parsed.version, 99);
    assert_eq!(parsed.fallback, "fallback plain text");
    assert_eq!(parsed.root, UiNode::Unknown);
    Ok(())
}

#[test]
fn conformance_fixtures_parse_and_validate() -> serde_json::Result<()> {
    use crate::CONFORMANCE_FIXTURES;
    for raw in CONFORMANCE_FIXTURES {
        let view: UiView = serde_json::from_str(raw)?;
        assert!(view.is_valid(), "fixture must satisfy the bounded contract");
    }
    Ok(())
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

    assert_eq!(
        prettify_tool_name("mcp__github__list_issues"),
        "⚡ github list_issues"
    );
    assert_eq!(prettify_tool_name("default_api:read"), "read");
}

#[test]
fn image_progress_and_intent_roundtrip_and_validate() -> serde_json::Result<()> {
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
                    vec![UiListItem::new("Result").with_intent(UiIntent::OpenUrl {
                        url: "https://example.com".into(),
                    })],
                ),
            ],
        ),
        "fallback",
    );
    assert!(view.is_valid());
    let json = serde_json::to_string(&view)?;
    let parsed: UiView = serde_json::from_str(&json)?;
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
        Err(UiViewViolation::TooMuchImageData { .. })
    ));
    Ok(())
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
    assert!(
        !saw_deep,
        "tree nodes past UI_VIEW_MAX_DEPTH must not be visited"
    );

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
    assert!(
        matches!(
            &img_view.root,
            UiNode::Stack { children, .. }
                if matches!(children.as_slice(), [UiNode::Image {
                    mime, alt: Some(alt), bytes_len: Some(12), data: None, ..
                }] if mime == "image/png" && alt == "shot")
        ),
        "stripping image data must preserve the image and its metadata"
    );
}

#[test]
fn validation_blocks_container_item_and_cumulative_image_bypasses() {
    use crate::{
        ShellStream, UI_VIEW_MAX_IMAGE_DATA_BYTES, UI_VIEW_MAX_ITEMS, UI_VIEW_MAX_TABLE_COLUMNS,
        UiListItem, UiTerminalLine, UiTreeNode, UiViewViolation,
    };

    // Empty table cells must still count toward UI_VIEW_MAX_ITEMS.
    let huge_table = UiView::new(
        UiNode::table(
            "t",
            vec!["".into(); 10],
            vec![vec!["".into(); 10]; (UI_VIEW_MAX_ITEMS / 10) + 1],
        ),
        "fallback",
    );
    assert!(matches!(
        huge_table.validate(),
        Err(UiViewViolation::TooManyItems { .. })
    ));

    // Overly wide table column count is rejected even with few rows.
    let wide_table = UiView::new(
        UiNode::table("w", vec!["c".into(); UI_VIEW_MAX_TABLE_COLUMNS + 1], vec![]),
        "fallback",
    );
    assert!(matches!(
        wide_table.validate(),
        Err(UiViewViolation::TooManyItems { .. })
    ));

    // Empty list items, terminal lines, key-value pairs, and tree nodes are bounded.
    let huge_list = UiView::new(
        UiNode::list("l", vec![UiListItem::new(""); UI_VIEW_MAX_ITEMS + 1]),
        "fallback",
    );
    assert!(matches!(
        huge_list.validate(),
        Err(UiViewViolation::TooManyItems { .. })
    ));

    let huge_term = UiView::new(
        UiNode::Terminal {
            id: "term".into(),
            command: "".into(),
            lines: vec![
                UiTerminalLine {
                    stream: ShellStream::Out,
                    text: String::new(),
                };
                UI_VIEW_MAX_ITEMS + 1
            ],
            exit: None,
            termination: Default::default(),
            truncated: false,
            note: None,
        },
        "fallback",
    );
    assert!(matches!(
        huge_term.validate(),
        Err(UiViewViolation::TooManyItems { .. })
    ));

    let huge_kv = UiView::new(
        UiNode::key_value("kv", vec![UiKeyValue::new("", ""); UI_VIEW_MAX_ITEMS + 1]),
        "fallback",
    );
    assert!(matches!(
        huge_kv.validate(),
        Err(UiViewViolation::TooManyItems { .. })
    ));

    let huge_tree = UiView::new(
        UiNode::Tree {
            id: "tree".into(),
            nodes: (0..=UI_VIEW_MAX_ITEMS)
                .map(|i| UiTreeNode::new(format!("{i}"), ""))
                .collect(),
            caption: None,
            truncated: false,
        },
        "fallback",
    );
    assert!(matches!(
        huge_tree.validate(),
        Err(UiViewViolation::TooManyItems { .. })
    ));

    // Cumulative image bytes across multiple image nodes must not exceed limit.
    let half_plus = (UI_VIEW_MAX_IMAGE_DATA_BYTES / 2) + 1;
    let two_images = UiView::new(
        UiNode::column(
            "root",
            vec![
                UiNode::Image {
                    id: "i1".into(),
                    mime: "image/png".into(),
                    alt: None,
                    bytes_len: None,
                    data: Some("A".repeat(half_plus)),
                },
                UiNode::Image {
                    id: "i2".into(),
                    mime: "image/png".into(),
                    alt: None,
                    bytes_len: None,
                    data: Some("B".repeat(half_plus)),
                },
            ],
        ),
        "fallback",
    );
    assert!(matches!(
        two_images.validate(),
        Err(UiViewViolation::TooMuchImageData { .. })
    ));
}

#[test]
fn canvas_roundtrips_validates_bounds_and_scrubs_text() -> serde_json::Result<()> {
    use crate::{
        CanvasViolation, UI_VIEW_MAX_CANVAS_EXTENT, UI_VIEW_MAX_CANVAS_LABELS,
        UI_VIEW_MAX_CANVAS_OPS, UI_VIEW_MAX_CANVAS_POINTS, UiCanvas, UiCanvasOp, UiColor, UiPoint,
        UiStroke, UiSurfaceRole, UiTone, UiViewViolation,
    };

    let mut canvas = UiCanvas::new(400, 160)
        .with_title("Secret title")
        .with_description("Secret desc");
    canvas
        .push(UiCanvasOp::rrect(
            0.0,
            0.0,
            400.0,
            160.0,
            8.0,
            Some(UiColor::surface(UiSurfaceRole::Panel)),
            Some(UiStroke::new(UiColor::surface(UiSurfaceRole::Border), 1.0)),
        ))
        .push(UiCanvasOp::line(
            10.0,
            120.0,
            390.0,
            120.0,
            UiStroke::new(UiColor::tone(UiTone::Muted), 1.5),
        ))
        .push(UiCanvasOp::polygon(
            vec![
                UiPoint::new(20.0, 120.0),
                UiPoint::new(100.0, 40.0),
                UiPoint::new(180.0, 120.0),
            ],
            Some(UiColor::tone_alpha(UiTone::Accent, 64)),
            Some(UiStroke::new(UiColor::tone(UiTone::Accent), 2.0)),
        ))
        .push(UiCanvasOp::circle(
            100.0,
            40.0,
            4.5,
            Some(UiColor::rgb(255, 120, 40)),
            None,
        ))
        .push(UiCanvasOp::label(
            16.0,
            14.0,
            "Secret label",
            UiColor::tone(UiTone::Default),
        ));

    let mut view = UiView::new(UiNode::canvas("chart", canvas), "fallback");
    assert!(view.is_valid());
    let json = serde_json::to_string(&view)?;
    let parsed: UiView = serde_json::from_str(&json)?;
    assert_eq!(parsed, view);

    // Negative zero normalizes to positive zero for Eq consistency.
    assert_eq!(UiPoint::new(-0.0, 1.0), UiPoint::new(0.0, 1.0));

    // Secret scrubbing visits title, description, and label text.
    view.visit_text_mut(&mut |s| {
        if s.contains("Secret") {
            *s = s.replace("Secret", "[REDACTED]");
        }
    });
    assert!(matches!(
        &view.root,
        UiNode::Canvas {
            title: Some(title),
            description: Some(description),
            ops,
            ..
        } if title == "[REDACTED] title"
            && description == "[REDACTED] desc"
            && ops.iter().any(|op| matches!(
                op,
                UiCanvasOp::Label { text, .. } if text == "[REDACTED] label"
            ))
    ));

    // Dimension bounds: zero, > extent, area > 2M.
    for (w, h) in [
        (0, 100),
        (100, 0),
        (UI_VIEW_MAX_CANVAS_EXTENT + 1, 100),
        (2048, 2048),
    ] {
        let bad = UiView::new(UiNode::canvas("c", UiCanvas::new(w, h)), "fb");
        assert!(matches!(
            bad.validate(),
            Err(UiViewViolation::InvalidCanvas {
                reason: CanvasViolation::InvalidDimensions { .. }
            })
        ));
    }

    // Non-finite, invalid stroke, invalid font size, degenerate polyline.
    let bad_ops = vec![
        UiCanvasOp::circle(
            f32::NAN,
            10.0,
            5.0,
            Some(UiColor::tone(UiTone::Accent)),
            None,
        ),
        UiCanvasOp::circle(10.0, 10.0, -2.0, Some(UiColor::tone(UiTone::Accent)), None),
        UiCanvasOp::rect(0.0, 0.0, 10.0, 10.0, None, None),
        UiCanvasOp::line(
            0.0,
            0.0,
            10.0,
            10.0,
            UiStroke::new(UiColor::tone(UiTone::Accent), 0.0),
        ),
        UiCanvasOp::line(
            0.0,
            0.0,
            10.0,
            10.0,
            UiStroke::new(UiColor::tone(UiTone::Accent), 100.0),
        ),
        UiCanvasOp::Polyline {
            points: vec![UiPoint::new(0.0, 0.0)],
            closed: false,
            fill: None,
            stroke: Some(UiStroke::new(UiColor::tone(UiTone::Accent), 1.0)),
        },
        UiCanvasOp::Label {
            x: 0.0,
            y: 0.0,
            text: "hi".into(),
            size: Some(2.0),
            color: UiColor::default(),
            align: Default::default(),
            mono: false,
        },
    ];
    for op in bad_ops {
        let bad = UiView::new(
            UiNode::canvas("c", UiCanvas::new(100, 100).with_ops(vec![op])),
            "fb",
        );
        assert!(matches!(
            bad.validate(),
            Err(UiViewViolation::InvalidCanvas {
                reason: CanvasViolation::InvalidGeometry
            })
        ));
    }

    // Op count limit.
    let too_many_ops = UiView::new(
        UiNode::canvas(
            "c",
            UiCanvas::new(100, 100).with_ops(vec![
                UiCanvasOp::circle(
                    10.0,
                    10.0,
                    2.0,
                    Some(UiColor::default()),
                    None
                );
                UI_VIEW_MAX_CANVAS_OPS + 1
            ]),
        ),
        "fb",
    );
    assert!(matches!(
        too_many_ops.validate(),
        Err(UiViewViolation::InvalidCanvas {
            reason: CanvasViolation::TooManyOps { .. }
        })
    ));

    // Cumulative point limit.
    let too_many_pts = UiView::new(
        UiNode::canvas(
            "c",
            UiCanvas::new(100, 100).with_ops(vec![UiCanvasOp::polyline(
                vec![UiPoint::new(1.0, 1.0); UI_VIEW_MAX_CANVAS_POINTS + 1],
                UiStroke::new(UiColor::default(), 1.0),
            )]),
        ),
        "fb",
    );
    assert!(matches!(
        too_many_pts.validate(),
        Err(UiViewViolation::InvalidCanvas {
            reason: CanvasViolation::TooManyPoints { .. }
        })
    ));

    // Cumulative label limit.
    let too_many_labels = UiView::new(
        UiNode::canvas(
            "c",
            UiCanvas::new(100, 100).with_ops(vec![
                UiCanvasOp::label(
                    0.0,
                    0.0,
                    "x",
                    UiColor::default()
                );
                UI_VIEW_MAX_CANVAS_LABELS + 1
            ]),
        ),
        "fb",
    );
    assert!(matches!(
        too_many_labels.validate(),
        Err(UiViewViolation::InvalidCanvas {
            reason: CanvasViolation::TooManyLabels { .. }
        })
    ));
    Ok(())
}
