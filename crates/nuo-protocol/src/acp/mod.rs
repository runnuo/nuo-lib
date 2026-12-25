//! Portable agent identities and ACP messages. Routing and grants live in the host.
pub mod address;
pub mod envelope;
pub mod error;
pub mod intent;
pub mod manifest;
pub mod signature;
pub mod channel {
    pub mod id;
    pub mod message;
    pub use message::ChannelMessage;
}
pub use address::AgentAddress;
pub use envelope::{AgentEnvelope, DelegationBudget};
pub use error::{ProtocolError, Result};
pub use intent::MessageIntent;
pub use manifest::AgentManifest;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// A process-lifetime incarnation. Never use this value as an access token.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct InstanceId(Uuid);

impl InstanceId {
    pub fn fresh() -> Self {
        Self(Uuid::new_v4())
    }

    pub fn address(self) -> AgentAddress {
        AgentAddress::instance(self.0)
    }
}

/// External transports exchange one versioned JSON frame per envelope.
#[derive(Serialize, Deserialize)]
#[serde(tag = "protocol", content = "envelope", deny_unknown_fields)]
enum Frame {
    #[serde(rename = "nuo.acp/1")]
    V1(Box<AgentEnvelope>),
}

pub const MAX_FRAME_BYTES: usize = 1024 * 1024;

pub fn encode(envelope: AgentEnvelope) -> Result<Vec<u8>> {
    let bytes = serde_json::to_vec(&Frame::V1(Box::new(envelope)))
        .map_err(|e| ProtocolError::Serialization(e.to_string()))?;
    check_size(&bytes)?;
    Ok(bytes)
}

fn check_size(bytes: &[u8]) -> Result<()> {
    if bytes.len() > MAX_FRAME_BYTES {
        return Err(ProtocolError::Serialization("oversized ACP frame".into()));
    }
    Ok(())
}

pub fn decode(bytes: &[u8]) -> Result<AgentEnvelope> {
    check_size(bytes)?;
    let Frame::V1(envelope) =
        serde_json::from_slice(bytes).map_err(|e| ProtocolError::Serialization(e.to_string()))?;
    Ok(*envelope)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portable_frame_roundtrip_and_rejections() {
        let wire = include_str!("delegate-v1.json");
        let task = decode(wire.as_bytes()).unwrap();
        let answer = task.reply(task.target.clone(), MessageIntent::resolve("done"));
        assert_eq!(answer.target, task.source);
        assert_eq!(answer.correlation_id, Some(task.id));
        assert_eq!(decode(&encode(task.clone()).unwrap()).unwrap(), task);
        for invalid in [
            wire.replace("acp/1", "acp/2"),
            wire.replace("delegate", "other"),
            wire.replace("agent://local/session/b", "no-scheme"),
        ] {
            assert!(decode(invalid.as_bytes()).is_err());
        }
        assert!(decode(&vec![0; MAX_FRAME_BYTES + 1]).is_err());
    }

    #[test]
    fn instance_and_route_have_disjoint_namespaces() {
        let id = InstanceId::fresh();
        assert_ne!(id.address(), InstanceId::fresh().address());
        assert_ne!(
            id.address(),
            AgentAddress::session(&id.0.to_string()).unwrap()
        );
        assert_eq!(
            AgentAddress::parse(id.address().as_str()).unwrap(),
            id.address()
        );
    }
}
