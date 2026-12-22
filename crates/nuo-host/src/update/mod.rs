//! Shared self-update engine for `nuo` (CLI) and `nuo-server` (daemon).
//!
//! Each binary updates **only itself** (`Component::Cli` or
//! `Component::Server`) through the same verified pipeline:
//!
//! 1. Acquire a per-component advisory lock (`[INV-UPD-04]`).
//! 2. Verify that the running image is self-managed (`[INV-UPD-05]`).
//! 3. Fetch the release manifest over HTTPS (`[INV-UPD-02]`).
//! 4. Download the target-triple binary, verify its SHA-256 (`[INV-UPD-01]`),
//!    stage beside the target (`[INV-UPD-03]`), and atomically replace it.
//!
//! Neither component restarts a running service; the supervisor owns daemon
//! lifecycle.

pub mod check;
pub mod install;
pub mod manifest;

use std::cmp::Ordering;
use std::path::{Path, PathBuf};
use std::time::Duration;

use install::{InstallOwner, Phase};
use manifest::{Component, ReleaseArtifact, ReleaseManifest};

/// What the user asked `<binary> update` to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateAction {
    /// Check, download, verify, and atomically install the binary.
    Install { version: Option<String> },
    /// Report whether a newer release exists without touching disk.
    Check,
}

/// The largest binary artifact this updater will buffer in memory.
pub const MAX_ARTIFACT_BYTES: usize = 256 * 1024 * 1024;

/// Deadline for a manifest fetch.
const MANIFEST_TIMEOUT: Duration = Duration::from_secs(20);

/// Deadline for an artifact download.
const ARTIFACT_TIMEOUT: Duration = Duration::from_secs(300);

/// Configuration describing which binary is running this update.
#[derive(Debug, Clone)]
pub struct UpdateTarget {
    /// Which component is being updated.
    pub component: Component,
    /// The currently running SemVer version (`env!("CARGO_PKG_VERSION")`).
    pub current_version: &'static str,
    /// Advisory lock path preventing concurrent updates of this component.
    pub lock_path: PathBuf,
}

impl UpdateTarget {
    /// Build a target for `component` using its standard `nuo-host` lock file.
    pub fn for_component(component: Component, current_version: &'static str) -> Self {
        let lock_path = crate::paths::for_app(component.app_name()).update_lock_file();
        Self {
            component,
            current_version,
            lock_path,
        }
    }
}

/// Result of a read-only update check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckOutcome {
    pub current: String,
    pub latest: String,
    pub latest_protocol: u32,
    pub update_available: bool,
    pub protocol_changed: bool,
}

/// Result of an install invocation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallOutcome {
    pub previous: String,
    pub installed: String,
    pub target_path: PathBuf,
    pub protocol: u32,
    pub protocol_changed: bool,
    pub already_current: bool,
}

/// Probe the release manifest without touching disk.
pub async fn check_latest(target: &UpdateTarget) -> Result<CheckOutcome, String> {
    let manifest = fetch_manifest(&ReleaseManifest::endpoint(), target.current_version).await?;
    let latest = manifest.version_trimmed().to_string();
    let current = target.current_version.to_string();
    let update_available = is_newer(&latest, &current);
    let protocol_changed = manifest.protocol_differs(nuo_protocol::PROTOCOL_VERSION);
    Ok(CheckOutcome {
        current,
        latest,
        latest_protocol: manifest.protocol,
        update_available,
        protocol_changed,
    })
}

