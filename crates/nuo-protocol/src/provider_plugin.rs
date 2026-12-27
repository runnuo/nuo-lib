//! Declarative Provider Plugin schemas (`$XDG_CONFIG_HOME/nuo-server/providers/<id>/provider.toml`).
//!
//! A Provider Plugin packages a third-party or relay LLM surface as a
//! self-contained directory containing:
//!
//! 1. **Service surface declaration** (`provider.toml`): endpoint, protocols,
//!    seed models, baseline capabilities, prompt-cache rules, catalog source,
//!    and optional declarative OAuth configuration.
//! 2. **Optional Core WASM extension** (`[wasm]`): sandboxed hooks for
//!    control-plane (`fetch_usage`, `fetch_catalog`, `exchange_credential`) and
//!    data-plane pipeline (`reshape_body`, `encode_body`, `sign_request`,
//!    `transform_event`) customization.
//! 3. **Explicit capability permissions** (`[permissions]`): allowlisted egress
//!    domains, allowlisted env vars, and opt-in raw credential access.
//!
//! Pure data schemas — discovery, SHA-256 digesting, Admission evaluation, and
//! WASM execution live in `nuo-persistence` and `nuo-runtime::plugin_host::wasm`.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use crate::inference::WireProtocol;
use serde::{Deserialize, Serialize};

use crate::RetryProfile;
use crate::agent_manifest::validate_relative_asset_path;
use crate::dialects::{ProviderDialect, ResponsesState};
use crate::surface::{
    ApiRoot, CatalogShape, ProviderPromptCache, ProviderTransportSpec, RemoteCatalogSource,
};

/// Current `provider.toml` manifest schema version.
pub const PROVIDER_PLUGIN_SCHEMA_VERSION: u32 = 1;

/// Default per-call wall-clock budget for a Provider Plugin WASM hook (30 s).
pub const DEFAULT_WASM_TIMEOUT_MS: u64 = 30_000;
/// Hard upper ceiling for a Provider Plugin WASM hook timeout (120 s).
pub const MAX_WASM_TIMEOUT_MS: u64 = 120_000;
/// Default linear memory ceiling per Provider Plugin WASM call (16 MiB).
pub const DEFAULT_WASM_MAX_MEMORY_BYTES: usize = 16 * 1024 * 1024;
/// Hard upper ceiling for linear memory per Provider Plugin WASM call (64 MiB).
pub const MAX_WASM_MEMORY_BYTES: usize = 64 * 1024 * 1024;
/// Default deterministic instruction fuel budget per Provider Plugin WASM call.
pub const DEFAULT_WASM_MAX_FUEL: u64 = 10_000_000;
/// Hard upper ceiling for deterministic instruction fuel per Provider Plugin WASM call.
pub const MAX_WASM_FUEL: u64 = 1_000_000_000;

/// Validate whether a provider plugin identifier is strict kebab-case:
/// lowercase ASCII letters, digits, and single internal hyphens.
#[must_use]
pub fn is_valid_provider_id(id: &str) -> bool {
    !id.is_empty()
        && !id.starts_with('-')
        && !id.ends_with('-')
        && !id.contains("--")
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// Exact provider audio and media models exclude patterns and path traversal.
pub(crate) fn is_exact_model_id(id: &str) -> bool {
    id.len() <= 256
        && id.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.:/+@".contains(&b))
        && !id.split('/').any(|part| matches!(part, "" | "." | ".."))
}

/// Wire protocols whose executor attaches a transport pipeline, i.e. the
/// protocols on which a pipeline hook can actually run.
///
/// This is one table because "the host can execute this hook" is one fact. It is
/// the single source of truth for
/// [`ProviderPluginManifest::validate`], which refuses a manifest declaring a
/// hook the host would never call — accepting one is the worst of the three
/// states, because the author cannot distinguish it from a working hook by any
/// external observation, and the surface silently ships without the behavior it
/// declared.
///
/// Adding a protocol here is a claim about the runtime: the executor in question
/// must route its request and response paths through the pipeline. A control-plane
/// hook ([`ProviderWasmHook::is_control_plane`]) needs no pipeline and stays
/// available on every protocol.
#[must_use]
pub const fn supports_pipeline_hooks(protocol: WireProtocol) -> bool {
    matches!(
        protocol,
        WireProtocol::OpenAiChatCompletions | WireProtocol::GoogleGenerateContent
    )
}

/// Whether the host will actually execute `hook` on a surface whose routes reach
/// `protocol`.
#[must_use]
pub const fn supports_hook_on(protocol: WireProtocol, hook: ProviderWasmHook) -> bool {
    if hook.is_control_plane() {
        return true;
    }
    supports_pipeline_hooks(protocol)
}

/// Namespace a plugin's host-owned state under one conversation.
///
/// Provider semantics that span turns (a subscription gateway's session id, a
/// per-round cascade ledger, a sticky route token) are the *surface's* business,
/// not the core's. The host supplies the three facts it alone knows — which
/// plugin, which connection, which conversation — and the plugin addresses
/// opaque keys inside that scope. Nothing in the core learns what a key means.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ProviderStateScope {
    pub provider_id: String,
    pub connection: String,
    /// Conversation identity. A resumed conversation keeps its scope, so a
    /// surface that minted an id on the first turn finds it on the next.
    pub thread: String,
}

