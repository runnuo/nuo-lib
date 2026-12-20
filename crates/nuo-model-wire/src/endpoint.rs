//! Shared connection configuration and typed request/response carriers.
//!
//! Every concrete provider carries the same connection fields —
//! `credentials`, `model`, `base_url`, `client_profile`, `id`.
//! [`Endpoint`] factors that out so each provider struct keeps only the fields
//! unique to its wire format.
use std::sync::Arc;

use nuo_protocol::SecretString;
use nuo_protocol::auth::{CredentialSource, ResolvedAuth, static_credential};

/// The connection fields every provider shares.
///
/// A provider-specific struct embeds this as `pub endpoint: Endpoint` and adds
/// only its wire-format-unique fields (e.g. Anthropic's `max_tokens` /
/// `thinking`). `id` is the stable provider/solution id surfaced via
/// [`nuo_protocol::capability::Provider::provider_id`] so assistant responses can be
/// attributed to the logical channel even after a mid-session switch.
#[derive(Clone)]
pub struct Endpoint {
    /// Dynamic or static credential source.
    pub credentials: Arc<dyn CredentialSource>,
    /// Model id sent on the wire (`model` field of the request body).
    pub model: String,
    /// Full endpoint URL. For OpenAI/Anthropic this is the chat-completions /
    /// `/messages` path; for Google it is the versioned base
    /// (`.../v1beta`) to which the per-call model path is appended.
    pub base_url: String,
    /// Resolved User-Agent header value sent with requests.
    pub user_agent: String,
    /// Resolved custom HTTP headers sent with requests.
    pub headers: Vec<(String, String)>,
    /// Header templates whose value is derived from this endpoint's own ingress
    /// host, declared by the surface (`[realm_headers]`).
    ///
    /// A realm header must name the account realm the request rides, which is the
    /// host the request is sent to. Declaring `name = "{ingress_host}"` makes it
    /// structurally incapable of disagreeing with that host, and keeps the
    /// transport from recognizing whose header it is.
    pub realm_headers: Vec<(String, String)>,
    /// Stable attribution id (`provider_id()`).
    pub id: String,
    /// Session-scoped header **templates** the surface declares.
    ///
    /// A value may reference `{session_id}` (the conversation's sticky id) or
    /// `{request_id}` (a fresh per-request id); anything else is sent literally.
    /// The declaration lives in the surface's package, so this layer carries
    /// templates and renders them — it never knows which vendor wants which
    /// header names.
    pub session_headers: Vec<(String, String)>,
    /// Optional session identifier for sticky routing / session affinity.
    pub session_id: Option<String>,
    pub(crate) fallback_session_id: Arc<std::sync::OnceLock<String>>,
    /// The catalog the model came from, as the provider names it (Qoder's
    /// `source`: `"system"` / `"custom"`). Carried on the wire by dialects
    /// whose surface declares a `CatalogSource` model carrier. Empty when the
    /// catalog advertises no provenance.
    pub catalog_source: String,
    /// The model's display label from the catalog, when it publishes one.
    /// Presentation only — it never becomes the wire identity, but
    /// a dialect whose surface declares a `DisplayName` carrier stamps it into
    /// the request envelope's `model_config.display_name`.
    pub display_name: String,
    /// Lazily derived ingress host (`base_url`'s authority, ports stripped).
    /// Feeds the CodeBuddy `X-Domain` realm header.
    ingress_host: std::sync::OnceLock<String>,
}

impl Endpoint {
    /// Construct an endpoint with a dynamic [`CredentialSource`].
    pub fn new(
        credentials: Arc<dyn CredentialSource>,
        model: impl Into<String>,
        base_url: impl Into<String>,
        id: impl Into<String>,
    ) -> Self {
        Self {
            credentials,
            model: model.into(),
            base_url: base_url.into(),
            user_agent: crate::NUO_USER_AGENT.to_string(),
            headers: Vec::new(),
            realm_headers: Vec::new(),
            id: id.into(),
            session_headers: Vec::new(),
            session_id: None,
            fallback_session_id: Arc::new(std::sync::OnceLock::new()),
            catalog_source: String::new(),
            display_name: String::new(),
            ingress_host: std::sync::OnceLock::new(),
        }
    }

    /// Declare the model's catalog provenance (the `source` the provider names)
    /// and its display label.
    pub fn with_catalog_provenance(
        mut self,
        catalog_source: impl Into<String>,
        display_name: impl Into<String>,
    ) -> Self {
        self.catalog_source = catalog_source.into();
        self.display_name = display_name.into();
        self
    }

