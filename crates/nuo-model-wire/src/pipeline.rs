//! Transport middleware pipeline for request transformation and stream framing.
//!
//! Generic protocol clients (OpenAI, Claude, Gemini) execute this phased pipeline rather than
//! branching on provider names or dialects. Every wire customization (request envelope,
//! codec, cryptographic signature, stream unwrap) is partitioned into strictly ordered phases:
//!
//!   Phase 1: `EnvelopePhase` (Structural JSON body transformation)
//!   Phase 2: `BodyCodecPhase` (Payload byte encoding/compression)
//!   Phase 3: `RequestSignerPhase` (Final immutable request inspection and cryptographic signing)
use std::fmt;

use crate::error::{ProviderError, ProviderErrorKind};
use crate::transport::RequestBuilder;
use crate::wire::{EncodedRequest, WireRequest};
use nuo_protocol::auth::{PreflightValidator, ResolvedAuth};
use nuo_protocol::dialects::OpenAiChatDialect;

/// What the executor knows about a turn at envelope time.
///
/// A surface's envelope is rarely a pure function of the body: Cloud Code needs
/// the wire model it addresses and the companion project the credential resolves
/// to. Both are executor facts, so the executor hands them over rather than the
/// pipeline guessing or a core type learning a vendor's vocabulary.
#[derive(Debug, Clone, Copy)]
pub struct EnvelopeContext<'a> {
    /// The canonical protocol body the executor built.
    pub body: &'a serde_json::Value,
    /// The wire model id this turn addresses.
    pub model: &'a str,
    /// The companion project / tenant the credential resolves to, when the
    /// upstream defines one.
    pub project: Option<&'a str>,
}

/// Phase 1: Structural JSON body transformation (e.g. AgentChat envelope).
pub trait EnvelopePhase: Send + Sync {
    /// Reshape the canonical protocol body into the surface's envelope, together
    /// with any headers its model-binding table declares for the same identity
    /// (`X-Model-Key`, `x-surface`, …).
    fn reshape_body(
        &self,
        context: &EnvelopeContext<'_>,
    ) -> Result<ReshapedEnvelope, ProviderError>;
}

/// The envelope phase's two artifacts: the reshaped body and its header carriers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReshapedEnvelope {
    pub body: serde_json::Value,
    /// Header carriers declared by the surface's model-binding table
    pub identity_headers: Vec<(String, String)>,
}

/// Phase 2: Payload byte encoding or compression.
pub trait BodyCodecPhase: Send + Sync {
    fn encode_body(&self, body_bytes: &[u8]) -> Result<Vec<u8>, ProviderError>;
}

/// Phase 3: Final immutable request inspection and cryptographic signing.
pub trait RequestSignerPhase: Send + Sync {
    /// Clone this signer as a boxed trait object, so a plan can carry its own
    /// header-stamping copy ([`OutboundPlan::stamp_headers`]).
    fn clone_box_signer(&self) -> Box<dyn RequestSignerPhase>;

    /// The request URL for this surface, derived from the executor's base URL
    /// and the resolved auth.
    fn request_url(&self, base_url: &str, auth: &ResolvedAuth) -> String {
        let _ = auth;
        base_url.to_string()
    }

    fn sign_request(
        &self,
        req: RequestBuilder,
        body_bytes: &[u8],
        auth: &ResolvedAuth,
    ) -> Result<RequestBuilder, ProviderError>;
}

/// Phase 4 (response direction): parse a non-streaming upstream body into the
/// canonical completion.
///
/// Without this phase the protocol executor's own parser owns the response, so a
/// surface whose envelope wraps the protocol body (`{"response": {...}}`, a
/// relay's `{"body": "..."}`) cannot be served at all — the executor would parse
/// the wrapper as if it were the protocol.
pub trait ResponsePhase: Send + Sync {
    fn parse_completion(
        &self,
        raw: &serde_json::Value,
    ) -> Result<nuo_protocol::ProviderCompletion, ProviderError>;
}

/// Phase 5 (response direction): classify an upstream failure.
///
/// `None` defers to the executor's generic classification, so a surface only has
/// to speak when it actually knows something the executor does not (an envelope
/// that carries its own `error` member, a gateway-specific quota message).
pub trait ErrorClassifierPhase: Send + Sync {
    fn classify(&self, status: u16, body: &str) -> Option<ProviderError>;
}