/// Host-owned, plugin-scoped key/value state for one conversation.
///
/// The store is implemented by the host (durable, transactional) and reached by
/// the guest through the `state_get` / `state_set` imports. It lives behind a
/// trait so the sandbox crate stays free of persistence dependencies.
///
/// Values are opaque strings with a bounded size; the host enforces the bound so
/// a guest cannot use its own state as unbounded storage.
pub trait ProviderStateStore: Send + Sync {
    /// Read one key. `None` means unset, which is distinct from set-to-empty.
    fn get(&self, scope: &ProviderStateScope, key: &str) -> Option<String>;

    /// Write one key. Overwrites any previous value for that key.
    fn set(&self, scope: &ProviderStateScope, key: &str, value: &str) -> Result<(), String>;
}

/// Largest value a plugin may store under one key (64 KiB).
pub const MAX_PROVIDER_STATE_VALUE_BYTES: usize = 64 * 1024;

/// Largest state key a plugin may address (256 bytes).
pub const MAX_PROVIDER_STATE_KEY_BYTES: usize = 256;

/// How a Provider Plugin's catalog model labels are produced.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ProviderDisplayPolicy {
    /// Trust published labels verbatim; fall back to bare wire id.
    #[default]
    Native,
    /// Lift bare ids structurally (e.g. `deepseek-v4.1-flash` -> `DeepSeek V4.1 Flash`).
    Structural,
}

/// Explicit transport endpoint override for a specific wire protocol.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProtocolRootSpec {
    pub protocol: WireProtocol,
    pub root_url: String,
}

/// Declarative rate card inside `provider.toml`.
///
/// A published price is transcribed once, next to the ids it belongs to, in the
/// package that publishes it. The resolver in the core is a lookup: exact id
/// first, then the declared globs in declaration order. It knows no vendor and
/// infers nothing — an id no package prices stays unpriced, which is visible,
/// rather than inheriting a neighbour's rate and silently mis-stating spend.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProviderPluginPricing {
    /// Exact wire ids this card prices (canonical id plus every retired alias).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub models: Vec<String>,
    /// Glob patterns (`*` matches any run of characters) this card prices,
    /// evaluated in declaration order after every exact id has been tried.
    ///
    /// A relay can serve a model id the vendor has not published — `gemini-9`
    /// next quarter — and a pattern keeps that route priced the way the vendor's
    /// family is, without the core carrying a `contains("gemini")` branch.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub matches: Vec<String>,
    /// The card itself: currency, context tiers, and an optional off-peak block.
    pub card: crate::pricing::ModelPricing,
}

/// `*` matches any run of characters; every other character is literal.
///
/// Deliberately not a regex: a rate card's match list has to be readable on the
/// price page it was transcribed from, and a typo must not turn into a pattern
/// that silently stops matching.
#[must_use]
pub fn glob_matches(pattern: &str, value: &str) -> bool {
    let mut rest = value;
    let mut parts = pattern.split('*').peekable();
    let mut first = true;
    while let Some(part) = parts.next() {
        if first {
            first = false;
            if !rest.starts_with(part) {
                return false;
            }
            rest = &rest[part.len()..];
            if parts.peek().is_none() {
                // A pattern with no wildcard must match exactly.
                return rest.is_empty();
            }
            continue;
        }
        if parts.peek().is_none() {
            return rest.ends_with(part);
        }
        match rest.find(part) {
            Some(at) => rest = &rest[at + part.len()..],
            None => return false,
        }
    }
    true
}

/// Declarative baseline model capability record inside `provider.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProviderPluginBaseline {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub family: Option<String>,
    #[serde(default = "default_context_window")]
    pub context_window: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_output_tokens: Option<u32>,
    /// The reasoning **encoding** this model uses, not merely on/off.
    ///
    /// `Adaptive`, `AdaptiveAlwaysOn`, and `AdaptiveOnByDefault` differ in what
    /// the wire says when the user asks for "off", so a boolean cannot carry it: a
    /// surface that declares `AdaptiveAlwaysOn` must keep a switch that the
    /// transport refuses to turn off, and one that declares `Adaptive` must let
    /// omission mean off.
    #[serde(default)]
    pub reasoning: crate::reasoning::ReasoningSupport,
    #[serde(default = "default_true")]
    pub tool_call: bool,
    /// Missing means unknown. Only an explicit false rules out image input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vision: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub protocol: Option<WireProtocol>,
    /// Reasoning depths this model accepts, shallowest first.
    ///
    /// Typed rather than free-form: a manifest that misspells a level would
    /// otherwise install a model whose ladder silently never matches.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub effort_levels: Vec<crate::effort::Effort>,
}

const fn default_context_window() -> usize {
    128_000
}

const fn default_true() -> bool {
    true
}

