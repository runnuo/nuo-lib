//! A suspended owner form describes data only. The host owns the operation,
//! wait identity and expiry. No field can supply a command or an authority.
use super::{HumanWait, Timestamp};
use crate::plugin::inputs::Values;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum FormField {
    Text {
        key: String,
        label: String,
        max_bytes: usize,
    },
    Integer {
        key: String,
        label: String,
        min: i64,
        max: i64,
    },
    Choice {
        key: String,
        label: String,
        options: Vec<String>,
    },
}

fn unsafe_char(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{061c}' | '\u{200e}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

fn text(value: &str, max_bytes: usize) -> bool {
    !value.is_empty()
        && value.len() <= max_bytes
        && value.trim() == value
        && !value.chars().any(unsafe_char)
}

impl FormField {
    pub fn key(&self) -> &str {
        match self {
            Self::Text { key, .. } | Self::Integer { key, .. } | Self::Choice { key, .. } => key,
        }
    }

    pub fn label(&self) -> &str {
        match self {
            Self::Text { label, .. } | Self::Integer { label, .. } | Self::Choice { label, .. } => {
                label
            }
        }
    }

    pub fn description(&self) -> String {
        match self {
            Self::Text {
                label, max_bytes, ..
            } => format!("{label} (up to {max_bytes} bytes)"),
            Self::Integer {
                label, min, max, ..
            } => format!("{label} ({min}–{max})"),
            Self::Choice { label, options, .. } => format!("{label} ({})", options.join(" / ")),
        }
    }

    pub fn valid_key(key: &str) -> bool {
        (1..=32).contains(&key.len())
            && key.as_bytes()[0].is_ascii_lowercase()
            && key
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
    }

    fn valid(&self) -> bool {
        Self::valid_key(self.key())
            && text(self.label(), 96)
            && match self {
                Self::Text { max_bytes, .. } => (1..=512).contains(max_bytes),
                Self::Integer { min, max, .. } => min <= max,
                Self::Choice { options, .. } => {
                    (2..=8).contains(&options.len())
                        && options
                            .iter()
                            .enumerate()
                            .all(|(i, s)| text(s, 96) && !options[..i].contains(s))
                }
            }
    }

    /// Reject alternate spellings so the preview and receipt agree byte for byte.
    pub fn accepts(&self, value: &str) -> bool {
        match self {
            Self::Text { max_bytes, .. } => text(value, *max_bytes),
            Self::Integer { min, max, .. } => value
                .parse::<i64>()
                .is_ok_and(|n| (*min..=*max).contains(&n) && n.to_string() == value),
            Self::Choice { options, .. } => options.iter().any(|s| s == value),
        }
    }
}

impl HumanWait {
    pub fn new_form(
        prompt: String,
        header: Option<String>,
        fields: Vec<FormField>,
        now: Timestamp,
        expires_at: Timestamp,
    ) -> Result<Self, String> {
        if fields.is_empty() {
            return Err("empty workflow form".into());
        }
        let wait = Self {
            id: uuid::Uuid::new_v4().to_string(),
            issued_at: now,
            expires_at,
            prompt,
            header,
            options: Vec::new(),
            fields,
        };
        wait.validate()?;
        Ok(wait)
    }

    pub fn is_form(&self) -> bool {
        !self.fields.is_empty()
    }

    pub fn is_open(&self, now: Timestamp) -> bool {
        self.issued_at <= now && now < self.expires_at && self.validate().is_ok()
    }

    pub(super) fn validate_form(&self) -> Result<(), String> {
        let mut keys = HashSet::new();
        let mut labels = HashSet::new();
        if !self.options.is_empty()
            || !(1..=8).contains(&self.fields.len())
            || self.prompt.chars().any(|c| c != '\n' && unsafe_char(c))
            || self
                .header
                .as_ref()
                .is_some_and(|s| s.chars().any(unsafe_char))
            || self.fields.iter().any(|field| {
                !field.valid() || !keys.insert(field.key()) || !labels.insert(field.label())
            })
        {
            return Err("invalid workflow form".into());
        }
        Ok(())
    }

    /// Strip the owner protocol envelope. The guest receives declared keys only.
    pub fn form_values(&self, input: &Values) -> Result<Values, String> {
        self.validate()?;
        if !self.is_form()
            || input.get("wait") != Some(&self.id)
            || input.len() != self.fields.len() + 1
        {
            return Err("missing or unexpected form fields or stale wait".into());
        }
        self.fields
            .iter()
            .map(|field| {
                let key = field.key();
                let value = input
                    .get(&format!("field.{key}"))
                    .filter(|v| field.accepts(v))
                    .ok_or_else(|| format!("invalid or missing form field {key}"))?;
                Ok((key.to_owned(), value.clone()))
            })
            .collect()
    }

    /// Recheck bare values against the live or restored checkpoint.
    pub fn validate_submission(&self, values: &Values, now: Timestamp) -> Result<(), String> {
        if !self.is_form() || !self.is_open(now) {
            return Err("stale or expired workflow form".into());
        }
        if values.len() != self.fields.len()
            || self
                .fields
                .iter()
                .any(|f| !values.get(f.key()).is_some_and(|v| f.accepts(v)))
        {
            return Err("invalid form submission".into());
        }
        Ok(())
    }
}
