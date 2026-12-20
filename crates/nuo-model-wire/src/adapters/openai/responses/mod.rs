//! OpenAI **Responses** API provider — the wire format spoken by the ChatGPT
//! Subscription backend (`chatgpt.com/backend-api/codex/responses`).
//!
//! Unlike the chat-completions [`OpenAiChatCompletionsProvider`](crate::adapters::openai::OpenAiChatCompletionsProvider),
//! this provider:
//! - sends dynamic OAuth credentials or static tokens,
//! - attaches the optional `ChatGPT-Account-Id` header for ChatGPT Subscriptions,
//! - builds a Responses request (`instructions` + `input` items) and parses
//!   `response.*` streaming events,
//! - supports self-healing reactive force-refresh on HTTP 401 Unauthorized for OAuth channels.
pub mod request;
pub mod response;
mod tool_trace;

use async_trait::async_trait;
use futures::StreamExt;
use futures::stream::BoxStream;
use nuo_protocol::capability::{ModelRequest, Provider, ProviderPromptHints, ProviderStreamEvent};
use nuo_protocol::{
    CredentialSource, Effort, ProviderError, ProviderErrorKind, ReasoningEffortControl,
    ResolvedAuth,
};

use std::sync::{Arc, Mutex};

use crate::transport::{Client, HttpResponse, RequestBuilder};
use crate::transport::{decode_response_json, ensure_success};
use crate::{Endpoint, PromptCacheConfig};

fn parse_retry_after_from_message(message: &str) -> Option<u64> {
    let lower = message.to_ascii_lowercase();
    let idx = lower.find("try again in")?;
    let remainder = lower[idx + "try again in".len()..].trim_start();
    let num_end = remainder.find(|c: char| !c.is_ascii_digit() && c != '.')?;
    let val_str = &remainder[..num_end];
    let unit_part = remainder[num_end..].trim_start();
    let val = val_str.parse::<f64>().ok()?;
    if unit_part.starts_with("ms") {
        Some(val as u64)
    } else if unit_part.starts_with('s') || unit_part.starts_with("sec") {
        Some((val * 1000.0) as u64)
    } else {
        None
    }
}

/// Classify one OpenAI-family `error` envelope into a typed [`ProviderError`].
///
/// A payload classifier, not a stream decoder: the Responses stream turns
/// terminal events into it, and a **non-streaming** 200 body carrying an
/// `error` object goes through the same function, so both transports agree on
/// what is retryable, what is a refusal, and what is a plain protocol fault.
fn parse_responses_stream_error(
    error_val: &serde_json::Value,
    label: &'static str,
) -> ProviderError {
    let code = error_val.get("code").and_then(serde_json::Value::as_str);
    let message = crate::transport::extract_error_message(error_val)
        .or_else(|| {
            error_val
                .get("message")
                .and_then(serde_json::Value::as_str)
                .map(str::to_string)
        })
        .unwrap_or_else(|| {
            if let Some(code) = code {
                format!("{label} error: {code}")
            } else if let Some(s) = error_val.as_str() {
                s.to_string()
            } else {
                format!("{label} error: {error_val}")
            }
        });

    let retry_delay = parse_retry_after_from_message(&message);

    match code {
        Some("server_is_overloaded" | "slow_down") => {
            ProviderError::new(label, ProviderErrorKind::Unavailable, message)
                .with_status(503)
                .retryable(retry_delay.or(Some(2000)))
        }
        Some("rate_limit_exceeded") => {
            ProviderError::new(label, ProviderErrorKind::RateLimited, message)
                .with_status(429)
                .retryable(retry_delay)
        }
        Some("context_length_exceeded" | "context_window_exceeded") => {
            ProviderError::new(label, ProviderErrorKind::ContextOverflow, message).with_status(400)
        }
        Some("insufficient_quota" | "usage_not_included") => {
            ProviderError::new(label, ProviderErrorKind::QuotaExhausted, message).with_status(402)
        }
        Some(
            "cyber_policy" | "misalignment_policy_violation" | "invalid_prompt" | "bio_policy",
        ) => ProviderError::new(label, ProviderErrorKind::InvalidRequest, message).with_status(400),
        _ => {
            let lower = message.to_ascii_lowercase();
            if lower.contains("overloaded") || lower.contains("capacity") {
                ProviderError::new(label, ProviderErrorKind::Unavailable, message)
                    .with_status(503)
                    .retryable(retry_delay.or(Some(2000)))
            } else if lower.contains("rate limit") {
                ProviderError::new(label, ProviderErrorKind::RateLimited, message)
                    .with_status(429)
                    .retryable(retry_delay)
            } else {
                let mut err = ProviderError::new(label, ProviderErrorKind::Protocol, message);
                if let Some(delay) = retry_delay {
                    err = err.retryable(Some(delay));
                }
                err
            }
        }
    }
}

