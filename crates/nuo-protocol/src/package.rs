//! Shared installation and discovery contracts. Package identity never implies admission.
use crate::PluginKind;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PackageKind {
    Provider,
    Tool,
    Skill,
    Agent,
    Workflow,
    Bundle,
}

impl From<PluginKind> for PackageKind {
    fn from(value: PluginKind) -> Self {
        match value {
            PluginKind::Provider => Self::Provider,
            PluginKind::Tool => Self::Tool,
            PluginKind::Agent => Self::Agent,
        }
    }
}

impl PackageKind {
    pub fn plugin(self) -> Option<PluginKind> {
        match self {
            Self::Provider => Some(PluginKind::Provider),
            Self::Tool => Some(PluginKind::Tool),
            Self::Agent => Some(PluginKind::Agent),
            Self::Workflow | Self::Skill | Self::Bundle => None,
        }
    }

    pub fn manifest(self) -> &'static str {
        match self {
            Self::Provider => "provider.toml",
            Self::Tool => "tool.toml",
            Self::Skill => "SKILL.md",
            Self::Agent => "agent.toml",
            Self::Workflow => "plugin.toml",
            Self::Bundle => "bundle.toml",
        }
    }
}

/// Names refer to packages, never the operations exported by a tool.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PackageMembers {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub providers: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub skills: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub agents: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub workflows: Vec<String>,
}

impl PackageMembers {
    pub fn iter(&self) -> impl Iterator<Item = (PackageKind, &str)> {
        [
            (PackageKind::Provider, &self.providers),
            (PackageKind::Tool, &self.tools),
            (PackageKind::Skill, &self.skills),
            (PackageKind::Agent, &self.agents),
            (PackageKind::Workflow, &self.workflows),
        ]
        .into_iter()
        .flat_map(|(kind, ids)| ids.iter().map(move |id| (kind, id.as_str())))
    }

    pub fn validate(&self) -> Result<(), String> {
        let mut ids = BTreeSet::new();
        for (_, id) in self.iter() {
            if !valid_id(id) || !ids.insert(id) || ids.len() > 64 {
                return Err(format!(
                    "Invalid, duplicate or excessive package reference: {id}"
                ));
            }
        }
        if ids.is_empty() {
            return Err("A package must declare members.".into());
        }
        Ok(())
    }
}

pub fn valid_id(id: &str) -> bool {
    id.len() <= 64 && crate::is_valid_agent_definition_id(id)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PackageBundle {
    pub schema_version: u32,
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub members: PackageMembers,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
}

impl PackageBundle {
    pub fn validate(&self) -> Result<(), String> {
        if self.schema_version != 1
            || !valid_id(&self.id)
            || self.name.trim().is_empty()
            || semver::Version::parse(&self.version).is_err()
            || self.icon.as_deref().is_some_and(|icon| icon != "icon.png")
            || self.members.iter().any(|(_, id)| id == self.id)
        {
            return Err("Invalid bundle manifest.".into());
        }
        self.members.validate()
    }
}

/// Canonical digest over the complete verified file inventory of a portable package.
pub fn content_digest(
    kind: PackageKind,
    files: &BTreeMap<String, String>,
) -> Result<String, String> {
    let mut hash = Sha256::new();
    match kind {
        PackageKind::Skill => hash.update(b"nuo.skill/1\0"),
        PackageKind::Bundle => hash.update(b"nuo.bundle/1\0"),
        _ => return Err("Native packages use their own digest contract.".into()),
    }
    if !files.contains_key(kind.manifest()) {
        return Err("Missing package manifest.".into());
    }
    for (path, digest) in files {
        if !valid_asset_path(path) || !valid_digest(digest) {
            return Err("Invalid file inventory.".into());
        }
        hash.update(path.as_bytes());
        hash.update([0]);
        hash.update(hex::decode(digest).map_err(|_| "Invalid digest.")?);
    }
    Ok(hex::encode(hash.finalize()))
}

pub fn valid_asset_path(path: &str) -> bool {
    !path.is_empty()
        && path.len() <= 1024
        && !path.contains(['\\', ':'])
        && !path.chars().any(char::is_control)
        && path
            .split('/')
            .all(|part| !part.is_empty() && !part.starts_with('.') && !part.ends_with([' ', '.']))
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "scope", rename_all = "snake_case", deny_unknown_fields)]
pub enum SkillInstallTarget {
    User,
    SharedUser,
    Role { role: String },
    Project { project: String },
    SharedProject { project: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum SkillPackageRequest {
    Preview {
        source: String,
        target: SkillInstallTarget,
    },
    Install {
        source: String,
        target: SkillInstallTarget,
        expected_plan: String,
    },
    List {
        target: SkillInstallTarget,
    },
    Uninstall {
        name: String,
        target: SkillInstallTarget,
        expected_digest: String,
    },
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SkillPackagePlan {
    pub name: String,
    pub target: SkillInstallTarget,
    pub path: String,
    pub digest: String,
    pub previous_digest: Option<String>,
    pub files: BTreeMap<String, String>,
    pub instructions: String,
    pub expected_plan: String,
    pub modified: bool,
}

impl std::fmt::Debug for SkillPackagePlan {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SkillPackagePlan")
            .field("name", &self.name)
            .field("digest", &self.digest)
            .field("modified", &self.modified)
            .finish_non_exhaustive()
    }
}

fn valid_digest(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
}

/// An owner-reported installation record. Member digests pin the resolved
/// package set, including shared dependencies. The receipt grants no access.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BundleReceipt {
    pub id: String,
    pub version: String,
    pub digest: String,
    pub members: BTreeMap<String, String>,
}

impl BundleReceipt {
    pub fn validate(&self) -> Result<(), String> {
        if !valid_id(&self.id)
            || self.version.len() > 1024
            || semver::Version::parse(&self.version).is_err()
            || !valid_digest(&self.digest)
            || self.members.is_empty()
            || self.members.len() > 4096
            || self
                .members
                .iter()
                .any(|(id, digest)| id == &self.id || !valid_id(id) || !valid_digest(digest))
        {
            return Err("Invalid bundle receipt.".into());
        }
        Ok(())
    }
}

/// Private owner control over bundle receipts. Forgetting a record leaves
/// each member's independent installation and permissions unchanged.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum BundleRequest {
    List,
    Record {
        receipt: BundleReceipt,
        previous_digest: Option<String>,
    },
    Forget {
        id: String,
        expected_digest: String,
    },
}
