//! Typed provider entry points shared between native fixtures and Wasm.
pub mod abi;
pub use abi::*;
pub use serde_json::{self, Value, json};
#[cfg(target_arch = "wasm32")]
mod wasm;
#[cfg(target_arch = "wasm32")]
pub use wasm::*;
#[cfg(not(target_arch = "wasm32"))]
pub mod testing;
#[cfg(not(target_arch = "wasm32"))]
pub use testing::*;
const HEX: &[u8; 16] = b"0123456789abcdef";

/// A random, version-4-shaped UUID string.
pub fn host_uuid_v4() -> String {
    let hi = host_random_u64();
    let lo = host_random_u64();
    let mut bytes = [0u8; 16];
    bytes[..8].copy_from_slice(&hi.to_le_bytes());
    bytes[8..].copy_from_slice(&lo.to_le_bytes());
    // RFC 4122 4.4: version 4 in the high nibble of byte 6, variant 10 in the
    // top bits of byte 8.
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let mut out = String::with_capacity(36);
    for (index, byte) in bytes.iter().enumerate() {
        if matches!(index, 4 | 6 | 8 | 10) {
            out.push('-');
        }
        out.push(char::from(HEX[(byte >> 4) as usize]));
        out.push(char::from(HEX[(byte & 0x0f) as usize]));
    }
    out
}

pub fn invoke<I: serde::de::DeserializeOwned, O: serde::Serialize>(
    name: &str,
    input: Value,
    f: fn(I) -> Result<O, String>,
) -> Result<Value, String> {
    let args = serde_json::from_value(input).map_err(|e| format!("invalid {name} input: {e}"))?;
    serde_json::to_value(f(args)?).map_err(|e| e.to_string())
}
#[macro_export]
macro_rules! hook_name {
    (FetchCatalog) => {
        "fetch_catalog"
    };
    (FetchUsage) => {
        "fetch_usage"
    };
    (TransformEvent) => {
        "transform_event"
    };
    (ParseResponse) => {
        "parse_response"
    };
    (MapError) => {
        "map_error"
    };
    (ReshapeBody) => {
        "reshape_body"
    };
}
#[macro_export]
macro_rules! export_provider {
    ($($hook:ident => $func:path),+ $(,)?) => {
        pub const HOOKS: &[&str] = &[$($crate::hook_name!($hook)),+];

        pub fn handle(hook: &str, input: $crate::Value) -> Result<$crate::Value, String> {
            match hook {
                $($crate::hook_name!($hook) => $crate::invoke(hook, input, $func),)+
                other => Err(format!("unsupported hook: {other}")),
            }
        }

        #[cfg(target_arch="wasm32")]
        #[unsafe(no_mangle)]
        pub extern "C" fn nuo_provider_hooks() -> i64 {
            $crate::encode_output(&$crate::json!(HOOKS))
        }

        #[cfg(target_arch="wasm32")]
        #[unsafe(no_mangle)]
        /// # Safety
        /// Called by the Nuo host using the guest allocation contract.
        pub unsafe extern "C" fn nuo_provider_call(ptr: i32, len: i32) -> i64 {
            unsafe { $crate::dispatch(ptr, len, handle) }
        }
    };
}
pub fn request(url: String) -> HttpRequest {
    HttpRequest {
        method: "GET".into(),
        url,
        headers: Default::default(),
        body: None,
        use_connection_auth: true,
    }
}
pub fn fetch(req: HttpRequest) -> Result<Value, String> {
    let resp = host_http_request(&req)?;
    if !(200..300).contains(&resp.status) {
        return Err(format!("provider HTTP {}", resp.status));
    }
    serde_json::from_str(&resp.body).map_err(|e| e.to_string())
}
/// Require an array if the upstream supplied a collection.
pub fn rows<'a>(body: &'a Value, key: &str) -> Result<&'a [Value], String> {
    match body.get(key) {
        None => Ok(&[]),
        Some(Value::Array(a)) => Ok(a),
        _ => Err(format!("invalid {key} collection")),
    }
}
pub fn model(id: &Value, name: &Value) -> Result<Value, String> {
    let mut m = json!({"id":id.as_str().ok_or("missing model id")?});
    if name.is_string() {
        m["name"] = name.clone()
    }
    Ok(m)
}
pub fn balance(currency: &str, total: f64) -> Value {
    json!({"quota":{"kind":"balance","currency":currency,"display_primary":format!("{currency} {total:.2}"),"total_balance":total}})
}
pub fn bucket(label: &str, unit: &str, used: f64, limit: Option<f64>, window: &Value) -> Value {
    let fraction = limit
        .filter(|l| *l > 0.)
        .map_or(0., |l| (used / l).clamp(0., 1.) as f32);
    let mut b = json!({"label":label,"unit":unit,"used_amount":used,"used_fraction":fraction,"window":window});
    if let Some(l) = limit {
        b["total_limit"] = json!(l)
    }
    b
}
