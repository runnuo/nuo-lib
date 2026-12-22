use serde::{Deserialize, Serialize};

use crate::is_false;
use crate::node::UiNode;

/// Semantic color/emphasis tone interpreted by each client's theme.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UiTone {
    #[default]
    Default,
    Muted,
    Accent,
    Success,
    Warning,
    Danger,
}

pub(crate) fn is_default_tone(tone: &UiTone) -> bool {
    *tone == UiTone::Default
}

/// One key/value metadata entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiKeyValue {
    pub key: String,
    pub value: String,
    #[serde(default, skip_serializing_if = "is_default_tone")]
    pub tone: UiTone,
    #[serde(default, skip_serializing_if = "is_false")]
    pub mono: bool,
}

impl UiKeyValue {
    pub fn new(key: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            value: value.into(),
            tone: UiTone::Default,
            mono: false,
        }
    }

    #[must_use]
    pub fn with_tone(mut self, tone: UiTone) -> Self {
        self.tone = tone;
        self
    }

    #[must_use]
    pub fn mono(mut self) -> Self {
        self.mono = true;
        self
    }
}

/// One interleaved line in a [`UiNode::Terminal`] view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiTerminalLine {
    pub stream: ShellStream,
    pub text: String,
}

/// Safe, client-interpreted interaction intent attached to a view element.
///
/// Plugins never execute code in the client; they declare an intent that each
/// client (CLI or Desktop) interprets natively according to its capabilities.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum UiIntent {
    /// Open an external HTTP/HTTPS URL.
    OpenUrl { url: String },
    /// Open or focus a workspace file at an optional 1-based line number.
    OpenFile {
        path: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        line: Option<usize>,
    },
    /// Copy a text payload to the clipboard.
    Copy { text: String },
}

/// One entry in a [`UiNode::List`] view (matches, search hits, checklists, files).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiListItem {
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub badge: Option<String>,
    #[serde(default, skip_serializing_if = "is_default_tone")]
    pub tone: UiTone,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checked: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intent: Option<UiIntent>,
}

impl UiListItem {
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            detail: None,
            badge: None,
            tone: UiTone::Default,
            checked: None,
            intent: None,
        }
    }

    #[must_use]
    pub fn with_detail(mut self, detail: impl Into<String>) -> Self {
        let text = detail.into();
        if !text.is_empty() {
            self.detail = Some(text);
        }
        self
    }

    #[must_use]
    pub fn with_badge(mut self, badge: impl Into<String>) -> Self {
        let text = badge.into();
        if !text.is_empty() {
            self.badge = Some(text);
        }
        self
    }

    #[must_use]
    pub fn with_tone(mut self, tone: UiTone) -> Self {
        self.tone = tone;
        self
    }

    #[must_use]
    pub fn with_checked(mut self, checked: bool) -> Self {
        self.checked = Some(checked);
        self
    }

    #[must_use]
    pub fn with_intent(mut self, intent: UiIntent) -> Self {
        self.intent = Some(intent);
        self
    }
}

/// One node in a [`UiNode::Tree`] view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiTreeNode {
    pub id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(default, skip_serializing_if = "is_default_tone")]
    pub tone: UiTone,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<UiTreeNode>,
}

impl UiTreeNode {
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            detail: None,
            tone: UiTone::Default,
            children: Vec::new(),
        }
    }

    #[must_use]
    pub fn with_detail(mut self, detail: impl Into<String>) -> Self {
        let text = detail.into();
        if !text.is_empty() {
            self.detail = Some(text);
        }
        self
    }

    #[must_use]
    pub fn with_children(mut self, children: Vec<UiTreeNode>) -> Self {
        self.children = children;
        self
    }
}

/// One tab inside [`UiNode::Tabs`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiTab {
    pub id: String,
    pub title: String,
    pub content: UiNode,
}

/// Why a shell step stopped. Drives the themed termination footer (L6) so the
/// user and the model can tell *why* a command ended — not just that it did.
/// A healthy `Exited` run is silent; every other variant renders a coloured
/// marker. Back-compat: restored sessions without this field deserialize as
/// [`ShellTermination::Exited`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ShellTermination {
    /// The child exited on its own (with whatever `exit` code). The normal
    /// case; the footer reads only `exit N` when non-zero.
    #[default]
    Exited,
    /// No output for longer than the idle budget — the child was almost
    /// certainly blocked waiting for stdin (a prompt the agent cannot answer).
    /// Rendered as a `warn()`-coloured footer with a non-interactive remedy
    /// hint. The process was terminated by the harness.
    IdleBlocked,
    /// The interactive classifier matched the command (sudo/gpg/passwd/…) and
    /// the operator declined to supply input (or none was reachable). The
    /// command was *not* executed. Rendered as a `warn()`-coloured footer
    /// with the suggested non-interactive flags.
    InteractiveBlocked,
    /// A supervised command reached an input wait, the operator was asked, and
    /// no answer was supplied (declined, or no reachable channel); the process
    /// was terminated by the harness. Distinct from [`InteractiveBlocked`](Self::InteractiveBlocked)
    /// (refused *before* spawn, by the classifier) — this is a wait the
    /// examiner detected *at runtime*. Rendered with a remedy hint.
    InputUnanswered,
    /// The sync budget expired while the child was still alive and producing
    /// output (detach-on-budget): the process was *not* terminated — it
    /// was adopted by the background-job fabric, results arrive via job
    /// notification. `exit` is `None`; the job id rides the output payload.
    Detached,
    /// The wall-clock timeout ceiling was reached (the command was producing
    /// output but running too long). The process was terminated by the harness.
    Timeout,
    /// The tool execution was cancelled by an operator interrupt. The process
    /// was terminated by the harness.
    Cancelled,
    /// The foreground command produced unbounded continuous streaming output
    /// reaching the StreamGuard budget without self-terminating.
    /// The process was terminated by the harness and an instantaneous snapshot was preserved.
    StreamGuard,
}

/// Which pipe a captured shell line came from. Lets the renderer colour
/// stderr distinctly while still emitting lines in their true arrival order
/// (interleaved), instead of the all-stdout-then-all-stderr split that lost
/// timing for tools like `cargo`/`git`/`npm`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ShellStream {
    /// Standard output.
    Out,
    /// Standard error.
    Err,
}

/// Kind of file change in a [`UiNode::Diff`] view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PatchOp {
    /// A new file was created (`old` is empty).
    Create,
    /// An existing file was edited.
    Edit,
    /// A file was deleted (`new` is empty).
    Delete,
}