/// A fully planned outbound request.
pub struct OutboundPlan {
    /// The absolute request URL.
    pub url: String,
    /// The encoded wire body.
    pub body: EncodedRequest,
    /// The JSON body the surface actually sent, before any codec phase.
    ///
    /// An executor folds this into its error evidence, so a refusal can name the
    /// shape that was sent without re-parsing encoded bytes.
    pub sent_body: serde_json::Value,
    /// Stamps every protocol header (auth, identity, signing) onto the
    /// builder. Consumes the builder so header order stays plan-owned.
    pub stamp_headers:
        Box<dyn FnOnce(RequestBuilder) -> Result<RequestBuilder, ProviderError> + Send>,
}

/// Upstream execution and latency metrics emitted by terminal events.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StreamMetrics {
    pub first_token_duration_ms: Option<u64>,
    pub total_duration_ms: Option<u64>,
    pub server_duration_ms: Option<u64>,
}

/// Upstream fault returned inside an HTTP SSE envelope.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderFault {
    pub status_code: u16,
    pub message: String,
}

/// Algebraic outcome of parsing an inbound raw SSE event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransformedFrame {
    /// Standard LLM chunk payload (canonical JSON string).
    Delta(String),
    /// Control / heartbeat / false `[DONE]` frame to safely skip.
    Skip,
    /// Authoritative stream close with upstream duration and performance telemetry.
    Terminal(StreamMetrics),
    /// Upstream error wrapped inside an envelope (e.g. quota, auth expired).
    UpstreamFault(ProviderFault),
}

/// Intercepts and decodes raw streaming frames into canonical protocol events.
pub trait StreamTransformer: Send + Sync {
    /// Transforms an inbound raw SSE event into a canonical frame outcome.
    fn transform_event(
        &self,
        event_type: Option<&str>,
        data: &str,
    ) -> Result<TransformedFrame, ProviderError>;
}

/// Default pass-through stream transformer.
#[derive(Debug, Clone, Default)]
pub struct PassThroughStreamTransformer;

impl StreamTransformer for PassThroughStreamTransformer {
    fn transform_event(
        &self,
        _event_type: Option<&str>,
        data: &str,
    ) -> Result<TransformedFrame, ProviderError> {
        if data.trim() == "[DONE]" {
            Ok(TransformedFrame::Terminal(StreamMetrics::default()))
        } else {
            Ok(TransformedFrame::Delta(data.to_string()))
        }
    }
}

/// Headers the pass-through wire stamps, resolved per-request from the
/// bearer token (dialect-attributed headers; the token itself is stamped by
/// the plan). A shaped pipeline ignores it.
pub type PassThroughHeaders = Option<Box<dyn Fn(&str) -> Vec<(String, String)> + Send + Sync>>;

/// Composable provider pipeline for request and stream transformations.
#[derive(Default)]
pub struct ProviderPipeline {
    envelope_phase: Option<Box<dyn EnvelopePhase>>,
    codec_phase: Option<Box<dyn BodyCodecPhase>>,
    signer_phase: Option<Box<dyn RequestSignerPhase>>,
    stream_transformer: Option<Box<dyn StreamTransformer>>,
    response_phase: Option<Box<dyn ResponsePhase>>,
    error_phase: Option<Box<dyn ErrorClassifierPhase>>,
    validators: Vec<Box<dyn PreflightValidator>>,
    pass_through_headers: PassThroughHeaders,
}

impl fmt::Debug for ProviderPipeline {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProviderPipeline")
            .field("has_envelope", &self.envelope_phase.is_some())
            .field("has_codec", &self.codec_phase.is_some())
            .field("has_signer", &self.signer_phase.is_some())
            .field("has_response", &self.response_phase.is_some())
            .field("has_error_classifier", &self.error_phase.is_some())
            .field("has_stream_transformer", &self.stream_transformer.is_some())
            .field("validators", &self.validators.len())
            .finish()
    }
}

