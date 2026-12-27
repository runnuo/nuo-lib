//! Native tools with only a bounded static image and a pair of protocol pipes.
//! This profile must never inherit the workspace sandbox's host mounts.
use std::path::Path;
use tokio::process::Child;

const UNAVAILABLE: &str = "native tool isolation unavailable";

#[cfg(all(
    target_os = "linux",
    target_arch = "x86_64",
    target_pointer_width = "64"
))]
mod linux;
#[cfg(all(
    target_os = "linux",
    target_arch = "x86_64",
    target_pointer_width = "64"
))]
use linux as platform;

#[cfg(not(all(
    target_os = "linux",
    target_arch = "x86_64",
    target_pointer_width = "64"
)))]
mod platform {
    use super::*;

    pub(super) fn image(_: &Path) -> Result<Vec<u8>, String> {
        Err(UNAVAILABLE.into())
    }

    pub(super) fn run(_: Vec<u8>) -> Result<Child, String> {
        Err(UNAVAILABLE.into())
    }
}

/// Check the package image. Successful validation alone confers no execution rights.
pub fn validate(executable: &Path) -> Result<(), String> {
    platform::image(executable).map(drop)
}

/// Launch a private, already admitted copy. Revalidate the exact bytes supplied
/// to the launcher. A failed launch or protocol handshake must end the request.
pub fn spawn(executable: &Path) -> Result<Child, String> {
    platform::run(platform::image(executable)?)
}

#[cfg(test)]
mod tests;
