//! A host-authenticated approval for one logical operation. The stable ID
//! must also be sent to an external system that supports idempotency keys.
//! Only hashes are retained. Hosts reconstruct the request and authorization
//! context independently before dispatch.
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

pub type Fingerprint = [u8; 32];

fn fingerprint(input: impl Serialize) -> Result<Fingerprint, String> {
    let mut value = serde_json::to_value(input).map_err(|e| e.to_string())?;
    value.sort_all_objects();
    let bytes = serde_json::to_vec(&value).map_err(|e| e.to_string())?;
    Ok(Sha256::digest(bytes).into())
}

/// Keep the stable request separate from mutable policy and target state
/// so a lost acknowledgement can be reconciled after the world has changed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Intent {
    id: Uuid,
    request: Fingerprint,
    context: Fingerprint,
}

impl Intent {
    /// Include the stable destination, business key and exact operation data
    /// in `request`. Only put mutable policy in `context`. Reconciliation can
    /// outlive that policy and compares the original request alone.
    pub fn new(
        id: Uuid,
        principal: &str,
        operation: &str,
        request: impl Serialize,
        context: impl Serialize,
    ) -> Result<Self, String> {
        if id.is_nil() || principal.trim().is_empty() || operation.trim().is_empty() {
            return Err("missing effect identity".into());
        }
        Ok(Self {
            id,
            request: fingerprint(("nuo-effect-v1", id, principal, operation, request))?,
            context: fingerprint(context)?,
        })
    }

    pub fn id(&self) -> Uuid {
        self.id
    }
}

/// An interrupted dispatch is uncertain from the instant its claim is durable.
/// A timeout or cancellation after dispatch cannot prove absence of an effect.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum State {
    Pending { expected: Fingerprint },
    Revoked,
    Uncertain { expected: Fingerprint },
    Applied { expected: Fingerprint },
    NotApplied,
}

/// Observations come from the target adapter, never from the model or guest.
pub enum Observation {
    Applied(Fingerprint),
    ConfirmedAbsent,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Approval {
    version: u8,
    intent: Intent,
    issued_at: Timestamp,
    expires_at: Timestamp,
    state: State,
}

impl Approval {
    pub fn issue(
        intent: Intent,
        expected: Fingerprint,
        now: Timestamp,
        expires_at: Timestamp,
    ) -> Result<Self, String> {
        let record = Self {
            version: 1,
            intent,
            issued_at: now,
            expires_at,
            state: State::Pending { expected },
        };
        record.validate(record.id())?;
        Ok(record)
    }

    pub fn validate(&self, id: Uuid) -> Result<(), String> {
        if self.version != 1
            || self.id() != id
            || id.is_nil()
            || self.issued_at >= self.expires_at
            || self.expires_at.as_nanosecond() - self.issued_at.as_nanosecond()
                > i128::from(super::MAX_WAIT_SECS) * 1_000_000_000
        {
            return Err("invalid effect record".into());
        }
        Ok(())
    }

    pub fn id(&self) -> Uuid {
        self.intent.id
    }
    pub fn state(&self) -> State {
        self.state
    }
    pub fn expires_at(&self) -> Timestamp {
        self.expires_at
    }
    pub fn same_request(&self, intent: &Intent) -> bool {
        self.id() == intent.id && self.intent.request == intent.request
    }

    pub fn revoke(&mut self) -> Result<(), String> {
        if !matches!(self.state, State::Pending { .. }) {
            return Err("only a pending effect can be revoked".into());
        }
        self.state = State::Revoked;
        Ok(())
    }

    /// Check whether a pending preview still matches, without consuming it.
    /// Dispatch must call `claim` under the durable record's lock.
    pub fn check_claim(
        &self,
        intent: &Intent,
        now: Timestamp,
        expected: Fingerprint,
    ) -> Result<(), String> {
        self.validate(intent.id())?;
        if self.intent != *intent || self.state != (State::Pending { expected }) {
            return Err("effect approval changed, revoked or already consumed".into());
        }
        if now < self.issued_at {
            return Err("current time precedes effect approval issue time".into());
        }
        if now >= self.expires_at {
            return Err("effect approval expired".into());
        }
        Ok(())
    }

    /// Call only after authenticating the approver and rechecking live policy.
    /// Persist this transition before invoking any side-effecting adapter.
    pub fn claim(
        &mut self,
        intent: &Intent,
        now: Timestamp,
        expected: Fingerprint,
    ) -> Result<(), String> {
        self.check_claim(intent, now, expected)?;
        self.state = State::Uncertain { expected };
        Ok(())
    }

