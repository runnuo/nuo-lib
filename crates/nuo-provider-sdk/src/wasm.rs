#![allow(unsafe_code)]
use super::*;
#[link(wasm_import_module = "nuo_host")]
unsafe extern "C" {
    fn log(level: i32, ptr: i32, len: i32);
    fn env_get(key_ptr: i32, key_len: i32, out_ptr_ptr: i32, out_len_ptr: i32) -> i32;
    fn http_request(req_ptr: i32, req_len: i32, out_ptr_ptr: i32, out_len_ptr: i32) -> i32;
    fn state_get(key_ptr: i32, key_len: i32, out_ptr_ptr: i32, out_len_ptr: i32) -> i32;
    fn state_set(key_ptr: i32, key_len: i32, val_ptr: i32, val_len: i32) -> i32;
    fn now_ms() -> i64;
    fn random_u64() -> i64;
}

/// Wall-clock milliseconds since the Unix epoch.
///
/// Provider plugins are the only guests that receive this: a surface mints
/// opaque identifiers its upstream only checks for shape and stability, and
/// inventing them from whatever state the guest holds would make them collide
/// across processes sharing one upstream.
pub fn host_now_ms() -> i64 {
    unsafe { now_ms() }
}

/// 64 random bits from the host.
pub fn host_random_u64() -> u64 {
    unsafe { random_u64() as u64 }
}

#[unsafe(no_mangle)]
pub extern "C" fn nuo_alloc(len: i32) -> i32 {
    if len <= 0 {
        return 0;
    }
    let mut buf = Vec::<u8>::with_capacity(len as usize);
    let ptr = buf.as_mut_ptr();
    std::mem::forget(buf);
    ptr as i32
}

#[unsafe(no_mangle)]
/// # Safety
/// Only pass live guest allocations with their original size, exactly once.
pub unsafe extern "C" fn nuo_dealloc(ptr: i32, len: i32) {
    if ptr == 0 || len <= 0 {
        return;
    }
    unsafe {
        let _ = Vec::from_raw_parts(ptr as *mut u8, 0, len as usize);
    }
}

pub fn host_log(level: i32, msg: &str) {
    unsafe {
        log(level, msg.as_ptr() as i32, msg.len() as i32);
    }
}

pub fn host_env_get(key: &str) -> Option<String> {
    let mut out_ptr: i32 = 0;
    let mut out_len: i32 = 0;
    let code = unsafe {
        env_get(
            key.as_ptr() as i32,
            key.len() as i32,
            &mut out_ptr as *mut i32 as i32,
            &mut out_len as *mut i32 as i32,
        )
    };
    if code != 0 || out_ptr == 0 || out_len < 0 {
        return None;
    }
    // The import writes its response into a new nuo_alloc allocation and
    // transfers ownership to this guest. Reclaim it even on decode errors.
    let bytes =
        unsafe { Vec::from_raw_parts(out_ptr as *mut u8, out_len as usize, out_len as usize) };
    String::from_utf8(bytes).ok()
}

/// Read one host-owned conversation-state key.
///
/// The host scopes it to (this plugin, this connection, this conversation), so
/// a key is only ever the plugin's own name for a fact. `None` means "never
/// written" — distinct from a value stored as an empty string.
pub fn host_state_get(key: &str) -> Option<String> {
    let mut out_ptr: i32 = 0;
    let mut out_len: i32 = 0;
    let code = unsafe {
        state_get(
            key.as_ptr() as i32,
            key.len() as i32,
            &mut out_ptr as *mut i32 as i32,
            &mut out_len as *mut i32 as i32,
        )
    };
    if code != 0 || out_ptr == 0 || out_len < 0 {
        return None;
    }
    // The import writes its response into a new nuo_alloc allocation and
    // transfers ownership to this guest. Reclaim it even on decode errors.
    let bytes =
        unsafe { Vec::from_raw_parts(out_ptr as *mut u8, out_len as usize, out_len as usize) };
    String::from_utf8(bytes).ok()
}

/// Write one host-owned conversation-state key, durably.
///
/// Returns an error when the host has no scope for this call (a control-plane
/// hook outside a conversation) or the write failed. A plugin must treat that as
/// "the ledger does not exist" rather than continuing as if it did.
pub fn host_state_set(key: &str, value: &str) -> Result<(), String> {
    let code = unsafe {
        state_set(
            key.as_ptr() as i32,
            key.len() as i32,
            value.as_ptr() as i32,
            value.len() as i32,
        )
    };
    if code == 0 {
        Ok(())
    } else {
        Err(format!("state_set failed with code {code}"))
    }
}

pub fn host_http_request(req: &HttpRequest) -> Result<HttpResponse, String> {
    let raw = serde_json::to_vec(req).map_err(|e| e.to_string())?;
    let mut out_ptr: i32 = 0;
    let mut out_len: i32 = 0;
    let code = unsafe {
        http_request(
            raw.as_ptr() as i32,
            raw.len() as i32,
            &mut out_ptr as *mut i32 as i32,
            &mut out_len as *mut i32 as i32,
        )
    };
    if code != 0 {
        return Err(format!("host http_request failed with code {code}"));
    }
    if out_ptr == 0 || out_len <= 0 {
        return Err("empty host response".into());
    }
    // The import writes its response into a new nuo_alloc allocation and
    // transfers ownership to this guest. Reclaim it even on decode errors.
    let bytes =
        unsafe { Vec::from_raw_parts(out_ptr as *mut u8, out_len as usize, out_len as usize) };
    serde_json::from_slice(&bytes).map_err(|e| e.to_string())
}

/// Dispatch helper for `nuo_provider_call(ptr, len) -> i64`.
/// # Safety
/// The host must supply a valid input allocation for the duration of this call.
pub unsafe fn dispatch<F>(ptr: i32, len: i32, handler: F) -> i64
where
    F: FnOnce(&str, Value) -> Result<Value, String>,
{
    if ptr == 0 || len <= 0 {
        return 0;
    }
    let input = unsafe { std::slice::from_raw_parts(ptr as *const u8, len.max(0) as usize) };
    let envelope = match serde_json::from_slice::<HookCall>(input) {
        Ok(call) => match handler(&call.hook, call.input) {
            Ok(ok) => json!({ "ok": ok }),
            Err(err) => json!({ "err": err }),
        },
        Err(err) => json!({ "err": format!("invalid hook call envelope: {err}") }),
    };
    encode_output(&envelope)
}

pub fn encode_output(envelope: &Value) -> i64 {
    let out = serde_json::to_vec(envelope).unwrap_or_else(|_| b"{\"err\":\"encode\"}".to_vec());
    let out_len = out.len() as i32;
    let out_ptr = Box::into_raw(out.into_boxed_slice()) as *mut u8 as i32;
    ((out_ptr as u64) << 32 | (out_len as u32 as u64)) as i64
}
