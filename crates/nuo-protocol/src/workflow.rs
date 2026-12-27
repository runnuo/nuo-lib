//! Portable decisions for suspended workflows. The host authenticates the
//! operator and atomically consumes a resolution with its exact checkpoint.
pub use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub mod effect;
mod form;
pub use form::FormField;

/// Maximum lifetime of a single unattended question.
pub const MAX_WAIT_SECS: u32 = 86_400;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Choice {
    pub label: String,
    pub description: Option<String>,
}

/// A question identifier correlates a reply. It conveys no authority.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HumanWait {
    pub id: String,
    pub issued_at: Timestamp,
    pub expires_at: Timestamp,
    pub prompt: String,
    pub header: Option<String>,
    pub options: Vec<Choice>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<FormField>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Resolution {
    Selected(String),
    Submitted(crate::plugin::inputs::Values),
    Cancelled,
}

fn text(s: &str, max: usize, multiline: bool) -> bool {
    !s.trim().is_empty()
        && s.len() <= max
        && s.chars()
            .all(|c| !c.is_control() || (multiline && c == '\n'))
}

impl HumanWait {
    pub fn new(
        prompt: String,
        header: Option<String>,
        options: Vec<Choice>,
        now: Timestamp,
        expires_at: Timestamp,
    ) -> Result<Self, String> {
        let wait = Self {
            id: Uuid::new_v4().to_string(),
            issued_at: now,
            expires_at,
            prompt,
            header,
            options,
            fields: Vec::new(),
        };
        wait.validate()?;
        Ok(wait)
    }

    /// Validate stored or received data before presenting or consuming it.
    pub fn validate(&self) -> Result<(), String> {
        if !Uuid::parse_str(&self.id)
            .is_ok_and(|id| id.get_version_num() == 4 && id.to_string() == self.id)
            || self.issued_at >= self.expires_at
            || self.expires_at.as_nanosecond() - self.issued_at.as_nanosecond()
                > i128::from(MAX_WAIT_SECS) * 1_000_000_000
        {
            return Err("invalid workflow wait identity or lifetime".into());
        }
        if !text(&self.prompt, 1024, true)
            || self.header.as_deref().is_some_and(|s| !text(s, 64, false))
            || (!self.is_form() && !(2..=4).contains(&self.options.len()))
        {
            return Err("invalid workflow question".into());
        }
        if self.is_form() {
            return self.validate_form();
        }
        for (index, choice) in self.options.iter().enumerate() {
            if !text(&choice.label, 128, false)
                || self.options[..index]
                    .iter()
                    .any(|other| other.label.trim() == choice.label.trim())
                || choice
                    .description
                    .as_deref()
                    .is_some_and(|s| !text(s, 256, false))
            {
                return Err("invalid workflow choice".into());
            }
        }
        Ok(())
    }

    /// The deadline is exclusive. A clock rollback cannot authorize an early reply.
    pub fn resolve(
        &self,
        id: &str,
        choice: Option<&str>,
        now: Timestamp,
    ) -> Result<Resolution, String> {
        self.validate()?;
        if self.id != id || now < self.issued_at || now >= self.expires_at {
            return Err("stale or expired workflow wait".into());
        }
        match choice {
            Some(label) if self.options.iter().any(|o| o.label == label) => {
                Ok(Resolution::Selected(label.into()))
            }
            Some(_) => Err("unknown workflow choice".into()),
            None => Ok(Resolution::Cancelled),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn question() -> HumanWait {
        let options = ["Ship", "Hold"]
            .into_iter()
            .map(|label| Choice {
                label: label.into(),
                description: None,
            })
            .collect();
        HumanWait::new(
            "Release?\nOrder 1".into(),
            None,
            options,
            Timestamp::UNIX_EPOCH,
            Timestamp::from_second(60).unwrap(),
        )
        .unwrap()
    }

    #[test]
    fn restored_question_rejects_wrong_wait_choice_and_expired_answers() {
        let original = question();
        let bytes = serde_json::to_vec(&original).unwrap();
        let restored: HumanWait = serde_json::from_slice(&bytes).unwrap();
        let now = original.issued_at;
        assert_eq!(
            restored.resolve(&original.id, Some("Ship"), now).unwrap(),
            Resolution::Selected("Ship".into())
        );
        assert_eq!(
            restored.resolve(&original.id, None, now).unwrap(),
            Resolution::Cancelled
        );
        assert!(restored.resolve(&question().id, Some("Ship"), now).is_err());
        assert!(restored.resolve(&original.id, Some(" Ship"), now).is_err());
        assert!(
            restored
                .resolve(&original.id, Some("Ship"), original.expires_at)
                .is_err()
        );
        assert!(
            restored
                .resolve(&original.id, None, Timestamp::MIN)
                .is_err()
        );
        let mut corrupt = restored;
        corrupt.options[0].label = " Hold ".into();
        assert!(corrupt.resolve(&original.id, Some("Hold"), now).is_err());
    }

    #[test]
    fn restored_question_revalidates_untrusted_fields() {
        let mut q = question();
        q.expires_at = Timestamp::MAX;
        assert!(q.validate().is_err());
        q = question();
        q.prompt = "\x1b[1m".into();
        assert!(q.validate().is_err());
        q = question();
        q.options[0].description = Some("x".repeat(257));
        assert!(q.validate().is_err());
        q = question();
        q.options.pop();
        assert!(q.validate().is_err());
    }
}
