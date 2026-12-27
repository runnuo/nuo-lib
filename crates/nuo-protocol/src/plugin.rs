//! Server plugin inventory, admission and control messages.
//! Client manifests are local to their application and never cross Wire.

pub mod bundle;
pub mod execution;
pub mod history;
pub mod inputs;
pub mod isolated;
pub mod management;
pub mod readiness;
pub mod report;
pub mod runtime;
pub mod setup;
use serde::{Deserialize, Serialize};

/// Package kinds accepted by the server control plane.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PluginKind {
    Provider,
    Tool,
    #[serde(rename = "role", alias = "agent")]
    Agent,
}

impl PluginKind {
    /// Every kind, in the order the scene lists them.
    pub const ALL: [Self; 3] = [Self::Provider, Self::Tool, Self::Agent];

    /// The slash verb that manages this kind (`/provider`, `/tool`, `/agent`).
    #[must_use]
    pub fn verb(self) -> &'static str {
        match self {
            Self::Provider => "/provider",
            Self::Tool => "/tool",
            Self::Agent => "/agent",
        }
    }

    /// Plural section heading.
    #[must_use]
    pub fn heading(self) -> &'static str {
        match self {
            Self::Provider => "Providers",
            Self::Tool => "Tools",
            Self::Agent => "Agents",
        }
    }

    /// CLI label. The existing wire format still serializes Agent as `role`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Provider => "provider",
            Self::Tool => "tool",
            Self::Agent => "agent",
        }
    }
    pub fn parse(raw: &str) -> Option<Self> {
        if raw == "role" {
            return Some(Self::Agent);
        }
        Self::ALL.into_iter().find(|k| k.as_str() == raw)
    }
    pub fn manifest(self) -> &'static str {
        match self {
            Self::Provider => "provider.toml",
            Self::Agent => "agent.toml",
            Self::Tool => "tool.toml",
        }
    }
}

/// Admission status of an installed plugin package (ADR-0010 / ADR-0016).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PluginAdmission {
    Trusted,
    #[serde(alias = "not_required")]
    NotRequired,
    #[serde(alias = "unapproved")]
    Pending,
    #[serde(alias = "drifted", alias = "changed")]
    DigestChanged,
    #[serde(alias = "denied")]
    Revoked,
    Expired,
    Invalid,
}

impl PluginAdmission {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Trusted => "trusted",
            Self::NotRequired => "not_required",
            Self::Pending => "pending",
            Self::DigestChanged => "digest_changed",
            Self::Expired => "expired",
            Self::Revoked => "revoked",
            Self::Invalid => "invalid",
        }
    }
}

/// One row in the server's plugin inventory snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginInventoryEntry {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<crate::extension_contract::MemberOrigin>,
    #[serde(flatten)]
    pub contract: crate::extension_contract::ExtensionContract,
    #[serde(flatten)]
    pub metadata: crate::extension::ExtensionDetails,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schema_version: Option<u32>,
    pub id: String,
    pub kind: PluginKind,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub runtime: String,
    pub admission: PluginAdmission,
    #[serde(default)]
    pub digest: Option<String>,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub details: Vec<String>,
    #[serde(default)]
    pub reload_pending: bool,
    #[serde(default)]
    pub error: Option<String>,
}

/// Session-free plugin inventory snapshot returned by `ControlRequest::QueryPluginInventory`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginInventory {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extensions: Vec<crate::extension_contract::ExtensionRevision>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bundles: Vec<bundle::Revision>,
    #[serde(default)]
    pub entries: Vec<PluginInventoryEntry>,
}

/// Receipt returned by session-free plugin mutation verbs (`ApprovePlugin`,
/// `RevokePlugin`, `ReloadPlugins`, `InstallPlugin`, `UninstallPlugin`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginActionReport {
    pub summary: String,
    pub inventory: PluginInventory,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn historical_admission_labels_round_trip_to_canonical_values() {
        for (old, canonical) in [
            ("changed", "digest_changed"),
            ("denied", "revoked"),
            ("expired", "expired"),
        ] {
            let parsed =
                PluginAdmission::deserialize(serde_json::json!(old)).expect("historical label");
            assert_eq!(parsed.as_str(), canonical);
            assert_eq!(serde_json::json!(parsed), canonical);
        }
    }

    #[test]
    fn client_packages_have_no_server_lifecycle() {
        for name in ["cli", "tui", "desktop", "renderer", "behavior", "theme"] {
            assert_eq!(PluginKind::parse(name), None);
            assert!(serde_json::from_value::<PluginKind>(serde_json::json!(name)).is_err());
        }
    }
}
