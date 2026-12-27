//! Versioned declarations shared by the installer and both clients.
//! An action is a reference to a closed host operation, never executable text.
use nuo_ui_view::UiNode;
pub use nuo_ui_view::UiView;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct BundleManifest {
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub inputs: super::inputs::Inputs,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<crate::extension_contract::MemberOrigin>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub agent_bindings: std::collections::BTreeMap<String, String>,
    #[serde(flatten)]
    pub metadata: crate::extension::ExtensionDetails,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub schema_version: u32,
    pub id: String,
    pub name: String,
    pub version: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    #[serde(rename = "role_templates", alias = "agent_templates")]
    pub agent_templates: Vec<String>,
    #[serde(default)]
    pub preset: bool,
    pub orchestration: Orchestration,
    pub actions: Vec<ActionSpec>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Orchestration {
    pub abi: u32,
    pub state_version: u32,
    #[serde(rename = "roles", alias = "agents")]
    pub agents: Vec<String>,
    #[serde(default, skip_serializing_if = "Strategy::is_wasm")]
    pub strategy: Strategy,
    #[serde(default)]
    pub change_keys: bool,
    #[serde(default)]
    pub receipt_diagnostics: bool,
}

/// Host implementations share the guest's bounded event/action contract.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Strategy {
    #[default]
    Wasm,
    Pipeline,
    Parallel,
}
impl Strategy {
    pub fn is_wasm(&self) -> bool {
        *self == Self::Wasm
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ActionSpec {
    pub id: String,
    pub title: String,
    pub operation: Operation,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Operation {
    Status,
    Report,
    Trigger,
}

impl BundleManifest {
    pub fn validate(&self) -> Result<(), String> {
        self.metadata.validate()?;
        super::inputs::validate(&self.inputs, self.preset)?;
        let id = |v: &str| v.len() <= 48 && crate::is_valid_agent_definition_id(v);
        let label = |v: &str| {
            !v.is_empty() && v.len() <= 96 && v.trim() == v && !v.chars().any(char::is_control)
        };
        let o = &self.orchestration;
        if self
            .origin
            .as_ref()
            .is_some_and(|origin| !origin.valid() || origin.member != self.id)
            || self.agent_bindings.iter().any(|(key, target)| {
                !o.agents.contains(key) || !id(target) || o.agents.contains(target)
            })
            || self
                .agent_bindings
                .values()
                .collect::<std::collections::BTreeSet<_>>()
                .len()
                != self.agent_bindings.len()
            || self.schema_version != 1
            || !id(&self.id)
            || !label(&self.name)
            || self.version.is_empty()
            || self.version.len() > 64
            || !self
                .version
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".-+".contains(&b))
            || !matches!(o.abi, 2..=4)
            || (!o.strategy.is_wasm() && (o.abi != 2 || o.change_keys || o.receipt_diagnostics))
            || o.state_version == 0
            || !(1..=8).contains(&o.agents.len())
            || o.agents
                .iter()
                .enumerate()
                .any(|(i, r)| !id(r) || o.agents[..i].contains(r))
            || self
                .agent_templates
                .iter()
                .enumerate()
                .any(|(i, r)| !o.agents.contains(r) || self.agent_templates[..i].contains(r))
            || !(1..=16).contains(&self.actions.len())
            || self.actions.iter().enumerate().any(|(i, a)| {
                !id(&a.id) || !label(&a.title) || self.actions[..i].iter().any(|b| a.id == b.id)
            })
        {
            return Err(
                "invalid plugin package identity, orchestration or action declaration".into(),
            );
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Revision {
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub input_defaults: super::inputs::Values,
    #[serde(flatten)]
    pub contract: crate::extension_contract::ExtensionContract,
    pub manifest: BundleManifest,
    pub digest: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Binding {
    /// Local owner snapshot. Older servers and shared catalogs omit it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime: Option<super::runtime::WorkflowRuntime>,
    pub schedule: String,
    pub revision: Revision,
    pub can_trigger: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Invocation {
    pub schedule: String,
    pub digest: String,
    pub action: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event_id: Option<String>,
}

impl Binding {
    pub fn available(&self) -> impl Iterator<Item = &ActionSpec> {
        self.revision
            .manifest
            .actions
            .iter()
            .filter(|a| a.operation != Operation::Trigger || self.can_trigger)
    }

    pub fn invocation(&self, action: &ActionSpec, event_id: Option<String>) -> Invocation {
        Invocation {
            schedule: self.schedule.clone(),
            digest: self.revision.digest.clone(),
            action: action.id.clone(),
            event_id,
        }
    }
}

pub fn text_view(text: String) -> UiView {
    UiView::new(
        UiNode::Text {
            id: "result".into(),
            content: text.clone(),
            tone: Default::default(),
            mono: true,
        },
        text,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_wasm_can_opt_into_structured_tool_receipts() {
        let mut manifest: BundleManifest = serde_json::from_value(serde_json::json!({
            "schema_version":1,"id":"demo","name":"Demo","version":"1.0.0",
            "orchestration":{"abi":4,"agents":["explore"],"state_version":1},
            "actions":[{"id":"show","title":"Details","operation":"status"}]
        }))
        .unwrap();
        for abi in 1..=5 {
            manifest.orchestration.abi = abi;
            for strategy in [Strategy::Wasm, Strategy::Parallel, Strategy::Pipeline] {
                manifest.orchestration.strategy = strategy;
                assert_eq!(
                    manifest.validate().is_ok(),
                    abi == 2 || (strategy.is_wasm() && matches!(abi, 3 | 4))
                );
            }
        }
    }

    #[test]
    fn rejects_ambiguous_or_executable_commands() {
        let mut v = serde_json::json!({"schema_version":1,"id":"demo","name":"Demo","version":"1.0.0",
          "orchestration":{"abi":2,"roles":["reviewer"],"state_version":1},
          "actions":[{"id":"show","title":"Details","operation":"status"}]});
        let valid = |v: &serde_json::Value| {
            serde_json::from_value::<BundleManifest>(v.clone()).is_ok_and(|m| m.validate().is_ok())
        };
        assert!(valid(&v)); // Legacy revision without a description.
        v["description"] = "Inspect a run".into();
        v["authors"] = serde_json::json!(["Ada"]);
        assert!(valid(&v));
        v["trusted"] = true.into();
        assert!(!valid(&v));
        v.as_object_mut().unwrap().remove("trusted");
        let first = v["actions"][0].clone();
        v["actions"].as_array_mut().unwrap().push(first);
        assert!(!valid(&v));
        v["actions"][1]["id"] = "more".into();
        v["actions"][1]["operation"] = "shell".into();
        assert!(!valid(&v));
    }
}
