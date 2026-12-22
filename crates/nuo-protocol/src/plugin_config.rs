//! Generic, schema-driven configuration for plugins.
//!
//! A plugin owns the *content* of its configuration: which settings exist,
//! which vendors or backends it offers, which of them need a credential or a
//! user-supplied endpoint, and how those are interpreted. The platform owns the
//! *mechanism*: a declarative schema (so settings can be rendered and readiness
//! computed without starting the plugin), typed validation, non-secret storage
//! in `agent.toml`, secret storage in `credentials.toml`, environment fallback,
//! revisioned hot reload, and forwarding the resolved map to the plugin process.
//!
//! Nothing in this module names a vendor, a backend, or a tool: a plugin that
//! speaks the search web declares its own providers in its own manifest, and
//! adding a vendor is a change to that plugin alone.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::{Arc, RwLock};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::secret::SecretString;

/// One settings page declared by a plugin.
///
/// Groups exist so a plugin with independent axes (for example search and page
/// reading) can expose them as separate pages, each with its own readiness.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginConfigGroup {
    pub id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
}

/// The value domain of one configuration field.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PluginConfigFieldKind {
    /// Free-form string, stored in `agent.toml`.
    Text,
    /// Bounded number, stored in `agent.toml`.
    Number,
    /// Boolean toggle, stored in `agent.toml`.
    Bool,
    /// One of the declared [`PluginConfigOption`]s, stored in `agent.toml`.
    Enum,
    /// Secret string. Stored in `credentials.toml`, never in `agent.toml`,
    /// and never echoed back over the wire.
    Secret,
}

/// One selectable value of an [`PluginConfigFieldKind::Enum`] field.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginConfigOption {
    pub id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
}

/// Visibility guard: the field is shown (and required-ness enforced) only
/// while another field holds the given value.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginConfigCondition {
    pub field: String,
    pub equals: Value,
}

/// One configurable setting.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginConfigField {
    /// Stable dotted identifier, e.g. `search.provider`. It is both the wire
    /// key and the `agent.toml` key under `[plugins.<id>]`.
    pub id: String,
    /// The group this field belongs to.
    pub group: String,
    /// Human label rendered by a settings client.
    pub label: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    pub kind: PluginConfigFieldKind,
    /// Default value for non-secret fields. A secret never has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<Value>,
    /// Allowed values for an `enum` field, in display order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<PluginConfigOption>,
    /// Inclusive bounds and increment for a `number` field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<f64>,
    /// Display suffix for a `number` field (e.g. `s`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    /// Environment variable consulted before the credential store, for a
    /// `secret` field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub env: Option<String>,
    /// When set, the field only applies while the condition holds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when: Option<PluginConfigCondition>,
    /// Whether the field must hold a value for its group to be ready.
    #[serde(default)]
    pub required: bool,
}

impl PluginConfigField {
    pub fn is_secret(&self) -> bool {
        self.kind == PluginConfigFieldKind::Secret
    }

    /// The option matching `id`, for an `enum` field.
    pub fn option(&self, id: &str) -> Option<&PluginConfigOption> {
        self.options.iter().find(|option| option.id == id)
    }
}

/// A plugin's configuration contract, as declared in its manifest.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PluginConfigSchema {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<PluginConfigGroup>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<PluginConfigField>,
}

fn valid_key(segment: &str) -> bool {
    !segment.is_empty()
        && segment
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
}

fn valid_field_id(id: &str) -> bool {
    !id.is_empty() && id.split('.').all(valid_key)
}

impl PluginConfigSchema {
    pub fn is_empty(&self) -> bool {
        self.fields.is_empty()
    }

    pub fn field(&self, id: &str) -> Option<&PluginConfigField> {
        self.fields.iter().find(|field| field.id == id)
    }

    pub fn group(&self, id: &str) -> Option<&PluginConfigGroup> {
        self.groups.iter().find(|group| group.id == id)
    }

