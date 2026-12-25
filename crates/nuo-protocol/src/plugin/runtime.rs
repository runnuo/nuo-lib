//! Bounded owner diagnostics. Fields describe a schedule across compatible
//! upgrades. No guest text, session identity or input belongs in this view.
use jiff::Timestamp;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkflowState {
    Running,
    Archived,
    Conflict,
    Paused,
    Blocked,
    Finished,
    Watching,
    Waiting,
    Pending,
    Unavailable,
}

impl WorkflowState {
    pub fn label(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Archived => "archived",
            Self::Conflict => "conflict",
            Self::Paused => "paused",
            Self::Blocked => "blocked",
            Self::Finished => "finished",
            Self::Watching => "watching",
            Self::Waiting => "waiting",
            Self::Pending => "pending",
            Self::Unavailable => "unavailable",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkflowOutcome {
    Succeeded,
    Failed,
    TimedOut,
    Cancelled,
    Interrupted,
}

impl WorkflowOutcome {
    fn label(self) -> &'static str {
        match self {
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
            Self::TimedOut => "timed out",
            Self::Cancelled => "cancelled",
            Self::Interrupted => "interrupted",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReadResult {
    Confirmed,
    NotCalled,
    Truncated,
    InvalidArticle,
    InvalidSequence,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskSample {
    pub cycle: u64,
    pub task: u64,
    pub outcome: Option<WorkflowOutcome>,
    pub elapsed_ms: Option<u64>,
    pub read_status: Option<ReadResult>,
    pub missing_price: bool,
    pub incomplete: bool,
    pub tokens: u64,
    pub cost_nano_usd: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct WorkflowUsage {
    pub tasks: u64,
    pub requests: u64,
    pub tokens: u64,
    pub cost_nano_usd: u64,
    pub incomplete: bool,
    pub recent_tasks: Vec<TaskSample>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkflowRuntime {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub readiness: Option<super::readiness::WorkflowReadiness>,
    pub state: WorkflowState,
    pub attempts: u64,
    pub max_runs: Option<u32>,
    pub active_since: Option<Timestamp>,
    pub last_outcome: Option<WorkflowOutcome>,
    pub last_finished: Option<Timestamp>,
    /// Earliest time allowed by the timer, cooldown and failure policy.
    /// Watching plans still need an event.
    pub eligible_at: Option<Timestamp>,
    pub backoff_until: Option<Timestamp>,
    /// Only populated for a dedicated or shared signal topic.
    pub signal_pending: Option<bool>,
    pub max_cost_nano_usd: Option<u64>,
    pub usage: WorkflowUsage,
}

fn usd(nano: u64) -> String {
    let whole = nano / 1_000_000_000;
    let fraction = nano % 1_000_000_000;
    let value = format!("USD {whole}.{fraction:09}");
    value.trim_end_matches('0').trim_end_matches('.').to_owned()
}

impl WorkflowRuntime {
    pub fn summary(&self) -> String {
        let mut line = self.state.label().to_owned();
        if matches!(
            self.state,
            WorkflowState::Conflict | WorkflowState::Unavailable
        ) {
            return line;
        }
        line.push_str(&format!(" · {} attempts", self.attempts));
        if let Some(max) = self.max_runs {
            line.push_str(&format!(" of {max}"))
        }
        if let Some(last) = self.last_outcome {
            line.push_str(&format!(" · last run {}", last.label()))
        }
        if self.backoff_until.is_some() {
            line.push_str(" · backing off")
        }
        if self.signal_pending == Some(true) {
            line.push_str(" · signal pending")
        }
        if self.readiness.as_ref().is_some_and(|r| r.needs_attention()) {
            line.push_str(" · check prerequisites");
        }
        line
    }

    /// Plain text fallback shared by the terminal and the desktop drawer.
    pub fn details(&self) -> Vec<String> {
        use WorkflowState::*;
        let mut lines = Vec::new();
        match self.state {
            Conflict => return vec![
                "Schedule identity changed. Restore the original settings or use a new schedule ID.".into()
            ],
            Unavailable => return vec![
                "Cannot read schedule state. Check the server ledger and signal files.".into()
            ],
            Blocked => lines.push("Check the spawn grants and upstream schedules.".into()),
            Paused => lines.push("Enable the schedule in the server configuration to resume.".into()),
            _ => {}
        }
        if let Some(check) = &self.readiness {
            lines.extend(check.details());
        }
        if let Some(t) = self.active_since {
            lines.push(format!("Started {t}"))
        }
        if let Some(t) = self.last_finished {
            lines.push(format!("Last finished {t}"))
        }
        if let Some(t) = self.backoff_until {
            lines.push(format!("Failure backoff until {t}"))
        }
        if let Some(t) = self.eligible_at {
            lines.push(if self.state == Watching {
                format!("Events eligible from {t}")
            } else {
                format!("Next due {t}")
            });
        }
        match self.last_outcome {
            Some(WorkflowOutcome::TimedOut) => lines.push(
                "Check provider latency, task timeouts and cycle deadlines.".into()
            ),
            Some(WorkflowOutcome::Interrupted) => lines.push(
                "Check partial usage before requesting new work. Interrupted tasks are never replayed.".into()
            ),
            Some(WorkflowOutcome::Failed) => lines.push(
                "Check the latest report and task results before requesting new work.".into()
            ),
            _ => {}
        }
        let u = &self.usage;
        let cost = if u.incomplete {
            format!("cost incomplete ({} recorded)", usd(u.cost_nano_usd))
        } else {
            usd(u.cost_nano_usd)
        };
        lines.push(format!(
            "Schedule total · {} tasks · {} requests · {} tokens · {cost}",
            u.tasks, u.requests, u.tokens
        ));
        if let Some(cap) = self.max_cost_nano_usd {
            if u.incomplete && self.readiness.is_none() {
                lines.push(
                    "Incomplete accounting blocks further budgeted tasks. Check provider pricing."
                        .into(),
                )
            } else if !u.incomplete && u.cost_nano_usd >= cap && self.readiness.is_none() {
                lines.push(
                    "Schedule cost limit reached. Review the budget before requesting new work."
                        .into(),
                )
            } else if !u.incomplete && u.cost_nano_usd < cap {
                lines.push(format!("{} remaining", usd(cap - u.cost_nano_usd)))
            }
        }
        for task in &u.recent_tasks {
            let mut line = format!(
                "Run {} · task {} · {}",
                task.cycle,
                task.task,
                task.outcome.map_or("unsettled", WorkflowOutcome::label)
            );
            if let Some(ms) = task.elapsed_ms {
                line.push_str(&format!(" · {ms} ms"))
            }
            if let Some(read) = task.read_status {
                line.push_str(match read {
                    ReadResult::Confirmed => " · read confirmed",
                    ReadResult::NotCalled => " · read skipped",
                    ReadResult::Truncated => " · read truncated",
                    ReadResult::InvalidArticle => " · invalid article",
                    ReadResult::InvalidSequence => " · invalid read sequence",
                });
            }
            if !task.incomplete {
                line.push_str(&format!(
                    " · {} tokens · {}",
                    task.tokens,
                    usd(task.cost_nano_usd)
                ));
            }
            if task.missing_price {
                line.push_str(" · missing provider price")
            } else if task.incomplete {
                line.push_str(" · usage incomplete")
            }
            lines.push(line);
        }
        lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn decimal_cost_preserves_small_charges_without_rounding() {
        assert_eq!(usd(0), "USD 0");
        assert_eq!(usd(1), "USD 0.000000001");
        assert_eq!(usd(12_300_000_000), "USD 12.3");
        assert_eq!(usd(u64::MAX), "USD 18446744073.709551615");
    }
}
