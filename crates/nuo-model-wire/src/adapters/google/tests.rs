use super::*;
use nuo_protocol::{Message, Role};

/// Baseline capability view for tests that need to stamp an effort ladder:
/// `GoogleProvider::new` derives capabilities from the registry, which the
/// llm-client crate's tests see as the fallback (`effort_levels == []`).
fn p_caps(model: &str) -> nuo_protocol::ModelCapabilities {
    nuo_protocol::ModelCapabilities::for_channel(model, None)
}

#[test]
fn default_constructor_targets_official_base() {
    // `new` resolves the official versioned base; the per-call path is
    // appended at request time, not stored on the base.
    let p = GoogleProvider::new("k".to_string(), "gemini-2.5-flash".to_string());
    assert_eq!(
        p.endpoint.base_url(),
        "https://generativelanguage.googleapis.com/v1beta"
    );
    assert_eq!(p.endpoint.user_agent(), NUO_USER_AGENT);
}

#[test]
fn custom_base_url_strips_trailing_slash() {
    // A relay/中转站 base supplied with a trailing slash must not yield a
    // double slash in the appended model path.
    let p = GoogleProvider::with_base_url_and_user_agent(
        "k".to_string(),
        "gemini-2.5-flash".to_string(),
        "https://relay.example.com/v1beta/",
        "relay-agent/1.0",
    );
    assert_eq!(p.endpoint.base_url(), "https://relay.example.com/v1beta");
    assert_eq!(p.endpoint.user_agent(), "relay-agent/1.0");
}

#[test]
fn prompt_hints_emit_no_system_guidance() {
    let p = GoogleProvider::new("k".to_string(), "gemini-2.5-flash".to_string());
    // No protocol note: native function calls are the wire default and the
    // model already follows its own functionResponse replay convention.
    assert!(p.prompt_hints().system_guidance.is_empty());
}

#[test]
fn thinking_rejected_flag_is_sticky_and_latches_once() {
    // One observation latches the channel-scoped flag; the exactly-once
    // return lets the caller log the downgrade exactly once per process.
    let p = GoogleProvider::new("k".to_string(), "gemini-3.7-flash".to_string());
    assert!(!p.thinking_was_rejected());
    assert!(p.note_thinking_rejected(), "first observation reports new");
    assert!(p.thinking_was_rejected());
    assert!(
        !p.note_thinking_rejected(),
        "later observations report already-known"
    );
    assert!(p.thinking_was_rejected());
}

#[test]
fn omit_thinking_strips_the_whole_thinking_surface() {
    // The downgrade must drop BOTH the disclosure request and the depth
    // directive: `includeThoughts` alone is what the upstream refused, but
    // `thinkingLevel`/`thinkingBudget` ride the same rejected object and
    // re-sending either would fail the retry identically.
    let capabilities = {
        let mut caps = p_caps("gemini-3.7-flash");
        caps.thinking = nuo_protocol::reasoning::ReasoningSupport::ReasoningContent;
        let levels = [
            nuo_protocol::Effort::Minimal,
            nuo_protocol::Effort::Low,
            nuo_protocol::Effort::Medium,
            nuo_protocol::Effort::High,
        ];
        caps.effort_levels = levels.iter().copied().map(Into::into).collect();
        caps
    };
    let p = GoogleProvider::new("k".to_string(), "gemini-3.7-flash".to_string())
        .with_model_capabilities(capabilities)
        .with_reasoning_effort(Some(nuo_protocol::Effort::High));
    let (_, _, with) = p.prepare_request(&ModelRequest::new(Vec::new()), true, false);
    assert_eq!(
        with.body["generationConfig"]["thinkingConfig"]["includeThoughts"],
        true
    );
    assert_eq!(
        with.body["generationConfig"]["thinkingConfig"]["thinkingLevel"],
        "HIGH"
    );

    let (_, _, without) = p.prepare_request(&ModelRequest::new(Vec::new()), true, true);
    assert!(
        without.body["generationConfig"]["thinkingConfig"].is_null(),
        "the entire thinkingConfig object must be absent after downgrade"
    );
}