    /// Construct an endpoint with a static API key string.
    pub fn from_static_key(
        api_key: impl Into<SecretString>,
        model: impl Into<String>,
        base_url: impl Into<String>,
        id: impl Into<String>,
    ) -> Self {
        Self::new(static_credential(api_key), model, base_url, id)
    }

    /// Construct an endpoint with dynamic credentials (alias for [`Self::new`]).
    pub fn with_credentials(
        credentials: Arc<dyn CredentialSource>,
        model: impl Into<String>,
        base_url: impl Into<String>,
        id: impl Into<String>,
    ) -> Self {
        Self::new(credentials, model, base_url, id)
    }

    /// Attach a dynamic credential source to this endpoint.
    pub fn with_credentials_source(mut self, credentials: Arc<dyn CredentialSource>) -> Self {
        self.credentials = credentials;
        self
    }

    /// Resolve the live authentication credentials for an outbound request.
    pub async fn resolve_auth(&self) -> Result<ResolvedAuth, String> {
        self.credentials.resolve_auth().await
    }

    /// Refresh in reaction to a rejection of the token used by this request.
    pub async fn force_refresh_auth_after(
        &self,
        rejected_access: &nuo_protocol::SecretString,
    ) -> Result<ResolvedAuth, String> {
        self.credentials
            .force_refresh_after_rejection(rejected_access)
            .await
    }

    /// Whether this endpoint uses dynamic negotiated credentials.
    pub fn is_negotiated(&self) -> bool {
        self.credentials.is_negotiated()
    }

    /// Set the User-Agent header value.
    pub fn with_user_agent(mut self, user_agent: impl Into<String>) -> Self {
        self.user_agent = user_agent.into();
        self
    }

    /// Set the User-Agent in place.
    pub fn set_user_agent(&mut self, user_agent: impl Into<String>) {
        self.user_agent = user_agent.into();
    }

