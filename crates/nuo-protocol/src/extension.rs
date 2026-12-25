//! Common, untrusted package metadata. Project this from the original manifest
//! before applying runtime defaults. Each kind still validates its own schema.
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtensionMetadata {
    pub schema_version: u32,
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    #[serde(flatten)]
    pub details: ExtensionDetails,
}

/// Optional publisher declarations. Never use these for identity or admission.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtensionDetails {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repository: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub homepage: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub documentation: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keywords: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub authors: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
}

fn text(value: &str, limit: usize) -> bool {
    !value.is_empty()
        && value.len() <= limit
        && value.trim() == value
        && !value.chars().any(char::is_control)
}

impl ExtensionDetails {
    pub fn validate(&self) -> Result<(), String> {
        if let Some(value) = &self.license
            && (!text(value, 256) || spdx::Expression::parse(value).is_err())
        {
            return Err("invalid SPDX license expression".into());
        }
        for (field, value) in [
            ("repository", &self.repository),
            ("homepage", &self.homepage),
            ("documentation", &self.documentation),
        ] {
            if let Some(value) = value
                && (!text(value, 2048)
                    || !url::Url::parse(value).is_ok_and(|url| {
                        url.scheme() == "https"
                            && url.has_host()
                            && url.username().is_empty()
                            && url.password().is_none()
                    }))
            {
                return Err(format!("expected an HTTPS {field} URL without credentials"));
            }
        }
        for (key, values, limit) in [
            ("keywords", &self.keywords, 64),
            ("authors", &self.authors, 128),
        ] {
            if values.len() > 32
                || values
                    .iter()
                    .enumerate()
                    .any(|(i, v)| !text(v, limit) || values[..i].contains(v))
            {
                return Err(format!("invalid or duplicate {key}"));
            }
        }
        if self.icon.as_deref().is_some_and(|s| s != "icon.png") {
            return Err("icon must be the package-local icon.png".into());
        }
        Ok(())
    }
}

impl ExtensionMetadata {
    pub fn validate(&self) -> Result<(), String> {
        if self.schema_version == 0 {
            return Err("invalid schema_version".into());
        }
        if !crate::is_valid_agent_definition_id(&self.id) {
            return Err("invalid extension id".into());
        }
        if !text(&self.name, 96) {
            return Err("invalid extension name".into());
        }
        if self.version.len() > 64 || semver::Version::parse(&self.version).is_err() {
            return Err("expected a SemVer extension version".into());
        }
        if !text(&self.description, 1024) {
            return Err("invalid extension description".into());
        }
        self.details.validate()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn package_contract() {
        let example = json!({"schema_version":1,"id":"tool-kit","name":"工具","version":"1.0.0-rc.1+local","description":"A toolkit","license":"MIT OR Apache-2.0","authors":["Ada"],"repository":"https://example.org/tools","icon":"icon.png","runtime":"stdio"});
        let valid = |v: &serde_json::Value| {
            ExtensionMetadata::deserialize(v).is_ok_and(|m| m.validate().is_ok())
        };
        assert!(valid(&example));
        for field in ["schema_version", "id", "name", "version", "description"] {
            let mut v = example.clone();
            v.as_object_mut().unwrap().remove(field);
            assert!(!valid(&v), "{field}");
        }
        for (key, value) in [
            ("schema_version", json!(0)),
            ("id", json!("a--b")),
            ("name", json!(" ")),
            ("version", json!("01.0.0")),
            ("description", json!("a\nb")),
            ("keywords", json!(["a", "a"])),
            ("license", json!("nonsense")),
            ("homepage", json!("javascript:alert(1)")),
            ("repository", json!("https://a:b@example.org")),
            ("icon", json!("../icon.png")),
        ] {
            let mut v = example.clone();
            v[key] = value;
            assert!(!valid(&v), "{key}");
        }
    }
}