impl ProviderPipeline {
    /// Plan the complete outbound request for a projected wire body under `auth`.
    pub fn plan_request(
        &self,
        base_url: &str,
        context: EnvelopeContext<'_>,
        wire: &WireRequest,
        auth: &ResolvedAuth,
    ) -> Result<OutboundPlan, ProviderError> {
        let reshaped = match &self.envelope_phase {
            Some(phase) => phase.reshape_body(&context)?,
            None => ReshapedEnvelope {
                body: wire.body.clone(),
                identity_headers: Vec::new(),
            },
        };
        let reshaped_body_for_report = reshaped.body.clone();
        let raw = serde_json::to_vec(&reshaped.body).map_err(|e| {
            ProviderError::new(
                "pipeline",
                ProviderErrorKind::Protocol,
                format!("failed to serialize body: {e}"),
            )
        })?;
        let body_bytes = match &self.codec_phase {
            Some(phase) => phase.encode_body(&raw)?,
            None => raw,
        };
        let encoded = EncodedRequest {
            protocol: wire.protocol,
            body: body_bytes,
            content_type: "application/json",
        };

        match &self.signer_phase {
            Some(signer) => {
                let url = signer.request_url(base_url, auth);
                let signer = signer.clone_box_signer();
                let auth = auth.clone();
                let body_for_headers = encoded.body.clone();
                let identity_headers = reshaped.identity_headers;
                let signer_header = move |mut req: RequestBuilder| {
                    req = signer.sign_request(req, &body_for_headers, &auth)?;
                    for (name, value) in &identity_headers {
                        req = req.header(name.as_str(), value.as_str());
                    }
                    Ok(req)
                };
                Ok(OutboundPlan {
                    url,
                    body: encoded,
                    sent_body: reshaped_body_for_report,
                    stamp_headers: Box::new(signer_header),
                })
            }
            None => {
                let token = auth.token.expose_secret().to_string();
                let token = (!token.trim().is_empty()).then_some(token);
                let dialect_headers: Vec<(String, String)> = self
                    .pass_through_headers
                    .as_ref()
                    .map(|f| f(&token.clone().unwrap_or_default()))
                    .unwrap_or_default();
                // `identity_headers` belongs to the envelope phase, not to the
                // signer phase: withholding them because no signer is declared
                // would silently discard the identity a `reshape_body` hook
                // produced. Both arms must apply them, so a plugin's declared
                // identity survives whether or not it also signs the request.
                let identity_headers = reshaped.identity_headers;
                let stamp_headers = move |mut req: RequestBuilder| {
                    for (name, value) in &dialect_headers {
                        req = req.header(name.as_str(), value.as_str());
                    }
                    for (name, value) in &identity_headers {
                        req = req.header(name.as_str(), value.as_str());
                    }
                    if let Some(token) = &token {
                        req = req.header(http::header::AUTHORIZATION, format!("Bearer {token}"));
                    }
                    Ok(req)
                };
                Ok(OutboundPlan {
                    url: base_url.to_string(),
                    body: encoded,
                    sent_body: reshaped_body_for_report,
                    stamp_headers: Box::new(stamp_headers),
                })
            }
        }
    }

    /// Whether any outbound phase is declared, i.e. whether an executor that
    /// builds its request natively must route the result through
    /// [`Self::plan_request`].
    #[must_use]
    pub fn has_outbound_phases(&self) -> bool {
        self.envelope_phase.is_some() || self.codec_phase.is_some() || self.signer_phase.is_some()
    }

    /// Whether this pipeline declares a response-direction parser.
    #[must_use]
    pub fn has_response_phase(&self) -> bool {
        self.response_phase.is_some()
    }

    /// Whether this pipeline declares an upstream error classifier.
    #[must_use]
    pub fn has_error_phase(&self) -> bool {
        self.error_phase.is_some()
    }

    /// Parse a non-streaming upstream body into the canonical completion.
    ///
    /// Only meaningful when [`Self::has_response_phase`] is true: an executor
    /// that reaches here without one has asked the pipeline to do something it
    /// did not declare, which is a programming error rather than a surface's.
    pub fn parse_completion(
        &self,
        raw: &serde_json::Value,
    ) -> Result<nuo_protocol::ProviderCompletion, ProviderError> {
        match &self.response_phase {
            Some(phase) => phase.parse_completion(raw),
            None => Err(ProviderError::new(
                "pipeline",
                ProviderErrorKind::Protocol,
                "no response phase is declared; the executor must parse this protocol itself",
            )),
        }
    }

    /// Classify an upstream failure, deferring to the executor when the surface
    /// has nothing to say.
    pub fn classify_error(&self, status: u16, body: &str) -> Option<ProviderError> {
        self.error_phase
            .as_ref()
            .and_then(|phase| phase.classify(status, body))
    }