#[test]
fn omit_thinking_is_orthogonal_to_non_antigravity_path() {
    // The native (non-envelope) path stamps thinkingConfig on the raw
    // body; the downgrade applies there identically.
    let capabilities = {
        let mut caps = p_caps("gemini-2.5-pro");
        caps.thinking = nuo_protocol::reasoning::ReasoningSupport::ReasoningContent;
        let budget_levels = [
            nuo_protocol::Effort::Minimal,
            nuo_protocol::Effort::Low,
            nuo_protocol::Effort::Medium,
            nuo_protocol::Effort::High,
            nuo_protocol::Effort::Max,
        ];
        caps.effort_levels = budget_levels.iter().copied().map(Into::into).collect();
        caps
    };
    let p = GoogleProvider::new("k".to_string(), "gemini-2.5-pro".to_string())
        .with_model_capabilities(capabilities)
        .with_reasoning_effort(Some(nuo_protocol::Effort::High));
    let (_, _, with) = p.prepare_request(&ModelRequest::new(Vec::new()), true, false);
    assert_eq!(
        with.body["generationConfig"]["thinkingConfig"]["thinkingBudget"],
        32768
    );
    let (_, _, without) = p.prepare_request(&ModelRequest::new(Vec::new()), true, true);
    assert!(without.body["generationConfig"]["thinkingConfig"].is_null());
}

#[test]
fn plain_api_key_travels_in_the_header() {
    let p = GoogleProvider::with_base_url(
        "AIza-key".to_string(),
        "gemini-3-flash".to_string(),
        "https://generativelanguage.googleapis.com/v1beta",
    );
    let auth = nuo_protocol::ResolvedAuth::new("AIza-key");
    let (url, headers, _) =
        p.prepare_request_for_auth(&ModelRequest::new(Vec::new()), false, true, &auth);
    assert!(url.ends_with(":generateContent"), "{url}");
    assert!(
        !url.contains("key="),
        "API key must not leak into URL: {url}"
    );
    assert_eq!(
        headers.get("x-goog-api-key").and_then(|v| v.to_str().ok()),
        Some("AIza-key")
    );
    assert!(!headers.contains_key("x-opencode-org-id"));
}

/// The signature origin must distinguish **backends**, not just models.
///
/// The same model id is served by Google AI Studio, by Cloud Code's
/// `v1internal`, and by any relay configured through `with_base_url`. A token
/// minted by one and replayed to another is the cross-backend case Google
/// answers `400 "Corrupted thought signature."` to, so the identity that gates
/// replay has to carry the ingress authority.
#[test]
fn signature_origin_distinguishes_backends_not_just_models() {
    let studio = GoogleProvider::with_base_url_and_user_agent(
        "k".to_string(),
        "gemini-3.8-flash".to_string(),
        "https://generativelanguage.googleapis.com/v1beta",
        "ua",
    );
    let cloudcode = GoogleProvider::with_base_url_and_user_agent(
        "k".to_string(),
        "gemini-3.8-flash".to_string(),
        "https://daily-cloudcode-pa.googleapis.com",
        "ua",
    );
    let relay = GoogleProvider::with_base_url_and_user_agent(
        "k".to_string(),
        "gemini-3.8-flash".to_string(),
        "https://relay.example.com/v1beta",
        "ua",
    );

    // Same channel model id, three different minting backends.
    assert_ne!(studio.signature_origin(), cloudcode.signature_origin());
    assert_ne!(studio.signature_origin(), relay.signature_origin());
    assert_ne!(cloudcode.signature_origin(), relay.signature_origin());
    assert_eq!(
        studio.signature_origin(),
        "generativelanguage.googleapis.com/gemini-3.8-flash",
        "the origin is the ingress authority plus the wire model"
    );
    assert_eq!(
        cloudcode.signature_origin(),
        "daily-cloudcode-pa.googleapis.com/gemini-3.8-flash",
        "a distinct ingress authority is what makes the origin distinct"
    );
}