    /// Attach an extra HTTP header to this endpoint.
    pub fn with_header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.headers.push((name.into(), value.into()));
        self
    }

    /// Attach extra HTTP headers to this endpoint.
    pub fn with_headers(mut self, headers: impl IntoIterator<Item = (String, String)>) -> Self {
        self.headers.extend(headers);
        self
    }

    /// Stamp an attribution id after construction.
    pub fn with_id(mut self, id: String) -> Self {
        self.id = id;
        self
    }

    /// Stamp the attribution id in place.
    pub fn set_id(&mut self, id: String) {
        self.id = id;
    }

    /// Stamp a session identifier onto this endpoint for sticky routing / session affinity.
    pub fn with_session_id(mut self, session_id: impl Into<String>) -> Self {
        self.session_id = Some(session_id.into());
        self
    }

    /// Stamp a session identifier in place.
    pub fn set_session_id(&mut self, session_id: Option<String>) {
        self.session_id = session_id;
    }

    /// The explicitly configured session identifier, if any.
    pub fn session_id(&self) -> Option<&str> {
        self.session_id.as_deref()
    }

    /// Return an effective session identifier for affinity and sticky routing.
    pub fn effective_session_id(&self) -> &str {
        if let Some(id) = self.session_id.as_deref()
            && !id.trim().is_empty()
        {
            return id;
        }
        self.fallback_session_id
            .get_or_init(|| format!("ses_{}", uuid::Uuid::new_v4().simple()))
            .as_str()
    }

    /// Render the surface's declared session-header templates.
    ///
    /// Placeholders: `{session_id}` expands to the conversation's sticky id,
    /// `{request_id}` to a fresh per-request id. A value with no placeholder is a
    /// constant. Rendering is the whole mechanism — a surface that wants
    /// `x-session-affinity` declares it, and one that wants
    /// `req_{request_id}` declares that, with no vendor branch in this layer.
    pub fn session_affinity_headers(
        &self,
        session_override: Option<&str>,
    ) -> Vec<(String, String)> {
        if self.session_headers.is_empty() {
            return Vec::new();
        }
        let sid = session_override
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| self.effective_session_id());
        let mut request_id: Option<String> = None;
        self.session_headers
            .iter()
            .map(|(name, template)| {
                let value = if template.contains("{request_id}") {
                    let id =
                        request_id.get_or_insert_with(|| uuid::Uuid::new_v4().simple().to_string());
                    template.replace("{request_id}", id)
                } else {
                    template.clone()
                };
                (name.clone(), value.replace("{session_id}", sid))
            })
            .collect()
    }

    /// Attach the rendered session headers to an outbound request builder.
    pub fn attach_session_affinity_headers(
        &self,
        mut req: crate::transport::RequestBuilder,
        session_override: Option<&str>,
    ) -> crate::transport::RequestBuilder {
        for (name, val) in self.session_affinity_headers(session_override) {
            req = req.header(&name, &val);
        }
        req
    }

    /// Declare the surface's ingress-host-derived header templates.
    pub fn with_realm_headers(
        mut self,
        headers: impl IntoIterator<Item = (String, String)>,
    ) -> Self {
        self.realm_headers = headers.into_iter().collect();
        self
    }

    /// Declare the surface's session-header templates.
    pub fn with_session_headers(
        mut self,
        headers: impl IntoIterator<Item = (String, String)>,
    ) -> Self {
        self.session_headers = headers.into_iter().collect();
        self
    }

    /// Headers that scope a resolved credential to the account it belongs to.
    pub fn auth_scoped_headers(&self, _auth: &ResolvedAuth) -> Vec<(&'static str, String)> {
        Vec::new()
    }

    /// Attach the credential-scoping headers to an outbound request builder.
    pub fn attach_auth_scoped_headers(
        &self,
        mut req: crate::transport::RequestBuilder,
        auth: &ResolvedAuth,
    ) -> crate::transport::RequestBuilder {
        for (name, val) in self.auth_scoped_headers(auth) {
            req = req.header(name, val);
        }
        req
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    pub fn model_id(&self) -> &str {
        &self.model
    }

    pub fn user_agent(&self) -> &str {
        &self.user_agent
    }

    /// Return the headers to attach to every request.
    ///
    /// For the CodeBuddy dialect this additionally stamps `X-Domain` from
    /// **this endpoint's own ingress host** ([INV-PROV-REALM-01] by
    /// construction): the header names the account realm the request rides,
    /// and it cannot disagree with the host the connection was built for,
    /// because it *is* that host. A channel crate that pinned a different
    /// origin would produce a different `X-Domain` with zero coordination.
    pub fn headers(&self) -> Vec<(&str, String)> {
        let mut headers: Vec<(&str, String)> = self
            .headers
            .iter()
            .map(|(name, value)| (name.as_str(), value.clone()))
            .collect();
        for (name, template) in &self.realm_headers {
            // The realm header is derived from *this endpoint's own ingress host*
            // — structurally incapable of disagreeing with the host the request is
            // sent to ([INV-PROV-REALM-01]).
            headers.retain(|(existing, _)| existing != name);
            headers.push((
                name.as_str(),
                template.replace("{ingress_host}", self.ingress_host()),
            ));
        }
        headers
    }

    /// The host component of this endpoint's ingress URL (scheme stripped).
    /// The bare host of this endpoint's base URL (ports and path stripped,
    /// lower-cased) — the ingress authority that actually serves this route.
    ///
    /// Feeds the CodeBuddy `X-Domain` realm header, and identifies the backend
    /// that minted a provider-opaque token (a Google thought signature only
    /// validates on the backend that issued it, so replay is gated on this).
    pub fn ingress_host(&self) -> &str {
        // Base URLs are API roots (`https://host[:port]/prefix`); the domain
        // header carries the bare host.
        self.ingress_host.get_or_init(|| {
            let rest = self
                .base_url
                .strip_prefix("https://")
                .or_else(|| self.base_url.strip_prefix("http://"))
                .unwrap_or(&self.base_url);
            let authority = rest.split(['/', '?', '#']).next().unwrap_or(rest);
            let host = authority
                .rsplit_once(':')
                .filter(|(_, port)| port.parse::<u16>().is_ok())
                .map(|(host, _)| host)
                .unwrap_or(authority);
            host.to_ascii_lowercase()
        })
    }

    pub fn id(&self) -> &str {
        &self.id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `X-Domain` is derived from the endpoint's own ingress host: a
    /// domestic-built endpoint rides `copilot.tencent.com`, an
    /// A realm header is declared, and its value is this endpoint's own ingress
    /// host — so it cannot disagree with the host the request is sent to
    /// ([INV-PROV-REALM-01]), and the transport never has to recognize whose
    /// header it is.
    #[test]
    fn a_declared_realm_header_names_the_endpoints_own_host() {
        let declared = || vec![("X-Realm".to_string(), "{ingress_host}".to_string())];
        let domestic = Endpoint::from_static_key(
            "k",
            "hy4-preview",
            "https://copilot.tencent.com/v2/chat/completions",
            "any-surface",
        )
        .with_realm_headers(declared());
        assert_eq!(
            domestic
                .headers()
                .iter()
                .find(|(k, _)| *k == "X-Realm")
                .map(|(_, v)| v.as_str()),
            Some("copilot.tencent.com")
        );

        let international = Endpoint::from_static_key(
            "k",
            "gpt-5.6-sol",
            "https://www.codebuddy.ai/v2/chat/completions",
            "any-surface",
        )
        .with_realm_headers(declared());
        assert_eq!(
            international
                .headers()
                .iter()
                .find(|(k, _)| *k == "X-Realm")
                .map(|(_, v)| v.as_str()),
            Some("www.codebuddy.ai"),
            "the same declaration yields a different realm per host, with no id branch"
        );

        // Without a declaration the header is absent, whatever the surface is
        // called.
        let undeclared = Endpoint::from_static_key(
            "k",
            "hy4-preview",
            "https://copilot.tencent.com/v2/chat/completions",
            "codebuddy-cn",
        );
        assert!(
            !undeclared.headers().iter().any(|(k, _)| *k == "X-Realm"),
            "a vendor-looking id must not conjure a realm header"
        );
    }

    /// Non-RFC-3986 shapes are still parsed deterministically: ports are
    /// stripped and case is normalized, so a realm header built from the host is
    /// stable across the spellings a config might carry.
    #[test]
    fn ingress_host_parsing_is_deterministic_and_scoped() {
        let realm = vec![("X-Realm".to_string(), "{ingress_host}".to_string())];
        let ep = Endpoint::from_static_key(
            "k",
            "m",
            "https://COPilot.Tencent.com:443/v2/chat/completions",
            "any-surface",
        )
        .with_realm_headers(realm.clone());
        assert_eq!(
            ep.headers()
                .iter()
                .find(|(k, _)| *k == "X-Realm")
                .map(|(_, v)| v.as_str()),
            Some("copilot.tencent.com"),
            "the realm is the normalized authority, so the port never leaks into it"
        );

        // An endpoint that declares no realm header gains none.
        let plain = Endpoint::from_static_key("k", "m", "https://api.openai.com/v1", "openai");
        assert!(
            !plain.headers().iter().any(|(k, _)| *k == "X-Realm"),
            "a realm header is a declaration, not a side effect of the host"
        );
    }
}

#[cfg(test)]
mod session_header_tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use super::*;

    fn endpoint(templates: &[(&str, &str)]) -> Endpoint {
        Endpoint::from_static_key("k", "m", "https://relay.example.com/v1", "any-surface")
            .with_session_headers(
                templates
                    .iter()
                    .map(|(name, value)| (name.to_string(), value.to_string())),
            )
    }

    /// The transport renders declared templates and knows nothing else: the same
    /// surface id with two different declarations produces two different header
    /// sets, and a surface whose id *looks* like a known vendor declares nothing
    /// and gets nothing.
    #[test]
    fn declared_templates_are_rendered_without_recognizing_the_surface() {
        let relay = endpoint(&[
            ("x-relay-session", "{session_id}"),
            ("x-relay-client", "cli"),
            ("x-relay-request", "req_{request_id}"),
        ]);
        let rendered = relay.session_affinity_headers(Some("ses_sticky"));
        let names: Vec<&str> = rendered.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(
            names,
            ["x-relay-session", "x-relay-client", "x-relay-request"]
        );
        assert_eq!(rendered[0].1, "ses_sticky");
        assert_eq!(
            rendered[1].1, "cli",
            "a value with no placeholder is literal"
        );
        assert!(
            rendered[2].1.starts_with("req_"),
            "the request id is minted per render: {}",
            rendered[2].1
        );
        assert_ne!(
            rendered[2].1,
            relay.session_affinity_headers(Some("ses_sticky"))[2].1,
            "two renders mint two request ids"
        );

        // Declaring nothing sends nothing, whatever the surface is called.
        let undeclared =
            Endpoint::from_static_key("k", "m", "https://opencode.ai/zen/go/v1", "opencode-go");
        assert!(
            undeclared
                .session_affinity_headers(Some("ses_sticky"))
                .is_empty(),
            "a vendor-looking id must not conjure headers"
        );
    }

    /// One render reuses one request id across every template that asks for it,
    /// so the headers describe the same request.
    #[test]
    fn one_render_mints_one_request_id() {
        let relay = endpoint(&[
            ("a-request", "{request_id}"),
            ("b-request", "{request_id}"),
            ("c-request", "id-{request_id}"),
        ]);
        let rendered = relay.session_affinity_headers(None);
        assert_eq!(rendered[0].1, rendered[1].1);
        assert_eq!(rendered[2].1, format!("id-{}", rendered[0].1));
    }
}