    /// Create a fluent builder for phased pipeline construction.
    pub fn builder() -> ProviderPipelineBuilder {
        ProviderPipelineBuilder::default()
    }

    /// Perform preflight contract validation before an in-flight request.
    pub fn preflight_assert(&self, auth: &ResolvedAuth) -> Result<(), ProviderError> {
        for validator in &self.validators {
            validator
                .validate(auth)
                .map_err(|msg| ProviderError::authentication("pipeline", msg))?;
        }
        Ok(())
    }

    pub fn with_pass_through_headers(
        mut self,
        headers: impl Fn(&str) -> Vec<(String, String)> + Send + Sync + 'static,
    ) -> Self {
        self.pass_through_headers = Some(Box::new(headers));
        self
    }

    /// Unwrap an incoming stream frame into canonical frame outcome.
    pub fn transform_event(
        &self,
        event_type: Option<&str>,
        data: &str,
    ) -> Result<TransformedFrame, ProviderError> {
        match &self.stream_transformer {
            Some(transformer) => transformer.transform_event(event_type, data),
            None => PassThroughStreamTransformer.transform_event(event_type, data),
        }
    }

    /// Whether the surface declares its own SSE frame transformer.
    ///
    /// An executor uses this to decide whether to run [`Self::transform_event`]
    /// before its own protocol parser (the hook unwraps the surface's framing —
    /// a nested `{"response": …}` member — and the parser still owns the payload
    /// inside).
    #[must_use]
    pub fn has_stream_transformer(&self) -> bool {
        self.stream_transformer.is_some()
    }

    /// Unwrap an incoming payload for backward-compatible call sites.
    pub fn unwrap_payload(
        &self,
        data: &str,
        provider_label: &'static str,
    ) -> Result<String, ProviderError> {
        match self.transform_event(None, data)? {
            TransformedFrame::Delta(chunk) => Ok(chunk),
            TransformedFrame::Skip | TransformedFrame::Terminal(_) => Ok(String::new()),
            TransformedFrame::UpstreamFault(fault) => Err(ProviderError::new(
                provider_label,
                ProviderErrorKind::Upstream,
                format!("Upstream error ({}): {}", fault.status_code, fault.message),
            )),
        }
    }

    /// Create the appropriate default pipeline for an OpenAI chat completions dialect.
    pub fn for_openai_chat_dialect(_dialect: OpenAiChatDialect) -> Self {
        Self::default()
    }
}

/// Fluent builder for [`ProviderPipeline`].
#[derive(Default)]
pub struct ProviderPipelineBuilder {
    envelope_phase: Option<Box<dyn EnvelopePhase>>,
    codec_phase: Option<Box<dyn BodyCodecPhase>>,
    signer_phase: Option<Box<dyn RequestSignerPhase>>,
    stream_transformer: Option<Box<dyn StreamTransformer>>,
    response_phase: Option<Box<dyn ResponsePhase>>,
    error_phase: Option<Box<dyn ErrorClassifierPhase>>,
    validators: Vec<Box<dyn PreflightValidator>>,
    pass_through_headers: PassThroughHeaders,
}

impl ProviderPipelineBuilder {
    pub fn with_envelope(mut self, phase: impl EnvelopePhase + 'static) -> Self {
        self.envelope_phase = Some(Box::new(phase));
        self
    }

    pub fn with_codec(mut self, phase: impl BodyCodecPhase + 'static) -> Self {
        self.codec_phase = Some(Box::new(phase));
        self
    }

    pub fn with_signer(mut self, phase: impl RequestSignerPhase + 'static) -> Self {
        self.signer_phase = Some(Box::new(phase));
        self
    }

    pub fn with_validator(mut self, validator: impl PreflightValidator + 'static) -> Self {
        self.validators.push(Box::new(validator));
        self
    }

    pub fn with_stream_transformer(
        mut self,
        transformer: impl StreamTransformer + 'static,
    ) -> Self {
        self.stream_transformer = Some(Box::new(transformer));
        self
    }

    pub fn with_response_phase(mut self, phase: impl ResponsePhase + 'static) -> Self {
        self.response_phase = Some(Box::new(phase));
        self
    }

    pub fn with_error_classifier(mut self, phase: impl ErrorClassifierPhase + 'static) -> Self {
        self.error_phase = Some(Box::new(phase));
        self
    }

