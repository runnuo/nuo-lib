//! Optional semantic contracts layered on top of generic view primitives.
use crate::{UiIntent, UiNode, UiView};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// One recommendation per client for a specific, versioned output shape.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolUi {
    pub contract: String,
    pub extensions: BTreeMap<String, String>,
}

pub fn valid_extension_id(id: &str) -> bool {
    id.len() <= 64
        && id.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

pub fn valid_contract(value: &str) -> bool {
    let Some((name, version)) = value.split_once('@') else {
        return false;
    };
    value.len() <= 96
        && name.contains('.')
        && name.split('.').all(valid_extension_id)
        && version.bytes().all(|b| b.is_ascii_digit())
        && !version.starts_with('0')
        && version.parse::<u32>().is_ok()
}

impl ToolUi {
    pub fn is_valid(&self) -> bool {
        valid_contract(&self.contract)
            && (1..=16).contains(&self.extensions.len())
            && self
                .extensions
                .iter()
                .all(|(host, id)| valid_extension_id(host) && valid_extension_id(id))
    }
}

impl UiView {
    /// A contract name alone never authorizes a renderer to assume the shape.
    pub fn link_list_contract(&self) -> Option<&str> {
        let contract = self.contract.as_deref()?;
        let UiNode::List { items, .. } = &self.root else {
            return None;
        };
        if self.failed || !valid_contract(contract) || items.is_empty() {
            return None;
        }
        for item in items {
            let Some(UiIntent::OpenUrl { url }) = &item.intent else {
                return None;
            };
            let target = url
                .strip_prefix("https://")
                .or_else(|| url.strip_prefix("http://"))?;
            if item.checked.is_some() || target.is_empty() || target.contains(char::is_whitespace) {
                return None;
            }
        }
        Some(contract)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn contract_is_optional_and_cannot_override_the_payload_shape() {
        let mut view = UiView::new(UiNode::text("body", "plain"), "plain");
        assert!(
            serde_json::to_value(&view)
                .unwrap()
                .get("contract")
                .is_none()
        );
        view.contract = Some("web.search@1".into());
        assert!(view.link_list_contract().is_none());
        view.root = UiNode::list("links", vec![crate::UiListItem::new("example")]);
        assert!(view.link_list_contract().is_none());
        view.contract = Some("x".repeat(crate::UI_VIEW_MAX_TEXT_BYTES));
        assert!(view.into_bounded().contract.is_none());
    }
}