/// A token minted by one backend must not be replayed to another, end to end:
/// build a turn stamped by AI Studio, then replay it on a Cloud Code channel.
#[test]
fn a_token_from_another_backend_is_not_replayed() {
    let call = nuo_protocol::ToolCall {
        id: "call_1".to_string(),
        name: "find_files".to_string(),
        arguments: r#"{"path":"."}"#.to_string(),
    };
    // Minted by AI Studio.
    let mut provider_meta = serde_json::Map::new();
    provider_meta.insert(
        response::THOUGHT_SIGNATURES_META_KEY.to_string(),
        serde_json::json!({ "call_1": "sig-from-studio" }),
    );
    provider_meta.insert(
        response::THOUGHT_SIGNATURE_ORIGIN_META_KEY.to_string(),
        serde_json::json!("generativelanguage.googleapis.com/gemini-3.8-flash"),
    );
    let messages = vec![
        Message::new(Role::User, "inspect"),
        Message {
            tool_calls: Some(vec![call.clone()]),
            provider_meta: Some(provider_meta),
            ..Message::new(Role::Assistant, "checking")
        },
        Message::tool_result(&call, "Cargo.toml"),
    ];

    // Replayed on the Cloud Code channel — a different backend.
    let p = GoogleProvider::with_base_url_and_user_agent(
        "k".to_string(),
        "gemini-3.8-flash".to_string(),
        "https://daily-cloudcode-pa.googleapis.com",
        "ua",
    );
    let (_, _, body) = p.prepare_request(&ModelRequest::new(messages), false, false);
    assert_eq!(
        body.body["contents"][1]["parts"][1]["thoughtSignature"],
        request::SKIP_THOUGHT_SIGNATURE_VALIDATOR,
        "a foreign backend's token must not be replayed"
    );
}

/// The counterpart: a token minted by THIS backend replays natively. Without
/// this the gate could be vacuously passing by dropping everything.
#[test]
fn a_token_from_the_same_backend_replays() {
    let call = nuo_protocol::ToolCall {
        id: "call_1".to_string(),
        name: "find_files".to_string(),
        arguments: r#"{"path":"."}"#.to_string(),
    };
    let p = GoogleProvider::with_base_url_and_user_agent(
        "k".to_string(),
        "gemini-3.8-flash".to_string(),
        "https://daily-cloudcode-pa.googleapis.com",
        "ua",
    );
    let mut provider_meta = serde_json::Map::new();
    provider_meta.insert(
        response::THOUGHT_SIGNATURES_META_KEY.to_string(),
        serde_json::json!({ "call_1": "sig-same-backend" }),
    );
    provider_meta.insert(
        response::THOUGHT_SIGNATURE_ORIGIN_META_KEY.to_string(),
        serde_json::json!(p.signature_origin()),
    );
    let (_, _, body) = p.prepare_request(
        &ModelRequest::new(vec![
            Message::new(Role::User, "inspect"),
            Message {
                tool_calls: Some(vec![call.clone()]),
                provider_meta: Some(provider_meta),
                ..Message::new(Role::Assistant, "checking")
            },
            Message::tool_result(&call, "Cargo.toml"),
        ]),
        false,
        false,
    );
    assert_eq!(
        body.body["contents"][1]["parts"][1]["thoughtSignature"],
        "sig-same-backend"
    );
}

