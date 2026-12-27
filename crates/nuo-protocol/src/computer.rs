//! A bounded form for owner-approved operations. Coordinates refer to this
//! isolated character grid exclusively. No host input or file access is implied.
use crate::strict_payload::{empty_payload, object};
use serde::{Deserialize, Serialize};

pub const WIDTH: u16 = 72;
pub const HEIGHT: u16 = 16;

fn valid_id(id: &str) -> bool {
    id.len() <= 64 && crate::is_valid_provider_id(id)
}

// Each permitted byte occupies one cell, including ordinary spaces.
fn printable(value: &str, limit: usize) -> bool {
    value.len() <= limit && value.bytes().all(|b| (b' '..=b'~').contains(&b))
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ComputerModel {
    pub model: String,
}

impl ComputerModel {
    pub fn validate(&self) -> Result<(), String> {
        if !crate::provider_plugin::is_exact_model_id(&self.model) {
            return Err("computer requires an exact model identifier".into());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    content = "value",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum State {
    Text(String),
    Checkbox(bool),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Control {
    pub id: String,
    pub row: u16,
    pub label: String,
    #[serde(deserialize_with = "object")]
    pub state: State,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Surface {
    pub id: String,
    #[serde(deserialize_with = "controls")]
    pub controls: Vec<Control>,
}

fn controls<'de, D: serde::Deserializer<'de>>(de: D) -> Result<Vec<Control>, D::Error> {
    #[derive(Deserialize)]
    #[serde(transparent)]
    struct NamedControl(#[serde(deserialize_with = "object")] Control);
    let controls = Vec::<NamedControl>::deserialize(de)?;
    Ok(controls.into_iter().map(|c| c.0).collect())
}

fn validate_selection(
    selection: &[String],
    available: impl Fn(&str) -> bool,
) -> Result<(), String> {
    if selection.len() > usize::from(HEIGHT)
        || selection
            .iter()
            .enumerate()
            .any(|(i, id)| !available(id) || selection[..i].contains(id))
    {
        return Err("computer selections must name distinct permitted controls".into());
    }
    Ok(())
}

impl Surface {
    pub fn validate(&self) -> Result<(), String> {
        if !valid_id(&self.id) || !(1..=usize::from(HEIGHT)).contains(&self.controls.len()) {
            return Err("expected a named surface with one to sixteen controls".into());
        }
        for (index, control) in self.controls.iter().enumerate() {
            if !valid_id(&control.id)
                || control.row >= HEIGHT
                || self.controls[..index]
                    .iter()
                    .any(|other| other.row == control.row || other.id == control.id)
            {
                return Err("computer controls require unique IDs and rows in range".into());
            }
            if control.label.trim().is_empty()
                || !printable(&control.label, 24)
                || matches!(&control.state, State::Text(value) if !printable(value, 40))
            {
                return Err("expected bounded printable ASCII labels and text".into());
            }
        }
        Ok(())
    }

    /// Preserve original row numbers so hiding another control never moves
    /// an approved click. No hidden labels, IDs or values leave the surface.
    pub fn project(&self, observe: &[String]) -> Result<Self, String> {
        self.validate()?;
        if observe.is_empty() {
            return Err("computer observation requires at least one control".into());
        }
        validate_selection(observe, |id| self.controls.iter().any(|c| c.id == id))?;
        Ok(Self {
            id: self.id.clone(),
            controls: self
                .controls
                .iter()
                .filter(|c| observe.contains(&c.id))
                .cloned()
                .collect(),
        })
    }

    /// Validate the entire target before the first mutation. The caller must
    /// separately enforce the session's authority and single-use approval.
    pub fn apply(&mut self, action: &Action) -> Result<(), String> {
        self.validate()?;
        action.validate()?;
        let control = self
            .controls
            .iter_mut()
            .find(|c| c.id == action.target())
            .ok_or("computer target not found")?;
        match (action, &mut control.state) {
            (Action::Click { y, .. }, State::Checkbox(value)) if *y == control.row => {
                *value = !*value;
            }
            (Action::SetText { text, .. }, State::Text(value)) => value.clone_from(text),
            _ => return Err("operation does not match the computer target".into()),
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    Click { target: String, x: u16, y: u16 },
    SetText { target: String, text: String },
}

/// Deserialize a provider proposal's operation as a named object, rejecting
/// positional arrays. Validation still requires the current surface and grant.
pub fn operation_object<'de, D: serde::Deserializer<'de>>(de: D) -> Result<Action, D::Error> {
    object(de)
}

impl Action {
    pub fn target(&self) -> &str {
        match self {
            Self::Click { target, .. } | Self::SetText { target, .. } => target,
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        if !valid_id(self.target()) {
            return Err("invalid computer target ID".into());
        }
        match self {
            // Only the three cells of the checkbox itself are clickable.
            Self::Click { x, y, .. } if *x < 3 && *y < HEIGHT => Ok(()),
            Self::SetText { text, .. } if printable(text, 40) => Ok(()),
            _ => Err("computer operation outside the form bounds".into()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    Open {
        provider: String,
        consent: bool,
        #[serde(deserialize_with = "object")]
        surface: Surface,
        observe: Vec<String>,
        operate: Vec<String>,
    },
    Approve {
        ticket: String,
    },
    #[serde(deserialize_with = "empty_payload")]
    Takeover,
    Manual {
        #[serde(deserialize_with = "operation_object")]
        operation: Action,
    },
    #[serde(deserialize_with = "empty_payload")]
    Finish,
}

impl Request {
    pub fn validate(&self) -> Result<(), String> {
        match self {
            Self::Open {
                provider,
                consent,
                surface,
                observe,
                operate,
            } => {
                if !consent || !valid_id(provider) {
                    return Err(
                        "computer use requires explicit consent and a valid provider".into(),
                    );
                }
                surface.project(observe)?;
                validate_selection(operate, |id| observe.iter().any(|allowed| allowed == id))
            }
            Self::Approve { ticket } => crate::knowledge::artifact::validate_id(ticket)
                .map(|_| ())
                .map_err(|_| "invalid computer approval ticket".into()),
            Self::Manual { operation } => operation.validate(),
            Self::Takeover | Self::Finish => Ok(()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case", deny_unknown_fields)]
pub enum Event {
    Review {
        ticket: String,
        #[serde(deserialize_with = "operation_object")]
        operation: Action,
        ttl_ms: u64,
    },
    Applied {
        #[serde(deserialize_with = "object")]
        surface: Surface,
    },
    TakenOver {
        #[serde(deserialize_with = "object")]
        surface: Surface,
    },
    Ended {
        #[serde(deserialize_with = "object")]
        surface: Surface,
    },
    Error {
        code: String,
    },
}

#[cfg(test)]
mod tests;