/// The failure a decoded **non-streaming** Responses body reports, if any.
///
/// The Responses object always carries an `error` member (`null` on success),
/// so presence alone is not evidence — see
/// [`crate::response::error_payload`]. Only a non-null member, or a
/// terminal `status: "failed"`, is an incident. A non-null payload goes through
/// the same classifier the stream uses, so a 429/overload delivered inside a
/// 200 body keeps its retry disposition instead of degrading to a bare
/// protocol fault.
fn failure_envelope(body: &serde_json::Value, label: &'static str) -> Option<ProviderError> {
    if let Some(err) = crate::response::error_payload(body) {
        return Some(parse_responses_stream_error(err, label));
    }
    if body["status"].as_str() == Some("failed") {
        return Some(ProviderError::protocol(
            label,
            "Responses completion failed without an error payload.",
        ));
    }
    None
}

fn decode_stream_payload(
    data: &str,
    label: &'static str,
) -> Result<serde_json::Value, ProviderError> {
    let value = serde_json::from_str::<serde_json::Value>(data).map_err(|error| {
        ProviderError::new(
            label,
            ProviderErrorKind::Decode,
            format!("Invalid JSON in Responses stream: {error}"),
        )
    })?;
    match value["type"].as_str() {
        Some("response.failed") => {
            let err_val = value
                .get("response")
                .and_then(|r| r.get("error"))
                .unwrap_or(&value["response"]);
            Err(parse_responses_stream_error(err_val, label))
        }
        Some("error") => {
            let err_val = value.get("error").unwrap_or(&value);
            Err(parse_responses_stream_error(err_val, label))
        }
        _ => {
            if let Some(err_val) = crate::response::error_payload(&value) {
                return Err(parse_responses_stream_error(err_val, label));
            }
            Ok(value)
        }
    }
}

