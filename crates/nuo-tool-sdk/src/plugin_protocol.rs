//! Wire contract for out-of-process stdio Tool Plugins (`nuo-tool-host-v2`).
//!
//! Both `nuo-server` (host) and external Tool Plugin binaries (`nuo-ext-*`) share
//! these newline-delimited JSON frame definitions so tool execution, streaming,
//! pure previews, permission submissions, cancellation, and VFS resolution stay
//! strongly typed with zero schema drift.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Opt in to receiving a visible prompt as a local, read-only retrieval query.
/// The host sends this through Execute and consumes Structured.value as a
/// ranked array of RetrievalPassage. No additional stdio operation is needed.
pub const LOCAL_RETRIEVAL_V1: &str = "retrieval.local.v1";

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RetrievalQuery {
    pub query: String,
    pub limit: Option<usize>,
}

impl RetrievalQuery {
    pub fn valid(&self) -> bool {
        !self.query.trim().is_empty()
            && self.query.len() <= 16384
            && self.limit.is_none_or(|n| (1..=20).contains(&n))
    }
}

pub use nuo_protocol::knowledge::{
    RetrievalPassage,
    artifact::{ArtifactPage, ArtifactRef},
};

/// Declarative per-call resource rule for a plugin tool's arguments.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ToolScopeRule {
    /// The tool declares no file or command target.
    #[default]
    None,
    /// Read/write/search a path-valued argument.
    PathArg {
        key: String,
        operation: crate::access::ToolFileAccessOperation,
        #[serde(default)]
        recursive: bool,
        #[serde(default)]
        scope_gated: bool,
    },
    /// Execute a shell-like command string-valued argument.
    CommandArg { key: String },
}

/// Declarative readiness rule evaluated by the host against runtime config.
///
/// The default representation is kept on purpose: `always` is the plain string
/// every package built before configuration schemas existed already declares,
/// so adding the configuration-driven rule does not invalidate them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ToolAvailabilityRule {
    /// Always available while the package is admitted.
    #[default]
    Always,
    /// Available when every required, currently visible field of the named
    /// configuration group holds a usable value.
    ConfigReady { group: String },
}

/// Declarative timeout rule evaluated by the host.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ToolTimeoutRule {
    /// Use `timeout_ms` as a fixed wall-clock budget.
    #[default]
    Fixed,
    /// Derive the call budget from a bounded `number` config field (seconds)
    /// plus a fixed grace. Falls back to `timeout_ms` when the field is absent
    /// or holds no number.
    ConfigTimeout {
        field: String,
        #[serde(default)]
        grace_ms: u64,
    },
}

/// Policy metadata returned by a stdio Tool Plugin's Initialize handshake.
///
/// The host builds a `Tool`-compatible adapter directly from this descriptor, so
/// policy decisions do not require the host to link any concrete tool crate.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolDescriptor {
    pub name: String,
    #[serde(default)]
    pub aliases: Vec<String>,
    pub description: String,
    pub parameters_schema: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_schema: Option<Value>,
    #[serde(default)]
    pub variant: String,
    pub risk_profile: crate::RiskProfile,
    pub effect_class: crate::EffectClass,
    pub exposure: crate::ToolExposure,
    #[serde(default)]
    pub scopes: Vec<crate::ToolScope>,
    #[serde(default)]
    pub capability_tags: Vec<String>,
    #[serde(default)]
    pub scope_rule: ToolScopeRule,
    #[serde(default)]
    pub path_bound: bool,
    #[serde(default)]
    pub requires_user: bool,
    #[serde(default)]
    pub requires_vision: bool,
    #[serde(default)]
    pub spawns_subagent: bool,
    #[serde(default)]
    pub affects_control_flow: bool,
    #[serde(default)]
    pub supports_preview: bool,
    #[serde(default, alias = "supports_cooperative_cancel")]
    pub supports_cancel: bool,
    #[serde(default)]
    pub speculative_safe: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<u64>,
    #[serde(default)]
    pub availability: ToolAvailabilityRule,
    #[serde(default)]
    pub timeout_rule: ToolTimeoutRule,
    /// Declarative client presentation metadata (summary template, category,
    /// default expansion). Forwarded to clients in `ThreadSnapshot::tool_display`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub presentation: Option<nuo_ui_view::ToolDisplaySpec>,
    #[serde(flatten)]
    pub extensions: std::collections::BTreeMap<String, Value>,
}

