//! Per-thread fixtures never open a socket or read environment credentials.
use super::*;
use std::{
    cell::RefCell,
    collections::{BTreeMap, VecDeque},
};
#[derive(Default)]
pub struct MockHost {
    pub requests: Vec<HttpRequest>,
    pub responses: VecDeque<HttpResponse>,
    pub state: BTreeMap<String, String>,
    pub now: i64,
    pub seed: u64,
}
thread_local! {static HOST:RefCell<MockHost>=RefCell::default();}
impl MockHost {
    pub fn install(self) {
        HOST.set(self)
    }
    pub fn take() -> Self {
        HOST.take()
    }
}
pub fn host_http_request(req: &HttpRequest) -> Result<HttpResponse, String> {
    HOST.with_borrow_mut(|h| {
        h.requests.push(req.clone());
        h.responses
            .pop_front()
            .ok_or_else(|| "no mock response".into())
    })
}
pub fn host_now_ms() -> i64 {
    HOST.with_borrow(|h| h.now)
}
pub fn host_random_u64() -> u64 {
    HOST.with_borrow_mut(|h| {
        h.seed = h.seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        h.seed
    })
}
pub fn host_state_get(k: &str) -> Option<String> {
    HOST.with_borrow(|h| h.state.get(k).cloned())
}
pub fn host_state_set(k: &str, v: &str) -> Result<(), String> {
    HOST.with_borrow_mut(|h| h.state.insert(k.into(), v.into()));
    Ok(())
}
pub fn host_log(_: i32, _: &str) {}
pub fn host_env_get(_: &str) -> Option<String> {
    None
}