    /// The fields of one group, in declaration order.
    pub fn fields_in<'a>(
        &'a self,
        group: &'a str,
    ) -> impl Iterator<Item = &'a PluginConfigField> + 'a {
        self.fields.iter().filter(move |field| field.group == group)
    }

    /// Structural validation, run when the manifest is loaded and whenever a
    /// schema is accepted from a package. A schema that fails here is refused
    /// as a whole: a half-valid schema would make readiness disagree with the
    /// settings a client renders.
    pub fn validate(&self) -> Result<(), String> {
        if self.fields.is_empty() {
            return Err("config schema declares no fields".into());
        }
        let mut group_ids = std::collections::BTreeSet::new();
        for group in &self.groups {
            if !valid_key(&group.id) {
                return Err(format!("invalid config group id `{}`", group.id));
            }
            if group.title.trim().is_empty() {
                return Err(format!("config group `{}` has an empty title", group.id));
            }
            if !group_ids.insert(group.id.as_str()) {
                return Err(format!("duplicate config group id `{}`", group.id));
            }
        }
        let mut seen_ids = std::collections::BTreeSet::new();
        for field in &self.fields {
            if !valid_field_id(&field.id) {
                return Err(format!("invalid config field id `{}`", field.id));
            }
            if !seen_ids.insert(field.id.as_str()) {
                return Err(format!("duplicate config field id `{}`", field.id));
            }
            if self.group(&field.group).is_none() {
                return Err(format!(
                    "config field `{}` names unknown group `{}`",
                    field.id, field.group
                ));
            }
            if field.label.trim().is_empty() {
                return Err(format!("config field `{}` has an empty label", field.id));
            }
            self.validate_field_shape(field)?;
            if let Some(when) = &field.when {
                if when.field == field.id {
                    return Err(format!("config field `{}` conditions on itself", field.id));
                }
                let target = self.field(&when.field).ok_or_else(|| {
                    format!(
                        "config field `{}` conditions on unknown field `{}`",
                        field.id, when.field
                    )
                })?;
                if target.is_secret() || target.when.is_some() {
                    return Err(format!(
                        "config field `{}` must condition on a top-level non-secret field",
                        field.id
                    ));
                }
                self.validate_value(target, &when.equals).map_err(|error| {
                    format!(
                        "config field `{}` has an impossible condition on `{}`: {error}",
                        field.id, when.field
                    )
                })?;
            }
        }
        Ok(())
    }

    fn validate_field_shape(&self, field: &PluginConfigField) -> Result<(), String> {
        let id = &field.id;
        match field.kind {
            PluginConfigFieldKind::Enum => {
                if field.options.is_empty() {
                    return Err(format!("config field `{id}` is an enum with no options"));
                }
                let mut option_ids = std::collections::BTreeSet::new();
                for option in &field.options {
                    if !valid_key(&option.id) {
                        return Err(format!(
                            "config field `{id}` has invalid option id `{}`",
                            option.id
                        ));
                    }
                    if option.label.trim().is_empty() {
                        return Err(format!(
                            "config field `{id}` option `{}` has an empty label",
                            option.id
                        ));
                    }
                    if !option_ids.insert(option.id.as_str()) {
                        return Err(format!(
                            "config field `{id}` repeats option `{}`",
                            option.id
                        ));
                    }
                }
                if let Some(default) = &field.default {
                    self.validate_value(field, default)?;
                }
            }
            PluginConfigFieldKind::Number => {
                if let (Some(min), Some(max)) = (field.min, field.max)
                    && min > max
                {
                    return Err(format!("config field `{id}` has min > max"));
                }
                if field
                    .step
                    .is_some_and(|step| !step.is_finite() || step <= 0.0)
                {
                    return Err(format!("config field `{id}` has a non-positive step"));
                }
                if let Some(default) = &field.default {
                    self.validate_value(field, default)?;
                }
            }
            PluginConfigFieldKind::Bool | PluginConfigFieldKind::Text => {
                if let Some(default) = &field.default {
                    self.validate_value(field, default)?;
                }
            }
            PluginConfigFieldKind::Secret => {
                if field.default.is_some() {
                    return Err(format!(
                        "config field `{id}` is a secret and must not declare a default"
                    ));
                }
                if !field.options.is_empty() {
                    return Err(format!(
                        "config field `{id}` is a secret and must not declare options"
                    ));
                }
            }
        }
        if !field.is_secret() && field.env.is_some() {
            return Err(format!(
                "config field `{id}` is not a secret and must not name an environment variable"
            ));
        }
        Ok(())
    }

    /// Whether `value` is a legal value for `field` on the `values` channel.
    pub fn validate_value(&self, field: &PluginConfigField, value: &Value) -> Result<(), String> {
        let id = &field.id;
        match field.kind {
            PluginConfigFieldKind::Text => {
                if value.is_string() {
                    Ok(())
                } else {
                    Err(format!("`{id}` expects a string"))
                }
            }
            PluginConfigFieldKind::Bool => {
                if value.is_boolean() {
                    Ok(())
                } else {
                    Err(format!("`{id}` expects true or false"))
                }
            }
            PluginConfigFieldKind::Number => {
                let Some(number) = value.as_f64() else {
                    return Err(format!("`{id}` expects a number"));
                };
                if let Some(min) = field.min
                    && number < min
                {
                    return Err(format!("`{id}` must be at least {min}"));
                }
                if let Some(max) = field.max
                    && number > max
                {
                    return Err(format!("`{id}` must be at most {max}"));
                }
                Ok(())
            }
            PluginConfigFieldKind::Enum => {
                let Some(text) = value.as_str() else {
                    return Err(format!("`{id}` expects one of the declared options"));
                };
                if field.option(text).is_some() {
                    Ok(())
                } else {
                    Err(format!(
                        "`{id}` does not offer `{text}`; expected one of {}",
                        field
                            .options
                            .iter()
                            .map(|option| option.id.as_str())
                            .collect::<Vec<_>>()
                            .join(", ")
                    ))
                }
            }
            PluginConfigFieldKind::Secret => Err(format!(
                "`{id}` is a secret and must be sent through the secret channel"
            )),
        }
    }

    /// The default value of every non-secret field that declares one.
    pub fn defaults(&self) -> BTreeMap<String, Value> {
        self.fields
            .iter()
            .filter(|field| !field.is_secret())
            .filter_map(|field| {
                field
                    .default
                    .as_ref()
                    .map(|default| (field.id.clone(), default.clone()))
            })
            .collect()
    }

    /// Whether `field` applies under `values` (its `when` condition, if any).
    pub fn visible(&self, field: &PluginConfigField, values: &BTreeMap<String, Value>) -> bool {
        let Some(when) = &field.when else {
            return true;
        };
        self.field(&when.field).is_some() && values.get(&when.field) == Some(&when.equals)
    }

    /// Whether `field` currently holds a usable value.
    pub fn satisfied(&self, field: &PluginConfigField, config: &PluginRuntimeConfig) -> bool {
        if field.is_secret() {
            return config
                .secrets
                .get(&field.id)
                .is_some_and(|secret| !secret.expose_secret().trim().is_empty());
        }
        match config.values.get(&field.id) {
            None | Some(Value::Null) => false,
            Some(Value::String(text)) => !text.trim().is_empty(),
            Some(_) => true,
        }
    }

    /// Whether every required, currently visible field of `group` holds a
    /// usable value. This is the single rule behind `config_ready` tool
    /// availability and the "Needs setup" state in a settings client.
    pub fn group_ready(&self, config: &PluginRuntimeConfig, group: &str) -> bool {
        self.fields_in(group)
            .filter(|field| field.required && self.visible(field, &config.values))
            .all(|field| self.satisfied(field, config))
    }

    /// The effective numeric value of `field`, clamped to its declared bounds.
    pub fn bounded_number(&self, config: &PluginRuntimeConfig, field_id: &str) -> Option<f64> {
        let field = self.field(field_id)?;
        let mut number = config.values.get(field_id)?.as_f64()?;
        if let Some(min) = field.min {
            number = number.max(min);
        }
        if let Some(max) = field.max {
            number = number.min(max);
        }
        Some(number)
    }
}