/// The package permission ceiling shared by offline validation and live mounts.
pub fn allows_delegated_read_permissions(permissions: &Value) -> bool {
    let Some(fields) = permissions.as_object() else {
        return false;
    };
    // New permission kinds need an explicit delegation decision.
    permissions["confined"] == true
        && fields.iter().all(|(key, value)| match key.as_str() {
            "confined" | "fs_read" | "network" | "config" => value.is_boolean(),
            "exec" | "fs_write" => value == false,
            _ => false,
        })
}

impl ToolDescriptor {
    /// Check the inspected package's permissions separately from the runtime
    /// risk and effect checks. No descriptor can override package rights.
    pub fn allows_delegated_read(&self, permissions: &Value) -> bool {
        use crate::{ToolFileAccessOperation as Operation, ToolScope};
        allows_delegated_read_permissions(permissions)
            && !self
                .scopes
                .iter()
                .any(|scope| matches!(scope, ToolScope::Execution | ToolScope::Collaboration))
            && matches!(
                self.scope_rule,
                ToolScopeRule::None
                    | ToolScopeRule::PathArg {
                        operation: Operation::Read | Operation::Search,
                        ..
                    }
            )
    }

    pub fn accesses(&self, arguments: &Value) -> crate::ToolAccesses {
        match &self.scope_rule {
            ToolScopeRule::None => crate::ToolAccesses::none(),
            ToolScopeRule::CommandArg { .. } => crate::ToolAccesses::all(),
            ToolScopeRule::PathArg {
                key,
                operation,
                recursive,
                ..
            } => {
                let path = arguments.get(key).and_then(Value::as_str).unwrap_or(".");
                crate::ToolAccesses::none().with_file(*operation, path, *recursive)
            }
        }
    }

    pub fn scope_target(&self, arguments: &Value) -> crate::ScopeTarget {
        match &self.scope_rule {
            ToolScopeRule::None => crate::ScopeTarget::Unspecified,
            ToolScopeRule::CommandArg { key } => arguments
                .get(key)
                .and_then(Value::as_str)
                .map(|command| crate::ScopeTarget::Command(command.to_string()))
                .unwrap_or(crate::ScopeTarget::Unspecified),
            ToolScopeRule::PathArg {
                key,
                scope_gated: true,
                ..
            } => arguments
                .get(key)
                .and_then(Value::as_str)
                .map(|path| crate::ScopeTarget::Path(std::path::PathBuf::from(path)))
                .unwrap_or(crate::ScopeTarget::Unspecified),
            ToolScopeRule::PathArg { .. } => crate::ScopeTarget::Unspecified,
        }
    }

    pub fn timeout(&self) -> Option<std::time::Duration> {
        self.timeout_ms.map(std::time::Duration::from_millis)
    }
}

use crate::hazard::ToolPermissionSubmission;
use crate::preview::PreviewResult;
use crate::stream::{InputContract, InputPrompt, ToolStream};
use crate::tool_output::ToolOutput;

/// Protocol version spoken by `nuo-tool-host-v2` stdio plugins.
pub const TOOL_HOST_PROTOCOL_VERSION: u32 = 2;

/// Per-call runtime metadata forwarded from `nuo-server` to a Tool Plugin.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolInvocationMeta {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(default)]
    pub workspace_roots: Vec<PathBuf>,
    #[serde(default = "default_confined")]
    pub confined: bool,
    /// Resolved configuration of this plugin (field id -> value, secrets
    /// included), forwarded only when the package manifest grants the
    /// `config` permission.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin_config: Option<Value>,
    /// Whether the host supports `ResolveVirtual` callbacks for `@vfs/...` handles.
    #[serde(default)]
    pub has_vfs_host: bool,
}

fn default_confined() -> bool {
    true
}

/// Top-level newline-delimited JSON frame exchanged over stdio.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ToolHostFrame {
    Request {
        id: u64,
        method: ToolHostRequest,
    },
    Response {
        id: u64,
        #[serde(flatten)]
        outcome: ToolHostOutcome,
    },
    Notification {
        method: ToolHostNotification,
    },
}

/// Outcome payload inside a [`ToolHostFrame::Response`].
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum ToolHostOutcome {
    Ok { result: ToolHostResponse },
    Err { error: ToolHostError },
}

