//! Installing a verified binary: ownership classification, checksum
//! verification, sibling staging, and atomic replacement.
//!
//! # Two phases, named once
//!
//! - [`Phase::Staged`] — bytes are downloaded into a temporary sibling of the
//!   target and their SHA-256 has been verified. Nothing executable on disk has
//!   changed yet.
//! - [`Phase::Installed`] — the directory entry at the target path now names
//!   the new image. Running processes keep their old inode and are unaffected.
//!
//! Neither `nuo` nor `nuo-server` ever restarts a daemon during self-update;
//! the OS supervisor owns service activation and restarts.

use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use super::manifest::{Component, ReleaseArtifact};

/// The two binary-install phases.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// Downloaded and checksum-verified, not yet at the target path.
    Staged,
    /// Atomically replaced at the target path; running processes unaffected.
    Installed,
}

/// Who owns the installed binary, which determines whether self-update may
/// replace it in place (`[INV-UPD-05]`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallOwner {
    /// A standalone binary in a user-writable directory: self-update owns it.
    SelfManaged,
    /// Homebrew's keg.
    Homebrew,
    /// A cargo-installed binary.
    Cargo,
    /// A Nix store path.
    Nix,
    /// WinGet or Scoop.
    WindowsPackageManager,
    /// Running inside an OCI / Docker / Podman container image.
    Container,
    /// A system/OS package location this user cannot write to.
    SystemPackage,
    /// A build under `target/` in a source checkout.
    DevBuild,
}

impl InstallOwner {
    /// Whether self-update may replace the binary in place.
    pub const fn is_self_managed(self) -> bool {
        matches!(self, Self::SelfManaged)
    }

    /// Human-readable name of the owning package manager or environment.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SelfManaged => "self-managed",
            Self::Homebrew => "Homebrew",
            Self::Cargo => "Cargo",
            Self::Nix => "Nix",
            Self::WindowsPackageManager => "WinGet/Scoop",
            Self::Container => "a container image",
            Self::SystemPackage => "system package manager",
            Self::DevBuild => "local development build",
        }
    }

    /// The exact remediation a user should run instead of self-updating.
    pub fn upgrade_hint(self, component: Component) -> String {
        let bin = component.binary_name();
        match self {
            Self::SelfManaged => format!("{bin} update"),
            Self::Homebrew => format!("brew upgrade {bin}"),
            Self::Cargo => format!("cargo install {bin} --locked"),
            Self::Nix => format!("nix profile upgrade {bin}"),
            Self::WindowsPackageManager => format!("winget upgrade {bin}"),
            Self::Container => {
                format!("pull the newer {bin} container image and recreate the container")
            }
            Self::SystemPackage => {
                format!("upgrade {bin} with your distribution's package manager")
            }
            Self::DevBuild => "git pull && cargo build --release".to_string(),
        }
    }
}

/// Classify who owns the binary at `exe_path`.
pub fn classify_install(exe_path: &Path) -> InstallOwner {
    classify_install_with_container(exe_path, is_in_container())
}

fn classify_install_with_container(exe_path: &Path, in_container: bool) -> InstallOwner {
    let canonical = std::fs::canonicalize(exe_path).unwrap_or_else(|_| exe_path.to_path_buf());
    let display = canonical
        .to_string_lossy()
        .replace('\\', "/")
        .to_lowercase();

    if display.contains("/nix/store/") {
        return InstallOwner::Nix;
    }
    if display.contains("/cellar/")
        || display.contains("/homebrew/")
        || display.contains("/linuxbrew/")
    {
        return InstallOwner::Homebrew;
    }
    if display.contains("/.cargo/bin/") || display.contains("/cargo/bin/") {
        return InstallOwner::Cargo;
    }
    if display.contains("/winget/") || display.contains("/scoop/") {
        return InstallOwner::WindowsPackageManager;
    }
    let in_profile = canonical
        .parent()
        .is_some_and(|dir| dir.join(".cargo-lock").is_file());
    if in_profile || display.contains("/target/debug/") || display.contains("/target/release/") {
        return InstallOwner::DevBuild;
    }
    if in_container {
        return InstallOwner::Container;
    }
    if directory_is_writable(canonical.parent().unwrap_or(Path::new("."))) {
        InstallOwner::SelfManaged
    } else {
        InstallOwner::SystemPackage
    }
}

