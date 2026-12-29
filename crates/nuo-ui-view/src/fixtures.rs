//! Cross-client conformance fixtures: every client renderer must render these
//! without panicking and degrade unknown nodes to `fallback`.

/// Shared shape for the two native link-list renderers.
pub const LINK_LIST_FIXTURE: &str = r#"{
    "contract":"web.search@1","fallback":"Example",
    "root":{"type":"list","id":"web_search","items":[
        {"label":"Example","badge":"example.com","detail":"https://example.com\nSnippet","intent":{"kind":"open_url","url":"https://example.com"}}
    ]}
}"#;

/// JSON fixtures covering every `UiNode` primitive and forward compatibility.
pub const CONFORMANCE_FIXTURES: &[&str] = &[
    r##"{
  "version": 1,
  "summary": "all primitives",
  "default_expanded": true,
  "failed": false,
  "fallback": "plain fallback",
  "root": {
    "type": "stack",
    "id": "root",
    "direction": "column",
    "children": [
      {
        "type": "section",
        "id": "sec",
        "title": "Details",
        "subtitle": "collapsible",
        "collapsible": true,
        "default_open": true,
        "children": [
          {"type": "text", "id": "t1", "content": "hello", "tone": "accent", "mono": false},
          {"type": "markdown", "id": "md", "content": "# Title\n\nbody"},
          {"type": "badge", "id": "b1", "label": "OK", "tone": "success"},
          {"type": "key_value", "id": "kv", "items": [{"key": "K", "value": "V", "tone": "muted", "mono": true}]}
        ]
      },
      {"type": "code", "id": "code", "lang": "rust", "content": "fn main() {}", "start_line": 10, "truncated": false},
      {
        "type": "diff",
        "id": "diff",
        "path": "src/lib.rs",
        "op": "Edit",
        "old": "a\n",
        "new": "b\n",
        "start_line": 1,
        "warnings": ["check this"]
      },
      {
        "type": "terminal",
        "id": "term",
        "command": "echo hi",
        "lines": [
          {"stream": "Out", "text": "hi"},
          {"stream": "Err", "text": "warn"}
        ],
        "exit": 1,
        "termination": "Timeout",
        "truncated": false,
        "note": "note"
      },
      {
        "type": "table",
        "id": "table",
        "columns": ["A", "B"],
        "rows": [["1", "2"]],
        "caption": "cap",
        "truncated": false
      },
      {
        "type": "tree",
        "id": "tree",
        "nodes": [{"id": "n1", "label": "src", "detail": "dir", "tone": "default", "children": [{"id": "n2", "label": "main.rs"}]}],
        "caption": "tree cap",
        "truncated": false
      },
      {
        "type": "list",
        "id": "list",
        "items": [
          {"label": "item", "detail": "detail", "badge": "badge", "tone": "warning", "checked": true, "intent": {"kind": "open_url", "url": "https://example.com"}},
          {"label": "src/main.rs:12", "intent": {"kind": "open_file", "path": "src/main.rs", "line": 12}},
          {"label": "token", "intent": {"kind": "copy", "text": "abc"}}
        ],
        "caption": "list cap",
        "truncated": false
      },
      {
        "type": "image",
        "id": "img",
        "mime": "image/png",
        "alt": "screenshot",
        "bytes_len": 128
      },
      {
        "type": "progress",
        "id": "prog",
        "message": "Indexing workspace",
        "current": 3,
        "total": 10
      },
      {
        "type": "canvas",
        "id": "chart",
        "width": 320,
        "height": 140,
        "title": "Latency (ms)",
        "description": "P50 and P99 trend",
        "ops": [
          {"op": "rect", "x": 0.0, "y": 0.0, "w": 320.0, "h": 140.0, "radius": 8.0, "fill": {"kind": "surface", "role": "panel"}},
          {"op": "line", "x1": 24.0, "y1": 110.0, "x2": 296.0, "y2": 110.0, "stroke": {"color": {"kind": "surface", "role": "border"}, "width": 1.0}},
          {"op": "polyline", "points": [{"x": 24.0, "y": 90.0}, {"x": 160.0, "y": 54.0}, {"x": 296.0, "y": 38.0}], "stroke": {"color": {"kind": "tone", "tone": "accent"}, "width": 2.0}},
          {"op": "circle", "cx": 296.0, "cy": 38.0, "r": 4.0, "fill": {"kind": "tone", "tone": "success"}},
          {"op": "label", "x": 16.0, "y": 14.0, "text": "P99 38ms", "size": 12.0, "color": {"kind": "tone", "tone": "default"}, "mono": true}
        ]
      },
      {
        "type": "tabs",
        "id": "tabs",
        "tabs": [{"id": "tab1", "title": "One", "content": {"type": "text", "id": "tt", "content": "inside"}}]
      },
      {"type": "stack", "id": "row", "direction": "row", "children": [{"type": "badge", "id": "b2", "label": "R"}]}
    ]
  }
}"##,
    r##"{
  "version": 99,
  "fallback": "future plugin output",
  "root": {"type": "future_chart", "id": "c", "series": [1, 2, 3]}
}"##,
];
