//! One static origin and one public key pinned at compile time.
use super::*;
use ring::signature::{ED25519, UnparsedPublicKey};
use serde::Serialize;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub(super) const OFFICIAL_URL: &str = "https://runnuo-hub.github.io/registry/stable/linux-x86_64/";
const OFFICIAL_KEY: &str = "8f73d63e9ca82ba1eca86e873d311ad018efa7c8241dd57ab2e1d981c0b843d1";
const BAD_CONFIG: &str = "The signed registry is not configured correctly for this build.";
const BAD_CACHE: &str = "The saved registry is incomplete. Refresh the signed catalog.";
const BAD_SIGNATURE: &str = "The registry signature is invalid. No changes were made.";
const SAVE_ERROR: &str = "Could not save the verified registry in client state.";
const ROLLBACK: &str = "A previous or conflicting catalog revision was rejected.";

enum DownloadError {
    Transient(&'static str),
    Rejected(String),
}

impl DownloadError {
    fn transport(error: &netune::AttemptError, message: &'static str) -> Self {
        if error.error().is_retryable() {
            Self::Transient(message)
        } else {
            Self::Rejected(message.into())
        }
    }
}

pub(super) struct Registry {
    base: Url,
    pub(super) key: [u8; 32],
    pub(super) state: PathBuf,
}

#[derive(Serialize, Deserialize)]
struct Watermark {
    version: u64,
    digest: String,
}

impl Registry {
    pub(super) fn configured(state: &Path) -> Result<Option<Self>, String> {
        let (base, pin) = match (
            option_env!("NUO_CATALOG_URL"),
            option_env!("NUO_CATALOG_PUBLIC_KEY"),
        ) {
            // Ordinary unit tests and previews must never depend on a live service.
            (None, None)
                if cfg!(all(target_os = "linux", target_arch = "x86_64"))
                    && (!cfg!(test) || std::env::var_os("NUO_TEST_PUBLIC_REGISTRY").is_some()) =>
            {
                (OFFICIAL_URL, OFFICIAL_KEY)
            }
            (None, None) | (Some("disabled"), None) => return Ok(None),
            (Some(url), Some(pin)) if valid_digest(pin) => (url, pin),
            _ => return Err(BAD_CONFIG.into()),
        };
        let mut key = [0; 32];
        for (i, byte) in key.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&pin[2 * i..2 * i + 2], 16).map_err(|_| BAD_CONFIG)?;
        }
        Self::new(base, key, state).map(Some)
    }

    pub(super) fn new(url: &str, key: [u8; 32], state: &Path) -> Result<Self, String> {
        let base = Url::parse(url).map_err(|_| BAD_CONFIG)?;
        let loopback = cfg!(test)
            && base.scheme() == "http"
            && matches!(base.host_str(), Some("127.0.0.1" | "[::1]"))
            && base.username().is_empty()
            && base.password().is_none()
            && base.query().is_none()
            && base.fragment().is_none();
        if !base.path().ends_with('/') || !(https_endpoint(url) || loopback) {
            return Err(BAD_CONFIG.into());
        }
        Ok(Self {
            base,
            key,
            state: state.join("discover").join(sha256(&key)),
        })
    }

    // All URLs are constants or validated object hashes. Forbid every redirect,
    // including redirects to a second HTTPS origin.
    pub(super) async fn get(&self, path: &str, limit: usize) -> Result<Vec<u8>, String> {
        let url = self.base.join(path).map_err(|_| BAD_CONFIG)?;
        if url.origin() != self.base.origin() || !url.path().starts_with(self.base.path()) {
            return Err(BAD_CONFIG.into());
        }
        let (target, path) = netune::Target::from_url(url.as_str()).map_err(|_| BAD_CONFIG)?;
        let attempt = || async {
            let mut config = netune::ClientConfig::default().with_max_redirects(0);
            config.limits.max_body_bytes = limit as u64;
            let connector =
                netune::TlsRouterConnector::platform_default(netune::TcpConnector::default());
            let client = netune::Client::new(connector, netune::Pool::default(), config);
            let request = netune::RequestHead::new(netune::Method::GET, path.clone());
            let mut response = client.request(&target, request, None).await.map_err(|e| {
                DownloadError::transport(&e, "Could not reach the signed plugin registry.")
            })?;
            if response.head.status.as_u16() != 200 {
                return Err(DownloadError::Rejected(format!(
                    "Registry returned HTTP {}.",
                    response.head.status
                )));
            }
            let mut bytes = Vec::new();
            while let Some(chunk) =
                tokio::time::timeout(Duration::from_secs(30), response.body.next_chunk())
                    .await
                    .map_err(|_| {
                        DownloadError::Transient(
                            "Plugin download stalled. Check your network and retry.",
                        )
                    })?
                    .map_err(|e| DownloadError::transport(&e, "Plugin download interrupted."))?
            {
                if chunk.len() > limit - bytes.len() {
                    return Err(DownloadError::Rejected(
                        "Registry response exceeded the download limit.".into(),
                    ));
                }
                bytes.extend_from_slice(&chunk);
            }
            Ok(bytes)
        };
        let fetch = async {
            // Retry a disconnected GET once, with a fresh connection and
            // buffer. Both attempts share the original transfer deadline.
            let result = match attempt().await {
                Err(DownloadError::Transient(_)) => {
                    tokio::time::sleep(Duration::from_millis(200)).await;
                    attempt().await
                }
                result => result,
            };
            result.map_err(|error| match error {
                DownloadError::Transient(message) => message.into(),
                DownloadError::Rejected(message) => message,
            })
        };
        // Large native tools need more time on slow links. Keep the overall
        // deadline bounded by the signed size even if the server trickles data.
        let transfer_secs = limit as u64 / (256 * 1024);
        tokio::time::timeout(Duration::from_secs(30 + transfer_secs), fetch)
            .await
            .map_err(|_| "Plugin registry request timed out.")?
    }

    fn watermark(&self) -> Result<Option<Watermark>, String> {
        let path = self.state.join("current.json");
        match path.symlink_metadata() {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err(BAD_CACHE.into()),
            Ok(_) => {}
        }
        let mark: Watermark =
            serde_json::from_slice(&regular_file(&path, 512)?).map_err(|_| BAD_CACHE)?;
        if !valid_digest(&mark.digest) || mark.version <= 1 {
            return Err(BAD_CACHE.into());
        }
        Ok(Some(mark))
    }

    // Keep verified objects for repeat installs and subsequent browser login
    // attempts. A cache hit still needs the signed length and digest.
    pub(super) async fn object(&self, hash: &str, size: usize) -> Result<Vec<u8>, String> {
        if !valid_digest(hash) || !(1..=MAX_PACKAGE).contains(&size) {
            return Err(INVALID.into());
        }
        let dir = self.state.join("objects");
        let path = dir.join(hash);
        if safe_directory(&dir)
            && let Ok(bytes) = regular_file(&path, size)
            && bytes.len() == size
            && sha256(&bytes) == hash
        {
            return Ok(bytes);
        }
        let bytes = self.get(&format!("objects/{hash}"), size).await?;
        if bytes.len() != size || sha256(&bytes) != hash {
            return Err("The downloaded plugin object did not match its signed digest.".into());
        }
        if fs::create_dir_all(&dir).is_ok() && safe_directory(&dir) {
            // A full cache volume must not invalidate a verified download.
            let _ = crate::fsutil::atomic_write_bytes(&path, &bytes);
        }
        Ok(bytes)
    }

    fn verify(&self, data: &[u8], signature: &[u8]) -> Result<Catalog, String> {
        if data.len() > MAX_INDEX || signature.len() != 64 {
            return Err(BAD_SIGNATURE.into());
        }
        UnparsedPublicKey::new(&ED25519, self.key)
            .verify(data, signature)
            .map_err(|_| BAD_SIGNATURE)?;
        let catalog = Catalog::parse(data, self.base.as_str())?;
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| "Check your system clock.")?
            .as_secs();
        if catalog.expires <= now {
            return Err("This catalog has expired. Refresh before installing plugins.".into());
        }
        if catalog.version <= 1 || catalog.expires > now.saturating_add(90 * 86400) {
            return Err(INVALID.into());
        }
        Ok(catalog)
    }

    pub(super) fn cached(&self) -> Result<Option<Catalog>, String> {
        let Some(mark) = self.watermark()? else {
            return Ok(None);
        };
        let raw =
            regular_file(&self.state.join(&mark.digest), MAX_INDEX + 64).map_err(|_| BAD_CACHE)?;
        let (signature, data) = raw.split_at_checked(64).ok_or(BAD_CACHE)?;
        let catalog = self.verify(data, signature)?;
        if catalog.version != mark.version || sha256(data) != mark.digest {
            return Err(BAD_CACHE.into());
        }
        Ok(Some(catalog))
    }

    pub(super) async fn refresh(&self) -> Result<Catalog, String> {
        let data = self.get("catalog.json", MAX_INDEX).await?;
        let signature = self.get("catalog.sig", 64).await?;
        self.accept(&data, &signature)
    }

    pub(super) fn accept(&self, data: &[u8], signature: &[u8]) -> Result<Catalog, String> {
        let catalog = self.verify(data, signature)?;
        let mark = Watermark {
            version: catalog.version,
            digest: sha256(data),
        };
        fs::create_dir_all(&self.state).map_err(|_| SAVE_ERROR)?;
        let lock = fs::File::options()
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.state.join("update.lock"))
            .map_err(|_| SAVE_ERROR)?;
        lock.try_lock()
            .map_err(|_| "Another catalog update is in progress.")?;
        let previous = self.watermark()?;
        if previous.as_ref().is_some_and(|old| {
            mark.version < old.version || (mark.version == old.version && mark.digest != old.digest)
        }) {
            return Err(ROLLBACK.into());
        }
        // Publish the immutable signed object first. A failed download or
        // interrupted update cannot silently lower the independent version floor.
        crate::fsutil::atomic_write_bytes(
            &self.state.join(&mark.digest),
            &[signature, data].concat(),
        )
        .map_err(|_| SAVE_ERROR)?;
        crate::fsutil::atomic_write_json(&self.state.join("current.json"), &mark)
            .map_err(|_| SAVE_ERROR)?;
        if let Some(old) = previous
            && old.digest != mark.digest
        {
            let _ = fs::remove_file(self.state.join(old.digest));
        }
        Ok(catalog)
    }
}