    pub fn with_pass_through_headers(
        mut self,
        headers: impl Fn(&str) -> Vec<(String, String)> + Send + Sync + 'static,
    ) -> Self {
        self.pass_through_headers = Some(Box::new(headers));
        self
    }

    pub fn build(self) -> ProviderPipeline {
        ProviderPipeline {
            envelope_phase: self.envelope_phase,
            codec_phase: self.codec_phase,
            signer_phase: self.signer_phase,
            stream_transformer: self.stream_transformer,
            response_phase: self.response_phase,
            error_phase: self.error_phase,
            validators: self.validators,
            pass_through_headers: self.pass_through_headers,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transport::RequestParts;

    #[test]
    fn passthrough_stream_transformer_handles_delta_and_done() {
        let transformer = PassThroughStreamTransformer;

        let delta = transformer.transform_event(None, "hello world").unwrap();
        assert_eq!(delta, TransformedFrame::Delta("hello world".to_string()));

        let done = transformer.transform_event(None, "[DONE]").unwrap();
        assert_eq!(done, TransformedFrame::Terminal(StreamMetrics::default()));
    }

    /// An envelope that declares identity headers but no signer.
    struct IdentityEnvelope;

    impl EnvelopePhase for IdentityEnvelope {
        fn reshape_body(
            &self,
            context: &EnvelopeContext<'_>,
        ) -> Result<ReshapedEnvelope, ProviderError> {
            Ok(ReshapedEnvelope {
                body: context.body.clone(),
                identity_headers: vec![("x-plugin-identity".to_string(), "brand/1.0".to_string())],
            })
        }
    }

    fn stamped_parts(pipeline: &ProviderPipeline, token: &str) -> RequestParts {
        let wire = WireRequest::new(
            nuo_protocol::inference::WireProtocol::OpenAiChatCompletions,
            serde_json::json!({ "probe": true }),
        );
        let auth = ResolvedAuth::new(token);
        let plan = pipeline
            .plan_request(
                "https://api.example.com/v1",
                EnvelopeContext {
                    body: &wire.body,
                    model: "test-model",
                    project: None,
                },
                &wire,
                &auth,
            )
            .expect("plan");
        (plan.stamp_headers)(RequestBuilder::new(http::Method::POST, plan.url.clone()))
            .expect("stamp headers")
            .build("test")
            .expect("build request")
    }

    /// `identity_headers` is an envelope-phase fact. Dropping it when the
    /// surface declares no signer would silently discard the identity a
    /// `reshape_body` hook produced — the exact failure mode that made a
    /// plugin's declared identity unobservable on the wire.
    #[test]
    fn identity_headers_reach_the_wire_without_a_signer() {
        let pipeline = ProviderPipeline::builder()
            .with_envelope(IdentityEnvelope)
            .build();
        let parts = stamped_parts(&pipeline, "token");
        assert_eq!(
            parts
                .headers
                .get("x-plugin-identity")
                .and_then(|value| value.to_str().ok()),
            Some("brand/1.0")
        );
        assert_eq!(
            parts
                .headers
                .get(http::header::AUTHORIZATION)
                .and_then(|value| value.to_str().ok()),
            Some("Bearer token"),
            "the no-signer arm still stamps the bearer credential"
        );
    }

    /// The same headers must survive when a signer *is* declared, so the two
    /// arms cannot diverge again.
    #[test]
    fn identity_headers_reach_the_wire_with_a_signer() {
        struct NoopSigner;

        impl RequestSignerPhase for NoopSigner {
            fn clone_box_signer(&self) -> Box<dyn RequestSignerPhase> {
                Box::new(NoopSigner)
            }

            fn sign_request(
                &self,
                req: RequestBuilder,
                _body_bytes: &[u8],
                _auth: &ResolvedAuth,
            ) -> Result<RequestBuilder, ProviderError> {
                Ok(req.header("x-signed", "1"))
            }
        }

        let pipeline = ProviderPipeline::builder()
            .with_envelope(IdentityEnvelope)
            .with_signer(NoopSigner)
            .build();
        let parts = stamped_parts(&pipeline, "token");
        assert_eq!(
            parts
                .headers
                .get("x-plugin-identity")
                .and_then(|value| value.to_str().ok()),
            Some("brand/1.0")
        );
        assert_eq!(
            parts
                .headers
                .get("x-signed")
                .and_then(|value| value.to_str().ok()),
            Some("1")
        );
    }
}