/// Catalog discovery strategy declared by a Provider Plugin.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ProviderPluginCatalogSpec {
    /// `"endpoint"` (default), `"wasm"`, or `"none"`.
    #[serde(default)]
    pub source: ProviderPluginCatalogMode,
    /// Wire shape when `source = "endpoint"`; defaults to deriving from `default_protocol`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shape: Option<CatalogShape>,
    /// Optional catalog API root override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root_url: Option<String>,
    /// Whether connecting this surface triggers a catalog sync immediately.
    ///
    /// Defaults to true. A surface turns it off when its catalog is not yet
    /// answerable at connect time — its account entitlements are materialized by
    /// a later step — so the sync would only warn about a list it cannot fetch.
    /// Declared rather than special-cased by id.
    #[serde(default = "default_true")]
    pub sync_on_connect: bool,
}

/// Mode for Provider Plugin remote catalog discovery.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ProviderPluginCatalogMode {
    #[default]
    Endpoint,
    Wasm,
    None,
}

/// Declarative OAuth flow kind supported natively by `nuo-model-routing::auth`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ProviderOAuthFlow {
    Pkce,
    Device,
}

/// Declarative OAuth configuration for a Provider Plugin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProviderPluginOAuthSpec {
    pub flow: ProviderOAuthFlow,
    pub client_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_secret: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub authorize_url: Option<String>,
    pub token_url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_url: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scopes: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub redirect_uri: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub extra_authorize_params: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub extra_token_params: BTreeMap<String, String>,
}

impl ProviderPluginOAuthSpec {
    pub fn validate(&self) -> Result<(), String> {
        if self.client_id.trim().is_empty() {
            return Err("auth.oauth.client_id must be non-empty".to_string());
        }
        ApiRoot::parse(&self.token_url)
            .map_err(|e| format!("invalid auth.oauth.token_url: {e}"))?;
        match self.flow {
            ProviderOAuthFlow::Pkce => {
                let Some(url) = self.authorize_url.as_deref() else {
                    return Err("auth.oauth.authorize_url is required for pkce flow".to_string());
                };
                ApiRoot::parse(url)
                    .map_err(|e| format!("invalid auth.oauth.authorize_url: {e}"))?;
            }
            ProviderOAuthFlow::Device => {
                let Some(url) = self.device_url.as_deref() else {
                    return Err("auth.oauth.device_url is required for device flow".to_string());
                };
                ApiRoot::parse(url).map_err(|e| format!("invalid auth.oauth.device_url: {e}"))?;
            }
        }
        Ok(())
    }
}

/// Optional authentication declaration inside `provider.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ProviderPluginAuthSpec {
    /// Optional OAuth configuration wired into the generic `nuo-model-routing::auth` engine.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oauth: Option<ProviderPluginOAuthSpec>,
    /// Optional API key environment variable hint (for UI / onboarding display).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_key_env: Option<String>,
}

/// Sandboxed Core WASM hooks a Provider Plugin may implement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderWasmHook {
    /// Control-plane: fetch account quota / balance (`ProviderQuotaData`).
    FetchUsage,
    /// Control-plane: fetch and parse remote model catalog (`Vec<DiscoveredModel>`).
    FetchCatalog,
    /// Control-plane: exchange or enrich credentials before outbound calls.
    ExchangeCredential,
    /// Data-plane pipeline phase 1: reshape canonical request JSON body & identity headers.
    ReshapeBody,
    /// Data-plane pipeline phase 2: encode/compress serialized request body bytes.
    EncodeBody,
    /// Data-plane pipeline phase 3: sign outbound request headers / URL.
    SignRequest,
    /// Data-plane stream framing: unwrap/transform inbound SSE frames.
    TransformEvent,
    /// Response direction: parse a non-streaming upstream body into the canonical
    /// completion, including any signature/`provider_meta` sidecar the surface mints.
    ///
    /// Without this hook the executor's own protocol parser owns the response, so a
    /// surface whose envelope it wraps (Cloud Code's `response` member, a relay's
    /// `body` member) cannot be served at all.
    ParseResponse,
    /// Response direction: classify an upstream failure into the canonical error
    /// kinds. Returning `None` defers to the executor's generic classification.
    MapError,
}

impl ProviderWasmHook {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::FetchUsage => "fetch_usage",
            Self::FetchCatalog => "fetch_catalog",
            Self::ExchangeCredential => "exchange_credential",
            Self::ReshapeBody => "reshape_body",
            Self::EncodeBody => "encode_body",
            Self::SignRequest => "sign_request",
            Self::TransformEvent => "transform_event",
            Self::ParseResponse => "parse_response",
            Self::MapError => "map_error",
        }
    }

    /// Hooks the host executes on a request's way out or a response's way in,
    /// i.e. hooks that need the protocol executor to carry a transport pipeline.
    #[must_use]
    pub const fn is_pipeline_hook(self) -> bool {
        matches!(
            self,
            Self::ReshapeBody
                | Self::EncodeBody
                | Self::SignRequest
                | Self::TransformEvent
                | Self::ParseResponse
                | Self::MapError
        )
    }

    /// Whether this hook is control-plane only: host-invoked, independent of the
    /// protocol executor, and therefore available on every surface.
    #[must_use]
    pub const fn is_control_plane(self) -> bool {
        matches!(
            self,
            Self::FetchUsage | Self::FetchCatalog | Self::ExchangeCredential
        )
    }
}

