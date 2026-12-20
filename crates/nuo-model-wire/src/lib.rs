//! Vendor request and response codecs, streaming and HTTP transport.
#![cfg_attr(
    test,
    allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, unsafe_code)
)]

pub mod adapters;
pub mod endpoint;
pub mod error;

pub mod pipeline;
pub mod prompt_cache;

/// Default user agent this project sends to providers.
pub use nuo_protocol::NUO_USER_AGENT;
pub mod response;

pub mod transport;
pub mod vision;
pub mod wire;

pub use endpoint::*;
pub use pipeline::{
    BodyCodecPhase, EnvelopeContext, EnvelopePhase, ErrorClassifierPhase, OutboundPlan,
    PassThroughHeaders, PassThroughStreamTransformer, ProviderFault, ProviderPipeline,
    ProviderPipelineBuilder, RequestSignerPhase, ReshapedEnvelope, ResponsePhase, StreamMetrics,
    StreamTransformer, TransformedFrame,
};
pub use prompt_cache::PromptCacheConfig;
pub use response::{decode_response_json, ensure_success};
pub use vision::project_images_for_route;

// Capability & Core Traits — the contract crate owns the `Provider` cognitive contract
pub use transport::{
    AttemptTrace, Client, EndpointRef, Http, HttpResponse, NetTransport, Reply, Request,
    RequestBuilder, RequestParts, Transport, TransportError,
};
pub use wire::{EncodedRequest, WireRequest};

#[cfg(test)]
fn test_manifests() -> Vec<nuo_protocol::ProviderPluginManifest> {
    [
        include_str!("../testdata/anthropic.toml"),
        include_str!("../testdata/openai.toml"),
    ]
    .into_iter()
    .map(|raw| toml::from_str(raw).expect("valid test manifest"))
    .collect()
}

#[cfg(test)]
pub(crate) fn install_test_surfaces() {
    use std::sync::Once;
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let manifests = test_manifests();

        use nuo_protocol::model::Model;
        let mut models = Vec::new();
        for m in manifests {
            models.extend(m.baselines.iter().map(|baseline| {
                Model {
                    id: Box::leak(baseline.id.clone().into_boxed_str()),
                    family: Box::leak(
                        baseline
                            .family
                            .clone()
                            .unwrap_or_else(|| m.id.clone())
                            .into_boxed_str(),
                    ),
                    context_window: baseline.context_window,
                    thinking: baseline.reasoning,
                    tool_call: baseline.tool_call,
                    vision: baseline.vision,
                    effort_levels: Box::leak(baseline.effort_levels.clone().into_boxed_slice()),
                    wire_entities: None,
                }
            }));
        }
        nuo_protocol::model::set_declared_models(models);
    });
}