fn models_etag(headers: &http::header::HeaderMap) -> Option<String> {
    headers
        .get("x-models-etag")
        .and_then(|value| value.to_str().ok())
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

/// OpenAI Responses-API provider (ChatGPT Subscription backend).
pub struct OpenAiResponsesProvider {
    pub endpoint: Endpoint,
    pub reasoning_effort: Option<Effort>,
    /// Channel-scoped capability view. A trusted remote catalogue overrides the
    /// static baseline only for this provider/model route.
    pub capabilities: nuo_protocol::ModelCapabilities,
    /// When `true`, attach ChatGPT Subscription headers (`originator: nuo` and
    /// `ChatGPT-Account-Id`).
    pub dialect: nuo_protocol::OpenAiResponsesDialect,
    /// Whether upstream persists response state and accepts
    /// `previous_response_id`. Stateless DeepSeek and subscription backends
    /// force this off.
    pub store: bool,
    /// Route-scoped prompt-cache capabilities, defaults, and affinity.
    pub prompt_cache: PromptCacheConfig,
    /// Pooled HTTP client reused across every request this provider makes.
    pub client: Client,
    /// Declarative retry-sensitivity profile for this surface.
    pub retry_profile: nuo_protocol::RetryProfile,
}

/// Canonical alias for the Responses protocol provider.
pub type ResponsesProvider = OpenAiResponsesProvider;

impl OpenAiResponsesProvider {
    pub fn new(
        credentials: std::sync::Arc<dyn CredentialSource>,
        model: String,
        base_url: &str,
    ) -> Self {
        let capabilities = nuo_protocol::ModelCapabilities::for_channel(&model, None);
        Self {
            endpoint: Endpoint::with_credentials(credentials, model, base_url, "chatgpt"),
            client: Client::new(),
            reasoning_effort: None,
            capabilities,
            dialect: nuo_protocol::OpenAiResponsesDialect::Standard,
            store: true,
            prompt_cache: PromptCacheConfig::default(),
            retry_profile: nuo_protocol::RetryProfile::Standard,
        }
    }

    /// Build a provider with static API key string.
    pub fn from_static_key(api_key: String, model: String, base_url: &str) -> Self {
        Self::new(nuo_protocol::static_credential(api_key), model, base_url)
    }

    /// Build a provider with dynamic credentials.
    pub fn with_credentials(
        credentials: std::sync::Arc<dyn CredentialSource>,
        model: String,
        base_url: &str,
    ) -> Self {
        Self::new(credentials, model, base_url)
    }

    pub fn with_user_agent(mut self, user_agent: impl Into<String>) -> Self {
        self.endpoint.set_user_agent(user_agent);
        self
    }

    pub fn with_headers(mut self, headers: impl IntoIterator<Item = (String, String)>) -> Self {
        self.endpoint.headers.extend(headers);
        self
    }

    /// Declare session-scoped header templates, rendered per request.
    ///
    /// `{session_id}` expands to the conversation's sticky id and `{request_id}`
    /// to a fresh per-request id, so a surface that wants per-conversation
    /// stickiness declares it here instead of the transport branching on its id.
    pub fn with_session_headers(
        mut self,
        headers: impl IntoIterator<Item = (String, String)>,
    ) -> Self {
        self.endpoint = self.endpoint.with_session_headers(headers);
        self
    }

    /// Declare headers whose value is this endpoint's ingress host.
    pub fn with_realm_headers(
        mut self,
        headers: impl IntoIterator<Item = (String, String)>,
    ) -> Self {
        self.endpoint = self.endpoint.with_realm_headers(headers);
        self
    }

    pub fn with_id(mut self, id: String) -> Self {
        self.endpoint.set_id(id);
        self
    }

    pub fn with_retry_profile(mut self, retry_profile: nuo_protocol::RetryProfile) -> Self {
        self.retry_profile = retry_profile;
        self
    }

    pub fn with_transport_profile(mut self, profile: nuo_protocol::TransportProfile) -> Self {
        self.client = self.client.with_transport_profile(profile);
        self
    }

    pub fn with_reasoning_effort(mut self, effort: Option<Effort>) -> Self {
        self.reasoning_effort = effort;
        self
    }

    /// Attach the effective provider-channel capability view.
    pub fn with_model_capabilities(
        mut self,
        capabilities: nuo_protocol::ModelCapabilities,
    ) -> Self {
        self.capabilities = capabilities;
        self
    }

    pub fn with_dialect(mut self, dialect: nuo_protocol::OpenAiResponsesDialect) -> Self {
        self.dialect = dialect;
        if dialect != nuo_protocol::OpenAiResponsesDialect::Standard {
            self.store = false;
        }
        self
    }

    pub fn with_store(mut self, store: bool) -> Self {
        self.store = store;
        self
    }

    pub fn with_prompt_cache(mut self, prompt_cache: PromptCacheConfig) -> Self {
        self.prompt_cache = prompt_cache;
        self
    }

    pub fn with_session_id(mut self, session_id: impl Into<String>) -> Self {
        self.endpoint = self.endpoint.with_session_id(session_id);
        self
    }

    /// Human-readable backend label for error messages and logs.
    fn label(&self) -> &'static str {
        match self.dialect {
            nuo_protocol::OpenAiResponsesDialect::PlaintextReasoning => "DeepSeek",
            nuo_protocol::OpenAiResponsesDialect::Portable => "OpenAI Responses (portable)",
            nuo_protocol::OpenAiResponsesDialect::Standard => "OpenAI Responses",
        }
    }

    /// Build the HTTP request for the given payload and resolved credentials.
    fn build_request_for_auth(
        &self,
        wire: &crate::WireRequest,
        auth: &ResolvedAuth,
    ) -> Result<RequestBuilder, ProviderError> {
        let encoded = wire.encode()?;
        let mut req = RequestBuilder::new(http::Method::POST, self.endpoint.base_url())
            .header(http::header::USER_AGENT, self.endpoint.user_agent())
            .encoded(&encoded);
        for (name, value) in request::headers(auth.token.expose_secret()) {
            req = req.header(name, value);
        }
        for (name, value) in self.endpoint.headers() {
            req = req.header(name, value);
        }
        req = self
            .endpoint
            .attach_session_affinity_headers(req, self.prompt_cache.routing_key());
        Ok(self.endpoint.attach_auth_scoped_headers(req, auth))
    }

    /// Send a projected request with automatic token resolution, timeout
    /// stamping, and reactive force-refresh on HTTP 401 Unauthorized for OAuth
    /// channels.
    async fn send_request(
        &self,
        wire: &crate::WireRequest,
        is_stream: bool,
        turn_context: &nuo_protocol::capability::ProviderTurnContext,
        telemetry: &nuo_protocol::TransportTelemetry,
    ) -> Result<HttpResponse, ProviderError> {
        let auth = self
            .endpoint
            .resolve_auth()
            .await
            .map_err(|e| ProviderError::authentication(self.label(), e))?;
        // `turn_context` stays a parameter: the surface-level knobs a plugin may
        // later drive (round-scoped slots) belong to the caller, not to this
        // protocol executor.
        let _ = turn_context;
        let mut req = self
            .build_request_for_auth(wire, &auth)?
            .with_telemetry(telemetry.clone());
        if !is_stream {
            req = req.timeout(self.client.request_timeout());
        }
        let mut response = self.client.send_raw(req, self.label()).await?;

        if response.status == http::StatusCode::UNAUTHORIZED && self.endpoint.is_negotiated() {
            tracing::warn!(
                provider = %self.endpoint.id,
                model = %self.endpoint.model,
                "OAuth token rejected by {} (401 Unauthorized); attempting force-refresh and retry",
                self.label()
            );
            let refreshed_auth = self
                .endpoint
                .force_refresh_auth_after(&auth.token)
                .await
                .map_err(|error| ProviderError::authentication(self.label(), error))?;
            let mut retry_req = self
                .build_request_for_auth(wire, &refreshed_auth)?
                .with_telemetry(telemetry.clone());
            if !is_stream {
                retry_req = retry_req.timeout(self.client.request_timeout());
            }
            response = self.client.send_raw(retry_req, self.label()).await?;
        }

        let response = ensure_success(response, self.label(), Some(&self.endpoint.model)).await?;
        Ok(response)
    }

    fn build_body(
        &self,
        request: &ModelRequest,
        stream: bool,
    ) -> Result<serde_json::Value, ProviderError> {
        let cache_plan = self
            .prompt_cache
            .resolve(request)
            .map_err(|e| ProviderError::invalid_request(self.label(), e))?;
        request::body_with_capabilities(
            &request.messages,
            request::BodyInput {
                model: &self.endpoint.model,
                stream,
                instructions: Some(&request.instructions),
                tool_specs: request.tool_specs(),
                reasoning_effort: ReasoningEffortControl::resolve(
                    request.reasoning_effort,
                    self.reasoning_effort,
                ),
                delivery: &request.delivery,
                store: self.store,
                dialect: self.dialect,
                cache_plan: &cache_plan,
            },
            &self.capabilities,
        )
        .map_err(|error| ProviderError::invalid_request(self.label(), error.to_string()))
    }

    /// The ChatGPT Subscription Responses endpoint is streaming-only. Collect
    /// its canonical event stream for callers of the provider's completion
    /// interface instead of maintaining a second, unsupported wire path.
    #[allow(dead_code)]
    async fn collect_streaming_completion(
        &self,
        request: &ModelRequest,
    ) -> Result<nuo_protocol::ProviderCompletion, ProviderError> {
        let mut stream = self
            .stream_chat_events(request, nuo_protocol::TransportTelemetry::default())
            .await?;
        let mut streamed_usage = None;
        let mut completion_meta = None;

        while let Some(event) = stream.next().await {
            let event = event?;
            match event {
                ProviderStreamEvent::Usage(usage) => streamed_usage = Some(usage),
                ProviderStreamEvent::Completed(mut meta) => {
                    if completion_meta.is_some() {
                        return Err(ProviderError::protocol(
                            self.label(),
                            "Responses stream emitted more than one terminal completion event.",
                        ));
                    }
                    if meta.usage.is_none() {
                        meta.usage = streamed_usage;
                    }
                    completion_meta = Some(meta);
                }
                ProviderStreamEvent::ModelCatalogEtag(_)
                | ProviderStreamEvent::TextDelta(_)
                | ProviderStreamEvent::ReasoningDelta(_)
                | ProviderStreamEvent::ToolCallDelta { .. } => {
                    if completion_meta.is_some() {
                        return Err(ProviderError::protocol(
                            self.label(),
                            "Responses stream emitted data after its terminal completion event.",
                        ));
                    }
                }
            }
        }

        let meta = completion_meta.ok_or_else(|| {
            ProviderError::protocol(
                self.label(),
                "Responses stream ended without a terminal completion event.",
            )
        })?;
        let output = meta
            .artifacts
            .as_ref()
            .and_then(|artifacts| artifacts.get(nuo_protocol::OPENAI_RESPONSE_OUTPUT_ARTIFACT_KEY))
            .filter(|output| output.as_array().is_some_and(|items| !items.is_empty()))
            .ok_or_else(|| {
                ProviderError::protocol(
                    self.label(),
                    "Responses stream completed without a valid output artifact.",
                )
            })?;
        let message = response::message(output);

        Ok(nuo_protocol::ProviderCompletion { message, meta })
    }
}