/// Core WASM extension declaration inside `provider.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProviderWasmSpec {
    /// Relative path to the `.wasm` module inside the plugin directory.
    pub module: String,
    /// Declared hooks implemented by `nuo_provider_call`.
    #[serde(default)]
    pub hooks: Vec<ProviderWasmHook>,
    /// Per-call wall-clock timeout in milliseconds (clamped to `MAX_WASM_TIMEOUT_MS`).
    #[serde(default = "default_wasm_timeout_ms")]
    pub timeout_ms: u64,
    /// Linear memory ceiling in bytes (clamped to `MAX_WASM_MAX_MEMORY_BYTES`).
    #[serde(default = "default_wasm_max_memory_bytes")]
    pub max_memory_bytes: usize,
    /// Deterministic instruction fuel budget per call (clamped to `MAX_WASM_FUEL`).
    #[serde(default = "default_wasm_max_fuel")]
    pub max_fuel: u64,
}

const fn default_wasm_timeout_ms() -> u64 {
    DEFAULT_WASM_TIMEOUT_MS
}

const fn default_wasm_max_memory_bytes() -> usize {
    DEFAULT_WASM_MAX_MEMORY_BYTES
}

const fn default_wasm_max_fuel() -> u64 {
    DEFAULT_WASM_MAX_FUEL
}

impl ProviderWasmSpec {
    pub fn validate(&self) -> Result<(), String> {
        validate_relative_asset_path(&self.module)?;
        if !self.module.ends_with(".wasm") {
            return Err(format!(
                "provider wasm module '{}' must end with '.wasm'",
                self.module
            ));
        }
        if self.hooks.is_empty() {
            return Err("provider [wasm] must declare at least one hook".to_string());
        }
        if self.timeout_ms == 0 || self.timeout_ms > MAX_WASM_TIMEOUT_MS {
            return Err(format!(
                "provider wasm timeout_ms {} must be in 1..={MAX_WASM_TIMEOUT_MS}",
                self.timeout_ms
            ));
        }
        if self.max_memory_bytes < 64 * 1024 || self.max_memory_bytes > MAX_WASM_MEMORY_BYTES {
            return Err(format!(
                "provider wasm max_memory_bytes {} must be in 65536..={MAX_WASM_MEMORY_BYTES}",
                self.max_memory_bytes
            ));
        }
        if self.max_fuel == 0 || self.max_fuel > MAX_WASM_FUEL {
            return Err(format!(
                "provider wasm max_fuel {} must be in 1..={MAX_WASM_FUEL}",
                self.max_fuel
            ));
        }
        Ok(())
    }

    #[must_use]
    pub fn has_hook(&self, hook: ProviderWasmHook) -> bool {
        self.hooks.contains(&hook)
    }

    #[must_use]
    pub fn has_pipeline_hooks(&self) -> bool {
        self.hooks.iter().any(|h| h.is_pipeline_hook())
    }
}

/// Host capability requirements declared by a Provider Plugin (`[permissions]`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ProviderPermissions {
    /// Allowlisted HTTP egress domains for WASM `http_request` calls
    /// (exact host or `"*.domain.tld"`).
    #[serde(default)]
    pub allow_domains: Vec<String>,
    /// Explicitly allowlisted environment variable names readable by WASM `env_get`.
    #[serde(default)]
    pub env_vars: Vec<String>,
    /// Whether the plugin requires direct access to the raw connection API key /
    /// bearer token (e.g. for custom HMAC request signing). Defaults to `false`:
    /// by default the host injects credentials on allowlisted `http_request` calls
    /// without exposing the raw secret to guest memory.
    #[serde(default)]
    pub raw_credential: bool,
}

impl ProviderPermissions {
    pub fn validate(&self) -> Result<(), String> {
        for domain in &self.allow_domains {
            let trimmed = domain.trim();
            if trimmed.is_empty()
                || trimmed == "*"
                || trimmed.contains('/')
                || trimmed.contains(':')
                || trimmed.contains(' ')
            {
                return Err(format!("invalid allow_domains entry '{domain}'"));
            }
        }
        for var in &self.env_vars {
            if var.trim().is_empty() || var.contains('=') || var.contains('\0') {
                return Err(format!("invalid env_vars entry '{var}'"));
            }
        }
        Ok(())
    }

    /// Whether these permissions require explicit user Admission.
    #[must_use]
    pub fn requires_admission(&self) -> bool {
        !self.allow_domains.is_empty() || !self.env_vars.is_empty() || self.raw_credential
    }