/// Resolved configuration for one plugin.
///
/// `values` are the non-secret fields (defaults applied) and `secrets` are the
/// resolved secret fields. Both are kept apart so [`Debug`] can redact the
/// secret half; [`Self::wire`] is the only place they are merged, and its
/// output goes to the plugin process alone.
#[derive(Clone, Default, PartialEq)]
pub struct PluginRuntimeConfig {
    pub values: BTreeMap<String, Value>,
    pub secrets: BTreeMap<String, SecretString>,
}

impl PluginRuntimeConfig {
    /// The flat `field id -> value` object forwarded to the plugin process.
    pub fn wire(&self) -> Value {
        let mut object = serde_json::Map::new();
        for (id, value) in &self.values {
            object.insert(id.clone(), value.clone());
        }
        for (id, secret) in &self.secrets {
            object.insert(
                id.clone(),
                Value::String(secret.expose_secret().to_string()),
            );
        }
        Value::Object(object)
    }
}

impl fmt::Debug for PluginRuntimeConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let secret_ids: Vec<&String> = self.secrets.keys().collect();
        f.debug_struct("PluginRuntimeConfig")
            .field("values", &self.values)
            .field("secrets", &secret_ids)
            .finish()
    }
}

/// The per-plugin resolved configuration, shared by the host and the plugin
/// mount so a revisioned update reaches the next tool call without rebuilding
/// the mounted toolset.
///
/// Revisions are per plugin: a settings client compares-and-swaps against the
/// plugin it is editing, and another plugin's update cannot invalidate it.
#[derive(Clone, Default)]
pub struct SharedPluginConfig(Arc<RwLock<BTreeMap<String, VersionedPluginConfig>>>);

