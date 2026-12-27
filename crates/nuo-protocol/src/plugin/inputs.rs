//! Declarative preset inputs. Keys resolve only through the declared schema.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

pub type Values = BTreeMap<String, String>;
pub type Inputs = BTreeMap<String, Input>;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Input {
    Boolean {
        label: String,
    },
    Integer {
        label: String,
        min: i64,
        max: i64,
    },
    Text {
        label: String,
        max_bytes: usize,
    },
    List {
        label: String,
        max_items: usize,
        max_bytes: usize,
    },
    Records {
        label: String,
        min: usize,
        max: usize,
        columns: BTreeMap<String, Column>,
    },
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Column {
    pub label: String,
    pub max_bytes: usize,
    #[serde(default)]
    pub page: bool,
}
fn valid_key(key: &str) -> bool {
    key.len() <= 48
        && key.starts_with(|c: char| c.is_ascii_lowercase())
        && key
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
}
fn valid_label(label: &str) -> bool {
    !label.is_empty()
        && label.len() <= 96
        && label.trim() == label
        && !label.chars().any(char::is_control)
}
pub fn validate(inputs: &Inputs, preset: bool) -> Result<(), String> {
    if inputs.len() > 16 || (!inputs.is_empty() && !preset) {
        return Err("inputs require a preset and at most 16 declarations".into());
    }
    let mut records = false;
    for (key, input) in inputs {
        let valid = match input {
            Input::Boolean { label } => valid_label(label),
            Input::Integer { label, min, max } => valid_label(label) && min <= max,
            Input::Text { label, max_bytes } => {
                valid_label(label) && (1..=4096).contains(max_bytes)
            }
            Input::List {
                label,
                max_items,
                max_bytes,
            } => {
                valid_label(label) && (1..=32).contains(max_items) && (1..=4096).contains(max_bytes)
            }
            Input::Records {
                label,
                min,
                max,
                columns,
            } => {
                let first = !records;
                records = true;
                first
                    && valid_label(label)
                    && *min >= 1
                    && min <= max
                    && *max <= 8
                    && (1..=8).contains(&columns.len())
                    && columns.values().filter(|c| c.page).count() <= 1
                    && columns.iter().all(|(k, c)| {
                        valid_key(k) && valid_label(&c.label) && (1..=4096).contains(&c.max_bytes)
                    })
            }
        };
        if !valid_key(key) || key == "plan" || !valid {
            return Err(format!("invalid workflow input {key}"));
        }
    }
    Ok(())
}

/// The same field paths and bounds drive CLI discovery and the Desktop form.
pub fn fields(inputs: &Inputs, values: &Values) -> Vec<(String, String)> {
    let mut out = vec![];
    for (k, input) in inputs {
        match input {
            Input::Boolean { label } => out.push((k.clone(), format!("{label} (true/false)"))),
            Input::Integer { label, min, max } => {
                out.push((k.clone(), format!("{label} ({min}–{max})")))
            }
            Input::Text { label, max_bytes } => {
                out.push((k.clone(), format!("{label} (up to {max_bytes} bytes)")))
            }
            Input::List {
                label, max_items, ..
            } => {
                let count = format!("{k}.count");
                let n = values
                    .get(&count)
                    .and_then(|s| s.parse::<usize>().ok())
                    .unwrap_or(0)
                    .min(*max_items)
                    .min(32);
                out.push((count, format!("{label} (0–{max_items})")));
                for i in 1..=n {
                    out.push((format!("{k}.{i}"), format!("{i} · {label}")));
                }
            }
            Input::Records {
                label,
                min,
                max,
                columns,
            } => {
                let count = format!("{k}.count");
                let n = values
                    .get(&count)
                    .and_then(|s| s.parse::<usize>().ok())
                    .unwrap_or(*min)
                    .min(*max)
                    .min(8);
                out.push((count, format!("{label} ({min}–{max})")));
                for i in 1..=n {
                    for (name, col) in columns {
                        out.push((format!("{k}.{i}.{name}"), format!("{i} · {}", col.label)));
                    }
                }
            }
        }
    }
    out
}

fn text(value: &str, max: usize) -> bool {
    !value.is_empty()
        && value.len() <= max
        && value.trim() == value
        && !value.chars().any(char::is_control)
}

/// Read only the explicitly editable subset. No owner settings enter the manifest.
pub fn defaults(inputs: &Inputs, settings: &Value) -> Result<Values, String> {
    let mut values = Values::new();
    for (key, input) in inputs {
        let v = &settings[key];
        let bad = || format!("invalid preset input {key}");
        match input {
            Input::Boolean { .. } => {
                values.insert(key.clone(), v.as_bool().ok_or_else(bad)?.to_string());
            }
            Input::Integer { .. } => {
                values.insert(key.clone(), v.as_i64().ok_or_else(bad)?.to_string());
            }
            Input::Text { .. } => {
                values.insert(key.clone(), v.as_str().ok_or_else(bad)?.into());
            }
            Input::List { max_items, .. } => {
                let rows = v.as_array().ok_or_else(bad)?;
                if rows.len() > *max_items {
                    return Err(bad());
                }
                values.insert(format!("{key}.count"), rows.len().to_string());
                for (i, row) in rows.iter().enumerate() {
                    values.insert(
                        format!("{key}.{}", i + 1),
                        row.as_str().ok_or_else(bad)?.into(),
                    );
                }
            }
            Input::Records {
                columns, min, max, ..
            } => {
                let rows = v.as_array().ok_or_else(bad)?;
                if rows.len() < *min || rows.len() > *max {
                    return Err(bad());
                }
                values.insert(format!("{key}.count"), rows.len().to_string());
                for (i, row) in rows.iter().enumerate() {
                    if row.as_object().is_none_or(|r| r.len() != columns.len()) {
                        return Err(bad());
                    }
                    for col in columns.keys() {
                        values.insert(
                            format!("{key}.{}.{col}", i + 1),
                            row[col].as_str().ok_or_else(bad)?.into(),
                        );
                    }
                }
            }
        }
    }
    Ok(values)
}

/// Rebuild declared fields in a private candidate. A page column owns the whole page list.
pub fn configure(
    inputs: &Inputs,
    settings: &mut Value,
    pages: &mut Vec<String>,
    mut changes: Values,
) -> Result<(), String> {
    let mut values = defaults(inputs, settings)?;
    for (key, input) in inputs {
        let invalid = || format!("invalid workflow input {key}");
        let mut take = |name: &str| {
            changes
                .remove(name)
                .or_else(|| values.remove(name))
                .ok_or_else(|| format!("missing input {name}"))
        };
        settings[key] = match input {
            Input::Boolean { .. } => Value::Bool(take(key)?.parse().map_err(|_| invalid())?),
            Input::Integer { min, max, .. } => {
                let n = take(key)?.parse::<i64>().map_err(|_| invalid())?;
                if n < *min || n > *max {
                    return Err(invalid());
                }
                Value::from(n)
            }
            Input::Text { max_bytes, .. } => {
                let s = take(key)?;
                if !text(&s, *max_bytes) {
                    return Err(invalid());
                }
                Value::String(s)
            }
            Input::List {
                max_items,
                max_bytes,
                ..
            } => {
                let n = take(&format!("{key}.count"))?
                    .parse::<usize>()
                    .map_err(|_| invalid())?;
                if n > *max_items || n > 32 {
                    return Err(invalid());
                }
                let mut rows = Vec::with_capacity(n);
                for i in 1..=n {
                    let path = format!("{key}.{i}");
                    let s = take(&path)?;
                    if !text(&s, *max_bytes) {
                        return Err(format!("invalid input {path}"));
                    }
                    rows.push(Value::String(s));
                }
                Value::Array(rows)
            }
            Input::Records {
                min, max, columns, ..
            } => {
                let n = take(&format!("{key}.count"))?
                    .parse::<usize>()
                    .map_err(|_| invalid())?;
                if n < *min || n > *max || n > 8 {
                    return Err(invalid());
                }
                if columns.values().any(|c| c.page) {
                    pages.clear();
                }
                let mut rows = vec![];
                for i in 1..=n {
                    let mut row = serde_json::Map::new();
                    for (col, c) in columns {
                        let path = format!("{key}.{i}.{col}");
                        let s = take(&path)?;
                        if !text(&s, c.max_bytes) {
                            return Err(format!("invalid input {path}"));
                        }
                        if c.page {
                            pages.push(s.clone());
                        }
                        row.insert(col.clone(), Value::String(s));
                    }
                    rows.push(Value::Object(row));
                }
                Value::Array(rows)
            }
        };
    }
    if !changes.is_empty() {
        return Err("unknown or inactive workflow input".into());
    }
    Ok(())
}

/// Explicit owner policy, never supplied by a plugin declaration.
pub const POLICY_FIELDS: [(&str, &str); 6] = [
    (
        "plan.human_wait_secs",
        "Wait for an owner response in seconds (1–86400, off to disable)",
    ),
    ("plan.max_tasks", "Tasks per cycle (1–16)"),
    ("plan.max_runs", "Maximum runs"),
    (
        "plan.max_cost_nano_usd",
        "Lifetime spending cap in nano-USD",
    ),
    (
        "plan.cooldown_secs",
        "Manual trigger cooldown in seconds (1–86400)",
    ),
    ("plan.notify", "Notifications (off/high/all)"),
];

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn schema() -> Inputs {
        serde_json::from_value(json!({
            "title":{"kind":"text","label":"Title","max_bytes":16},
            "enabled":{"kind":"boolean","label":"Active"},
            "age":{"kind":"integer","label":"Age","min":0,"max":10},
            "tags":{"kind":"list","label":"Tags","max_items":3,"max_bytes":32},
            "items":{"kind":"records","label":"Items","min":1,"max":2,"columns":{
                "url":{"label":"Page","max_bytes":128,"page":true},
                "name":{"label":"Name","max_bytes":16}
            }}
        }))
        .unwrap()
    }

    #[test]
    fn closed_schema_rejects_unbounded_and_ambiguous_inputs() {
        let mut inputs = schema();
        validate(&inputs, true).unwrap();
        assert!(validate(&inputs, false).is_err());
        for key in ["plan", "plan.max_tasks", "items.1.url", "", "bad key"] {
            let mut bad = inputs.clone();
            bad.insert(key.into(), inputs["title"].clone());
            assert!(validate(&bad, true).is_err());
        }
        let Input::Records { columns, .. } = inputs.get_mut("items").unwrap() else {
            unreachable!()
        };
        columns.get_mut("name").unwrap().page = true;
        assert!(validate(&inputs, true).is_err());
        assert!(
            serde_json::from_value::<Input>(json!({"kind":"boolean","label":"A","target":"spawn"}))
                .is_err()
        );
    }

    #[test]
    fn typed_fields_round_trip_with_exact_page_projection() {
        let inputs = schema();
        let mut settings = json!({"private":5,"title":"old","age":1,"enabled":false,"tags":[],"items":[{"url":"https://a.example/","name":"a"}]});
        let mut pages = vec![];
        let mut values = defaults(&inputs, &settings).unwrap();
        assert!(!values.contains_key("private"));
        assert_eq!(values["tags.count"], "0");
        values.insert("tags.count".into(), "1".into());
        assert!(fields(&inputs, &values).iter().any(|(k, _)| k == "tags.1"));
        values.insert("tags.1".into(), "alpha".into());
        values.insert("items.count".into(), "2".into());
        assert!(
            fields(&inputs, &values)
                .iter()
                .any(|(k, _)| k == "items.2.url")
        );
        assert!(configure(&inputs, &mut settings.clone(), &mut pages, values.clone()).is_err());
        for (k, v) in [
            ("items.2.url", "https://b.example/"),
            ("items.2.name", "b"),
            ("age", "10"),
            ("enabled", "true"),
            ("title", "new"),
        ] {
            values.insert(k.into(), v.into());
        }
        configure(&inputs, &mut settings, &mut pages, values.clone()).unwrap();
        assert_eq!(defaults(&inputs, &settings).unwrap(), values);
        assert_eq!(settings["private"], 5);
        assert_eq!(settings["enabled"], true);
        assert_eq!(settings["age"], 10);
        assert_eq!(settings["tags"], json!(["alpha"]));
        assert_eq!(pages, ["https://a.example/", "https://b.example/"]);
        for (k, v) in [
            ("items.3.url", "https://x.example/"),
            ("items.count", "9"),
            ("tags.count", "4"),
            ("tags.2", "stray"),
            ("age", "-1"),
            ("title", "a\nb"),
            ("enabled", "1"),
            ("private", "2"),
        ] {
            assert!(
                configure(
                    &inputs,
                    &mut settings.clone(),
                    &mut pages.clone(),
                    Values::from([(k.into(), v.into())])
                )
                .is_err()
            );
        }
        configure(
            &inputs,
            &mut settings,
            &mut pages,
            Values::from([("items.count".into(), "1".into())]),
        )
        .unwrap();
        assert_eq!(pages, ["https://a.example/"]);
    }
}
