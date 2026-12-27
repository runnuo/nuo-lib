//! Workspace-scoped editing of a WebAssembly addition function with inline tests.
mod change;
mod verify;

use change::Outcome;
use nuo_tool_sdk::{RiskProfile, Tool, ToolContext, ToolError, ToolOutput, plugin_runtime};
use serde_json::{Value, json};
use std::sync::Arc;

#[derive(Clone, Copy)]
enum Wat {
    Read,
    Edit,
}

impl Wat {
    fn descriptor(self) -> Value {
        let operation = match self {
            Self::Read => "read",
            Self::Edit => "readwrite",
        };
        json!({
            "name":self.name(), "description":self.description(),
            "parameters_schema":self.parameters_schema(), "risk_profile":self.risk_profile(),
            "effect_class":self.effect_class(), "exposure":self.exposure(), "scopes":self.scopes(),
            "scope_rule":{"kind":"path_arg","key":"path","operation":operation,"scope_gated":true},
            "path_bound":true
        })
    }

    fn run(self, ctx: &ToolContext, args: Value) -> Result<ToolOutput, String> {
        let field = |key: &str| args[key].as_str().ok_or_else(|| format!("invalid {key}"));
        let root = ctx.workspace_root().ok_or("no bound workspace")?;
        let path = change::target(root, field("path")?)?;
        match self {
            Self::Read => {
                let source = change::read(&path)?;
                let data = json!({"sha256":change::digest(&source),"source":source});
                Ok(ToolOutput::structured(data.to_string(), data))
            }
            Self::Edit => match change::apply(
                &path,
                field("expected_sha256")?,
                field("old")?,
                field("new")?,
                verify::verify,
            )? {
                Outcome::Applied(hash) => Ok(ToolOutput::structured(
                    format!("add tests passed, edit applied. SHA-256 {hash}"),
                    json!({"status":"applied","sha256":hash}),
                )),
                Outcome::RolledBack(reason) => Ok(ToolOutput::Structured {
                    content: format!("add tests failed, original restored. {reason}"),
                    value: json!({"status":"rolled_back","reason":reason}),
                    failed: true,
                }),
            },
        }
    }
}

#[async_trait::async_trait]
impl Tool for Wat {
    fn name(&self) -> &str {
        match self {
            Self::Read => "read_wat",
            Self::Edit => "checked_edit",
        }
    }

    fn description(&self) -> &str {
        match self {
            Self::Read => "Read an existing workspace-root .wat source and its SHA-256 version.",
            Self::Edit => {
                "Replace one unique substring in a versioned .wat file. Run add(i32,i32) tests and restore on failure unless the file changed."
            }
        }
    }

    fn risk_profile(&self) -> RiskProfile {
        match self {
            Self::Read => RiskProfile::ReadOnly,
            Self::Edit => RiskProfile::IdempotentMutation,
        }
    }

    fn parameters_schema(&self) -> Value {
        let path = json!({"type":"string","minLength":1,"maxLength":1024});
        match self {
            Self::Read => json!({"type":"object","properties":{"path":path},
                "required":["path"],"additionalProperties":false}),
            Self::Edit => json!({"type":"object","properties":{
                "path":path,
                "expected_sha256":{"type":"string","pattern":"^[0-9a-f]{64}$"},
                "old":{"type":"string","minLength":1,"maxLength":verify::MAX_SOURCE_BYTES},
                "new":{"type":"string","maxLength":verify::MAX_SOURCE_BYTES}},
                "required":["path","expected_sha256","old","new"],"additionalProperties":false}),
        }
    }

    async fn execute(&self, ctx: &ToolContext, args: Value) -> Result<ToolOutput, ToolError> {
        self.run(ctx, args)
            .map_err(|e| ToolError::execution(self.name(), e))
    }
}

fn main() -> std::io::Result<()> {
    let descriptors = json!([Wat::Read.descriptor(), Wat::Edit.descriptor()]);
    plugin_runtime::run(&descriptors.to_string(), |_, _, _| {
        Ok(vec![Arc::new(Wat::Read), Arc::new(Wat::Edit)])
    })
}
