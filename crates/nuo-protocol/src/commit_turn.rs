//! Pure turn-commit payload shared between `nuo-agent` and host session stores.

use crate::{Message, RequestUsageRecord, RetryPoint, RoundInterrupt, RoundSummary};

/// Atomic delta emitted by a completed or interrupted ReAct turn.
#[derive(Debug, Clone)]
pub struct CommitTurn<'a> {
    /// Strictly the newly produced messages to append to the durable transcript.
    pub appended: &'a [Message],
    pub round_counter: Option<u64>,
    pub usage_records: &'a [RequestUsageRecord],
    pub retry_point: Option<Option<RetryPoint>>,
    pub round_interrupt: Option<RoundInterrupt>,
    /// Authoritative completion summary for a naturally completed round.
    pub round_summary: Option<RoundSummary>,
    /// Idempotency identity. `None` mints a fresh identity for this commit.
    pub operation_id: Option<String>,
    /// Optional revision precondition for optimistic concurrency control.
    pub expected_revision: Option<u64>,
}

impl<'a> CommitTurn<'a> {
    pub fn new(appended: &'a [Message]) -> Self {
        Self {
            appended,
            round_counter: None,
            usage_records: &[],
            retry_point: None,
            round_interrupt: None,
            round_summary: None,
            operation_id: None,
            expected_revision: None,
        }
    }
}
