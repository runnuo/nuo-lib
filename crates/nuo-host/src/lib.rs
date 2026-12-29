//! Native operating-system capabilities used by nuo's business layers.
//!
//! The public API is expressed in semantic operations (local IPC, an owned
//! process tree, server detachment, and an advisory process lock). OS-specific
//! mechanisms stay behind those boundaries so callers never emulate a missing
//! capability with a successful no-op.

// Unit tests assert by panicking: a failed `unwrap`/`expect`/`panic!` *is* the
// test result. `cfg_attr(test, ..)` scopes that exemption to the test build only,
// so the shipped graph stays under the workspace `deny` for these lints.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]
// `nuo-host` is the workspace's OS-boundary crate (Win32 APIs, POSIX libc/flock/
// process-group/IPC FFI). Every other shipped crate inherits `unsafe_code = "deny"`.
#![allow(unsafe_code)]

pub mod artifact;
pub mod clipboard;
pub mod data;
pub mod diagnostics;
pub mod discovery;
pub mod environment;
pub mod extensions;
pub mod fs;
#[cfg(feature = "fs-watcher")]
pub mod fs_watcher;
pub mod fsutil;
#[cfg(feature = "image")]
pub mod image;
pub mod ipc;
pub mod isolated_tool;
pub mod knowledge;
pub mod lock;
#[cfg(feature = "marketplace")]
pub mod marketplace;
pub mod paths;
pub mod process;
pub mod secure_file;
pub mod shell;
pub mod supervised;
#[cfg(feature = "update")]
pub mod update;
#[cfg(feature = "websocket")]
pub mod websocket;
pub mod workflow;
pub mod workspace_sandbox;

pub use environment::{detect_device_fingerprint, detect_runtime_environment, generate_session_id};
#[cfg(feature = "fs-watcher")]
pub use fs_watcher::{FsEvent, FsEventKind, FsWatcher, WatchSubscription};
pub use supervised::{
    BackgroundJobInfo, BackgroundJobOutcome, BackgroundJobService, JobId, JobKind, JobSpec,
    JobState, Readiness, RestartPolicy,
};

/// Default TCP control-plane port shared by the daemon host and clients.
pub const DEFAULT_SERVER_PORT: u16 = 9800;

/// Resolve the default server port, honouring `NUO_PORT` when set to a valid `u16`.
///
/// An isolated instance (`NUO_HOME` sandbox, second user session, container)
/// sets `NUO_PORT` so it does not collide with the host daemon. Unparsable
/// values fall back to [`DEFAULT_SERVER_PORT`].
pub fn env_default_port() -> u16 {
    std::env::var("NUO_PORT")
        .ok()
        .and_then(|raw| raw.trim().parse::<u16>().ok())
        .unwrap_or(DEFAULT_SERVER_PORT)
}

#[cfg(windows)]
mod windows_security;

#[cfg(not(any(unix, windows)))]
compile_error!("nuo-platform supports Unix and Windows targets only");
