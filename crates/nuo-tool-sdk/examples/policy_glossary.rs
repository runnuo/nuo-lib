//! Public, offline definitions for a local retrieval producer. No owner API.
use nuo_tool_sdk::{
    Tool, ToolContext, ToolError, ToolOutput,
    plugin_protocol::{LOCAL_RETRIEVAL_V1, RetrievalPassage, RetrievalQuery},
    plugin_runtime,
};
use serde_json::{Value, json};
use std::sync::Arc;

struct Glossary;

fn lookup(args: Value) -> Result<Vec<RetrievalPassage>, ToolError> {
    let invalid = || ToolError::invalid_args(Glossary.name(), "invalid retrieval query or limit");
    let request: RetrievalQuery = serde_json::from_value(args).map_err(|_| invalid())?;
    if !request.valid() {
        return Err(invalid());
    }
    let query = request.query.to_ascii_lowercase();
    let entries = [
        (
            "refund",
            "退款",
            "A refund returns funds from the merchant to the customer.",
        ),
        (
            "chargeback",
            "拒付",
            "A chargeback is a payment reversal through the card issuer.",
        ),
    ];
    Ok(entries
        .into_iter()
        .filter(|(term, alias, _)| query.contains(term) || query.contains(alias))
        .take(request.limit.unwrap_or(20))
        .map(|(term, alias, text)| RetrievalPassage {
            citation: format!("glossary/v1#{term}"),
            text: format!("{term} ({alias}) — {text}"),
        })
        .collect())
}

#[async_trait::async_trait]
impl Tool for Glossary {
    fn name(&self) -> &str {
        "lookup_policy_term"
    }

    fn description(&self) -> &str {
        "Look up public refund and chargeback definitions in the offline glossary."
    }

    fn parameters_schema(&self) -> Value {
        json!({"type":"object","properties":{
            "query":{"type":"string","minLength":1,"maxLength":16384},
            "limit":{"type":"integer","minimum":1,"maximum":20}},
            "required":["query"],"additionalProperties":false})
    }

    fn output_schema(&self) -> Option<Value> {
        Some(json!({"type":"array","maxItems":20,"items":{
            "type":"object","properties":{"citation":{"type":"string"},"text":{"type":"string"}},
            "required":["citation","text"],"additionalProperties":false}}))
    }

    async fn execute(&self, _: &ToolContext, args: Value) -> Result<ToolOutput, ToolError> {
        let hits = lookup(args)?;
        Ok(ToolOutput::structured("Public glossary", json!(hits)))
    }
}

fn main() -> std::io::Result<()> {
    let descriptor = json!([{
        "name": Glossary.name(),
        "description": Glossary.description(),
        "parameters_schema": Glossary.parameters_schema(),
        "output_schema": Glossary.output_schema(),
        "risk_profile":"read_only", "effect_class":"none",
        "exposure":"direct", "scopes":["read_only"],
        "speculative_safe":true, "capability_tags":[LOCAL_RETRIEVAL_V1]
    }]);
    plugin_runtime::run(&descriptor.to_string(), |_, _, _| {
        Ok(vec![Arc::new(Glossary)])
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn returns_only_matching_cited_entries_within_limit() -> Result<(), ToolError> {
        let hits = lookup(json!({"query":"拒付和 REFUND", "limit":1}))?;
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].citation, "glossary/v1#refund");
        assert!(hits[0].valid());
        assert_eq!(
            lookup(json!({"query":"拒付"}))?[0].citation,
            "glossary/v1#chargeback"
        );
        assert!(lookup(json!({"query":"stock"}))?.is_empty());
        Ok(())
    }

    #[test]
    fn rejects_malformed_requests() {
        for args in [
            json!({"query":" "}),
            json!({"query":"退".repeat(6000)}),
            json!({"query":"refund","limit":0}),
            json!({"query":"refund","limit":21}),
            json!({"query":"refund","role":"admin"}),
        ] {
            assert!(lookup(args).is_err());
        }
    }
}