#[async_trait]
impl Provider for OpenAiResponsesProvider {
    fn provider_id(&self) -> String {
        self.endpoint.id.clone()
    }

    fn retry_profile(&self) -> nuo_protocol::RetryProfile {
        self.retry_profile
    }

    fn model(&self) -> String {
        self.endpoint.model.clone()
    }

    fn wire_protocol(&self) -> Option<nuo_protocol::inference::WireProtocol> {
        Some(nuo_protocol::inference::WireProtocol::OpenAiResponses)
    }

    fn effort(&self) -> Option<Effort> {
        self.reasoning_effort
    }

    fn model_capabilities(&self) -> nuo_protocol::ModelCapabilities {
        self.capabilities.clone()
    }

    fn route_fingerprint(&self) -> nuo_protocol::RouteFingerprint {
        nuo_protocol::RouteFingerprint(format!(
            "openai-responses:{}:{}:{}",
            self.endpoint.base_url,
            self.endpoint.model,
            if self.store { "stored" } else { "local" }
        ))
    }

    fn continuation_mode(&self) -> nuo_protocol::ContinuationMode {
        if self.store {
            nuo_protocol::ContinuationMode::RemoteStored
        } else {
            nuo_protocol::ContinuationMode::OpaqueReplay
        }
    }

    fn prompt_hints(&self) -> ProviderPromptHints {
        ProviderPromptHints {
            system_guidance: "",
        }
    }

