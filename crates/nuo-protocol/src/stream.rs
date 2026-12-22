//! Tool invocation I/O vocabulary: streaming chunks, input-execution contracts,
//! and shell termination/line types ( `[INV-TOOL-11]`).
//!
//! These are pure data types with no dependency on any higher layer, so they
//! live in the tool leaf where every capability crate can reach them. A tool
//! streams progress through the [`ToolStream`] sink in its `ToolContext`; the
//! input-execution contract ([`InputContract`]) tells the command tool how a
//! child's stdin/terminal is provisioned; and [`ShellTermination`] /
//! [`ShellLine`] carry *why* and *how* a shell step ended.
use serde::{Deserialize, Serialize};

pub use nuo_ui_view::{ShellStream, ShellTermination};

/// An incremental chunk streamed by a long-running tool before its final
/// output lands. Lets the UI render partial output (e.g. a bash command's
/// stdout as it arrives) instead of freezing on a spinner until the process
/// exits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
// The Web app has always called this `ToolStreamFrame` (`ToolStream` is the
// event variant that carries it); keep the established TS name.
pub enum ToolStream {
    /// Bytes appended to the running stdout buffer.
    Stdout(String),
    /// Bytes appended to the running stderr buffer.
    Stderr(String),
    /// A structured progress tick from a long-running tool (MCP
    /// `notifications/progress`, a background indexer, …). Ephemeral: it is
    /// rendered while the call runs and never enters the durable transcript.
    Progress(ToolProgress),
}

/// One progress tick for a running tool.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolProgress {
    /// Human-readable status (may be empty when the server only reports counts).
    pub message: String,
    /// Completed work units, when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current: Option<u64>,
    /// Total work units, when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total: Option<u64>,
}

impl ToolProgress {
    pub fn new(message: impl Into<String>, current: Option<u64>, total: Option<u64>) -> Self {
        Self {
            message: message.into(),
            current,
            total,
        }
    }

    /// One display line. The TUI and headless surfaces share this composition so
    /// a progress tick reads the same everywhere.
    pub fn render(&self) -> String {
        match (self.current, self.total) {
            (Some(current), Some(total)) if total > 0 => {
                let percent = (current.saturating_mul(100) / total).min(100);
                if self.message.is_empty() {
                    format!("{current}/{total} ({percent}%)")
                } else {
                    format!("{} — {current}/{total} ({percent}%)", self.message)
                }
            }
            (Some(current), _) if self.message.is_empty() => format!("{current}"),
            (_, Some(total)) if self.message.is_empty() => format!("/{total}"),
            _ => self.message.clone(),
        }
    }
}

/// How a child process's input channels are provisioned for one invocation.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum InputContract {
    /// Immediate-EOF stdin (`/dev/null`), no controlling terminal, no runtime
    /// supervision. The default hard floor.
    #[default]
    Sealed,
    /// Harness-held stdin pipe prefilled with `data` (a declared source), then
    /// closed so the child reads the bytes followed by EOF. No terminal.
    Prefilled { data: String },
    /// Held-open stdin pipe, a child-owned controlling terminal (`/dev/tty`),
    /// and runtime examination. `expectation` is the pre-spawn classifier's
    /// advisory hint, used to seed the first prompt and to mask secrets; the
    /// examiner is the source of truth for *whether* input is awaited.
    Supervised {
        expectation: Option<InputExpectation>,
    },
}

/// The pre-spawn classifier's advisory guess about what an interactive command
/// will ask for. Advisory only: correctness rests on the runtime examiner,
/// which reports the command's *actual* wait state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InputExpectation {
    /// Human-facing instruction shown in the operator input panel.
    pub prompt: String,
    /// Mask the operator's typing (passwords / passphrases).
    pub secret: bool,
}

/// A runtime request for one line of operator input for a supervised command.
/// Runtime-only (never crosses the wire as such); the agent layer translates
/// it into a stdin-request event.
///
/// The channel the answer goes to is not named here: in the supervised model
/// the child's stdin *is* its controlling terminal, so there is exactly one
/// channel and the platform seam owns it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InputPrompt {
    /// The command awaiting input, shown for context.
    pub command: String,
    /// Human-facing instruction (the classifier's expectation, or a description
    /// of the detected wait state).
    pub prompt: String,
    /// Mask the operator's typing.
    pub secret: bool,
}

/// One captured line of shell output with its source stream tagged. The TUI
/// renders a shell output's `lines` verbatim in order (the source tag only
/// picks the colour), which preserves stdout/stderr interleaving. The
/// model-facing text path keeps using the flat `stdout`/`stderr` fields, so the
/// two audiences stay decoupled.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShellLine {
    pub stream: ShellStream,
    pub text: String,
}

/// Runtime input supervisor for a supervised command invocation. Implemented
/// by the agent layer (which owns the human-input channel) and handed to the
/// command tool through the tool context. Kept as a trait so the tool leaf
/// stays free of agent/async-runtime coupling.
#[async_trait::async_trait]
pub trait InputHandler: Send + Sync {
    /// Resolve one runtime input prompt. `Ok(Some(line))` — the operator's
    /// answer, written into the reported channel. `Ok(None)` — no answer
    /// (declined, or no reachable human channel); the caller kills the child
    /// with [`ShellTermination::InputUnanswered`].
    async fn resolve(&self, prompt: InputPrompt) -> Option<String>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_contract_defaults_to_sealed() {
        assert_eq!(InputContract::default(), InputContract::Sealed);
    }

    #[test]
    fn shell_termination_defaults_to_exited() {
        assert_eq!(ShellTermination::default(), ShellTermination::Exited);
    }

    #[test]
    fn tool_stream_round_trips() {
        let s = ToolStream::Stdout("hello".into());
        let json = serde_json::to_string(&s).unwrap();
        assert_eq!(serde_json::from_str::<ToolStream>(&json).unwrap(), s);
    }
}