#[test]
fn request_reasoning_effort_cap_and_override_respect_route_state() {
    let capabilities = {
        let mut caps = p_caps("gemini-2.5-flash");
        caps.thinking = nuo_protocol::reasoning::ReasoningSupport::ReasoningContent;
        let levels = [
            nuo_protocol::Effort::None,
            nuo_protocol::Effort::Minimal,
            nuo_protocol::Effort::Low,
            nuo_protocol::Effort::Medium,
            nuo_protocol::Effort::High,
            nuo_protocol::Effort::Max,
        ];
        caps.effort_levels = levels.iter().copied().map(Into::into).collect();
        caps
    };
    let cap_low = ModelRequest::new(Vec::new()).with_reasoning_effort(Some(
        nuo_protocol::ReasoningEffortControl::Cap(nuo_protocol::Effort::Low),
    ));
    let high_p = GoogleProvider::new("k".to_string(), "gemini-2.5-flash".to_string())
        .with_model_capabilities(capabilities.clone())
        .with_reasoning_effort(Some(nuo_protocol::Effort::High));
    let (_, _, capped) = high_p.prepare_request(&cap_low, true, false);
    assert_eq!(
        capped.body["generationConfig"]["thinkingConfig"]["thinkingBudget"],
        6144
    );
    assert_eq!(
        capped.body["generationConfig"]["thinkingConfig"]["includeThoughts"],
        true
    );

    // Off stays off under Cap(Low).
    let off_p = GoogleProvider::new("k".to_string(), "gemini-2.5-flash".to_string())
        .with_model_capabilities(capabilities)
        .with_reasoning_effort(Some(nuo_protocol::Effort::None));
    let (_, _, off_body) = off_p.prepare_request(&cap_low, true, false);
    assert_eq!(
        off_body.body["generationConfig"]["thinkingConfig"]["thinkingBudget"],
        0
    );
    assert!(
        off_body.body["generationConfig"]["thinkingConfig"]["includeThoughts"].is_null(),
        "includeThoughts must be omitted when effort resolves to None"
    );

    // Override(None) disables active High thinking.
    let override_off = ModelRequest::new(Vec::new()).with_reasoning_effort(Some(
        nuo_protocol::ReasoningEffortControl::Override(nuo_protocol::Effort::None),
    ));
    let (_, _, forced_off) = high_p.prepare_request(&override_off, true, false);
    assert_eq!(
        forced_off.body["generationConfig"]["thinkingConfig"]["thinkingBudget"],
        0
    );
    assert!(
        forced_off.body["generationConfig"]["thinkingConfig"]["includeThoughts"].is_null(),
        "includeThoughts must be omitted when overridden to None"
    );
}

// ── Pipeline-attached surfaces ────────────────────────────────────────────
//
// A Provider Plugin attaches phases to the pipeline instead of forking this
// executor. What matters is that each phase actually reaches the wire, because a
// phase the executor never consults is a hook that silently does nothing.

/// An envelope that wraps the canonical body the way Cloud Code does, declares
/// the identity headers the surface needs, and rewrites the URL to its own lane.
struct WrappingEnvelope;

impl crate::EnvelopePhase for WrappingEnvelope {
    fn reshape_body(
        &self,
        context: &crate::EnvelopeContext<'_>,
    ) -> Result<crate::ReshapedEnvelope, nuo_protocol::ProviderError> {
        Ok(crate::ReshapedEnvelope {
            body: serde_json::json!({
                "wrapped": context.body,
                "model": context.model,
                "surface": "relay",
            }),
            identity_headers: vec![("x-surface".to_string(), "relay-1".to_string())],
        })
    }
}

struct RewritingSigner;

impl crate::RequestSignerPhase for RewritingSigner {
    fn clone_box_signer(&self) -> Box<dyn crate::RequestSignerPhase> {
        Box::new(RewritingSigner)
    }

    fn request_url(&self, base_url: &str, _auth: &nuo_protocol::ResolvedAuth) -> String {
        format!("{base_url}?lane=wrapped")
    }

    fn sign_request(
        &self,
        req: crate::transport::RequestBuilder,
        _body_bytes: &[u8],
        _auth: &nuo_protocol::ResolvedAuth,
    ) -> Result<crate::transport::RequestBuilder, nuo_protocol::ProviderError> {
        Ok(req)
    }
}