    fn usage_supported(&self) -> bool {
        true
    }

    async fn chat(
        &self,
        request: &ModelRequest,
    ) -> Result<nuo_protocol::ProviderCompletion, nuo_protocol::ProviderError> {
        let label = self.label();
        let transport_telemetry = nuo_protocol::TransportTelemetry::default();
        let turn_context = Arc::clone(&request.turn_context);
        let body = self.build_body(request, false)?;
        let resp = self
            .send_request(
                &crate::WireRequest::new(nuo_protocol::WireProtocol::OpenAiResponses, body.clone()),
                false,
                &turn_context,
                &transport_telemetry,
            )
            .await?;
        let value: serde_json::Value = decode_response_json(resp, label).await?;
        if let Some(error) = failure_envelope(&value, label) {
            return Err(error);
        }
        let output = value
            .get("output")
            .and_then(serde_json::Value::as_array)
            .filter(|items| !items.is_empty())
            .ok_or_else(|| {
                ProviderError::protocol(label, "Responses completion contains no output items.")
            })?;
        let output = serde_json::Value::Array(output.clone());
        let mut artifacts = serde_json::Map::new();
        artifacts.insert(
            nuo_protocol::OPENAI_RESPONSE_OUTPUT_ARTIFACT_KEY.to_string(),
            output.clone(),
        );
        let continuation =
            value["id"]
                .as_str()
                .map(|response_id| nuo_protocol::ContinuationCursor {
                    route: self.route_fingerprint(),
                    local_head: String::new(),
                    response_id: response_id.to_string(),
                });
        Ok(nuo_protocol::ProviderCompletion {
            message: response::message(&output),
            meta: nuo_protocol::ProviderCompletionMeta {
                usage: response::usage(&value["usage"]),
                artifacts: Some(artifacts),
                continuation,
            },
        })
    }

