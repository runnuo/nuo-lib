//! Import-free ABI 4 form declarations and receipt validation.
use serde::{Deserialize, Deserializer, Serialize, de};
use std::collections::{BTreeMap, BTreeSet};

const MAX_FIELDS: usize = 8;
const MAX_TEXT: usize = 512;
const MAX_LABEL: usize = 96;

/// One required field of an ABI 4 owner form.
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

    fn valid_bounds(&self) -> bool {
        match self {
            Self::Text { max_bytes, .. } => (1..=MAX_TEXT).contains(max_bytes),
            Self::Integer { min, max, .. } => min <= max,
            Self::Choice { options, .. } => {
                let mut seen = BTreeSet::new();
                (2..=8).contains(&options.len())
                    && options
                        .iter()
                        .all(|s| valid_line(s, MAX_LABEL) && seen.insert(s))
            }
        }
    }

    fn accepts(&self, value: &str) -> bool {
        match self {
            Self::Text { max_bytes, .. } => valid_line(value, *max_bytes),
            Self::Integer { min, max, .. } => value
                .parse::<i64>()
                .is_ok_and(|n| (*min..=*max).contains(&n) && n.to_string() == value),
            Self::Choice { options, .. } => options.iter().any(|option| option == value),
        }
    }
}

pub(super) fn forbidden_format(c: char) -> bool {
    matches!(c, '\u{061c}' | '\u{200e}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

fn valid_line(s: &str, limit: usize) -> bool {
    !s.is_empty()
        && s.len() <= limit
        && s.trim() == s
        && !s.chars().any(|c| c.is_control() || forbidden_format(c))
}

fn valid_key(key: &str) -> bool {
    key.len() <= 32
        && key.starts_with(|c: char| c.is_ascii_lowercase())
        && key
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

pub(super) fn valid_fields(fields: &[FormField]) -> bool {
    let mut keys = BTreeSet::new();
    let mut labels = BTreeSet::new();
    (1..=MAX_FIELDS).contains(&fields.len())
        && fields.iter().all(|field| {
            valid_key(field.key())
                && keys.insert(field.key())
                && valid_line(field.label(), MAX_LABEL)
                && labels.insert(field.label())
                && field.valid_bounds()
        })
}

pub(super) fn valid_receipt(values: &BTreeMap<String, String>) -> bool {
    (1..=MAX_FIELDS).contains(&values.len())
        && values
            .iter()
            .all(|(key, value)| valid_key(key) && valid_line(value, MAX_TEXT))
}

/// Check the declaration and require exactly one valid answer for every field.
/// The guest must use the same fields it sent in its original request.
pub fn valid_form_values(fields: &[FormField], values: &BTreeMap<String, String>) -> bool {
    fields.len() == values.len()
        && valid_fields(fields)
        && fields
            .iter()
            .all(|field| values.get(field.key()).is_some_and(|v| field.accepts(v)))
}

// A JSON object with a repeated key must never silently select the last answer.
pub(super) fn deserialize_present<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<BTreeMap<String, String>>, D::Error> {
    struct Answers;
    impl<'de> de::Visitor<'de> for Answers {
        type Value = BTreeMap<String, String>;

        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("a map of form field names to strings")
        }

        fn visit_map<M: de::MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
            let mut answers = BTreeMap::new();
            while let Some((key, value)) = map.next_entry()? {
                if answers.len() >= MAX_FIELDS || answers.insert(key, value).is_some() {
                    return Err(de::Error::custom("too many or duplicate form fields"));
                }
            }
            Ok(answers)
        }
    }
    deserializer.deserialize_map(Answers).map(Some)
}

#[cfg(test)]
mod tests;