#[test]
fn an_envelope_phase_reaches_the_wire_through_the_google_executor() {
    let bare = GoogleProvider::with_base_url_and_user_agent(
        "k".to_string(),
        "gemini-3.8-flash".to_string(),
        "https://relay.example.com/v1beta",
        "ua",
    );
    let shaped = GoogleProvider::with_base_url_and_user_agent(
        "k".to_string(),
        "gemini-3.8-flash".to_string(),
        "https://relay.example.com/v1beta",
        "ua",
    )
    .with_pipeline(
        crate::ProviderPipeline::builder()
            .with_envelope(WrappingEnvelope)
            .with_signer(RewritingSigner)
            .build(),
    );

    let auth = nuo_protocol::ResolvedAuth::new("k");
    let req = ModelRequest::new(vec![Message::new(Role::User, "hi")]);

    let (bare_out, _) = bare
        .plan_outbound(&req, false, false, &auth)
        .expect("bare plan");
    let (shaped_out, _) = shaped
        .plan_outbound(&req, false, false, &auth)
        .expect("shaped plan");

    let bare_body: serde_json::Value =
        serde_json::from_slice(&bare_out.encoded.body).expect("bare body is JSON");
    let shaped_body: serde_json::Value =
        serde_json::from_slice(&shaped_out.encoded.body).expect("shaped body is JSON");

    assert!(
        bare_body.get("wrapped").is_none(),
        "an unshaped surface sends the protocol body"
    );
    assert_eq!(
        shaped_body["wrapped"]["contents"], bare_body["contents"],
        "the envelope wraps the same canonical body the executor built"
    );
    assert_eq!(shaped_body["surface"], "relay");
    assert_eq!(
        shaped_out
            .headers
            .get("x-surface")
            .and_then(|value| value.to_str().ok()),
        Some("relay-1"),
        "the envelope's identity headers reach the request"
    );
    assert!(
        shaped_out.url.ends_with("?lane=wrapped"),
        "the signer's URL rewrite reaches the request: {}",
        shaped_out.url
    );
}

/// A `parse_response` surface owns the response body outright: its envelope wraps
/// the protocol payload, so the executor must not read the wrapper as the payload.
struct UnwrappingResponse;

impl crate::ResponsePhase for UnwrappingResponse {
    fn parse_completion(
        &self,
        raw: &serde_json::Value,
    ) -> Result<nuo_protocol::ProviderCompletion, nuo_protocol::ProviderError> {
        let inner = raw
            .get("wrapped")
            .cloned()
            .unwrap_or(serde_json::Value::Null);
        let text = inner
            .get("text")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default();
        Ok(nuo_protocol::ProviderCompletion {
            message: Message::new(Role::Assistant, text),
            meta: nuo_protocol::ProviderCompletionMeta::default(),
        })
    }
}

#[test]
fn a_parse_response_phase_owns_the_completion() {
    let shaped = GoogleProvider::with_base_url_and_user_agent(
        "k".to_string(),
        "gemini-3.8-flash".to_string(),
        "https://relay.example.com/v1beta",
        "ua",
    )
    .with_pipeline(
        crate::ProviderPipeline::builder()
            .with_response_phase(UnwrappingResponse)
            .build(),
    );
    let shape = response::RequestShape::of("gemini-3.8-flash", &serde_json::json!({}));

    let completion = shaped
        .parse_completion(
            &serde_json::json!({ "wrapped": { "text": "from the surface" } }),
            &shape,
        )
        .expect("the surface parses its own envelope");
    assert_eq!(completion.message.content, "from the surface");

    // And a bare executor still owns its protocol's own shape.
    let bare = GoogleProvider::new("k".to_string(), "gemini-3.8-flash".to_string());
    let completion = bare
        .parse_completion(
            &serde_json::json!({
                "candidates": [{ "content": { "parts": [{ "text": "native" }] } }]
            }),
            &shape,
        )
        .expect("the native parser reads the protocol body");
    assert_eq!(completion.message.content, "native");
}

/// A `map_error` surface classifies a failure the generic classifier would
/// mis-read, and declining a classification leaves the generic one intact.
struct QuotaClassifier {
    claims: bool,
}

impl crate::ErrorClassifierPhase for QuotaClassifier {
    fn classify(&self, status: u16, body: &str) -> Option<nuo_protocol::ProviderError> {
        if self.claims && body.contains("SURFACE_QUOTA") {
            return Some(
                nuo_protocol::ProviderError::new(
                    "relay",
                    nuo_protocol::ProviderErrorKind::QuotaExhausted,
                    "the surface says the plan is spent",
                )
                .with_status(status),
            );
        }
        None
    }
}