    async fn stream_chat(
        &self,
        request: &ModelRequest,
        telemetry: nuo_protocol::TransportTelemetry,
    ) -> Result<
        BoxStream<'static, Result<String, nuo_protocol::ProviderError>>,
        nuo_protocol::ProviderError,
    > {
        let label = self.label();
        let turn_context = Arc::clone(&request.turn_context);
        let body = self.build_body(request, true)?;
        let resp = self
            .send_request(
                &crate::WireRequest::new(nuo_protocol::WireProtocol::OpenAiResponses, body.clone()),
                true,
                &turn_context,
                &telemetry,
            )
            .await?;
        let stream = crate::transport::sse::data_payloads(resp, label).map(|item| {
            let data = item.map_err(ProviderError::from)?;
            let value = decode_stream_payload(&data, label)?;
            // Accumulate only output_text deltas on the text-only path.
            if value["type"].as_str() == Some("response.output_text.delta") {
                Ok(value["delta"].as_str().unwrap_or("").to_string())
            } else {
                Ok(String::new())
            }
        });
        Ok(stream.boxed())
    }

    async fn stream_chat_events(
        &self,
        request: &ModelRequest,
        telemetry: nuo_protocol::TransportTelemetry,
    ) -> Result<
        BoxStream<'static, Result<ProviderStreamEvent, nuo_protocol::ProviderError>>,
        nuo_protocol::ProviderError,
    > {
        let label = self.label();
        let turn_context = Arc::clone(&request.turn_context);
        let body = self.build_body(request, true)?;
        let resp = self
            .send_request(
                &crate::WireRequest::new(nuo_protocol::WireProtocol::OpenAiResponses, body.clone()),
                true,
                &turn_context,
                &telemetry,
            )
            .await?;
        let model_catalog_etag = models_etag(&resp.headers);

        // One stateful parser threads the function-call item state across the
        // whole stream; each SSE payload becomes zero or more events. Terminal
        // usage arrives as a `Usage` event here, which the harness books
        // directly (mirrors the chat-completions streaming path) — no stashing
        // into the turn is needed.
        let parser = Arc::new(Mutex::new(response::ResponsesStream::new()));
        let route = self.route_fingerprint();
        let stream = crate::transport::sse::data_payloads(resp, label).map(move |item| {
            let data = item.map_err(ProviderError::from)?;
            let value = decode_stream_payload(&data, label)?;
            let mut p = parser.lock().unwrap_or_else(|e| e.into_inner());
            let mut events = p
                .parse_value(&value)
                .map_err(|error| ProviderError::protocol(label, error))?;
            for event in &mut events {
                if let ProviderStreamEvent::Completed(meta) = event
                    && let Some(artifacts) = meta.artifacts.as_mut()
                    && let Some(response_id) = artifacts
                        .remove(nuo_protocol::OPENAI_RESPONSE_ID_ARTIFACT_KEY)
                        .and_then(|value| value.as_str().map(str::to_string))
                {
                    meta.continuation = Some(nuo_protocol::ContinuationCursor {
                        route: route.clone(),
                        local_head: String::new(),
                        response_id,
                    });
                }
            }
            Ok::<_, ProviderError>(events)
        });
        let events = stream.flat_map(|result| match result {
            Ok(events) => futures::stream::iter(events.into_iter().map(Ok).collect::<Vec<_>>()),
            Err(error) => futures::stream::iter(vec![Err(error)]),
        });
        let controls = futures::stream::iter(
            model_catalog_etag
                .into_iter()
                .map(|etag| Ok(ProviderStreamEvent::ModelCatalogEtag(etag))),
        );
        Ok(controls.chain(events).boxed())
    }
}

#[cfg(test)]
mod stream_protocol_tests {
    use super::*;

