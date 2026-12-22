//! Cached outcome of a rate-limited background release check (`[INV-UPD-07]`).
//!
//! One cached record holds the latest published version and its Wire protocol
//! number, allowing a client to compare both its own version and the version of
//! any connected `nuo-server` without making additional network requests.

use std::path::Path;

use serde::{Deserialize, Serialize};

/// How long a recorded check stays fresh.
pub const CHECK_INTERVAL: std::time::Duration = std::time::Duration::from_secs(24 * 60 * 60);

/// Environment variable that disables background update checks outright.
pub const DISABLE_ENV: &str = "NUO_NO_UPDATE_CHECK";

/// The cached outcome of the most recent release manifest probe.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckRecord {
    /// Seconds since the Unix epoch when the check ran.
    pub checked_at: u64,
    /// The newest release version advertised by the manifest.
    pub latest: String,
    /// The Wire protocol number advertised by the manifest (0 if absent in an
    /// older cache file).
    #[serde(default)]
    pub protocol: u32,
    /// The version of the process that performed the check.
    pub current: String,
}

impl CheckRecord {
    /// Whether `latest` is newer than the version that wrote this record.
    pub fn update_available(&self) -> bool {
        super::is_newer(&self.latest, &self.current)
    }

    /// Whether `latest` is newer than an arbitrary installed version (such as
    /// a connected `nuo-server`).
    pub fn is_older_than_latest(&self, installed: &str) -> bool {
        super::is_newer(&self.latest, installed)
    }

    /// Whether the advertised release changes the Wire protocol relative to
    /// `installed_protocol`.
    pub const fn protocol_changed(&self, installed_protocol: u32) -> bool {
        self.protocol != 0 && self.protocol != installed_protocol
    }

    /// Whether this record is still inside [`CHECK_INTERVAL`].
    pub const fn is_fresh(&self, now: u64) -> bool {
        now.saturating_sub(self.checked_at) < CHECK_INTERVAL.as_secs()
    }
}

/// Load the cached record, if any.
pub fn load(path: &Path) -> Option<CheckRecord> {
    let bytes = std::fs::read(path).ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// Persist a record. Best-effort: a cache that cannot be written is never a
/// user-facing error.
pub fn store(path: &Path, record: &CheckRecord) {
    if let Err(error) = crate::fsutil::atomic_write_json(path, record) {
        tracing::debug!(%error, "could not persist the update check cache");
    }
}

/// Current Unix timestamp in seconds.
pub fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_record_round_trips_and_compares_versions() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("update-check.json");
        let record = CheckRecord {
            checked_at: 1_000,
            latest: "v0.1.0".into(),
            protocol: 51,
            current: "0.0.1".into(),
        };
        store(&path, &record);
        assert_eq!(load(&path), Some(record.clone()));
        assert!(record.update_available());
        assert!(record.is_older_than_latest("0.0.9"));
        assert!(!record.is_older_than_latest("0.1.0"));
        assert!(!record.is_older_than_latest("0.2.0"));
        assert!(record.protocol_changed(50));
        assert!(!record.protocol_changed(51));
    }

    #[test]
    fn freshness_is_bounded_by_the_check_interval() {
        let record = CheckRecord {
            checked_at: 10_000,
            latest: "1.0.0".into(),
            protocol: 50,
            current: "1.0.0".into(),
        };
        assert!(record.is_fresh(10_000));
        assert!(record.is_fresh(10_000 + CHECK_INTERVAL.as_secs() - 1));
        assert!(!record.is_fresh(10_000 + CHECK_INTERVAL.as_secs()));
        assert!(record.is_fresh(9_000));
    }

    #[test]
    fn a_missing_or_corrupt_cache_is_simply_no_news() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nope.json");
        assert_eq!(load(&path), None);

        std::fs::write(&path, b"{ not json").unwrap();
        assert_eq!(load(&path), None);
    }
}
