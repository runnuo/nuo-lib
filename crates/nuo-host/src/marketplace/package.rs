//! Materialize only the manifest and known assets. There is no archive parser.
use super::*;
use nuo_protocol::{PackageBundle, plugin::bundle::BundleManifest};
use ring::digest::Context;
use std::{collections::HashMap, io::Write};

type Objects<'a> = HashMap<&'a str, Vec<u8>>;

pub(super) const PACKAGE_ICON: &str = "icon.png";
const MAX_PACKAGE_ICON: usize = 256 * 1024;
const BAD_PACKAGE: &str = "The downloaded plugin did not match its reviewed digest.";

pub struct Staged {
    _dir: tempfile::TempDir,
    path: PathBuf,
}

impl Staged {
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Entry {
    pub(super) fn verify_manifest(&self, raw: &[u8]) -> Result<(), String> {
        let text = std::str::from_utf8(raw).map_err(|_| BAD_PACKAGE)?;
        if self.kind == CatalogKind::Skill {
            // The skill loader verifies frontmatter, name and scope before activation.
            return Ok(());
        }
        if self.kind == CatalogKind::Bundle {
            let manifest: PackageBundle = parse_manifest(raw)?;
            manifest.validate()?;
            if manifest.members != self.provides {
                return Err(BAD_PACKAGE.into());
            }
        }
        let spec: toml::Table = toml::from_str(text).map_err(|_| BAD_PACKAGE)?;
        let string = |field: &str| spec.get(field).and_then(toml::Value::as_str);
        let declares_icon = match spec.get("icon") {
            None => false,
            Some(toml::Value::String(path)) if path == PACKAGE_ICON => true,
            _ => return Err(BAD_PACKAGE.into()),
        };
        if declares_icon != self.files.iter().any(|file| file.path == PACKAGE_ICON)
            || string("id") != Some(self.id.as_str())
            || string("name") != Some(self.name.as_str())
            || string("version") != Some(self.version.as_str())
            || string("description").unwrap_or_default() != self.description
        {
            return Err(BAD_PACKAGE.into());
        }
        if self.kind == CatalogKind::Tool {
            let exports = spec
                .get("provides")
                .and_then(|p| p.get("tools"))
                .and_then(|t| t.as_array())
                .ok_or(BAD_PACKAGE)?;
            if !exports
                .iter()
                .map(|v| v.as_str())
                .eq(self.exports.iter().map(|v| Some(v.as_str())))
            {
                return Err(BAD_PACKAGE.into());
            }
        }
        if self.kind == CatalogKind::Provider {
            let oauth = spec.get("auth").and_then(|a| a.get("oauth")).is_some();
            if string("root_url") != Some(self.endpoint.as_str()) || self.static_key == oauth {
                return Err(BAD_PACKAGE.into());
            }
        }
        if self.kind == CatalogKind::Agent {
            let mut role: nuo_protocol::AgentDefinitionManifest =
                toml::from_str(text).map_err(|_| BAD_PACKAGE)?;
            role.validate(&self.id).map_err(|_| BAD_PACKAGE)?;
            if role.dependencies.tools != self.dependencies {
                return Err(
                    "The agent's required tools changed. Refresh its catalog entry.".into(),
                );
            }
        }
        Ok(())
    }

    fn companion(&self) -> String {
        match self.kind {
            CatalogKind::Provider => "plugin.wasm".into(),
            CatalogKind::Agent => "prompt.md".into(),
            CatalogKind::Tool => format!("bin/nuo-tool-{}", self.id),
            CatalogKind::Workflow | CatalogKind::Bundle | CatalogKind::Skill => String::new(),
        }
    }

    pub(super) fn validate_files(&self) -> Result<(), String> {
        let manifest = self.kind.manifest();
        let companion = self.companion();
        let mut paths = HashSet::new();
        let mut remaining = MAX_PACKAGE;
        for file in &self.files {
            let path = file.path.as_str();
            let allowed = match self.kind {
                CatalogKind::Workflow => {
                    matches!(
                        path,
                        "plugin.toml" | "example.toml" | "app.wasm" | PACKAGE_ICON
                    )
                }
                CatalogKind::Skill => {
                    nuo_protocol::package::valid_asset_path(path)
                        && self.files.len() <= 256
                        && (matches!(path, "SKILL.md" | PACKAGE_ICON)
                            || (["scripts/", "assets/", "references/"]
                                .iter()
                                .any(|prefix| path.starts_with(prefix))
                                && !path.ends_with("/SKILL.md")))
                }
                CatalogKind::Bundle => path == manifest || path == PACKAGE_ICON,
                _ => [manifest, &companion, PACKAGE_ICON].contains(&path),
            };
            if !allowed
                || !paths.insert(path)
                || !valid_digest(&file.sha256)
                || !(1..=remaining).contains(&file.size)
                || (path == PACKAGE_ICON && file.size > MAX_PACKAGE_ICON)
                || (path.ends_with(".toml") && file.size > 1024 * 1024)
                || (path.ends_with("app.wasm") && file.size > 4 * 1024 * 1024)
            {
                return Err(INVALID.into());
            }
            remaining -= file.size;
        }
        if !paths.contains(manifest)
            || (self.kind == CatalogKind::Tool && !paths.contains(companion.as_str()))
        {
            return Err(INVALID.into());
        }
        Ok(())
    }

    // Reproduce the wire-visible package digest checked by the server at
    // installation. Object hashes additionally bind each individual download.
    pub(super) fn package_digest(&self, files: &Objects<'_>) -> Result<String, String> {
        match self.kind {
            CatalogKind::Workflow => return self.revision_digest(files),
            CatalogKind::Bundle | CatalogKind::Skill => {
                let hashes = files
                    .iter()
                    .map(|(path, bytes)| (path.to_string(), sha256(bytes)))
                    .collect();
                return nuo_protocol::package::content_digest(self.kind, &hashes);
            }
            _ => {}
        }
        let mut hash = Context::new(&SHA256);
        let manifest = self.kind.manifest();
        let companion = self.companion();
        let raw = &files[manifest];
        let icon = |hash: &mut Context| {
            if let Some(bytes) = files.get(PACKAGE_ICON) {
                hash.update(b"\0icon.png\0");
                hash.update(&(bytes.len() as u64).to_le_bytes());
                hash.update(bytes);
            }
        };
        if self.kind == CatalogKind::Provider {
            hash.update(b"provider_plugin_v1\0provider.toml\0");
            hash.update(&(raw.len() as u64).to_le_bytes());
            hash.update(raw);
            icon(&mut hash);
            if let Some(bytes) = files.get(companion.as_str()) {
                hash.update(b"\0wasm\0plugin.wasm\0");
                hash.update(&(bytes.len() as u64).to_le_bytes());
                hash.update(bytes);
            }
        } else {
            hash.update(manifest.as_bytes());
            hash.update(b"\0");
            hash.update(raw);
            hash.update(b"\0");
            if let Some(bytes) = files.get(companion.as_str()) {
                hash.update(if self.kind == CatalogKind::Tool {
                    b"bin:"
                } else {
                    b"prompt:"
                });
                hash.update(companion.as_bytes());
                hash.update(b"\0");
                hash.update(bytes);
                hash.update(b"\0");
            }
            icon(&mut hash);
        }
        Ok(hex(hash.finish().as_ref()))
    }

    // The server stores immutable revisions by digest. Account for every
    // member, including native workflows without a Wasm module.
    fn revision_digest(&self, files: &Objects<'_>) -> Result<String, String> {
        let mut used = 0;
        let mut agents = HashSet::new();
        let result = workflow_digest(files, "", &self.id, &mut used, &mut agents)?;
        if used != files.len() || agents != self.required_agents.iter().cloned().collect() {
            return Err(
                "The workflow files or dependencies changed. Refresh its catalog entry.".into(),
            );
        }
        Ok(result)
    }
}

fn asset<'a>(files: &'a Objects<'_>, name: &str, used: &mut usize) -> Result<&'a [u8], String> {
    *used += 1;
    files
        .get(name)
        .map(Vec::as_slice)
        .ok_or_else(|| BAD_PACKAGE.into())
}

fn parse_manifest<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Result<T, String> {
    toml::from_str(std::str::from_utf8(bytes).map_err(|_| BAD_PACKAGE)?)
        .map_err(|_| BAD_PACKAGE.into())
}

fn hash_field(hash: &mut Context, bytes: &[u8]) {
    hash.update(&(bytes.len() as u64).to_be_bytes());
    hash.update(bytes);
}

fn workflow_digest(
    files: &Objects<'_>,
    prefix: &str,
    id: &str,
    used: &mut usize,
    agents: &mut HashSet<String>,
) -> Result<String, String> {
    let raw = asset(files, &format!("{prefix}plugin.toml"), used)?;
    let workflow: BundleManifest = parse_manifest(raw)?;
    workflow.validate().map_err(|_| BAD_PACKAGE)?;
    if workflow.id != id
        || workflow.origin.is_some()
        || !workflow.agent_templates.is_empty()
        || !workflow.agent_bindings.is_empty()
        || workflow
            .metadata
            .icon
            .as_deref()
            .is_some_and(|path| path != PACKAGE_ICON)
    {
        return Err(BAD_PACKAGE.into());
    }
    agents.extend(workflow.orchestration.agents);
    let module = if workflow.orchestration.strategy.is_wasm() {
        asset(files, &format!("{prefix}app.wasm"), used)?
    } else {
        &[][..]
    };
    let mut hash = Context::new(&SHA256);
    hash.update(b"nuo.plugin/1\0");
    hash_field(&mut hash, raw);
    hash.update(&(module.len() as u64).to_be_bytes());
    if workflow.preset {
        hash_field(&mut hash, b"example.toml");
        hash_field(
            &mut hash,
            asset(files, &format!("{prefix}example.toml"), used)?,
        );
    }
    if workflow.metadata.icon.is_some() {
        hash_field(&mut hash, PACKAGE_ICON.as_bytes());
        hash_field(&mut hash, asset(files, PACKAGE_ICON, used)?);
    }
    hash.update(module);
    Ok(hex(hash.finish().as_ref()))
}

impl Object {
    pub(super) fn bundled_bytes(&self, objects: &Path) -> Result<Vec<u8>, String> {
        let bytes = regular_file(&objects.join(&self.sha256), self.size)?;
        if bytes.len() != self.size || sha256(&bytes) != self.sha256 {
            return Err(BAD_PACKAGE.into());
        }
        Ok(bytes)
    }
}

impl Store {
    pub async fn stage(&self, entry: &Entry) -> Result<Staged, String> {
        let current = self.read(false).await?;
        if !current.entries.contains(entry) {
            return Err(STALE.into());
        }
        let mut files = HashMap::new();
        for file in &entry.files {
            let bytes = if current.expires == 0 {
                let objects = self.bundle.join("objects");
                if !safe_directory(&objects) {
                    return Err(MISSING.into());
                }
                file.bundled_bytes(&objects)?
            } else {
                self.online
                    .as_ref()
                    .ok_or(STALE)?
                    .object(&file.sha256, file.size)
                    .await?
            };
            // Both object readers check length and SHA-256 before returning bytes.
            files.insert(file.path.as_str(), bytes);
        }
        if entry.package_digest(&files)? != entry.digest {
            return Err(BAD_PACKAGE.into());
        }
        entry.verify_manifest(&files[entry.kind.manifest()])?;
        if !self.read(false).await?.entries.contains(entry) {
            return Err(STALE.into());
        }
        write_snapshot(&self.cache, entry, files)
            .map_err(|error| stage_error(&entry.id, &self.cache, error))
    }
}

fn stage_error(id: &str, cache: &Path, error: std::io::Error) -> String {
    use std::io::ErrorKind;
    let hint = match error.kind() {
        ErrorKind::StorageFull | ErrorKind::QuotaExceeded => {
            " Free space on the cache volume and retry."
        }
        ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem => {
            " Check that Nuo can write to the cache."
        }
        _ => "",
    };
    format!(
        "Could not prepare {id} in the package cache ({}): {error}.{hint}",
        cache.display()
    )
}

fn write_snapshot(cache: &Path, entry: &Entry, files: Objects<'_>) -> std::io::Result<Staged> {
    fs::create_dir_all(cache)?;
    if !cache.symlink_metadata()?.is_dir() {
        return Err(std::io::Error::other("expected a real cache directory"));
    }
    let mut builder = tempfile::Builder::new();
    builder.prefix("nuo-plugin-");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o700));
    }
    let dir = builder.tempdir_in(cache)?;
    let path = dir.path().join(&entry.id);
    fs::create_dir(&path)?;
    for (name, bytes) in files {
        if let Some((folder, _)) = name.rsplit_once('/') {
            fs::create_dir_all(path.join(folder))?;
        }
        let mut file = fs::File::create_new(path.join(name))?;
        file.write_all(&bytes)?;
        #[cfg(unix)]
        if entry.kind == CatalogKind::Tool && name.starts_with("bin/") {
            use std::os::unix::fs::PermissionsExt;
            file.set_permissions(fs::Permissions::from_mode(0o700))?;
        }
    }
    Ok(Staged { _dir: dir, path })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::ErrorKind;

    #[test]
    fn staging_diagnostics_identify_the_package_volume_and_remedy() {
        for (kind, hint) in [
            (ErrorKind::StorageFull, "Free space"),
            (ErrorKind::QuotaExceeded, "Free space"),
            (ErrorKind::PermissionDenied, "can write"),
            (ErrorKind::ReadOnlyFilesystem, "can write"),
        ] {
            let error = stage_error("shell", Path::new("profile-cache"), kind.into());
            assert!(
                error.contains("shell") && error.contains("profile-cache") && error.contains(hint),
                "{error}"
            );
        }
    }
}
