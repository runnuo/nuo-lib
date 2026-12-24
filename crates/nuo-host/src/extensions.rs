//! Local, data-only client extensions. Remote recommendations never reach the installer.
use crate::{fsutil, secure_file};
use nuo_protocol::{ToolUi, valid_contract, valid_extension_id};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::Path,
};

/// The client supplies its native renderer and API level. The shared loader
/// only verifies the requested binding and manages its local lifecycle.
#[derive(Clone, Copy, Debug)]
pub struct Host {
    pub name: &'static str,
    pub api: u32,
    pub renderer: &'static str,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    schema_version: u32,
    id: String,
    version: u32,
    host: String,
    host_api: u32,
    contract: String,
    renderer: String,
    #[serde(default)]
    disabled: bool,
}

impl Manifest {
    fn read(path: &Path) -> io::Result<Self> {
        let meta = path.symlink_metadata()?;
        if !meta.is_file() || meta.len() > 65536 {
            return Err(io::Error::other("expected a regular manifest up to 64 KiB"));
        }
        let bytes = secure_file::read_private(path)?;
        let m: Self = serde_json::from_slice(&bytes)?;
        if m.schema_version != 1
            || m.version == 0
            || !valid_extension_id(&m.id)
            || !valid_extension_id(&m.host)
            || !valid_contract(&m.contract)
        {
            return Err(io::Error::other("invalid extension manifest"));
        }
        Ok(m)
    }
    fn compatible(&self, host: Host) -> bool {
        self.host == host.name && self.host_api == host.api && self.renderer == host.renderer
    }
}

#[derive(Default, Debug)]
pub struct Registry {
    entries: BTreeMap<String, Manifest>,
    active: BTreeSet<String>,
    pub diagnostics: Vec<String>,
}

fn check_dir(dir: &Path) -> io::Result<()> {
    match dir.symlink_metadata() {
        Ok(m) if m.is_dir() => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
        _ => Err(io::Error::other("expected a local extension directory")),
    }
}

impl Registry {
    pub fn load(dir: &Path, host: Host) -> Self {
        let mut reg = Self::default();
        let files = match check_dir(dir).and_then(|()| fs::read_dir(dir)) {
            Ok(files) => files,
            Err(e) => {
                if e.kind() != io::ErrorKind::NotFound {
                    reg.diagnostics.push(e.to_string())
                }
                return reg;
            }
        };
        let mut conflicts = BTreeSet::new();
        for file in files {
            let path = match file {
                Ok(f) => f.path(),
                Err(e) => {
                    reg.diagnostics.push(e.to_string());
                    continue;
                }
            };
            if path.extension().is_none_or(|ext| ext != "json") {
                continue;
            }
            let m = match Manifest::read(&path) {
                Ok(m) if path.file_stem() == Some(m.id.as_ref()) => m,
                _ => {
                    reg.diagnostics
                        .push(format!("Invalid extension {:?}", path.file_name()));
                    continue;
                }
            };
            if m.compatible(host) && !m.disabled && !reg.active.insert(m.contract.clone()) {
                conflicts.insert(m.contract.clone());
            }
            reg.entries.insert(m.id.clone(), m);
        }
        // Ambiguity fails closed regardless of filesystem enumeration order.
        reg.active.retain(|c| !conflicts.contains(c));
        reg.diagnostics.sort();
        reg
    }

    pub fn active(&self) -> &BTreeSet<String> {
        &self.active
    }

    fn status(&self, host: Host, m: &Manifest) -> &'static str {
        if !m.compatible(host) {
            "incompatible"
        } else if m.disabled {
            "disabled"
        } else if self.active.contains(&m.contract) {
            "active"
        } else {
            "conflict"
        }
    }

    pub fn describe<'a>(
        &self,
        host: Host,
        recommended: impl Iterator<Item = &'a ToolUi>,
    ) -> Vec<String> {
        let mut rows = BTreeSet::new();
        let mut seen = BTreeSet::new();
        for ui in recommended.filter(|ui| ui.is_valid()) {
            if let Some(id) = ui.extensions.get(host.name) {
                let state = match self.entries.get(id) {
                    None => "missing",
                    Some(m) if m.contract != ui.contract => "incompatible",
                    Some(m) => self.status(host, m),
                };
                rows.insert(format!("{id} ({}, {state})", ui.contract));
                seen.insert((id, &ui.contract));
            }
        }
        for (id, m) in &self.entries {
            if !seen.contains(&(id, &m.contract)) {
                rows.insert(format!(
                    "{id} v{} ({}, {})",
                    m.version,
                    m.contract,
                    self.status(host, m)
                ));
            }
        }
        rows.into_iter()
            .chain(self.diagnostics.iter().cloned())
            .collect()
    }
}

pub const USAGE: &str =
    "extension list | install FILE | upgrade FILE | enable ID | disable ID | uninstall ID";

/// Handle commands before connecting to a server or opening the graphical shell.
pub fn manage(dir: &Path, host: Host, args: &[String]) -> io::Result<()> {
    match args {
        [cmd] if cmd == "list" => {
            for row in Registry::load(dir, host).describe(host, std::iter::empty()) {
                println!("{row}")
            }
        }
        [cmd, arg]
            if matches!(
                cmd.as_str(),
                "install" | "upgrade" | "enable" | "disable" | "uninstall"
            ) =>
        {
            change(dir, host, cmd, arg)?;
            println!("Extension updated. Restart running clients to apply changes.");
        }
        [] => println!("{USAGE}"),
        [arg] if arg == "--help" || arg == "-h" => println!("{USAGE}"),
        _ => return Err(io::Error::other(USAGE)),
    }
    Ok(())
}