    /// A non-streaming Responses body is the only thing session-title
    /// distillation ever reads (`Provider::chat`), and the Responses object
    /// spells success as `"error": null`. Reading that member's presence as a
    /// failure turned every title request on every Responses route into
    /// `OpenAI Responses (portable) Error: null` while the streaming rounds
    /// kept working — titles silently never landed (opencode-go, commandcode).
    #[tokio::test]
    async fn chat_accepts_a_success_body_that_spells_error_as_null() {
        use mockito::Server;
        let mut server = Server::new_async().await;
        let provider = OpenAiResponsesProvider::from_static_key(
            "test".into(),
            "deepseek-v4.1-flash".into(),
            &server.url(),
        )
        .with_dialect(nuo_protocol::OpenAiResponsesDialect::Portable);
        let success = serde_json::json!({
            "id": "resp_123",
            "object": "response",
            "status": "completed",
            "error": null,
            "output": [{
                "type": "message",
                "role": "assistant",
                "content": [{ "type": "output_text", "text": "Fix auth retry loop" }],
            }],
        });
        let mock = server
            .mock("POST", "/")
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(success.to_string())
            .create_async()
            .await;

        let request = ModelRequest::new(vec![nuo_protocol::Message::new(
            nuo_protocol::Role::User,
            "fix the auth retry loop",
        )]);
        let completion = provider
            .chat(&request)
            .await
            .expect("a null error is not a failure");
        assert_eq!(completion.message.content, "Fix auth retry loop");
        mock.assert_async().await;
        mock.remove_async().await;

        let failed = serde_json::json!({
            "id": "resp_124",
            "status": "failed",
            "error": { "type": "server_error", "message": "upstream exploded" },
        });
        let mock = server
            .mock("POST", "/")
            .with_status(200)
            .with_header("content-type", "application/json")
            .with_body(failed.to_string())
            .create_async()
            .await;
        let error = provider
            .chat(&request)
            .await
            .expect_err("a real envelope fails");
        assert_eq!(error.kind(), ProviderErrorKind::Protocol);
        assert!(
            error.to_string().contains("upstream exploded"),
            "got: {error}"
        );
        mock.assert_async().await;
    }

    #[test]
    fn malformed_sse_payload_is_a_decode_error() {
        let error = decode_stream_payload("{", "ChatGPT").unwrap_err();
        assert_eq!(error.kind(), ProviderErrorKind::Decode);
    }

    #[test]
    fn terminal_sse_failures_are_not_silently_ignored() {
        for payload in [
            r#"{"type":"response.failed","response":{"error":{"message":"denied"}}}"#,
            r#"{"type":"error","error":{"message":"denied"}}"#,
        ] {
            let error = decode_stream_payload(payload, "ChatGPT").unwrap_err();
            assert_eq!(error.kind(), ProviderErrorKind::Protocol);
        }
    }

    #[test]
    fn server_is_overloaded_and_slow_down_are_classified_as_unavailable_and_retryable() {
        for payload in [
            r#"{"type":"error","error":{"code":"server_is_overloaded","message":"Our servers are currently overloaded. Please try again later.","type":"service_unavailable_error"}}"#,
            r#"{"type":"response.failed","response":{"error":{"code":"slow_down","message":"Please slow down."}}}"#,
        ] {
            let error = decode_stream_payload(payload, "ChatGPT").unwrap_err();
            assert_eq!(error.kind(), ProviderErrorKind::Unavailable);
            assert_eq!(error.status(), Some(503));
            assert!(matches!(
                error.retry_disposition(),
                nuo_protocol::RetryDisposition::Retry { .. }
            ));
        }
    }

    #[test]
    fn rate_limit_with_parsed_duration_is_classified_as_rate_limited_and_retryable() {
        let payload = r#"{"type":"response.failed","response":{"error":{"code":"rate_limit_exceeded","message":"Rate limit reached. Please try again in 11.054s."}}}"#;
        let error = decode_stream_payload(payload, "ChatGPT").unwrap_err();
        assert_eq!(error.kind(), ProviderErrorKind::RateLimited);
        assert_eq!(error.status(), Some(429));
        assert_eq!(
            error.retry_disposition(),
            nuo_protocol::RetryDisposition::Retry {
                retry_after_ms: Some(11054)
            }
        );
    }

    #[test]
    fn context_length_exceeded_is_classified_as_context_overflow() {
        let payload = r#"{"type":"response.failed","response":{"error":{"code":"context_length_exceeded","message":"Your input exceeds the context window."}}}"#;
        let error = decode_stream_payload(payload, "ChatGPT").unwrap_err();
        assert_eq!(error.kind(), ProviderErrorKind::ContextOverflow);
        assert_eq!(error.status(), Some(400));
    }