fn is_in_container() -> bool {
    #[cfg(all(target_os = "linux", not(test)))]
    {
        Path::new("/.dockerenv").exists() || Path::new("/run/.containerenv").exists()
    }
    #[cfg(not(all(target_os = "linux", not(test))))]
    {
        false
    }
}

/// Whether this process can create a file in `dir`.
pub fn directory_is_writable(dir: &Path) -> bool {
    let probe = dir.join(format!(
        ".nuo-write-probe-{}-{}",
        std::process::id(),
        short_nonce()
    ));
    match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
    {
        Ok(_) => {
            let _ = std::fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

fn short_nonce() -> String {
    let full = uuid::Uuid::new_v4().simple().to_string();
    full[..8].to_string()
}

/// The lowercase hex SHA-256 of `bytes`.
pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    let mut out = String::with_capacity(64);
    for byte in digest {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

/// Verify `bytes` against `artifact`'s digest (`[INV-UPD-01]`).
pub fn verify(artifact: &ReleaseArtifact, bytes: &[u8]) -> Result<(), String> {
    let expected = artifact.sha256.trim();
    if expected.len() != 64 {
        return Err(format!(
            "release artifact has no usable SHA-256 digest (got {} chars)",
            expected.len()
        ));
    }
    let actual = sha256_hex(bytes);
    if actual.eq_ignore_ascii_case(expected) {
        Ok(())
    } else {
        Err(format!(
            "checksum mismatch: expected {expected}, downloaded {actual}"
        ))
    }
}

/// A downloaded artifact that has been verified and staged beside its target.
#[derive(Debug)]
pub struct Staged {
    #[cfg(unix)]
    digest: String,
    /// Which component is being replaced.
    pub component: Component,
    /// The temporary sibling of the target path holding the verified bytes.
    pub path: PathBuf,
    /// The target path this staging will replace.
    pub target: PathBuf,
    /// The release version being installed.
    pub version: String,
}

/// Write verified bytes to a staging file beside `target` (`[INV-UPD-03]`).
pub fn stage(
    component: Component,
    target: &Path,
    version: &str,
    bytes: &[u8],
) -> Result<Staged, String> {
    let parent = target
        .parent()
        .ok_or_else(|| format!("target {} has no parent directory", target.display()))?;
    std::fs::create_dir_all(parent)
        .map_err(|error| format!("could not create {}: {error}", parent.display()))?;

    let file_name = target
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(component.binary_name());
    let staged = parent.join(format!(
        ".{file_name}.staged-{}-{}",
        std::process::id(),
        short_nonce()
    ));

    if let Err(error) = std::fs::write(&staged, bytes) {
        let _ = std::fs::remove_file(&staged);
        return Err(format!("could not write {}: {error}", staged.display()));
    }
    if let Err(error) = set_executable(&staged) {
        let _ = std::fs::remove_file(&staged);
        return Err(error);
    }

    Ok(Staged {
        #[cfg(unix)]
        digest: sha256_hex(bytes),
        component,
        path: staged,
        target: target.to_path_buf(),
        version: version.to_string(),
    })
}

/// The public installer tracks installed binaries by digest. Only advance an
/// existing, matching receipt after a verified self-update.
#[cfg(unix)]
struct ReleaseReceipt {
    dir: PathBuf,
    receipt_path: PathBuf,
}

#[cfg(unix)]
impl ReleaseReceipt {
    fn lock(component: Component, target: &Path) -> Result<Option<Self>, String> {
        if !target.ends_with(component.bin_rel_path()) {
            return Ok(None);
        }
        let Some(prefix) = target.ancestors().nth(2) else {
            return Ok(None);
        };
        let receipt_path = prefix.join(component.receipt_rel_path());
        if !receipt_path.try_exists().map_err(|e| e.to_string())? {
            return Ok(None);
        }
        let Some(dir) = receipt_path.parent().map(Path::to_path_buf) else {
            return Ok(None);
        };
        std::fs::create_dir(dir.join(".lock"))
            .map_err(|e| format!("cannot lock {}: {e}", dir.display()))?;
        let guard = Self {
            dir,
            receipt_path: receipt_path.clone(),
        };
        let meta = receipt_path.symlink_metadata().map_err(|e| e.to_string())?;
        if !meta.is_file() {
            return Err(format!("invalid receipt {}", receipt_path.display()));
        }
        let expected = std::fs::read_to_string(&receipt_path).map_err(|e| e.to_string())?;
        let current = std::fs::read(target).map_err(|e| e.to_string())?;
        if sha256_hex(&current) != expected.trim() {
            return Err(format!(
                "installed {} differs from {}",
                component.binary_name(),
                receipt_path.display()
            ));
        }
        Ok(Some(guard))
    }
}

#[cfg(unix)]
impl Drop for ReleaseReceipt {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir(self.dir.join(".lock"));
    }
}

/// Atomically move a staging file onto its target ([`Phase::Installed`]).
pub fn commit(staged: &Staged) -> Result<(), String> {
    #[cfg(unix)]
    {
        let receipt = ReleaseReceipt::lock(staged.component, &staged.target).inspect_err(|_| {
            let _ = std::fs::remove_file(&staged.path);
        })?;
        std::fs::rename(&staged.path, &staged.target).map_err(|error| {
            let _ = std::fs::remove_file(&staged.path);
            format!(
                "could not replace {} atomically: {error}",
                staged.target.display()
            )
        })?;
        if let Some(guard) = receipt {
            crate::fsutil::atomic_write_bytes(&guard.receipt_path, staged.digest.as_bytes())
                .map_err(|e| {
                    format!(
                        "{} updated but could not refresh {}: {e}",
                        staged.component.binary_name(),
                        guard.receipt_path.display()
                    )
                })?;
        }
        Ok(())
    }

    #[cfg(not(unix))]
    {
        let file_name = staged
            .target
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or(staged.component.binary_name());
        let old = staged
            .target
            .with_file_name(format!(".{file_name}.old.{}", std::process::id()));
        let had_previous = staged.target.exists();
        if had_previous {
            std::fs::rename(&staged.target, &old).map_err(|error| {
                let _ = std::fs::remove_file(&staged.path);
                format!("could not move the running image aside: {error}")
            })?;
        }
        match std::fs::rename(&staged.path, &staged.target) {
            Ok(()) => Ok(()),
            Err(error) => {
                if had_previous {
                    let _ = std::fs::rename(&old, &staged.target);
                }
                let _ = std::fs::remove_file(&staged.path);
                Err(format!(
                    "could not install {}: {error}",
                    staged.target.display()
                ))
            }
        }
    }
}

/// Remove `<image>.old.<pid>` siblings left by a Windows swap whose process is
/// gone. A no-op elsewhere.
pub fn sweep_old_images(target: &Path) {
    let Some(parent) = target.parent() else {
        return;
    };
    let Some(name) = target.file_name().and_then(|name| name.to_str()) else {
        return;
    };
    let prefix = format!(".{name}.old.");
    let Ok(entries) = std::fs::read_dir(parent) else {
        return;
    };
    for entry in entries.flatten() {
        let file_name = entry.file_name();
        let Some(file_name) = file_name.to_str() else {
            continue;
        };
        if !file_name.starts_with(&prefix) {
            continue;
        }
        let Some(pid) = file_name[prefix.len()..].parse::<u32>().ok() else {
            continue;
        };
        if pid == std::process::id() {
            continue;
        }
        if !process_alive(pid) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

fn process_alive(pid: u32) -> bool {
    crate::process::process_identity(pid).is_ok()
}

#[cfg(unix)]
fn set_executable(path: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    let mut permissions = std::fs::metadata(path)
        .map_err(|error| format!("could not stat {}: {error}", path.display()))?
        .permissions();
    permissions.set_mode(0o755);
    std::fs::set_permissions(path, permissions)
        .map_err(|error| format!("could not mark {} executable: {error}", path.display()))
}

#[cfg(not(unix))]
fn set_executable(_path: &Path) -> Result<(), String> {
    Ok(())
}

/// The path of the running binary, canonicalized where possible.
pub fn current_image() -> Result<PathBuf, String> {
    let exe = std::env::current_exe()
        .map_err(|error| format!("could not resolve the running binary: {error}"))?;
    Ok(std::fs::canonicalize(&exe).unwrap_or(exe))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn artifact(digest: &str) -> ReleaseArtifact {
        ReleaseArtifact {
            url: "https://example.test/nuo".into(),
            sha256: digest.into(),
        }
    }

    #[test]
    fn verification_accepts_only_the_exact_digest() {
        let bytes = b"the new image";
        let digest = sha256_hex(bytes);
        assert!(verify(&artifact(&digest), bytes).is_ok());
        assert!(verify(&artifact(&digest.to_uppercase()), bytes).is_ok());
        assert!(verify(&artifact(&"0".repeat(64)), bytes).is_err());
        assert!(verify(&artifact("short"), bytes).is_err());
    }

    #[test]
    fn staging_writes_beside_the_target_and_commit_replaces_it() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("nuo-server");
        std::fs::write(&target, b"old image").unwrap();

        let bytes = b"new image";
        let staged = stage(Component::Server, &target, "0.1.0", bytes).unwrap();
        assert_eq!(staged.path.parent(), Some(dir.path()));
        assert_eq!(std::fs::read(&target).unwrap(), b"old image");

        commit(&staged).unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), bytes);
        assert!(!staged.path.exists());
    }

    #[cfg(unix)]
    #[test]
    fn update_advances_only_a_matching_installer_receipt() {
        let dir = tempfile::tempdir().unwrap();
        for component in [Component::Cli, Component::Server] {
            let target = dir.path().join(component.bin_rel_path());
            let receipt = dir.path().join(component.receipt_rel_path());
            let replace = |bytes| commit(&stage(component, &target, "0.1.0", bytes).unwrap());

            replace(b"standalone").unwrap();
            assert!(!receipt.exists());

            std::fs::create_dir_all(receipt.parent().unwrap()).unwrap();
            std::fs::write(&receipt, sha256_hex(b"standalone")).unwrap();
            let lock = receipt.with_file_name(".lock");
            std::fs::create_dir(&lock).unwrap();
            assert!(replace(b"blocked").is_err());
            assert_eq!(std::fs::read(&target).unwrap(), b"standalone");
            std::fs::remove_dir(&lock).unwrap();

            replace(b"release").unwrap();
            assert!(!lock.exists());
            assert_eq!(
                std::fs::read_to_string(&receipt).unwrap(),
                sha256_hex(b"release")
            );

            std::fs::write(&target, b"changed").unwrap();
            assert!(replace(b"new").is_err());
            assert_eq!(std::fs::read(&target).unwrap(), b"changed");
        }
    }

    #[test]
    fn vendor_and_container_layouts_are_classified() {
        assert_eq!(
            classify_install_with_container(Path::new("/nix/store/abc-nuo/bin/nuo"), false),
            InstallOwner::Nix
        );
        assert_eq!(
            classify_install_with_container(
                Path::new("/opt/homebrew/Cellar/nuo/0.1.0/bin/nuo"),
                false
            ),
            InstallOwner::Homebrew
        );
        assert_eq!(
            classify_install_with_container(Path::new("/home/u/.cargo/bin/nuo-server"), false),
            InstallOwner::Cargo
        );
        assert_eq!(
            classify_install_with_container(
                Path::new("C:/Users/u/AppData/Local/Microsoft/WinGet/Packages/nuo.exe"),
                false
            ),
            InstallOwner::WindowsPackageManager
        );
        assert_eq!(
            classify_install_with_container(Path::new("/src/nuo/target/release/nuo"), false),
            InstallOwner::DevBuild
        );
        assert_eq!(
            classify_install_with_container(Path::new("/usr/local/bin/nuo-server"), true),
            InstallOwner::Container
        );
    }

    #[test]
    fn every_refused_owner_names_a_real_remediation() {
        for component in [Component::Cli, Component::Server] {
            for owner in [
                InstallOwner::Homebrew,
                InstallOwner::Cargo,
                InstallOwner::Nix,
                InstallOwner::WindowsPackageManager,
                InstallOwner::Container,
                InstallOwner::SystemPackage,
                InstallOwner::DevBuild,
            ] {
                assert!(!owner.is_self_managed());
                assert!(!owner.upgrade_hint(component).is_empty());
            }
        }
    }

    #[test]
    fn old_image_sweeping_ignores_live_and_unrelated_files() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("nuo");
        std::fs::write(&target, b"current").unwrap();

        let dead = dir.path().join(".nuo.old.4000000000");
        std::fs::write(&dead, b"old").unwrap();
        let live = dir.path().join(format!(".nuo.old.{}", std::process::id()));
        std::fs::write(&live, b"old").unwrap();
        let unrelated = dir.path().join("nuo.notes");
        std::fs::write(&unrelated, b"keep").unwrap();

        sweep_old_images(&target);
        assert!(!dead.exists());
        assert!(live.exists());
        assert!(unrelated.exists());
    }
}