#[test]
fn a_map_error_phase_takes_precedence_and_can_decline() {
    let body = r#"{"error":{"status":"SURFACE_QUOTA","message":"plan spent"}}"#;

    let claiming = GoogleProvider::with_base_url_and_user_agent(
        "k".to_string(),
        "gemini-3.8-flash".to_string(),
        "https://relay.example.com/v1beta",
        "ua",
    )
    .with_pipeline(
        crate::ProviderPipeline::builder()
            .with_error_classifier(QuotaClassifier { claims: true })
            .build(),
    );
    let error = claiming
        .pipeline
        .classify_error(429, body)
        .expect("the surface recognizes its own refusal");
    assert_eq!(
        error.kind(),
        nuo_protocol::ProviderErrorKind::QuotaExhausted
    );

    let declining = GoogleProvider::with_base_url_and_user_agent(
        "k".to_string(),
        "gemini-3.8-flash".to_string(),
        "https://relay.example.com/v1beta",
        "ua",
    )
    .with_pipeline(
        crate::ProviderPipeline::builder()
            .with_error_classifier(QuotaClassifier { claims: false })
            .build(),
    );
    assert!(
        declining.pipeline.classify_error(429, body).is_none(),
        "declining must leave the executor's own classification in charge"
    );
}

/// A surface that nests each SSE frame's payload one level deeper than the
/// protocol does.
struct NestedFrameUnwrapper;

impl crate::StreamTransformer for NestedFrameUnwrapper {
    fn transform_event(
        &self,
        _event_type: Option<&str>,
        data: &str,
    ) -> Result<crate::TransformedFrame, nuo_protocol::ProviderError> {
        if data.trim() == "[DONE]" {
            return Ok(crate::TransformedFrame::Terminal(
                crate::StreamMetrics::default(),
            ));
        }
        let parsed: serde_json::Value = serde_json::from_str(data).map_err(|error| {
            nuo_protocol::ProviderError::new(
                "relay",
                nuo_protocol::ProviderErrorKind::Decode,
                error.to_string(),
            )
        })?;
        let inner = parsed.get("payload").cloned().unwrap_or(parsed);
        Ok(crate::TransformedFrame::Delta(inner.to_string()))
    }
}

#[tokio::test]
async fn a_transform_event_phase_unwraps_frames_before_the_protocol_parser() {
    use crate::transport::{HttpResponse, TransportError};
    use futures::StreamExt;

    let frames = [
        // One frame carrying the surface's extra envelope around a real Google chunk.
        r#"data: {"payload":{"candidates":[{"content":{"parts":[{"text":"ok"}]},"finishReason":"STOP"}]}}"#,
        r#"data: [DONE]"#,
    ];
    // SSE frames end with a blank line; without the trailing separator the
    // decoder reports the last frame as truncated.
    let body_bytes = format!("{}\n\n", frames.join("\n\n")).into_bytes();
    let response = HttpResponse {
        status: http::StatusCode::OK,
        headers: http::HeaderMap::new(),
        body: futures::stream::once(async move {
            Ok::<_, TransportError>(bytes::Bytes::from(body_bytes))
        })
        .boxed(),
    };

    let provider = GoogleProvider::with_base_url_and_user_agent(
        "k".to_string(),
        "gemini-3.8-flash".to_string(),
        "https://relay.example.com/v1beta",
        "ua",
    )
    .with_pipeline(
        crate::ProviderPipeline::builder()
            .with_stream_transformer(NestedFrameUnwrapper)
            .build(),
    );

    let mut stream = provider.wrap_event_stream(response);
    let mut text = String::new();
    while let Some(event) = stream.next().await {
        if let nuo_protocol::ProviderStreamEvent::TextDelta(delta) = event.expect("frame decodes") {
            text.push_str(&delta);
        }
    }
    assert_eq!(
        text, "ok",
        "the hook's unwrapped payload reached the parser"
    );
}