    /// Even a definitively absent write needs a new owner decision to try again.
    pub fn reconcile(&mut self, observation: Observation) -> Result<(), String> {
        let State::Uncertain { expected } = self.state else {
            return Err("effect has no outstanding dispatch".into());
        };
        self.state = match observation {
            Observation::Applied(actual) if actual == expected => State::Applied { expected },
            Observation::Applied(_) => return Err("effect receipt does not match claim".into()),
            Observation::ConfirmedAbsent => State::NotApplied,
            Observation::Unknown => return Ok(()),
        };
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn matching_a_pending_preview_never_claims_or_renews_it() {
        let id = Uuid::new_v4();
        let intent =
            |policy| Intent::new(id, "owner", "order", ("store", "PO-1", 3), policy).unwrap();
        let now = Timestamp::UNIX_EPOCH;
        let deadline = Timestamp::from_second(60).unwrap();
        let mut approval = Approval::issue(intent(1), [7; 32], now, deadline).unwrap();
        let original = approval.clone();
        approval.check_claim(&intent(1), now, [7; 32]).unwrap();
        assert!(approval.check_claim(&intent(2), now, [7; 32]).is_err());
        assert!(approval.check_claim(&intent(1), now, [0; 32]).is_err());
        assert!(approval.check_claim(&intent(1), deadline, [7; 32]).is_err());
        assert_eq!(approval, original);
        approval.claim(&intent(1), now, [7; 32]).unwrap();
        assert!(approval.check_claim(&intent(1), now, [7; 32]).is_err());
    }

    #[test]
    fn persisted_approval_distinguishes_early_and_expired_claims() {
        let intent = Intent::new(Uuid::new_v4(), "owner", "setup", "draft", 1).unwrap();
        let issued = Timestamp::new(10, 123_456_789).unwrap();
        let end = Timestamp::from_second(910).unwrap();
        let preview = Approval::issue(intent.clone(), [3; 32], issued, end).unwrap();
        let mut saved: Approval =
            serde_json::from_slice(&serde_json::to_vec(&preview).unwrap()).unwrap();
        let early = Timestamp::new(10, 123_456_788).unwrap();
        assert_eq!(
            saved.claim(&intent, early, [3; 32]).unwrap_err(),
            "current time precedes effect approval issue time"
        );
        assert_eq!(
            saved.claim(&intent, end, [3; 32]).unwrap_err(),
            "effect approval expired"
        );
        assert_eq!(saved, preview);
        saved.claim(&intent, issued, [3; 32]).unwrap();
    }

    #[test]
    fn approval_binds_actor_parameters_revision_deadline_and_one_dispatch() {
        let id = Uuid::new_v4();
        let intent = |actor: &str, amount: u32, revision: &str| {
            Intent::new(
                id,
                actor,
                "post",
                json!({"to":"a","amount":amount}),
                revision,
            )
            .unwrap()
        };
        let expected = intent("alice", 7, "v1");
        let now = Timestamp::UNIX_EPOCH;
        let deadline = Timestamp::from_second(60).unwrap();
        let mut approval = Approval::issue(expected.clone(), [1; 32], now, deadline).unwrap();
        assert!(approval.claim(&expected, now, [0; 32]).is_err());
        for other in [
            intent("bob", 7, "v1"),
            intent("alice", 8, "v1"),
            intent("alice", 7, "v2"),
        ] {
            assert!(approval.claim(&other, now, [1; 32]).is_err());
        }
        let mut revoked = approval.clone();
        revoked.revoke().unwrap();
        assert!(revoked.claim(&expected, now, [1; 32]).is_err());
        assert!(approval.claim(&expected, deadline, [1; 32]).is_err());
        approval.claim(&expected, now, [1; 32]).unwrap();
        assert!(approval.claim(&expected, now, [1; 32]).is_err());
        assert!(approval.reconcile(Observation::Applied([2; 32])).is_err());
        assert!(approval.revoke().is_err());
        approval.reconcile(Observation::Unknown).unwrap();
        assert!(matches!(approval.state(), State::Uncertain { .. }));
        approval.reconcile(Observation::ConfirmedAbsent).unwrap();
        assert!(approval.claim(&expected, now, [1; 32]).is_err());
    }
}
