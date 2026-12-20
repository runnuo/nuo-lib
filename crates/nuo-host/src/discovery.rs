//! Local instance paths and read-only discovery. Only an explicit wake may probe an unadvertised endpoint.
use crate::env_default_port;
use std::time::Duration;

use std::path::{Path, PathBuf};

use crate::paths;

pub use nuo_protocol::discovery::Discovery;

const LIVENESS_TIMEOUT: Duration = Duration::from_millis(500);

/// The global discovery path for the unified server: one record
/// per user, in the instance dir (`NUO_HOME`, else
/// `$XDG_RUNTIME_DIR`, else the native data/state fallback).
pub fn global_discovery_path() -> PathBuf {
    paths::get().instance_dir().join("server.json")
}

/// The resolved server instance directory. Exposed for
/// diagnostics so a report can name *which* instance — host or sandbox —
/// it probed before listing paths inside it.
pub fn instance_dir() -> PathBuf {
    paths::get().instance_dir()
}

/// Native local endpoint for the unified per-user server.
pub fn default_local_endpoint() -> Result<crate::ipc::LocalEndpoint, String> {
    let instance_dir = paths::get().instance_dir();
    let instance_key = format!("server-{}", paths::project_bucket_name(&instance_dir));
    crate::ipc::endpoint_for_instance(instance_dir.join("server.sock"), &instance_key)
        .map_err(|error| format!("could not resolve local server endpoint: {error}"))
}

/// The server's single-instance lock path: a companion `server.lock` next to
/// the global discovery record. The server holds an exclusive lock on it for
/// its whole lifetime.
pub fn global_lock_path() -> PathBuf {
    paths::get().instance_dir().join("server.lock")
}

/// Read the global discovery record.
pub fn read() -> Option<Discovery> {
    read_at(&global_discovery_path())
}

pub fn read_at(path: &Path) -> Option<Discovery> {
    let bytes = crate::secure_file::read_private(path).ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// Read and validate the discovery record at `path`.
///
/// Async because liveness is proven by *connecting*, and the blocking form of
/// that parks the calling thread. This is the hot path — every client start and
/// every control verb comes through here — so a blocking probe cost a worker
/// thread for the duration of each endpoint probe.
pub async fn discover_at(path: &Path) -> Option<Discovery> {
    let path = path.to_owned();
    let info = tokio::task::spawn_blocking(move || read_at(&path).filter(server_process_matches))
        .await
        .ok()??;
    if !is_alive(&info).await {
        return None;
    }
    Some(info)
}

fn server_process_matches(info: &Discovery) -> bool {
    crate::process::process_identity(info.pid).is_ok_and(|identity| {
        info.process_birth_token
            .is_none_or(|expected| expected == identity.birth_token)
    })
}

/// Whether the advertised server still answers.
///
/// A completed connect is the signal; the stream is dropped at once rather
/// than spoken to.
async fn is_alive(info: &Discovery) -> bool {
    match info.local_endpoint.clone() {
        Some(endpoint)
            if tokio::time::timeout(LIVENESS_TIMEOUT, crate::ipc::probe_async(&endpoint))
                .await
                .is_ok_and(|probe| probe.connectable) =>
        {
            true
        }
        _ if info.port == 0 => false,
        _ => {
            let addr = std::net::SocketAddr::from(([127, 0, 0, 1], info.port));
            tokio::time::timeout(LIVENESS_TIMEOUT, tokio::net::TcpStream::connect(addr))
                .await
                .is_ok_and(|result| result.is_ok())
        }
    }
}

pub async fn discover() -> Option<Discovery> {
    discover_at(&global_discovery_path()).await
}

/// Explicit activation for applications that intend to start work.
pub async fn wake(explicit_port: Option<u16>) -> bool {
    let mut woken = false;
    if let Ok(endpoint) = default_local_endpoint() {
        woken = tokio::time::timeout(LIVENESS_TIMEOUT, crate::ipc::probe_async(&endpoint))
            .await
            .is_ok_and(|probe| probe.connectable);
    }
    if !woken {
        let port = explicit_port.unwrap_or_else(env_default_port);
        let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
        woken = tokio::time::timeout(
            Duration::from_millis(250),
            tokio::net::TcpStream::connect(addr),
        )
        .await
        .is_ok_and(|result| result.is_ok());
    }
    woken
}

/// Check advertised process identity without opening either listener.
pub fn read_live_record() -> Option<Discovery> {
    read().filter(server_process_matches)
}
