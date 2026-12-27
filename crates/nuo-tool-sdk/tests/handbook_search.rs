//! Exercise the same local corpus and ranking logic as the installed stdio reader.
#[path = "../examples/handbook_search/sections.rs"]
mod sections;

use nuo_tool_sdk::ToolError;
use sections::{EDITION, SECTIONS, search};
use serde_json::json;

#[test]
fn bilingual_queries_preserve_complete_section_citations() -> Result<(), ToolError> {
    for &(id, text) in SECTIONS {
        let query = text.split(" / ").next().unwrap_or_default();
        let hits = search(json!({"query":query}))?;
        assert!(hits[0].valid());
        assert_eq!(hits[0].citation, format!("{EDITION}#{id}"));
        assert_eq!(hits[0].text, text);
    }
    for query in ["REFUND", "退款"] {
        let hits = search(json!({"query":query}))?;
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].citation, "handbook/v1#refund");
    }
    assert!(search(json!({"query":"nonrefundable"}))?.is_empty());
    Ok(())
}

#[test]
fn ranks_by_coverage_before_applying_the_requested_limit() -> Result<(), ToolError> {
    let hits = search(json!({"query":"receipt archive"}))?;
    assert_eq!(hits.len(), 2);
    assert_eq!(hits[0].citation, "handbook/v1#receipt");
    assert_eq!(hits[1].citation, "handbook/v1#refund");
    let top = search(json!({"query":"收据归档", "limit":1}))?;
    assert_eq!(top.len(), 1);
    assert_eq!(top[0].citation, hits[0].citation);
    Ok(())
}

#[test]
fn rejects_invalid_queries_and_caller_supplied_authority() {
    for args in [
        json!({"query":" "}),
        json!({"query":"退".repeat(6000)}),
        json!({"query":"refund","limit":0}),
        json!({"query":"refund","limit":21}),
        json!({"query":"refund","limit":null}),
        json!({"query":"refund","role":"owner"}),
        json!({"query":"refund","path":"private.md"}),
        json!(["refund", 1]),
    ] {
        assert!(search(args).is_err());
    }
}
