//! Builtin seed/baseline model lists for the shipped model providers.
//!
//! Pure static data shared by the server (catalog reconciliation) and the
//! frontend (add-connection chooser). Single source of truth.
pub const ANTHROPIC_BUILTIN_MODELS: &[&str] = &[
    "claude-fable-5",
    "claude-sonnet-5",
    "claude-opus-4-8",
    "claude-sonnet-4-6",
    "claude-haiku-4-5-20251001",
];

pub const GOOGLE_BUILTIN_MODELS: &[&str] = &[
    // Gemini 4
    "gemini-4-neon",
    "gemini-4-argon",
    "gemini-4-hydrogen",
    "gemini-4-carbon",
    // Gemini 3.x
    "gemini-3.8-flash",
    "gemini-3.7-flash",
    "gemini-3.5-flash",
    "gemini-3-pro-preview",
    "gemini-3-flash-preview",
    "gemini-3.1-pro-preview",
    "gemini-3.1-pro-preview-customtools",
    "gemini-3.1-flash-lite",
    // Gemini 2.5
    "gemini-2.5-flash",
    "gemini-2.5-pro",
    "gemini-2.5-flash-lite",
    // Gemini 2.0 (still widely served by relays)
    "gemini-2.0-flash",
];

pub const OPENAI_BUILTIN_MODELS: &[&str] = &[
    "gpt-5.6-sol",
    "gpt-5.6-terra",
    "gpt-5.6-luna",
    "gpt-5.5",
    "gpt-5.4",
    "gpt-5.4-mini",
];

use serde::{Deserialize, Serialize};

/// A first-class user-declared model provider surface.
///
/// Declares the physical transport endpoint, default protocol, catalog discovery,
/// dialect, and client identity preset for a custom LLM service surface (e.g.
/// corporate relay, local vLLM, or self-hosted gateway).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UserDeclaredProvider {
    /// Optional human-readable display label.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Root API URL (e.g. `https://relay.example.com/v1`, without trailing slash).
    pub root_url: String,
    /// Default wire transport protocol (e.g. `chat-completions`, `responses`, `anthropic-messages`, `google-gemini`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_protocol: Option<crate::inference::WireProtocol>,
    /// Optional User-Agent override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_agent: Option<String>,
    /// Optional custom headers to send on requests.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub headers: Option<std::collections::BTreeMap<String, String>>,
    /// Environment variable holding this surface's API key.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_key_env: Option<String>,
    /// Headers whose value is this endpoint's ingress host (`{ingress_host}`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub realm_headers: Option<std::collections::BTreeMap<String, String>>,
    /// Session-scoped header templates (`{session_id}`, `{request_id}`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_headers: Option<std::collections::BTreeMap<String, String>>,
    /// Catalog discovery format: `openai`, `anthropic`, `google`, `none`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub catalog: Option<crate::surface::RemoteCatalogSource>,
    /// Typed service dialect, inherited independently of model protocol.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dialect: Option<crate::dialects::ProviderDialect>,
    /// Optional explicit transport endpoints, keyed by model wire protocol.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub protocol_roots: Vec<(crate::inference::WireProtocol, String)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub catalog_root_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt_cache: Option<crate::surface::ProviderPromptCache>,
    /// Optional retry-sensitivity profile (`standard`, `conservative`, `relay`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_profile: Option<crate::RetryProfile>,
}

impl UserDeclaredProvider {
    pub fn validate(&self, id: &str) -> Result<(), String> {
        if id.is_empty() || id.trim() != id {
            return Err("provider id must be nonempty and trimmed".into());
        }
        // A user declaration may not take over a packaged surface: the registry
        // refuses to let an installed package or a declaration shadow an id it
        // already resolved, so the check lives where the resolved set lives. Here
        // the only thing to reject is a declaration naming an id it cannot own.
        if canonical_provider_id(id).as_deref() != Some(id) {
            return Err(format!(
                "provider `{id}` is an alias of a different surface; declare the canonical id"
            ));
        }
        crate::surface::ApiRoot::parse(&self.root_url)?;
        if let Some(cache) = &self.prompt_cache {
            cache.validate()?;
        }
        if let Some(root) = &self.catalog_root_url {
            crate::surface::ApiRoot::parse(root)?;
        }
        let mut wires = std::collections::HashSet::new();
        for (wire, root) in &self.protocol_roots {
            if !wires.insert(*wire) {
                return Err(format!("duplicate protocol root for {wire}"));
            }
            crate::surface::ApiRoot::parse(root)?;
        }
        if !self.dialect.unwrap_or_default().supports(
            self.default_protocol
                .unwrap_or(crate::inference::WireProtocol::OpenAiChatCompletions),
        ) {
            return Err(format!(
                "provider `{id}` has an incompatible default protocol"
            ));
        }
        Ok(())
    }
}

// ═════════════════════════════════════════════════════════════════════════════
// Model provider ids — contract vocabulary
// ═════════════════════════════════════════════════════════════════════════════

/// Historical id → current id, for datastores written before a rename.
///
/// A pure alias map: it says nothing about what is *installed*, so a stored
/// connection keeps resolving when its surface is delivered as a Provider Plugin
/// that has not been loaded yet. Whether an id names a surface at all is a
/// question for the registry, not for this table.
pub fn canonical_provider_id(id: &str) -> Option<String> {
    let canonical = match id {
        "xai-oauth" => "xai",
        "kimi" => "kimi-code",
        "google-ai-studio" | "ai-studio" | "google-studio" | "gemini" => "google",
        "" => return None,
        other => other,
    };
    Some(canonical.to_string())
}

/// Resolve a provider id's current spelling.
///
/// This module no longer carries a provider vocabulary: a surface's label,
/// endpoints, User-Agent, and seed models are its package's `provider.toml`
/// (ADR-0001). What remains here is the one thing a *datastore* needs — the alias
/// map above — so a stored id keeps canonicalizing before its package is loaded.
#[cfg(test)]
mod provider_id_tests {
    use super::*;

    /// A stored id keeps resolving when its surface is delivered as a Provider
    /// Plugin that has not been loaded yet: canonicalization is an alias map, not
    /// an installed-set check.
    #[test]
    fn legacy_ids_canonicalize_without_consulting_an_installed_set() {
        assert_eq!(
            canonical_provider_id("google-ai-studio").as_deref(),
            Some("google")
        );
        assert_eq!(canonical_provider_id("gemini").as_deref(), Some("google"));
        assert_eq!(canonical_provider_id("kimi").as_deref(), Some("kimi-code"));
        assert_eq!(canonical_provider_id("xai-oauth").as_deref(), Some("xai"));
        assert_eq!(
            canonical_provider_id("deepseek").as_deref(),
            Some("deepseek")
        );
        assert_eq!(
            canonical_provider_id("some-relay").as_deref(),
            Some("some-relay")
        );
        assert!(canonical_provider_id("").is_none());
    }

    /// A provider id names a service surface: never an auth mode, never a
    /// protocol. The alias targets obey the same rule, so a rename cannot smuggle
    /// one in.
    #[test]
    fn surface_ids_never_encode_protocol_or_auth() {
        for id in [
            "xai",
            "xai-oauth",
            "kimi-code",
            "kimi",
            "google",
            "google-ai-studio",
            "deepseek",
        ] {
            let canonical = canonical_provider_id(id).expect("known alias");
            assert!(
                !canonical.ends_with("-oauth") && !canonical.ends_with("-compatible"),
                "{id} canonicalizes to {canonical}, which encodes an auth mode"
            );
        }
    }
}