fn change(dir: &Path, host: Host, cmd: &str, arg: &str) -> io::Result<()> {
    check_dir(dir)?;
    let incoming = matches!(cmd, "install" | "upgrade")
        .then(|| Manifest::read(Path::new(arg)))
        .transpose()?;
    let id = incoming.as_ref().map_or(arg, |m| &m.id);
    if !valid_extension_id(id) {
        return Err(io::Error::other("invalid extension ID"));
    }
    let path = dir.join(format!("{id}.json"));
    let _lock = fsutil::FileLock::acquire(&dir.join("registry"))?;
    let old = match Manifest::read(&path) {
        Ok(m) if m.id == id => Some(m),
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        _ => return Err(io::Error::other("invalid installed extension")),
    };
    if (cmd == "install") != old.is_none() {
        return Err(io::Error::other(
            "install requires a new ID, other operations require an installed ID",
        ));
    }
    let next = if let Some(mut m) = incoming {
        if let Some(previous) = old {
            if m.version <= previous.version {
                return Err(io::Error::other("upgrade requires a higher version"));
            }
            m.disabled = previous.disabled;
        }
        m
    } else {
        let mut m = old.ok_or_else(|| io::Error::other("missing extension"))?;
        if cmd == "uninstall" {
            return fs::remove_file(path);
        }
        m.disabled = cmd == "disable";
        m
    };
    if !next.compatible(host) && cmd != "disable" {
        return Err(io::Error::other("incompatible host, API or renderer"));
    }
    if !next.disabled
        && Registry::load(dir, host).entries.values().any(|other| {
            other.id != next.id
                && other.compatible(host)
                && !other.disabled
                && other.contract == next.contract
        })
    {
        return Err(io::Error::other(
            "another enabled renderer claims this contract",
        ));
    }
    fsutil::atomic_write_json(&path, &next).map_err(io::Error::other)
}

#[cfg(test)]
mod tests {
    use super::*;
    const CLI: Host = Host {
        name: "cli",
        api: 1,
        renderer: "numbered_links",
    };
    const DESKTOP: Host = Host {
        name: "desktop",
        api: 1,
        renderer: "link_cards",
    };
    const SAMPLE: &str = r#"{"schema_version":1,"host":"cli","host_api":1,"id":"links","version":1,"contract":"web.search@1","renderer":"numbered_links"}"#;

    #[test]
    fn independent_lifecycle_and_snapshot_recommendations() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("extensions");
        let src = root.path().join("source.json");
        let file = src.to_str().unwrap();
        fs::write(&src, SAMPLE).unwrap();
        let mut ui = ToolUi {
            contract: "web.search@1".into(),
            extensions: BTreeMap::from([("cli".into(), "links".into())]),
        };
        let describe = |ui: &ToolUi| Registry::load(&dir, CLI).describe(CLI, [ui, ui].into_iter());
        assert_eq!(describe(&ui), ["links (web.search@1, missing)"]);
        assert!(!dir.exists());
        assert!(change(&dir, DESKTOP, "install", file).is_err());
        change(&dir, CLI, "install", file).unwrap();
        assert!(change(&dir, CLI, "install", file).is_err());
        assert_eq!(describe(&ui), ["links (web.search@1, active)"]);
        change(&dir, CLI, "disable", "links").unwrap();
        assert!(change(&dir, CLI, "upgrade", file).is_err());
        fs::write(&src, SAMPLE.replace("\"version\":1", "\"version\":2")).unwrap();
        change(&dir, CLI, "upgrade", file).unwrap();
        assert_eq!(describe(&ui), ["links (web.search@1, disabled)"]);
        change(&dir, CLI, "enable", "links").unwrap();
        ui.contract = "web.search@2".into();
        assert!(describe(&ui).contains(&"links (web.search@2, incompatible)".into()));
        change(&dir, CLI, "uninstall", "links").unwrap();
        assert_eq!(describe(&ui), ["links (web.search@2, missing)"]);
    }

    #[test]
    fn duplicate_claims_fail_closed_and_invalid_input_is_isolated() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        fs::write(dir.join("links.json"), SAMPLE).unwrap();
        fs::write(
            dir.join("other.json"),
            SAMPLE.replace("\"links\"", "\"other\""),
        )
        .unwrap();
        fs::write(
            dir.join("bad.json"),
            SAMPLE.replace("{", "{\"command\":\"bad\","),
        )
        .unwrap();
        let reg = Registry::load(dir, CLI);
        assert!(reg.active().is_empty());
        assert_eq!(reg.diagnostics.len(), 1);
        assert!(change(dir, CLI, "uninstall", "../other").is_err());
        change(dir, CLI, "disable", "other").unwrap();
        assert!(change(dir, CLI, "enable", "other").is_err());
        assert!(Registry::load(dir, CLI).active().contains("web.search@1"));
        assert!(Registry::load(dir, DESKTOP).active().is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn rejects_links_and_unsafe_files() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("links.json");
        fs::write(&path, SAMPLE).unwrap();
        let link = root.path().join("alias");
        std::os::unix::fs::symlink(&path, &link).unwrap();
        assert!(Manifest::read(&link).is_err());
        fs::write(&path, vec![0; 65537]).unwrap();
        assert!(Manifest::read(&path).is_err());
    }
}