#[derive(Clone, Default)]
struct VersionedPluginConfig {
    revision: u64,
    config: PluginRuntimeConfig,
}

impl SharedPluginConfig {
    pub fn new(configs: BTreeMap<String, PluginRuntimeConfig>) -> Self {
        let map = configs
            .into_iter()
            .map(|(id, config)| {
                (
                    id,
                    VersionedPluginConfig {
                        revision: 0,
                        config,
                    },
                )
            })
            .collect();
        Self(Arc::new(RwLock::new(map)))
    }

    pub fn revision(&self, plugin_id: &str) -> u64 {
        self.0
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(plugin_id)
            .map_or(0, |entry| entry.revision)
    }

    pub fn get(&self, plugin_id: &str) -> PluginRuntimeConfig {
        self.0
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(plugin_id)
            .map(|entry| entry.config.clone())
            .unwrap_or_default()
    }

    /// Seed a plugin's configuration only if the handle has no entry for it.
    ///
    /// Used when the host mounts an installed package whose schema the
    /// bootstrap did not see (it was installed after the session started), so
    /// the plugin sees its schema defaults rather than an empty map and the
    /// revision a settings client reads is the one its next update will
    /// compare against.
    pub fn ensure(&self, plugin_id: &str, config: PluginRuntimeConfig) {
        let mut map = self
            .0
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        map.entry(plugin_id.to_string())
            .or_insert_with(|| VersionedPluginConfig {
                revision: 0,
                config,
            });
    }

    /// Replace one plugin's configuration and advance *its* revision.
    pub fn replace(&self, plugin_id: &str, config: PluginRuntimeConfig) -> u64 {
        let mut map = self
            .0
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let entry = map.entry(plugin_id.to_string()).or_default();
        entry.revision = entry.revision.saturating_add(1);
        entry.config = config;
        entry.revision
    }
}

/// What a settings client sees for one secret field: whether a value is
/// resolvable, never the value itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PluginSecretState {
    /// Resolved from the field's declared environment variable.
    Environment,
    /// Stored in the credential store.
    Stored,
    /// No value resolved.
    Missing,
}

/// The effective configuration of one plugin, as shown to a settings client.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginConfigView {
    pub plugin_id: String,
    pub revision: u64,
    pub schema: PluginConfigSchema,
    /// Effective non-secret values (defaults applied).
    #[serde(default)]
    pub values: BTreeMap<String, Value>,
    /// Resolved state of every secret field, keyed by field id.
    #[serde(default)]
    pub secrets: BTreeMap<String, PluginSecretState>,
}

impl PluginConfigView {
    pub fn group(&self, id: &str) -> Option<&PluginConfigGroup> {
        self.schema.group(id)
    }

    pub fn field(&self, id: &str) -> Option<&PluginConfigField> {
        self.schema.field(id)
    }

