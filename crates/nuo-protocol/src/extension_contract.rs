//! Public package surface. IDs name contributions, never arbitrary file paths.
//! A dependency or a permission request cannot authorize execution.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// A logical member qualified by distribution and immutable revision.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MemberOrigin {
    pub extension: String,
    pub revision: String,
    pub member: String,
}
impl MemberOrigin {
    pub fn valid(&self) -> bool {
        crate::is_valid_agent_definition_id(&self.extension)
            && crate::is_valid_agent_definition_id(&self.member)
            && self.revision.len() == 64
            && self
                .revision
                .bytes()
                .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
    }
    /// A filesystem-safe, bounded identifier for the existing runtime registries.
    /// Never use the short ID as a trust decision.
    pub fn runtime_id(&self) -> String {
        use sha2::{Digest, Sha256};
        let hash = Sha256::digest(format!(
            "{}\0{}\0{}",
            self.extension, self.revision, self.member
        ));
        let label = self.member.chars().take(11).collect::<String>();
        format!(
            "nx-{}-{}",
            label.trim_end_matches('-'),
            hex::encode(&hash[..16])
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolBinding {
    pub package: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}
impl ToolBinding {
    pub fn matches(&self, id: &str, version: Option<&str>) -> bool {
        self.package == id
            && self.version.as_ref().is_none_or(|v| {
                semver::VersionReq::parse(v).is_ok_and(|req| {
                    version.is_some_and(|s| {
                        semver::Version::parse(s).is_ok_and(|version| req.matches(&version))
                    })
                })
            })
    }
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Bindings {
    pub tools: BTreeMap<String, ToolBinding>,
}
impl Bindings {
    pub fn is_empty(&self) -> bool {
        self.tools.is_empty()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Provides {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub agents: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub providers: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub workflows: Vec<String>,
}

impl Provides {
    pub fn groups(&self) -> [(&'static str, &[String]); 4] {
        [
            ("agents", &self.agents),
            ("tools", &self.tools),
            ("providers", &self.providers),
            ("workflows", &self.workflows),
        ]
    }

    pub fn labels(&self) -> impl Iterator<Item = &'static str> + '_ {
        self.groups()
            .into_iter()
            .filter_map(|(key, ids)| (!ids.is_empty()).then_some(key))
    }

    pub fn validate(&self) -> Result<(), String> {
        let mut count = 0;
        for (key, ids) in self.groups() {
            count += ids.len();
            if count > 64 {
                return Err("too many extension members".into());
            }
            for (i, id) in ids.iter().enumerate() {
                if id.len() > 96
                    || !crate::is_valid_agent_definition_id(id)
                    || ids[..i].contains(id)
                {
                    return Err(format!("invalid or duplicate {key} ID"));
                }
            }
        }
        if count == 0 {
            return Err("empty provides declaration".into());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Dependencies {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tools: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub agents: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ExtensionContract {
    pub provides: Provides,
    pub dependencies: Dependencies,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requires_host: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub bindings: BTreeMap<String, Bindings>,
    /// Agent requests keyed by qualified member ID. Never an owner grant.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub delegation: BTreeMap<String, crate::agent_manifest::AgentDelegation>,
    /// Original kind-specific requests keyed by qualified member ID.
    pub permissions: BTreeMap<String, serde_json::Value>,
}

impl ExtensionContract {
    /// Review the logical names in a staged revision before activation.
    pub fn delegation_details(&self, member: &str) -> Vec<String> {
        let Some(request) = self.delegation.get(member) else {
            return Vec::new();
        };
        request.tools.iter().map(|name| {
            let source = self.bindings.get(member)
                .and_then(|bindings| bindings.tools.get(name))
                .map(|binding| format!("{} {}", binding.package, binding.version.as_deref().unwrap_or("*")))
                .unwrap_or_else(|| "missing binding".to_owned());
            format!("{member} requests read-only delegation of {name} ({source}). Requires separate permission.")
        }).collect()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "ManifestFields")]
pub struct ExtensionManifest {
    #[serde(flatten)]
    pub metadata: super::extension::ExtensionMetadata,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub requires_host: Option<String>,
    pub provides: Provides,
    #[serde(default)]
    pub dependencies: Dependencies,
}

// Serde cannot reject unknown fields reliably across two flattened structs.
// Decode a single flattened layer and reuse the common metadata validator.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ManifestFields {
    schema_version: u32,
    id: String,
    name: String,
    version: String,
    description: String,
    #[serde(flatten)]
    details: super::extension::ExtensionDetails,
    requires_host: Option<String>,
    provides: Provides,
    #[serde(default)]
    dependencies: Dependencies,
}
impl From<ManifestFields> for ExtensionManifest {
    fn from(f: ManifestFields) -> Self {
        Self {
            metadata: super::extension::ExtensionMetadata {
                schema_version: f.schema_version,
                id: f.id,
                name: f.name,
                version: f.version,
                description: f.description,
                details: f.details,
            },
            requires_host: f.requires_host,
            provides: f.provides,
            dependencies: f.dependencies,
        }
    }
}

impl ExtensionManifest {
    pub fn check_host(&self, host: &str) -> Result<(), String> {
        if let Some(required) = &self.requires_host {
            let req = semver::VersionReq::parse(required).map_err(|_| "invalid requires_host")?;
            let version = semver::Version::parse(host).map_err(|_| "invalid host version")?;
            if !req.matches(&version) {
                return Err(format!("requires host {required}, found {host}"));
            }
        }
        Ok(())
    }
    pub fn validate(&self) -> Result<(), String> {
        if self.metadata.schema_version != 2 {
            return Err("expected extension schema 2".into());
        }
        if self
            .requires_host
            .as_ref()
            .is_some_and(|r| semver::VersionReq::parse(r).is_err())
        {
            return Err("invalid requires_host".into());
        }
        self.metadata.validate()?;
        self.provides.validate()?;
        for (required, supplied) in [
            (&self.dependencies.agents, &self.provides.agents),
            (&self.dependencies.tools, &self.provides.tools),
        ] {
            if required.len() > 64
                || required.iter().enumerate().any(|(i, id)| {
                    !crate::is_valid_agent_definition_id(id)
                        || required[..i].contains(id)
                        || supplied.contains(id)
                })
            {
                return Err("invalid, duplicate or internally provided dependency".into());
            }
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtensionRevision {
    pub metadata: super::extension::ExtensionMetadata,
    pub digest: String,
    #[serde(flatten)]
    pub contract: ExtensionContract,
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn delegated_bindings_are_requests_in_the_revision_review() {
        let contract: ExtensionContract = serde_json::from_value(serde_json::json!({
            "delegation":{"agents/reader":{"tools":["lookup"]}},
            "bindings":{"agents/reader":{"tools":{"lookup":{"package":"catalog","version":"^1"}}}}
        }))
        .unwrap();
        assert_eq!(
            contract.delegation_details("agents/reader"),
            [
                "agents/reader requests read-only delegation of lookup (catalog ^1). Requires separate permission."
            ]
        );
        assert!(contract.delegation_details("tools/reader").is_empty());
        let legacy = serde_json::to_value(ExtensionContract::default()).unwrap();
        assert!(legacy.get("delegation").is_none());
    }

    #[test]
    fn host_range_and_revision_identity() {
        let mut origin = MemberOrigin {
            extension: "kit".into(),
            revision: "a".repeat(64),
            member: "long-member-label".into(),
        };
        let id = origin.runtime_id();
        assert!(crate::is_valid_agent_definition_id(&id) && id.len() <= 48);
        origin.revision = "b".repeat(64);
        assert_ne!(id, origin.runtime_id());
        let mut m=ExtensionManifest::deserialize(&serde_json::json!({"schema_version":2,"id":"suite","name":"Suite","version":"1.0.0","description":"Example","provides":{"agents":["a"]},"requires_host":"^1.1"})).expect("valid");
        assert!(m.check_host("1.2.0").is_ok());
        assert!(m.check_host("2.0.0").is_err());
        m.requires_host = Some("any".into());
        assert!(m.validate().is_err());
    }
    #[test]
    fn manifest_is_strict_and_flat() {
        let mut v = serde_json::json!({"schema_version":2,"id":"suite","name":"Suite","version":"1.0.0","description":"Example","authors":["Ada"],"provides":{"agents":["a"]},"dependencies":{"tools":["web"]}});
        let m = ExtensionManifest::deserialize(&v).expect("valid schema");
        assert!(m.validate().is_ok());
        assert_eq!(serde_json::json!(m), v);
        v["permissions"] = serde_json::json!({"trusted":true});
        assert!(ExtensionManifest::deserialize(&v).is_err());
    }

    #[test]
    fn inferred_labels_and_typed_namespaces() {
        let mut provides = Provides::default();
        assert!(provides.validate().is_err());
        provides.agents.push("scout".into());
        provides.workflows.push("scout".into());
        assert!(provides.validate().is_ok());
        assert_eq!(
            provides.labels().collect::<Vec<_>>(),
            ["agents", "workflows"]
        );
        provides.agents.push("scout".into());
        assert!(provides.validate().is_err());
        provides.agents[1] = "../outside".into();
        assert!(provides.validate().is_err());
    }
}
