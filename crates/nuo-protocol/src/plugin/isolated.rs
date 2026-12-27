//! Closed manifest for an untrusted, standalone, pure calculation tool.
//! The runtime name must be unknown to hosts that only support trusted stdio.
use crate::{BuiltinTool, extension::ExtensionMetadata, is_valid_tool_name};
use semver::Version;
use serde::Deserialize;
use serde_json::{Value, json};

pub const RUNTIME: &str = "isolated-stdio";

/// No implicit defaults, callbacks, configuration, package dependencies or
/// permission extensions. Each package exports one stable name derived from its ID.
pub fn validate(manifest: &Value) -> Result<(), String> {
    let fields = manifest.as_object().ok_or("expected a tool manifest")?;
    if fields.keys().any(|key| {
        !matches!(
            key.as_str(),
            "schema_version"
                | "id"
                | "name"
                | "version"
                | "description"
                | "license"
                | "repository"
                | "homepage"
                | "documentation"
                | "keywords"
                | "authors"
                | "runtime"
                | "command"
                | "permissions"
                | "provides"
        )
    }) {
        return Err("unsupported isolated tool manifest field".into());
    }
    let metadata = ExtensionMetadata::deserialize(manifest)
        .map_err(|_| "expected complete isolated tool metadata")?;
    metadata.validate()?;
    if metadata.schema_version != 1 || manifest["runtime"] != RUNTIME {
        return Err("expected isolated-stdio schema 1".into());
    }
    let id = &metadata.id;
    let name = id.replace('-', "_");
    if id.len() > 64
        || !is_valid_tool_name(&name)
        || BuiltinTool::from_name(&name).is_some()
        || manifest["provides"] != json!({"tools":[name]})
        || manifest["command"] != json!([format!("bin/{id}")])
    {
        return Err(
            "expected a single non-builtin tool and bin/<id> executable matching the package ID"
                .into(),
        );
    }
    if manifest["permissions"] != json!({"confined":true}) {
        return Err("isolated tools require confined=true and no other permissions".into());
    }
    Ok(())
}

/// Call only for a replacement. New bytes require an actual SemVer advance.
/// Reinstalling the same revision is handled separately by the host.
pub fn validate_upgrade(current: &Value, next: &Value) -> Result<(), String> {
    validate(current)?;
    validate(next)?;
    let version = |m: &Value| {
        m["version"]
            .as_str()
            .and_then(|s| Version::parse(s).ok())
            .ok_or("invalid isolated tool version")
    };
    if current["id"] != next["id"] || !version(next)?.cmp_precedence(&version(current)?).is_gt() {
        return Err(
            "isolated replacement requires the same ID and a higher SemVer precedence".into(),
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Value {
        json!({
            "schema_version":1, "id":"sealed-math", "name":"Sealed math", "version":"1.0.0",
            "description":"Multiply two integers.", "runtime":"isolated-stdio",
            "command":["bin/sealed-math"], "provides":{"tools":["sealed_math"]},
            "permissions":{"confined":true}
        })
    }

    #[test]
    fn one_executable_and_export_are_bound_to_the_package() {
        validate(&sample()).unwrap();
        for (key, value) in [
            ("schema_version", json!(2)),
            ("runtime", json!("stdio")),
            ("id", json!("other")),
            ("command", json!(["bin/../sealed-math"])),
            ("command", json!(["bin/sealed-math", "extra"])),
            ("provides", json!({"tools":["sealed_math","another"]})),
            ("provides", json!({"tools":["sealed_math"],"agents":[]})),
            ("version", json!("1")),
        ] {
            let mut m = sample();
            m[key] = value;
            assert!(validate(&m).is_err(), "{key}");
        }
        let mut builtin = sample();
        builtin["id"] = json!("execute-command");
        builtin["command"] = json!(["bin/execute-command"]);
        builtin["provides"] = json!({"tools":["execute_command"]});
        assert!(validate(&builtin).is_err());
    }

    #[test]
    fn no_extra_authority_or_dependencies_are_accepted() {
        for key in ["fs_read", "fs_write", "config", "network", "exec", "future"] {
            let mut manifest = sample();
            manifest["permissions"][key] = json!(true);
            assert!(validate(&manifest).is_err());
        }
        for key in ["config", "dependencies", "bindings", "ui", "env", "unknown"] {
            let mut manifest = sample();
            manifest[key] = json!({});
            assert!(validate(&manifest).is_err());
        }
        for value in [json!({}), json!({"confined":false}), Value::Null] {
            let mut manifest = sample();
            manifest["permissions"] = value;
            assert!(validate(&manifest).is_err());
        }
    }

    #[test]
    fn upgrades_preserve_identity_and_require_strict_version_precedence() {
        let current = sample();
        let mut next = sample();
        for version in ["0.9.9", "1.0.0", "1.0.0+rebuild", "1.0.0-beta", "bad"] {
            next["version"] = json!(version);
            assert!(validate_upgrade(&current, &next).is_err(), "{version}");
        }
        next["version"] = json!("1.0.1");
        validate_upgrade(&current, &next).unwrap();
        next["runtime"] = json!("stdio");
        assert!(validate_upgrade(&current, &next).is_err());
        next["runtime"] = json!(RUNTIME);
        next["id"] = json!("other");
        next["command"] = json!(["bin/other"]);
        next["provides"] = json!({"tools":["other"]});
        validate(&next).unwrap();
        assert!(validate_upgrade(&current, &next).is_err());
    }
}