    /// Check whether `host` matches any entry in `allow_domains`.
    #[must_use]
    pub fn admits_domain(&self, host: &str) -> bool {
        let host = host.trim().to_ascii_lowercase();
        if host.is_empty() {
            return false;
        }
        self.allow_domains.iter().any(|pattern| {
            let pat = pattern.trim().to_ascii_lowercase();
            if let Some(suffix) = pat.strip_prefix("*.") {
                host.len() > suffix.len() + 1
                    && host.ends_with(suffix)
                    && host.as_bytes()[host.len() - suffix.len() - 1] == b'.'
            } else {
                host == pat
            }
        })
    }

    /// Check whether an environment variable name is explicitly allowlisted.
    #[must_use]
    pub fn admits_env_var(&self, key: &str) -> bool {
        self.env_vars.iter().any(|allowed| allowed == key)
    }
}

/// Declarative Provider Plugin manifest (`provider.toml`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ProviderPluginManifest {
    #[serde(flatten)]
    pub metadata: crate::extension::ExtensionDetails,
    /// Manifest format version (must be [`PROVIDER_PLUGIN_SCHEMA_VERSION`]).
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    /// Stable kebab-case provider identifier (must match plugin directory name).
    pub id: String,
    /// Human-readable display name.
    pub name: String,
    /// Optional semantic version string.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// Short summary shown in `/provider` listings and Admission prompts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Connection-level default API root URL (no trailing slash, no query/fragment).
    pub root_url: String,
    /// Default inference wire protocol.
    #[serde(default)]
    pub default_protocol: WireProtocol,
    /// Service behavior dialect (`standard`, `deepseek`, `openrouter`, `portable`).
    #[serde(default)]
    pub dialect: ProviderDialect,
    /// Optional User-Agent header override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_agent: Option<String>,
    /// Static default transport headers.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub headers: BTreeMap<String, String>,
    /// Headers whose value is this endpoint's ingress host (`{ingress_host}`).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub realm_headers: BTreeMap<String, String>,
    /// Session-scoped header templates (`{session_id}`, `{request_id}`).
    ///
    /// A relay that wants per-conversation stickiness declares the header names
    /// and the placeholders it needs; the transport renders them and never learns
    /// whose header it is.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub session_headers: BTreeMap<String, String>,
    /// Explicit API root overrides per wire protocol.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub protocol_roots: Vec<ProtocolRootSpec>,
    /// Per-model wire protocol overrides for multi-protocol relays.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub model_protocols: BTreeMap<String, WireProtocol>,
    /// Opt in to sharing exact baseline identities with gateway catalogs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_namespace: Option<String>,
    /// Offline seed model ids in activation/display order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub models: Vec<String>,
    /// Optional image and video generation models, separate from chat routes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media: Option<crate::media::MediaModels>,
    /// Optional duplex voice model and formats, separate from chat routes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub voice: Option<crate::voice::VoiceModel>,
    /// Optional model for proposing actions on owner-defined forms.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub computer: Option<crate::computer::ComputerModel>,
    /// Optional declarative baseline model capability records.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub baselines: Vec<ProviderPluginBaseline>,
    /// Optional declarative rate cards.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pricing: Vec<ProviderPluginPricing>,
    /// Remote model-catalog discovery configuration.
    #[serde(default)]
    pub catalog: ProviderPluginCatalogSpec,
    /// Optional declarative prompt-cache policy.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt_cache: Option<ProviderPromptCache>,
    /// Model label display policy (`native` or `structural`).
    #[serde(default)]
    pub display_policy: ProviderDisplayPolicy,
    /// Whether `/responses` persists server-side turn state.
    #[serde(default)]
    pub responses_state: ResponsesState,
    /// Retry-sensitivity profile for the universal engine retry loop.
    #[serde(default)]
    pub retry_profile: RetryProfile,
    /// Optional vendor-neutral `netune` transport profile (HTTP version / TLS profile).
    #[serde(default)]
    pub transport: ProviderTransportSpec,
    /// Optional authentication / OAuth declaration.
    #[serde(default)]
    pub auth: ProviderPluginAuthSpec,
    /// Optional Core WASM module & hook declarations.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wasm: Option<ProviderWasmSpec>,
    /// Host capability requirements for WASM execution.
    #[serde(default)]
    pub permissions: ProviderPermissions,
}

const fn default_schema_version() -> u32 {
    PROVIDER_PLUGIN_SCHEMA_VERSION
}

impl Default for ProviderPluginManifest {
    fn default() -> Self {
        Self {
            metadata: Default::default(),
            schema_version: PROVIDER_PLUGIN_SCHEMA_VERSION,
            id: String::new(),
            name: String::new(),
            version: None,
            description: None,
            root_url: String::new(),
            default_protocol: WireProtocol::OpenAiChatCompletions,
            dialect: ProviderDialect::Standard,
            user_agent: None,
            headers: BTreeMap::new(),
            realm_headers: BTreeMap::new(),
            session_headers: BTreeMap::new(),
            protocol_roots: Vec::new(),
            model_protocols: BTreeMap::new(),
            model_namespace: None,
            models: Vec::new(),
            media: None,
            voice: None,
            computer: None,
            baselines: Vec::new(),
            pricing: Vec::new(),
            catalog: ProviderPluginCatalogSpec::default(),
            prompt_cache: None,
            display_policy: ProviderDisplayPolicy::Native,
            responses_state: ResponsesState::Stateless,
            retry_profile: RetryProfile::Standard,
            transport: ProviderTransportSpec::STANDARD,
            auth: ProviderPluginAuthSpec::default(),
            wasm: None,
            permissions: ProviderPermissions::default(),
        }
    }
}