/// Download, verify, stage, and atomically install `target`.
pub async fn install_release(
    target: &UpdateTarget,
    version: Option<&str>,
) -> Result<InstallOutcome, String> {
    let bin = target.component.binary_name();
    let _guard = crate::lock::ProcessLock::acquire(&target.lock_path)
        .map_err(|error| format!("another {bin} update appears to be running: {error}"))?;

    let image = install::current_image()?;
    install::sweep_old_images(&image);

    let owner = install::classify_install(&image);
    if !owner.is_self_managed() {
        return Err(refusal_message(target.component, owner, &image));
    }

    let manifest_url = match version {
        Some(requested) => {
            let trimmed = requested.trim().trim_start_matches('v');
            if parse_semver(trimmed).is_none() {
                return Err(format!("invalid target version '{requested}'"));
            }
            version_manifest_url(trimmed)
        }
        None => ReleaseManifest::endpoint(),
    };
    let manifest = fetch_manifest(&manifest_url, target.current_version).await?;

    let target_version = match version {
        Some(requested) => {
            let requested = requested.trim().trim_start_matches('v');
            if manifest.version_trimmed() != requested {
                return Err(format!(
                    "release manifest at {manifest_url} describes {}, not {requested}",
                    manifest.version_trimmed()
                ));
            }
            requested.to_string()
        }
        None => manifest.version_trimmed().to_string(),
    };

    let current = target.current_version;
    let protocol_changed = manifest.protocol_differs(nuo_protocol::PROTOCOL_VERSION);
    if version.is_none() && target_version != current && !is_newer(&target_version, current) {
        return Err("refusing automatic downgrade; specify a version explicitly".into());
    }
    if target_version == current {
        return Ok(InstallOutcome {
            previous: current.to_string(),
            installed: current.to_string(),
            target_path: image,
            protocol: manifest.protocol,
            protocol_changed,
            already_current: true,
        });
    }

    let triple = manifest::host_target_triple()?;
    let artifact = manifest
        .artifact_for(target.component, triple)
        .ok_or_else(|| {
            let supported = manifest
                .artifacts_for(target.component)
                .keys()
                .cloned()
                .collect::<Vec<_>>()
                .join(", ");
            if supported.is_empty() {
                format!("release {target_version} publishes no {bin} artifact")
            } else {
                format!(
                    "release {target_version} publishes no {bin} artifact for {triple}; \
                     supported targets are: {supported}"
                )
            }
        })?;

    eprintln!("{bin}: {current} -> {target_version} ({triple})");

    // Phase 1: Staged
    let bytes = fetch_artifact(artifact, target.current_version).await?;
    install::verify(artifact, &bytes)?;
    let staged = install::stage(target.component, &image, &target_version, &bytes)?;
    report(bin, Phase::Staged, &target_version, &image);

    // Phase 2: Installed
    install::commit(&staged)?;
    report(bin, Phase::Installed, &target_version, &image);

    Ok(InstallOutcome {
        previous: current.to_string(),
        installed: target_version,
        target_path: image,
        protocol: manifest.protocol,
        protocol_changed,
        already_current: false,
    })
}

/// Build the manifest URL for one explicit version tag.
pub fn version_manifest_url(version: &str) -> String {
    let version = version.trim().trim_start_matches('v');
    let latest = ReleaseManifest::endpoint();
    latest.replace("/latest/download/", &format!("/download/v{version}/"))
}

fn report(bin: &str, phase: Phase, version: &str, image: &Path) {
    match phase {
        Phase::Staged => {
            eprintln!("{bin}: staged {version} (checksum verified, target untouched)");
        }
        Phase::Installed => {
            eprintln!("{bin}: installed {version} -> {}", image.display());
        }
    }
}

/// Human-readable refusal when the running binary is managed externally.
pub fn refusal_message(component: Component, owner: InstallOwner, image: &Path) -> String {
    let bin = component.binary_name();
    format!(
        "this {bin} is managed by {} ({}), so `{bin} update` will not overwrite it.\n  \
         • upgrade with: {}\n  \
         • install a self-managed copy instead: see the README's install section",
        owner.as_str(),
        image.display(),
        owner.upgrade_hint(component)
    )
}

/// Parsed SemVer 2.0.0 version (major, minor, patch, optional prerelease
/// identifiers). Build metadata (`+...`) is ignored for precedence per spec.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SemVer {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pub pre: Vec<PreId>,
}