/// Structured error returned across the Tool Plugin stdio boundary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolHostError {
    pub code: String,
    pub message: String,
    #[serde(default)]
    pub retryable: bool,
}

/// Request variants sent between host and plugin.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum ToolHostRequest {
    /// Host -> Plugin: negotiate version and collect tool descriptors.
    Initialize { protocol_version: u32 },
    /// Host -> Plugin: compute a pure pre-authorization diff preview.
    Preview {
        tool: String,
        arguments: Value,
        context: ToolInvocationMeta,
    },
    /// Host -> Plugin: build a tool-specific permission submission.
    PermissionSubmission {
        tool: String,
        arguments: Value,
        context: ToolInvocationMeta,
    },
    /// Host -> Plugin: execute a validated tool call.
    Execute {
        call_id: String,
        tool: String,
        arguments: Value,
        context: ToolInvocationMeta,
        #[serde(default)]
        input: InputContract,
    },
    /// Host -> Plugin: cooperatively cancel an in-flight call.
    Cancel { call_id: String },
    /// Plugin -> Host: resolve a `@vfs/...` virtual handle from host offstream storage.
    ResolveVirtual { call_id: String, path: String },
    /// Plugin -> Host: request one line of operator input for a supervised child.
    RequestInput {
        call_id: String,
        command: String,
        prompt: String,
        secret: bool,
    },
}

impl ToolHostRequest {
    /// Construct a [`ToolHostRequest::RequestInput`] from an [`InputPrompt`].
    pub fn from_input_prompt(call_id: impl Into<String>, prompt: InputPrompt) -> Self {
        Self::RequestInput {
            call_id: call_id.into(),
            command: prompt.command,
            prompt: prompt.prompt,
            secret: prompt.secret,
        }
    }
}

/// Response payloads matching [`ToolHostRequest`].
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum ToolHostResponse {
    Initialize {
        protocol_version: u32,
        tools: Vec<ToolDescriptor>,
    },
    Preview {
        preview: Option<PreviewResult>,
    },
    PermissionSubmission {
        submission: Option<ToolPermissionSubmission>,
    },
    Execute {
        output: ToolOutput,
    },
    Cancel {
        cancelled: bool,
    },
    ResolveVirtual {
        text: Option<String>,
    },
    RequestInput {
        reply: Option<String>,
    },
}

impl Default for ToolInvocationMeta {
    fn default() -> Self {
        Self {
            session_id: None,
            workspace_roots: vec![],
            confined: true,
            plugin_config: None,
            has_vfs_host: false,
        }
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum ToolHostNotification {
    Stream { call_id: String, stream: ToolStream },
}

#[cfg(test)]
mod delegation_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn delegation_checks_package_permissions_and_resource_claims() {
        let mut descriptor: ToolDescriptor = serde_json::from_value(json!({
            "name":"lookup", "description":"read", "parameters_schema":{},
            "risk_profile":"read_only", "effect_class":"none", "exposure":"direct"
        }))
        .unwrap();
        let permissions = json!({"confined":true,"fs_read":true});
        assert!(descriptor.allows_delegated_read(&permissions));
        assert!(descriptor.allows_delegated_read(&json!({
            "confined":true,"exec":false,"fs_write":false,"network":true,"config":true
        })));
        for invalid in [
            json!({}),
            json!({"confined":false}),
            json!({"confined":true,"exec":true}),
            json!({"confined":true,"fs_write":true}),
            json!({"confined":true,"fs_write":"false"}),
            json!({"confined":true,"network":"true"}),
            json!({"confined":true,"future_permission":true}),
        ] {
            assert!(!descriptor.allows_delegated_read(&invalid));
        }
        descriptor.scope_rule = ToolScopeRule::CommandArg { key: "cmd".into() };
        assert!(!descriptor.allows_delegated_read(&permissions));
        for operation in [
            crate::ToolFileAccessOperation::Write,
            crate::ToolFileAccessOperation::ReadWrite,
        ] {
            descriptor.scope_rule = ToolScopeRule::PathArg {
                key: "path".into(),
                operation,
                recursive: false,
                scope_gated: true,
            };
            assert!(!descriptor.allows_delegated_read(&permissions));
        }
        descriptor.scope_rule = ToolScopeRule::None;
        for scope in [crate::ToolScope::Execution, crate::ToolScope::Collaboration] {
            descriptor.scopes = vec![scope];
            assert!(!descriptor.allows_delegated_read(&permissions));
        }
    }
}
