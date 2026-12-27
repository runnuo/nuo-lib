//! Personal memory is addressed through a host-resolved thread binding.
//! A request names the expected role to guard against a stale selection.
//! Neither the physical storage key nor the project root comes from the caller.
use crate::{AgentMemoryScope, ThreadAgentSnapshot, is_valid_agent_definition_id};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::Path;

pub const MAX_RETENTION_SECONDS: u32 = 365 * 24 * 60 * 60;
pub const MAX_PAGE_SIZE: u32 = 50;

fn default_limit() -> u32 {
    20
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    Status {
        session: String,
        role: String,
    },
    Export {
        session: String,
        role: String,
        #[serde(default)]
        after: Option<String>,
        #[serde(default = "default_limit")]
        limit: u32,
    },
    Delete {
        session: String,
        role: String,
        id: String,
        confirm: bool,
    },
    Clear {
        session: String,
        role: String,
        confirm: bool,
    },
    /// Bound the lifetime of existing and future data, measured from creation.
    /// A later policy change never extends an assigned expiration.
    Retain {
        session: String,
        role: String,
        seconds: u32,
        confirm: bool,
    },
}

impl Request {
    fn binding(&self) -> (&str, &str) {
        match self {
            Self::Status { session, role }
            | Self::Export { session, role, .. }
            | Self::Delete { session, role, .. }
            | Self::Clear { session, role, .. }
            | Self::Retain { session, role, .. } => (session, role),
        }
    }

    pub fn session(&self) -> &str {
        self.binding().0
    }

    pub fn role(&self) -> &str {
        self.binding().1
    }

    pub fn validate(&self) -> Result<(), String> {
        let (session, role) = self.binding();
        if !valid_session(session) || !is_valid_agent_definition_id(role) || role.len() > 256 {
            return Err("invalid memory session or role".into());
        }
        match self {
            Self::Delete { confirm: false, .. }
            | Self::Clear { confirm: false, .. }
            | Self::Retain { confirm: false, .. } => {
                Err("memory change requires confirm=true".into())
            }
            Self::Retain { seconds, .. } if !(1..=MAX_RETENTION_SECONDS).contains(seconds) => Err(
                format!("retention must be between 1 and {MAX_RETENTION_SECONDS} seconds"),
            ),
            Self::Export { limit, .. } if !(1..=MAX_PAGE_SIZE).contains(limit) => Err(format!(
                "export limit must be between 1 and {MAX_PAGE_SIZE}"
            )),
            Self::Export {
                after: Some(id), ..
            }
            | Self::Delete { id, .. }
                if !uuid::Uuid::try_parse(id).is_ok_and(|parsed| parsed.to_string() == *id) =>
            {
                Err("invalid memory exchange id".into())
            }
            _ => Ok(()),
        }
    }
}

fn valid_session(session: &str) -> bool {
    !session.is_empty()
        && session.len() <= 256
        && session.trim() == session
        && !session.chars().any(char::is_control)
        && !session.contains('*')
}

/// Use this same derivation for recall, writes and owner operations. Hosts
/// supply the frozen manifest and bound workspace path of the selected thread.
pub fn scope(manifest: &ThreadAgentSnapshot, session: &str, root: Option<&Path>) -> Option<String> {
    let role = &manifest.role_id;
    if !is_valid_agent_definition_id(role) || !valid_session(session) {
        return None;
    }
    match manifest.memory.as_ref()?.scope {
        AgentMemoryScope::None => None,
        AgentMemoryScope::Role => Some(role.clone()),
        AgentMemoryScope::Session => Some(format!(
            "{role}:session:{:x}",
            Sha256::digest(session.as_bytes())
        )),
        AgentMemoryScope::Project => Some(format!(
            "{role}:project:{:x}",
            Sha256::digest(
                root.filter(|path| !path.as_os_str().is_empty())?
                    .as_os_str()
                    .as_encoded_bytes()
            )
        )),
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reply {
    pub scope: AgentMemoryScope,
    pub role: String,
    pub retention_seconds: Option<u32>,
    /// Number of recallable exchanges in the entire scope after the operation.
    pub entries: u64,
    pub profile_count: u64,
    /// Physical exchanges and profile items removed by the operation.
    pub removed: u64,
    pub exchanges: Vec<Exchange>,
    /// Profile items are included only on the first export page.
    pub profile: Vec<Fact>,
    /// Opaque keyset cursor for the next export page, when present.
    pub next: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Exchange {
    pub id: String,
    pub session_id: Option<String>,
    pub user_prompt: String,
    pub role_response: String,
    pub created_at_s: i64,
    pub last_accessed_at_s: i64,
    pub access_count: u32,
    pub expires_at_s: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fact {
    pub slot: String,
    pub kind: String,
    pub value: String,
    pub updated: i64,
    pub expires: Option<i64>,
    pub source_id: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AgentMemoryPolicy, AgentMemoryWrite};
    use serde_json::json;

    #[test]
    fn rejects_scope_injection_unconfirmed_changes_and_unbounded_pages() {
        let request = json!({"action":"export","session":"s","role":"developer"});
        let parsed = serde_json::from_value::<Request>(request.clone()).unwrap();
        assert!(matches!(parsed, Request::Export { limit: 20, .. }));
        parsed.validate().unwrap();
        let mut injected = request.clone();
        injected["scope"] = json!("owner");
        assert!(serde_json::from_value::<Request>(injected).is_err());
        for patch in [
            json!({"limit":0}),
            json!({"limit":51}),
            json!({"after":"?"}),
            json!({"session":"*"}),
            json!({"role":"developer:project:x"}),
            json!({"action":"clear","confirm":false}),
            json!({"action":"delete","confirm":false,"id":uuid::Uuid::new_v4().to_string()}),
            json!({"action":"retain","confirm":true,"seconds":0}),
            json!({"action":"retain","confirm":true,"seconds":31536001}),
        ] {
            let mut invalid = request.clone();
            invalid
                .as_object_mut()
                .unwrap()
                .extend(patch.as_object().unwrap().clone());
            assert!(
                serde_json::from_value::<Request>(invalid)
                    .unwrap()
                    .validate()
                    .is_err()
            );
        }
    }

    #[test]
    fn frozen_policy_requires_a_binding_and_keeps_namespaces_disjoint() {
        let mut m = ThreadAgentSnapshot::developer();
        assert_eq!(scope(&m, "s", None), None);
        m.memory = Some(AgentMemoryPolicy {
            scope: AgentMemoryScope::Session,
            write: AgentMemoryWrite::Off,
            strategy: "hybrid".into(),
            profile: false,
        });
        let session = scope(&m, "s", None).unwrap();
        assert_eq!(scope(&m, "", None), None);
        assert_ne!(scope(&m, "t", None).unwrap(), session);
        m.memory.as_mut().unwrap().scope = AgentMemoryScope::Project;
        assert_eq!(scope(&m, "s", None), None);
        assert_eq!(scope(&m, "s", Some(Path::new(""))), None);
        assert_ne!(scope(&m, "s", Some(Path::new("s"))).unwrap(), session);
        m.memory.as_mut().unwrap().scope = AgentMemoryScope::Role;
        assert_eq!(scope(&m, "t", None).as_deref(), Some("developer"));
    }
}
