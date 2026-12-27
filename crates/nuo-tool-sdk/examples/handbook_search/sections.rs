use nuo_protocol::knowledge::retrieval::{DocumentInput, MAX_RESULT_BYTES, Query, Timestamp};
use nuo_tool_sdk::{
    ToolError,
    plugin_protocol::{RetrievalPassage, RetrievalQuery},
};
use serde_json::Value;

pub const NAME: &str = "search_handbook";

// Keep each section short enough to return in full and bump the edition on revision.
pub const EDITION: &str = "handbook/v1";
pub const SECTIONS: &[(&str, &str)] = &[
    (
        "refund",
        "Refund checklist / 退款清单 — Match the order ID and receipt before routing a refund. 退款前先核对订单号与收据。",
    ),
    (
        "chargeback",
        "Chargeback records / 拒付记录 — Keep the dispute ID and shipping evidence together. 将争议编号与发货凭证一并保存。",
    ),
    (
        "receipt",
        "Receipt archive / 收据归档 — Remove payment card numbers from the receipt before filing. 归档收据前请移除支付卡号。",
    ),
];

pub fn search(args: Value) -> Result<Vec<RetrievalPassage>, ToolError> {
    let invalid = || ToolError::invalid_args(NAME, "invalid retrieval query or limit");
    if !args.is_object() || args.get("limit").is_some_and(Value::is_null) {
        return Err(invalid());
    }
    let request: RetrievalQuery = serde_json::from_value(args).map_err(|_| invalid())?;
    let query = Query::new(
        &request.query,
        request.limit.unwrap_or(20),
        MAX_RESULT_BYTES,
    )
    .map_err(|_| invalid())?;
    let mut sections = Vec::new();
    for &(id, text) in SECTIONS {
        let doc = DocumentInput {
            id: id.into(),
            source: format!("{EDITION}#{id}"),
            text: text.into(),
            readers: Vec::new(),
            expires_at: None,
        };
        sections.push((
            doc.metadata("handbook", Timestamp::UNIX_EPOCH)
                .map_err(|reason| ToolError::execution(NAME, reason))?,
            text,
        ));
    }
    Ok(query
        .rank(sections.iter().map(|(info, text)| (info, *text)))
        .into_iter()
        .map(|hit| RetrievalPassage {
            citation: hit.source,
            text: hit.text,
        })
        .collect())
}
