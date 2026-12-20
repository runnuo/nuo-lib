//! Pure workspace-effect journal vocabulary shared between `nuo-runtime`
//! (reversal & capture) and host storage implementations.

use serde::{Deserialize, Serialize};

/// What a journaled operation did to its path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JournalOp {
    /// The call brought the path into existence. Reversal removes it.
    Create,
    /// The call rewrote existing content. Reversal restores the pre-image.
    Edit,
    /// The call removed the path. Reversal recreates it from the pre-image.
    Delete,
}

impl JournalOp {
    /// The durable token.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Create => "create",
            Self::Edit => "edit",
            Self::Delete => "delete",
        }
    }

    /// Parse the durable token. `None` for an unknown value.
    pub fn parse(token: &str) -> Option<Self> {
        match token {
            "create" => Some(Self::Create),
            "edit" => Some(Self::Edit),
            "delete" => Some(Self::Delete),
            _ => None,
        }
    }
}

/// One appended effect, as read back from the journal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceEffect {
    /// Journal identity, monotonic within the store.
    pub id: i64,
    /// Owning thread.
    pub thread_id: String,
    /// Round the effect happened in.
    pub round_id: String,
    /// ReAct turn within that round.
    pub turn_id: String,
    /// The dispatch call id that produced the effect.
    pub call_id: String,
    /// Journal-local observation order.
    pub seq: i64,
    /// Canonical tool name.
    pub tool_name: String,
    /// Absolute normalized path, when the effect touched exactly one file.
    pub path: Option<String>,
    /// What happened to the path.
    pub op: JournalOp,
    /// Reversibility classification, as a durable token.
    pub effect_class: String,
    /// CAS hash of the pre-image, `None` for a creation.
    pub before_hash: Option<String>,
    /// CAS hash of the post-image, `None` until the call completes.
    pub after_hash: Option<String>,
    /// Why the effect is not reversible, copied at write time.
    pub irreversible_reason: Option<String>,
    /// When the call returned and the post-image was observed.
    pub completed_at_ms: Option<u64>,
    /// When the pre-image was written back, if it ever was.
    pub reversed_at_ms: Option<u64>,
    /// What the reversal actually did.
    pub reversal_note: Option<String>,
    /// When the pre-image aged out of the retention window.
    pub expired_at_ms: Option<u64>,
    /// Observation timestamp.
    pub created_at_ms: u64,
}

impl WorkspaceEffect {
    /// Whether this row is a confirmed observation.
    pub fn is_completed(&self) -> bool {
        self.completed_at_ms.is_some()
    }

    /// When the call returned and its post-image was observed, if it did.
    pub fn finished_at(&self) -> Option<u64> {
        self.completed_at_ms
    }

    /// Whether this row can be reversed: reversible class, confirmed
    /// observation, no prior reversal, and pre-image not expired.
    pub fn is_undoable(&self) -> bool {
        self.effect_class == "file_bytes"
            && self.irreversible_reason.is_none()
            && self.is_completed()
            && self.reversed_at_ms.is_none()
            && self.expired_at_ms.is_none()
    }
}

/// Outcome of attempting to reverse one journaled effect.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceEffectReversal {
    /// The row being stamped.
    pub effect_id: i64,
    /// Whether the pre-image was written back.
    pub restored: bool,
    /// What happened, in the form the user will read on a later `/diff`.
    pub note: String,
}

impl WorkspaceEffectReversal {
    /// A reversal that wrote the pre-image back.
    pub fn restored(effect_id: i64) -> Self {
        Self {
            effect_id,
            restored: true,
            note: "restored".to_string(),
        }
    }

    /// A reversal that deliberately left the file alone, with the reason.
    pub fn refused(effect_id: i64, reason: impl Into<String>) -> Self {
        Self {
            effect_id,
            restored: false,
            note: reason.into(),
        }
    }
}