    /// The visible fields of one group, in declaration order — the rows a
    /// settings client renders for that page.
    pub fn visible_fields<'a>(
        &'a self,
        group: &'a str,
    ) -> impl Iterator<Item = &'a PluginConfigField> + 'a {
        self.schema
            .fields_in(group)
            .filter(|field| self.schema.visible(field, &self.values))
    }

    /// Whether a field currently holds a usable value.
    pub fn satisfied(&self, field: &PluginConfigField) -> bool {
        if field.is_secret() {
            return !matches!(
                self.secrets.get(&field.id),
                None | Some(PluginSecretState::Missing)
            );
        }
        match self.values.get(&field.id) {
            None | Some(Value::Null) => false,
            Some(Value::String(text)) => !text.trim().is_empty(),
            Some(_) => true,
        }
    }

    /// Whether a group is ready: every required, visible field is satisfied.
    pub fn group_ready(&self, group: &str) -> bool {
        self.schema
            .fields_in(group)
            .filter(|field| field.required && self.schema.visible(field, &self.values))
            .all(|field| self.satisfied(field))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn schema() -> PluginConfigSchema {
        PluginConfigSchema {
            groups: vec![PluginConfigGroup {
                id: "search".into(),
                title: "Search".into(),
                description: String::new(),
            }],
            fields: vec![
                PluginConfigField {
                    id: "search.provider".into(),
                    group: "search".into(),
                    label: "Provider".into(),
                    description: String::new(),
                    kind: PluginConfigFieldKind::Enum,
                    default: Some(json!("keyless")),
                    options: vec![
                        PluginConfigOption {
                            id: "keyless".into(),
                            label: "Keyless".into(),
                            description: String::new(),
                        },
                        PluginConfigOption {
                            id: "hosted".into(),
                            label: "Hosted".into(),
                            description: String::new(),
                        },
                    ],
                    min: None,
                    max: None,
                    step: None,
                    unit: None,
                    env: None,
                    when: None,
                    required: false,
                },
                PluginConfigField {
                    id: "search.hosted.token".into(),
                    group: "search".into(),
                    label: "API token".into(),
                    description: String::new(),
                    kind: PluginConfigFieldKind::Secret,
                    default: None,
                    options: Vec::new(),
                    min: None,
                    max: None,
                    step: None,
                    unit: None,
                    env: Some("HOSTED_TOKEN".into()),
                    when: Some(PluginConfigCondition {
                        field: "search.provider".into(),
                        equals: json!("hosted"),
                    }),
                    required: true,
                },
                PluginConfigField {
                    id: "timeout_secs".into(),
                    group: "search".into(),
                    label: "Timeout".into(),
                    description: String::new(),
                    kind: PluginConfigFieldKind::Number,
                    default: Some(json!(20)),
                    options: Vec::new(),
                    min: Some(1.0),
                    max: Some(120.0),
                    step: Some(5.0),
                    unit: Some("s".into()),
                    env: None,
                    when: None,
                    required: false,
                },
            ],
        }
    }

    #[test]
    fn a_well_formed_schema_validates() {
        schema().validate().expect("schema is valid");
    }

    #[test]
    fn structural_defects_are_refused() {
        let mut bad = schema();
        bad.fields.push(bad.fields[0].clone());
        assert!(bad.validate().unwrap_err().contains("duplicate"));

        let mut bad = schema();
        bad.fields[1].when = Some(PluginConfigCondition {
            field: "search.provider".into(),
            equals: json!("unknown"),
        });
        assert!(bad.validate().unwrap_err().contains("impossible condition"));

        let mut bad = schema();
        bad.fields[2].min = Some(200.0);
        assert!(bad.validate().unwrap_err().contains("min > max"));
    }

    #[test]
    fn a_secret_never_declares_a_default() {
        let mut bad = schema();
        bad.fields[1].default = Some(json!("oops"));
        assert!(
            bad.validate()
                .unwrap_err()
                .contains("must not declare a default")
        );
    }

    #[test]
    fn required_fields_gate_readiness_only_while_visible() {
        let schema = schema();
        let config = PluginRuntimeConfig {
            values: schema.defaults(),
            secrets: BTreeMap::new(),
        };
        // Default provider is keyless: the hosted token is not visible, so the
        // group is ready without it.
        assert!(schema.group_ready(&config, "search"));

        let mut hosted = PluginRuntimeConfig {
            values: schema.defaults(),
            secrets: BTreeMap::new(),
        };
        hosted
            .values
            .insert("search.provider".into(), json!("hosted"));
        assert!(
            !schema.group_ready(&hosted, "search"),
            "selecting a credentialed backend without its secret is not ready"
        );
        hosted
            .secrets
            .insert("search.hosted.token".into(), SecretString::new("sk-test"));
        assert!(schema.group_ready(&hosted, "search"));
    }

    #[test]
    fn visibility_follows_the_condition() {
        let schema = schema();
        let mut values = schema.defaults();
        let token = schema.field("search.hosted.token").unwrap();
        assert!(!schema.visible(token, &values));
        values.insert("search.provider".into(), json!("hosted"));
        assert!(schema.visible(token, &values));
        values.insert("search.provider".into(), json!("retired-vendor"));
        assert!(
            !schema.visible(token, &values),
            "a value the schema does not offer must never reveal a dependent field"
        );
    }

    #[test]
    fn values_are_validated_against_their_field() {
        let schema = schema();
        let provider = schema.field("search.provider").unwrap();
        assert!(schema.validate_value(provider, &json!("hosted")).is_ok());
        assert!(schema.validate_value(provider, &json!("bogus")).is_err());
        assert!(schema.validate_value(provider, &json!(3)).is_err());

        let timeout = schema.field("timeout_secs").unwrap();
        assert!(schema.validate_value(timeout, &json!(30)).is_ok());
        assert!(schema.validate_value(timeout, &json!(0)).is_err());
        assert!(schema.validate_value(timeout, &json!("30")).is_err());

        let token = schema.field("search.hosted.token").unwrap();
        assert!(
            schema.validate_value(token, &json!("sk")).is_err(),
            "a secret must not travel on the plain values channel"
        );
    }

    #[test]
    fn bounded_numbers_clamp_to_the_declared_range() {
        let schema = schema();
        let mut config = PluginRuntimeConfig {
            values: schema.defaults(),
            secrets: BTreeMap::new(),
        };
        config.values.insert("timeout_secs".into(), json!(9_999));
        assert_eq!(schema.bounded_number(&config, "timeout_secs"), Some(120.0));
        config.values.insert("timeout_secs".into(), json!(0));
        assert_eq!(schema.bounded_number(&config, "timeout_secs"), Some(1.0));
    }

    #[test]
    fn wire_merges_secrets_for_the_plugin_only() {
        let mut config = PluginRuntimeConfig {
            values: BTreeMap::from([("search.provider".to_string(), json!("hosted"))]),
            secrets: BTreeMap::from([(
                "search.hosted.token".to_string(),
                SecretString::new("sk-wire"),
            )]),
        };
        let wire = config.wire();
        assert_eq!(wire["search.provider"], json!("hosted"));
        assert_eq!(wire["search.hosted.token"], json!("sk-wire"));
        let debug = format!("{config:?}");
        assert!(!debug.contains("sk-wire"), "Debug must redact secrets");
        config.secrets.clear();
        assert!(!format!("{config:?}").contains("sk-wire"));
    }

    #[test]
    fn ensure_seeds_only_a_missing_entry_and_keeps_its_revision() {
        let shared = SharedPluginConfig::default();
        let seeded = PluginRuntimeConfig {
            values: BTreeMap::from([("timeout_secs".to_string(), json!(20))]),
            secrets: BTreeMap::new(),
        };
        shared.ensure("web", seeded.clone());
        assert_eq!(shared.revision("web"), 0);
        assert_eq!(shared.get("web"), seeded);

        // A second ensure is a no-op: an existing entry (and any update it
        // already received) is never overwritten.
        shared.replace("web", PluginRuntimeConfig::default());
        shared.ensure("web", seeded);
        assert_eq!(shared.revision("web"), 1);
        assert_eq!(shared.get("web"), PluginRuntimeConfig::default());
    }

    #[test]
    fn revisions_are_per_plugin() {
        let shared = SharedPluginConfig::new(BTreeMap::from([(
            "web".to_string(),
            PluginRuntimeConfig::default(),
        )]));
        assert_eq!(shared.revision("web"), 0);
        assert_eq!(shared.replace("web", PluginRuntimeConfig::default()), 1);
        assert_eq!(shared.revision("web"), 1);
        assert_eq!(
            shared.revision("other"),
            0,
            "an unknown plugin has no revision to conflict with"
        );
    }

    #[test]
    fn a_view_reports_readiness_from_its_own_state() {
        let schema = schema();
        let mut view = PluginConfigView {
            plugin_id: "demo".into(),
            revision: 0,
            schema,
            values: BTreeMap::new(),
            secrets: BTreeMap::new(),
        };
        view.values = view.schema.defaults();
        assert!(view.group_ready("search"));
        assert_eq!(
            view.visible_fields("search").count(),
            2,
            "the hosted token belongs to a backend that is not selected"
        );
        view.values
            .insert("search.provider".into(), json!("hosted"));
        assert_eq!(view.visible_fields("search").count(), 3);
        assert!(
            !view.group_ready("search"),
            "the required token is visible and unsatisfied"
        );
        view.secrets
            .insert("search.hosted.token".into(), PluginSecretState::Environment);
        assert!(view.group_ready("search"));
    }
}