    #[test]
    fn models_etag_header_becomes_a_catalog_control_event() {
        let mut headers = http::header::HeaderMap::new();
        headers.insert("X-Models-Etag", "  etag-42  ".parse().unwrap());
        assert_eq!(models_etag(&headers).as_deref(), Some("etag-42"));
    }

    #[test]
    fn deepseek_uses_stateless_opaque_replay() {
        let provider = OpenAiResponsesProvider::from_static_key(
            "test-key".to_string(),
            "deepseek-v4-flash".to_string(),
            "https://api.deepseek.com/v1/responses",
        )
        .with_dialect(nuo_protocol::OpenAiResponsesDialect::PlaintextReasoning);

        assert!(!provider.store);
        assert_eq!(
            provider.continuation_mode(),
            nuo_protocol::ContinuationMode::OpaqueReplay
        );
    }

    #[test]
    fn deepseek_and_standard_providers_support_parallel_tool_calls() {
        let provider = OpenAiResponsesProvider::from_static_key(
            "test-key".to_string(),
            "deepseek-flash".to_string(),
            "https://api.deepseek.com/v1/responses",
        )
        .with_dialect(nuo_protocol::OpenAiResponsesDialect::PlaintextReasoning);

        assert!(provider.supports_parallel_tool_calls());

        let gpt_provider = OpenAiResponsesProvider::from_static_key(
            "test-key".to_string(),
            "gpt-5".to_string(),
            "https://api.openai.com/v1/responses",
        )
        .with_dialect(nuo_protocol::OpenAiResponsesDialect::Standard);

        assert!(gpt_provider.supports_parallel_tool_calls());
    }

    #[test]
    fn request_reasoning_effort_overrides_provider_default() {
        let mut caps = nuo_protocol::ModelCapabilities::for_channel("deepseek-flash", None);
        caps.effort_levels = [Effort::None, Effort::Low, Effort::Medium, Effort::High]
            .into_iter()
            .map(nuo_protocol::EffortLevel::Known)
            .collect();
        let provider = OpenAiResponsesProvider::from_static_key(
            "test-key".to_string(),
            "deepseek-flash".to_string(),
            "https://api.deepseek.com/v1/responses",
        )
        .with_dialect(nuo_protocol::OpenAiResponsesDialect::PlaintextReasoning)
        .with_model_capabilities(caps)
        .with_reasoning_effort(Some(Effort::High));

        let base_req = ModelRequest::new(vec![nuo_protocol::Message::new(
            nuo_protocol::Role::User,
            "hi",
        )]);
        let body_default = provider.build_body(&base_req, false).unwrap();
        assert_eq!(body_default["reasoning"]["effort"], "high");

        let cap_low_req = base_req
            .clone()
            .with_reasoning_effort(Some(ReasoningEffortControl::Cap(Effort::Low)));
        let body_cap_low = provider.build_body(&cap_low_req, false).unwrap();
        assert_eq!(body_cap_low["reasoning"]["effort"], "low");

        let override_req = base_req
            .clone()
            .with_reasoning_effort(Some(ReasoningEffortControl::Override(Effort::None)));
        let body_none = provider.build_body(&override_req, false).unwrap();
        assert_eq!(body_none["reasoning"]["effort"], "none");

        // Cap(Low) must never escalate an explicit None or Minimal route setting.
        let off_provider = OpenAiResponsesProvider::from_static_key(
            "test-key".to_string(),
            "deepseek-flash".to_string(),
            "https://api.deepseek.com/v1/responses",
        )
        .with_dialect(nuo_protocol::OpenAiResponsesDialect::PlaintextReasoning)
        .with_model_capabilities(nuo_protocol::ModelCapabilities {
            effort_levels: [Effort::None, Effort::Low, Effort::Medium, Effort::High]
                .into_iter()
                .map(nuo_protocol::EffortLevel::Known)
                .collect(),
            ..nuo_protocol::ModelCapabilities::for_channel("deepseek-flash", None)
        })
        .with_reasoning_effort(Some(Effort::None));
        let body_still_off = off_provider.build_body(&cap_low_req, false).unwrap();
        assert_eq!(body_still_off["reasoning"]["effort"], "none");
    }
}
