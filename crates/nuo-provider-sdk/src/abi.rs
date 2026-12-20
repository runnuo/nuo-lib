//! Guest allocates the UTF-8 JSON input and output via nuo_alloc.
//! The caller releases both with nuo_dealloc(ptr, len). The high 32 bits
//! of nuo_provider_call identify the result address, the low 32 its length.
#![forbid(unsafe_code)]
pub const MODULE: &str = "nuo_host";
pub const CALL: &str = "nuo_provider_call";
pub const HOOKS_EXPORT: &str = "nuo_provider_hooks";
pub const ALLOC: &str = "nuo_alloc";
pub const DEALLOC: &str = "nuo_dealloc";
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct HttpRequest {
    pub method: String,
    pub url: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub headers: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    /// Ask the host to inject the connection's active credential header.
    pub use_connection_auth: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct HttpResponse {
    pub status: u16,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub headers: BTreeMap<String, String>,
    pub body: String,
}

/// The canonical error kinds a `map_error` hook may claim.
///
/// Mirrors `nuo_protocol::ProviderErrorKind` by value; the host decodes the same
/// names, so a guest never has to depend on the host crate to classify.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub enum ErrorKind {
    Transport,
    Unreachable,
    Timeout,
    RateLimited,
    QuotaExhausted,
    Authentication,
    InvalidRequest,
    ContextOverflow,
    PayloadTooLarge,
    Upstream,
    Decode,
    Protocol,
    Unavailable,
    Other,
}

/// What a `map_error` hook returns to claim an upstream failure.
///
/// Return `None` from the hook instead to defer to the host's own
/// classification — the right answer when the surface has nothing to add.
#[derive(Debug, Clone, Serialize)]
pub struct ClassifiedError {
    pub kind: ErrorKind,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retry_after_ms: Option<u64>,
}

#[derive(Deserialize)]
pub struct HookCall {
    pub hook: String,
    pub input: Value,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Outcome {
    Ok(Value),
    Err(String),
}
pub mod provider {
    use super::*;
    #[derive(Deserialize)]
    pub struct CatalogInput {
        pub base_url: String,
    }
    pub type UsageInput = CatalogInput;
    #[derive(Serialize, Deserialize, Default)]
    pub struct Catalog {
        #[serde(default)]
        pub models: Vec<Value>,
    }
    #[derive(Deserialize)]
    pub struct EventInput {
        pub data: String,
        pub event_type: Option<String>,
    }
    #[derive(Deserialize)]
    pub struct ParseInput {
        pub body: Value,
    }
    #[derive(Deserialize)]
    pub struct ErrorInput {
        pub status: u16,
        pub body: String,
    }
    #[derive(Deserialize)]
    pub struct ReshapeInput {
        pub body: Value,
        pub model: String,
        pub project: Option<String>,
    }
}