impl ProviderPluginManifest {
    /// Validate structural invariants of the manifest against its directory `dir_id`.
    pub fn validate(&mut self, dir_id: &str) -> Result<(), String> {
        self.metadata.validate()?;
        if self.schema_version != PROVIDER_PLUGIN_SCHEMA_VERSION {
            return Err(format!(
                "unsupported schema_version {} (expected {})",
                self.schema_version, PROVIDER_PLUGIN_SCHEMA_VERSION
            ));
        }
        if self.id.trim().is_empty() {
            self.id = dir_id.to_string();
        }
        if !is_valid_provider_id(&self.id) {
            return Err(format!(
                "invalid provider id '{}': must be strict kebab-case",
                self.id
            ));
        }
        if let Some(namespace) = &self.model_namespace
            && !is_valid_provider_id(namespace)
        {
            return Err(format!(
                "invalid model namespace '{namespace}': must be strict kebab-case"
            ));
        }
        if self.id != dir_id {
            return Err(format!(
                "manifest id '{}' does not match plugin directory '{}'",
                self.id, dir_id
            ));
        }
        if matches!(
            self.id.as_str(),
            "approve" | "revoke" | "list" | "inspect" | "plugins"
        ) {
            return Err(format!(
                "provider id '{}' is reserved by a /provider subcommand",
                self.id
            ));
        }
        if self.name.trim().is_empty() {
            self.name = self.id.clone();
        }
        ApiRoot::parse(&self.root_url)?;
        if !self.dialect.supports(self.default_protocol) {
            return Err(format!(
                "provider '{}' dialect does not support default_protocol '{}'",
                self.id, self.default_protocol
            ));
        }
        let mut seen_wires = std::collections::HashSet::new();
        for pr in &self.protocol_roots {
            if !seen_wires.insert(pr.protocol) {
                return Err(format!(
                    "duplicate protocol_roots entry for {}",
                    pr.protocol
                ));
            }
            ApiRoot::parse(&pr.root_url)?;
        }
        for (model_id, wire) in &self.model_protocols {
            if !self.dialect.supports(*wire) {
                return Err(format!(
                    "provider '{}' dialect does not support protocol override {} for model '{model_id}'",
                    self.id, wire
                ));
            }
        }
        if let Some(root) = &self.catalog.root_url {
            ApiRoot::parse(root)?;
        }
        if let Some(cache) = &self.prompt_cache {
            cache.validate()?;
        }
        if let Some(oauth) = &self.auth.oauth {
            oauth.validate()?;
        }
        self.transport.validate()?;
        if let Some(media) = &self.media {
            media.validate()?;
        }
        if let Some(voice) = &self.voice {
            voice.validate()?;
        }
        if let Some(computer) = &self.computer {
            computer.validate()?;
        }
        for (index, row) in self.pricing.iter().enumerate() {
            if row.models.is_empty() && row.matches.is_empty() {
                // A card nothing can reach is a transcription mistake: it would
                // look like the surface is priced while every route resolves
                // unpriced.
                return Err(format!(
                    "provider '{}': pricing entry {index} names neither a model nor a pattern",
                    self.id
                ));
            }
            row.card.validate().map_err(|error| {
                format!("provider '{}': pricing entry {index}: {error}", self.id)
            })?;
            for pattern in &row.matches {
                if pattern.is_empty() {
                    return Err(format!(
                        "provider '{}': pricing entry {index} has an empty pattern",
                        self.id
                    ));
                }
            }
        }
        if let Some(wasm) = &self.wasm {
            wasm.validate()?;
            if wasm.has_pipeline_hooks() {
                // Collect every protocol this surface can actually route to: the
                // default, any per-model override, and any explicit root. A
                // pipeline hook declared on a surface that reaches a protocol whose
                // executor attaches no pipeline would fire for some models and
                // silently not fire for others.
                let mut protocols = vec![self.default_protocol];
                protocols.extend(self.model_protocols.values().copied());
                protocols.extend(self.protocol_roots.iter().map(|root| root.protocol));
                protocols.sort_by_key(|protocol| protocol.as_str());
                protocols.dedup();
                for hook in wasm.hooks.iter().filter(|h| h.is_pipeline_hook()) {
                    if let Some(unsupported) = protocols
                        .iter()
                        .find(|protocol| !supports_hook_on(**protocol, *hook))
                    {
                        return Err(format!(
                            "provider '{}': hook '{}' is declared but the host runs no \
                             pipeline on protocol '{}'; a hook that never fires is rejected \
                             rather than silently ignored",
                            self.id,
                            hook.as_str(),
                            unsupported
                        ));
                    }
                }
            }
        }
        if self.catalog.source == ProviderPluginCatalogMode::Wasm {
            let has_hook = self
                .wasm
                .as_ref()
                .is_some_and(|w| w.has_hook(ProviderWasmHook::FetchCatalog));
            if !has_hook {
                return Err(
                    "catalog.source = \"wasm\" requires [wasm] with hook \"fetch_catalog\""
                        .to_string(),
                );
            }
        }
        self.permissions.validate()?;
        Ok(())
    }