/// One dot-separated prerelease identifier.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PreId {
    Numeric(u64),
    AlphaNumeric(String),
}

impl Ord for PreId {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Self::Numeric(a), Self::Numeric(b)) => a.cmp(b),
            (Self::Numeric(_), Self::AlphaNumeric(_)) => Ordering::Less,
            (Self::AlphaNumeric(_), Self::Numeric(_)) => Ordering::Greater,
            (Self::AlphaNumeric(a), Self::AlphaNumeric(b)) => a.cmp(b),
        }
    }
}

impl PartialOrd for PreId {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for SemVer {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.major, self.minor, self.patch)
            .cmp(&(other.major, other.minor, other.patch))
            .then_with(|| match (self.pre.is_empty(), other.pre.is_empty()) {
                (true, true) => Ordering::Equal,
                (true, false) => Ordering::Greater,
                (false, true) => Ordering::Less,
                (false, false) => self.pre.cmp(&other.pre),
            })
    }
}

impl PartialOrd for SemVer {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// Parse a SemVer 2.0.0 string (with optional leading `v`).
pub fn parse_semver(raw: &str) -> Option<SemVer> {
    let s = raw.trim().trim_start_matches('v');
    let without_build = s.split('+').next()?;
    let (core, pre_raw) = match without_build.split_once('-') {
        Some((core, pre)) => (core, Some(pre)),
        None => (without_build, None),
    };
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next()?.parse::<u64>().ok()?;
    let patch = parts.next()?.parse::<u64>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    let pre = match pre_raw {
        None => Vec::new(),
        Some("") => return None,
        Some(raw_pre) => {
            let mut ids = Vec::new();
            for part in raw_pre.split('.') {
                if part.is_empty() {
                    return None;
                }
                if part.bytes().all(|b| b.is_ascii_digit()) {
                    ids.push(PreId::Numeric(part.parse::<u64>().ok()?));
                } else {
                    ids.push(PreId::AlphaNumeric(part.to_string()));
                }
            }
            ids
        }
    };
    Some(SemVer {
        major,
        minor,
        patch,
        pre,
    })
}

/// Whether `candidate` is strictly newer than `installed`, by SemVer.
///
/// Unparseable versions fall back to inequality so non-SemVer builds are never
/// falsely told they are current.
pub fn is_newer(candidate: &str, installed: &str) -> bool {
    match (parse_semver(candidate), parse_semver(installed)) {
        (Some(candidate), Some(installed)) => candidate > installed,
        _ => candidate.trim() != installed.trim(),
    }
}

/// Fetch and validate the release manifest.
pub async fn fetch_manifest(
    url: &str,
    user_agent_version: &str,
) -> Result<ReleaseManifest, String> {
    let bytes = get(url, MANIFEST_TIMEOUT, 4 * 1024 * 1024, user_agent_version).await?;
    ReleaseManifest::parse(&bytes)
}

async fn fetch_artifact(
    artifact: &ReleaseArtifact,
    user_agent_version: &str,
) -> Result<Vec<u8>, String> {
    let bytes = get(
        &artifact.url,
        ARTIFACT_TIMEOUT,
        MAX_ARTIFACT_BYTES,
        user_agent_version,
    )
    .await?;
    if bytes.is_empty() {
        return Err(format!(
            "downloaded an empty artifact from {}",
            artifact.url
        ));
    }
    Ok(bytes)
}

// Netune follows redirects inside Client::request. Check each destination
// before DNS or connection establishment. Each fetch owns a fresh pool.
struct UpdateConnector(netune::TlsRouterConnector<netune::TcpConnector>);

impl netune::Connector for UpdateConnector {
    async fn connect(
        &self,
        target: &netune::Target,
        recorder: &netune::TraceCollector,
    ) -> Result<netune::Established, netune::NetError> {
        if target.tls_server_name().is_none()
            && !(cfg!(any(test, feature = "test-path-override"))
                && target.authority.starts_with("127.0.0.1:"))
        {
            return Err(netune::NetError::Security("updates require HTTPS".into()));
        }
        self.0.connect(target, recorder).await
    }
}

/// A bounded GET over the owned transport (`[INV-UPD-02]`), exposed for
/// downstream transport-security tests.
#[cfg(any(test, feature = "test-path-override"))]
pub async fn get_bounded(
    url: &str,
    timeout: Duration,
    limit: usize,
    user_agent_version: &str,
) -> Result<Vec<u8>, String> {
    get(url, timeout, limit, user_agent_version).await
}

/// A bounded GET over the owned transport (`[INV-UPD-02]`).
async fn get(
    url: &str,
    timeout: Duration,
    limit: usize,
    user_agent_version: &str,
) -> Result<Vec<u8>, String> {
    let mut config = netune::ClientConfig::default()
        .with_max_redirects(4)
        .with_user_agent(format!("nuo/{user_agent_version} (+self-update)"));
    config.limits.max_body_bytes = limit as u64;
    let connector = UpdateConnector(netune::TlsRouterConnector::platform_default(
        netune::TcpConnector::default(),
    ));
    let client = netune::Client::new(connector, netune::Pool::default(), config);
    let fetch = async {
        let (target, path) =
            netune::Target::from_url(url).map_err(|_| "invalid update URL".to_string())?;
        let head = netune::RequestHead::new(netune::Method::GET, path);
        let mut response = client.request(&target, head, None).await.map_err(|error| {
            format!(
                "{} [{} trace {}]",
                error,
                error.diagnostic().code,
                error.trace().meta.id
            )
        })?;
        if !response.head.status.is_success() {
            return Err(format!("HTTP {}", response.head.status));
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response
            .body
            .next_chunk()
            .await
            .map_err(|e| e.to_string())?
        {
            if chunk.len() > limit - bytes.len() {
                return Err(format!("response exceeded {limit} byte limit"));
            }
            bytes.extend_from_slice(&chunk);
        }
        Ok(bytes)
    };
    tokio::time::timeout(timeout, fetch)
        .await
        .map_err(|_| "update request timed out".to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_comparison_uses_semver_and_is_never_optimistic() {
        assert!(is_newer("0.0.109", "0.0.108"));
        assert!(is_newer("v0.1.0", "0.0.108"));
        assert!(is_newer("0.1.0", "0.1.0-rc.1"));
        assert!(is_newer("0.1.0-rc.2", "0.1.0-rc.1"));
        assert!(!is_newer("0.1.0-rc.1", "0.1.0"));
        assert!(!is_newer("0.0.108", "0.0.108"));
        assert!(!is_newer("0.0.107", "0.0.108"));
        assert!(is_newer("nightly", "0.0.108"));
        assert!(!is_newer(" 0.0.108 ", "0.0.108"));
    }

    #[test]
    fn an_explicit_version_keeps_the_manifest_host() {
        let url = version_manifest_url("v0.0.109");
        assert!(url.contains("/releases/download/v0.0.109/"));
        assert!(!url.contains("/latest/"));
        assert!(url.ends_with(manifest::MANIFEST_ASSET));
    }

    #[test]
    fn refusal_names_owner_and_component_command() {
        let cli_msg = refusal_message(
            Component::Cli,
            InstallOwner::Homebrew,
            Path::new("/opt/homebrew/bin/nuo"),
        );
        assert!(cli_msg.contains("Homebrew"));
        assert!(cli_msg.contains("brew upgrade nuo"));

        let srv_msg = refusal_message(
            Component::Server,
            InstallOwner::Container,
            Path::new("/usr/local/bin/nuo-server"),
        );
        assert!(srv_msg.contains("container image"));
        assert!(srv_msg.contains("nuo-server"));
    }
}
