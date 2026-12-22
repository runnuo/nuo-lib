//! Release manifest: what a newer Nuo release contains and where its verified
//! binaries live.
//!
//! One JSON document is published per release at a stable URL so both `nuo`
//! (CLI) and `nuo-server` (daemon) resolve updates from the same source of
//! truth without scraping HTML or trusting redirects:
//!
//! ```json
//! {
//!   "version": "0.1.0",
//!   "protocol": 50,
//!   "cli": {
//!     "x86_64-unknown-linux-gnu": {
//!       "url": "https://github.com/runnuo/nuo-server/releases/download/v0.1.0/nuo-x86_64-unknown-linux-gnu",
//!       "sha256": "<64 hex chars>"
//!     }
//!   },
//!   "server": {
//!     "x86_64-unknown-linux-gnu": {
//!       "url": "https://github.com/runnuo/nuo-server/releases/download/v0.1.0/nuo-server-x86_64-unknown-linux-gnu",
//!       "sha256": "<64 hex chars>"
//!     }
//!   }
//! }
//! ```
//!
//! Three invariants govern parsing and validation:
//!
//! - **Every listed artifact requires an `https://` URL and a 64-hex SHA-256
//!   digest (`[INV-UPD-01]`).** There is no unsigned fallback.
//! - **The manifest never chooses the target.** Each binary resolves its own
//!   compiled target triple and looks up its own [`Component`] table.
//! - **Protocol changes are surfaced, not fatal to parsing.** A newer release
//!   that bumps [`nuo_protocol::PROTOCOL_VERSION`] must still be parseable and
//!   installable so users can upgrade both ends across a protocol boundary;
//!   callers inspect [`ReleaseManifest::protocol_differs`] to emit a clear
//!   co-upgrade notice.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::paths;

/// The environment variable that overrides the manifest URL (mirrors, tests,
/// air-gapped installs).
pub const MANIFEST_URL_ENV: &str = "NUO_UPDATE_MANIFEST_URL";

/// The default manifest location: the `latest` release asset of the release
/// repository.
pub const DEFAULT_MANIFEST_URL: &str =
    "https://github.com/runnuo/nuo-server/releases/latest/download/nuo-release-manifest.json";

/// The release asset name that [`DEFAULT_MANIFEST_URL`] resolves to.
pub const MANIFEST_ASSET: &str = "nuo-release-manifest.json";

/// Which Nuo binary is being updated.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Component {
    /// The terminal client (`nuo`).
    Cli,
    /// The headless daemon host (`nuo-server`).
    Server,
}

impl Component {
    /// The executable basename on Unix.
    pub const fn binary_name(self) -> &'static str {
        match self {
            Self::Cli => "nuo",
            Self::Server => "nuo-server",
        }
    }

    /// The XDG / `nuo-host` application namespace for state and locks.
    pub const fn app_name(self) -> &'static str {
        match self {
            Self::Cli => paths::CLI_APP_NAME,
            Self::Server => paths::SERVER_APP_NAME,
        }
    }

    /// The relative installer receipt path under `<prefix>/` when installed by
    /// the public release installer.
    pub const fn receipt_rel_path(self) -> &'static str {
        match self {
            Self::Cli => "share/nuo-cli/installer/cli.sha256",
            Self::Server => "share/nuo-server/installer/server.sha256",
        }
    }

    /// The relative binary path suffix under `<prefix>/` matching an installer
    /// receipt.
    pub const fn bin_rel_path(self) -> &'static str {
        match self {
            Self::Cli => "bin/nuo",
            Self::Server => "bin/nuo-server",
        }
    }

    /// The counterpart component that must be upgraded alongside this one when
    /// the Wire protocol number changes.
    pub const fn peer_binary_name(self) -> &'static str {
        match self {
            Self::Cli => "nuo-server",
            Self::Server => "nuo",
        }
    }
}