    /// Resolve the canonical [`RemoteCatalogSource`] declared by this plugin.
    #[must_use]
    pub fn resolve_catalog_source(&self) -> RemoteCatalogSource {
        match self.catalog.source {
            ProviderPluginCatalogMode::Endpoint => {
                let shape = self
                    .catalog
                    .shape
                    .unwrap_or_else(|| CatalogShape::from_wire_protocol(self.default_protocol));
                RemoteCatalogSource::Endpoint(shape)
            }
            ProviderPluginCatalogMode::Wasm => RemoteCatalogSource::Plugin(self.id.clone()),
            ProviderPluginCatalogMode::None => RemoteCatalogSource::None,
        }
    }

    /// Whether this plugin requires explicit user Admission against its SHA-256
    /// content digest before its WASM hooks, custom transport profile, or
    /// elevated permissions may run.
    #[must_use]
    pub fn requires_admission(&self) -> bool {
        self.wasm.is_some()
            || self.permissions.requires_admission()
            || !self.transport.is_standard()
    }

    #[must_use]
    pub fn has_wasm_hook(&self, hook: ProviderWasmHook) -> bool {
        self.wasm.as_ref().is_some_and(|w| w.has_hook(hook))
    }
}

/// A discovered, validated Provider Plugin package loaded from disk, together
/// with its deterministic SHA-256 content digest and pre-loaded WASM bytes.
#[derive(Debug, Clone)]
pub struct ResolvedProviderPlugin {
    pub manifest: ProviderPluginManifest,
    /// Canonical directory of the installed package.
    pub package_dir: PathBuf,
    /// Deterministic SHA-256 hex digest covering `provider.toml` and optional `.wasm`.
    pub content_digest: String,
    /// Raw `.wasm` bytes read from disk during digest computation (prevents TOCTOU).
    pub wasm_bytes: Option<Arc<[u8]>>,
}

impl ResolvedProviderPlugin {
    #[must_use]
    pub fn requires_admission(&self) -> bool {
        self.manifest.requires_admission()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn baseline_vision_round_trips_missing_true_and_false() {
        for vision in [None, Some(true), Some(false)] {
            let mut input = serde_json::json!({"id":"model"});
            if let Some(value) = vision {
                input["vision"] = value.into();
            }
            let row: ProviderPluginBaseline = serde_json::from_value(input).unwrap();
            assert_eq!(row.vision, vision);
            assert_eq!(
                serde_json::to_value(row).unwrap().get("vision").cloned(),
                vision.map(Into::into)
            );
        }
    }

    #[test]
    fn valid_pure_declarative_manifest_requires_no_admission() {
        let mut manifest: ProviderPluginManifest = toml::from_str(
            r#"
            schema_version = 1
            id = "opencode-zen"
            name = "OpenCode Zen"
            root_url = "https://opencode.ai/zen/v1"
            default_protocol = "openai-chat-completions"
            models = ["deepseek-v4.1-flash", "glm-5.3-flash"]
            "#,
        )
        .expect("parse provider.toml");
        manifest.validate("opencode-zen").expect("validate");
        assert!(!manifest.requires_admission());
        assert_eq!(
            manifest.resolve_catalog_source(),
            RemoteCatalogSource::Endpoint(CatalogShape::OpenAi)
        );
    }

    #[test]
    fn wasm_manifest_requires_admission_and_validates_hooks() {
        let mut manifest: ProviderPluginManifest = toml::from_str(
            r#"
            schema_version = 1
            id = "opencode-go"
            name = "OpenCode Go"
            root_url = "https://opencode.ai/zen/go/v1"
            default_protocol = "openai-responses"
            dialect = "portable"

            [wasm]
            module = "plugin.wasm"
            hooks = ["fetch_usage"]

            [permissions]
            allow_domains = ["opencode.ai"]
            "#,
        )
        .expect("parse provider.toml");
        manifest.validate("opencode-go").expect("validate");
        assert!(manifest.requires_admission());
        assert!(manifest.has_wasm_hook(ProviderWasmHook::FetchUsage));
        assert!(manifest.permissions.admits_domain("opencode.ai"));
        assert!(!manifest.permissions.admits_domain("evil.example.com"));
    }

    /// A plugin may not take a `/provider` subcommand's name: its id doubles as a
    /// command argument, and `plugins`/`list` would become ambiguous.
    ///
    /// A *surface* id is not reserved this way — a provider package is an
    /// embedded package, and the registry refuses to let an installed package
    /// shadow an embedded one by comparing resolved ids, which does not need a
    /// compile-time list.
    #[test]
    fn rejects_subcommand_names_as_provider_ids() {
        for reserved in ["list", "approve", "revoke", "inspect", "plugins"] {
            let manifest = format!(
                r#"
                schema_version = 1
                id = "{reserved}"
                name = "Collides"
                root_url = "https://example.com/v1"
                "#,
            );
            let mut manifest: ProviderPluginManifest = toml::from_str(&manifest).expect("parse");
            let err = manifest.validate(reserved).unwrap_err();
            assert!(err.contains("subcommand"), "{reserved}: {err}");
        }
    }

    /// A data-plane hook the host cannot execute is a lie the author cannot
    /// detect: the manifest parses, Admission passes, the surface ships, and the
    /// identity the hook was meant to stamp never reaches the wire.
    #[test]
    fn rejects_data_plane_hooks_on_a_protocol_without_a_pipeline() {
        let mut manifest: ProviderPluginManifest = toml::from_str(
            r#"
            schema_version = 1
            id = "relay-antigravity"
            name = "Relay Antigravity"
            root_url = "https://relay.example.com"
            default_protocol = "anthropic-messages"

            [wasm]
            module = "plugin.wasm"
            hooks = ["fetch_catalog", "reshape_body"]
            "#,
        )
        .expect("parse");
        let err = manifest.validate("relay-antigravity").unwrap_err();
        assert!(
            err.contains("anthropic-messages"),
            "the error must name the protocol the host cannot pipeline: {err}"
        );
        assert!(err.contains("never fires"), "{err}");
    }

    /// The generate-content executor attaches the pipeline too, so a surface that
    /// wraps that protocol may declare the response-direction hooks it needs.
    #[test]
    fn admits_pipeline_hooks_on_the_google_generate_content_surface() {
        let mut manifest: ProviderPluginManifest = toml::from_str(
            r#"
            schema_version = 1
            id = "relay-agy"
            name = "Relay Antigravity"
            root_url = "https://relay.example.com"
            default_protocol = "google-generate-content"

            [wasm]
            module = "plugin.wasm"
            hooks = ["fetch_catalog", "reshape_body", "transform_event", "parse_response", "map_error"]
            "#,
        )
        .expect("parse");
        manifest.validate("relay-agy").expect("validate");
    }

    /// The error names the offending hook, not just the protocol: a manifest with
    /// five hooks must say which one the host would never call.
    #[test]
    fn rejects_a_never_exercised_hook_by_name() {
        let mut manifest: ProviderPluginManifest = toml::from_str(
            r#"
            schema_version = 1
            id = "relay-anthropic"
            name = "Relay Anthropic"
            root_url = "https://relay.example.com/v1"
            default_protocol = "anthropic-messages"

            [wasm]
            module = "plugin.wasm"
            hooks = ["fetch_usage", "parse_response"]
            "#,
        )
        .expect("parse");
        let err = manifest.validate("relay-anthropic").unwrap_err();
        assert!(err.contains("parse_response"), "{err}");
        assert!(err.contains("anthropic-messages"), "{err}");
    }

    /// The same hook is admitted on a protocol whose executor runs the pipeline.
    #[test]
    fn admits_data_plane_hooks_on_a_pipelined_protocol() {
        let mut manifest: ProviderPluginManifest = toml::from_str(
            r#"
            schema_version = 1
            id = "relay-chat"
            name = "Relay Chat"
            root_url = "https://relay.example.com/v1"
            default_protocol = "openai-chat-completions"

            [wasm]
            module = "plugin.wasm"
            hooks = ["fetch_catalog", "reshape_body"]
            "#,
        )
        .expect("parse");
        manifest.validate("relay-chat").expect("validate");
    }

    /// A per-model protocol override reaches a protocol the host cannot
    /// pipeline, so the hook would fire for some models and not others.
    #[test]
    fn rejects_data_plane_hooks_when_a_model_override_has_no_pipeline() {
        let mut manifest: ProviderPluginManifest = toml::from_str(
            r#"
            schema_version = 1
            id = "relay-mixed"
            name = "Relay Mixed"
            root_url = "https://relay.example.com/v1"
            default_protocol = "openai-chat-completions"
            model_protocols = { "claude-sonnet-4-6" = "anthropic-messages" }

            [wasm]
            module = "plugin.wasm"
            hooks = ["reshape_body"]
            "#,
        )
        .expect("parse");
        let err = manifest.validate("relay-mixed").unwrap_err();
        assert!(err.contains("anthropic-messages"), "{err}");
    }

    /// Control-plane hooks are host-invoked and need no pipeline, so they stay
    /// admitted on every protocol.
    #[test]
    fn admits_control_plane_hooks_on_any_protocol() {
        let mut manifest: ProviderPluginManifest = toml::from_str(
            r#"
            schema_version = 1
            id = "relay-google"
            name = "Relay Google"
            root_url = "https://relay.example.com"
            default_protocol = "google-generate-content"

            [wasm]
            module = "plugin.wasm"
            hooks = ["fetch_catalog", "fetch_usage"]
            "#,
        )
        .expect("parse");
        manifest.validate("relay-google").expect("validate");
    }
}