/// One downloadable binary entry in a [`ReleaseManifest`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseArtifact {
    /// Absolute `https` URL of the binary for this target.
    pub url: String,
    /// Lowercase or uppercase 64-character hex SHA-256 of the binary bytes.
    pub sha256: String,
}

/// A published Nuo release describing paired CLI and Server artifacts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseManifest {
    /// SemVer product version, with or without a leading `v`.
    pub version: String,
    /// Wire protocol version spoken by this release.
    pub protocol: u32,
    /// Per-target CLI artifacts, keyed by Rust target triple.
    #[serde(default)]
    pub cli: BTreeMap<String, ReleaseArtifact>,
    /// Per-target Server artifacts, keyed by Rust target triple.
    #[serde(default)]
    pub server: BTreeMap<String, ReleaseArtifact>,
}

impl ReleaseManifest {
    /// The version with any leading `v` removed.
    pub fn version_trimmed(&self) -> &str {
        self.version.trim().trim_start_matches('v')
    }

    /// The artifact table for `component`.
    pub fn artifacts_for(&self, component: Component) -> &BTreeMap<String, ReleaseArtifact> {
        match component {
            Component::Cli => &self.cli,
            Component::Server => &self.server,
        }
    }

    /// The artifact for `(component, target)`, if this release ships one.
    pub fn artifact_for(&self, component: Component, target: &str) -> Option<&ReleaseArtifact> {
        self.artifacts_for(component).get(target)
    }

    /// Whether this release speaks a different Wire protocol than `installed`.
    pub const fn protocol_differs(&self, installed_protocol: u32) -> bool {
        self.protocol != installed_protocol
    }

    /// Parse and validate a manifest body.
    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        let manifest: Self = serde_json::from_slice(bytes)
            .map_err(|error| format!("invalid release manifest: {error}"))?;
        manifest.validate()?;
        Ok(manifest)
    }

    fn validate(&self) -> Result<(), String> {
        if self.version_trimmed().is_empty() {
            return Err("release manifest carries no version".into());
        }
        if super::parse_semver(self.version_trimmed()).is_none() {
            return Err(format!(
                "invalid release version '{}'",
                self.version_trimmed()
            ));
        }
        if self.protocol == 0 {
            return Err("release manifest carries invalid protocol 0".into());
        }
        if self.cli.is_empty() && self.server.is_empty() {
            return Err(format!(
                "release manifest for {} lists no artifacts",
                self.version_trimmed()
            ));
        }
        for (group, map) in [("cli", &self.cli), ("server", &self.server)] {
            for (target, artifact) in map {
                if !is_sha256_hex(&artifact.sha256) {
                    return Err(format!(
                        "release manifest {group} artifact '{target}' has no 64-hex SHA-256 digest"
                    ));
                }
                if !artifact.url.starts_with("https://") {
                    return Err(format!(
                        "release manifest {group} artifact '{target}' URL must use HTTPS: {}",
                        artifact.url
                    ));
                }
            }
        }
        Ok(())
    }

    /// The manifest URL this process should consult.
    pub fn endpoint() -> String {
        std::env::var(MANIFEST_URL_ENV)
            .ok()
            .map(|raw| raw.trim().to_string())
            .filter(|raw| !raw.is_empty())
            .unwrap_or_else(|| DEFAULT_MANIFEST_URL.to_string())
    }
}

/// Whether `value` is exactly 64 hexadecimal characters.
pub fn is_sha256_hex(value: &str) -> bool {
    value.len() == 64 && value.chars().all(|c| c.is_ascii_hexdigit())
}

/// The Rust target triple this binary was built for.
///
/// Resolved from the compiler's own `cfg` values rather than a runtime probe:
/// an artifact is linked for one ABI, and asking the OS what it is can disagree
/// with what the binary is (Rosetta, WSL, a container).
pub fn host_target_triple() -> Result<&'static str, String> {
    let triple = match (std::env::consts::ARCH, std::env::consts::OS) {
        ("x86_64", "linux") => "x86_64-unknown-linux-gnu",
        ("aarch64", "linux") => "aarch64-unknown-linux-gnu",
        ("x86_64", "macos") => "x86_64-apple-darwin",
        ("aarch64", "macos") => "aarch64-apple-darwin",
        ("x86_64", "windows") => "x86_64-pc-windows-msvc",
        ("aarch64", "windows") => "aarch64-pc-windows-msvc",
        (arch, os) => {
            return Err(format!(
                "no prebuilt nuo release for this platform ({arch}-{os}); \
                 build from source instead"
            ));
        }
    };
    Ok(triple)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn digest() -> String {
        "a".repeat(64)
    }

    fn manifest_json(version: &str, protocol: u32, digest: &str) -> String {
        format!(
            r#"{{
                "version": "{version}",
                "protocol": {protocol},
                "cli": {{
                    "x86_64-unknown-linux-gnu": {{
                        "url": "https://example.test/nuo",
                        "sha256": "{digest}"
                    }}
                }},
                "server": {{
                    "x86_64-unknown-linux-gnu": {{
                        "url": "https://example.test/nuo-server",
                        "sha256": "{digest}"
                    }}
                }}
            }}"#
        )
    }

    #[test]
    fn a_well_formed_manifest_parses_both_components() {
        let manifest =
            ReleaseManifest::parse(manifest_json("v0.1.0", 50, &digest()).as_bytes()).unwrap();
        assert_eq!(manifest.version_trimmed(), "0.1.0");
        assert!(
            manifest
                .artifact_for(Component::Cli, "x86_64-unknown-linux-gnu")
                .is_some()
        );
        assert!(
            manifest
                .artifact_for(Component::Server, "x86_64-unknown-linux-gnu")
                .is_some()
        );
        assert!(
            manifest
                .artifact_for(Component::Cli, "aarch64-apple-darwin")
                .is_none()
        );
    }

    #[test]
    fn a_protocol_bump_is_parseable_and_flagged() {
        let next_proto = nuo_protocol::PROTOCOL_VERSION + 1;
        let manifest =
            ReleaseManifest::parse(manifest_json("0.2.0", next_proto, &digest()).as_bytes())
                .expect("a protocol bump must not block self-update");
        assert!(manifest.protocol_differs(nuo_protocol::PROTOCOL_VERSION));
        assert!(!manifest.protocol_differs(next_proto));
    }

    #[test]
    fn rejects_protocol_zero_plaintext_and_bad_digest() {
        assert!(ReleaseManifest::parse(manifest_json("0.1.0", 0, &digest()).as_bytes()).is_err());
        assert!(
            ReleaseManifest::parse(manifest_json("0.1.0", 50, "short").as_bytes())
                .unwrap_err()
                .contains("SHA-256")
        );
        let http = manifest_json("0.1.0", 50, &digest()).replace("https://", "http://");
        assert!(ReleaseManifest::parse(http.as_bytes()).is_err());
    }

    #[test]
    fn rejects_empty_artifacts_and_blank_version() {
        assert!(
            ReleaseManifest::parse(br#"{"version":"1.0.0","protocol":50,"cli":{},"server":{}}"#)
                .is_err()
        );
        assert!(ReleaseManifest::parse(manifest_json("  ", 50, &digest()).as_bytes()).is_err());
    }

    #[test]
    fn digests_must_be_exactly_64_hex_characters() {
        assert!(is_sha256_hex(&"0".repeat(64)));
        assert!(is_sha256_hex(&"aB".repeat(32)));
        assert!(!is_sha256_hex(&"0".repeat(63)));
        assert!(!is_sha256_hex(&"0".repeat(65)));
        assert!(!is_sha256_hex(&"g".repeat(64)));
    }

    #[test]
    fn the_host_triple_resolves_on_supported_platforms() {
        let triple = host_target_triple().expect("supported test platform");
        assert!(triple.contains(std::env::consts::ARCH));
    }
}
