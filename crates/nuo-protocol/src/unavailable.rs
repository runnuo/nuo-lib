//! Unavailable provider used when a host has no selected model.
use crate::{ModelRequest, Provider, ProviderCompletion};
use async_trait::async_trait;
use futures::stream::BoxStream;

/// The provider id reported by [`NoProvider`]. Callers that need to gate on
/// "is there a real provider installed?" compare against this constant (or
/// prefer the [`NoProvider::is`] helper, which is the recommended path).
pub const NO_PROVIDER_ID: &str = "none";

/// Returns an unavailable error for every request. Hosts choose how to handle it.
pub struct NoProvider;

impl NoProvider {
    /// The stable sentinel id reported by [`Provider::provider_id`].
    pub const ID: &'static str = NO_PROVIDER_ID;

    /// Whether `provider` is a [`NoProvider`]. Use this instead of comparing
    /// `provider_id()` strings, so the sentinel's identity is owned by the
    /// type, not by every call site.
    pub fn is(provider: &dyn Provider) -> bool {
        provider.provider_id() == Self::ID
    }
}

#[async_trait]
impl Provider for NoProvider {
    async fn chat(
        &self,
        _request: &ModelRequest,
    ) -> Result<ProviderCompletion, crate::ProviderError> {
        Err(crate::ProviderError::new(
            "none",
            crate::ProviderErrorKind::Unavailable,
            no_provider_message(),
        ))
    }

    async fn stream_chat(
        &self,
        _request: &ModelRequest,
        _telemetry: crate::TransportTelemetry,
    ) -> Result<BoxStream<'static, Result<String, crate::ProviderError>>, crate::ProviderError>
    {
        Err(crate::ProviderError::new(
            "none",
            crate::ProviderErrorKind::Unavailable,
            no_provider_message(),
        ))
    }

    fn provider_id(&self) -> String {
        Self::ID.to_string()
    }

    fn model(&self) -> String {
        Self::ID.to_string()
    }
}

fn no_provider_message() -> String {
    "No provider configured.".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_sentinel_identity() {
        let p = NoProvider;
        assert_eq!(p.provider_id(), NO_PROVIDER_ID);
        assert_eq!(p.model(), NO_PROVIDER_ID);
        assert!(NoProvider::is(&p));
    }

    #[test]
    fn is_returns_false_for_other_ids() {
        struct Other;
        #[async_trait]
        impl Provider for Other {
            async fn chat(
                &self,
                _request: &ModelRequest,
            ) -> Result<crate::ProviderCompletion, crate::ProviderError> {
                unreachable!()
            }
            async fn stream_chat(
                &self,
                _request: &ModelRequest,
                _telemetry: crate::TransportTelemetry,
            ) -> Result<
                BoxStream<'static, Result<String, crate::ProviderError>>,
                crate::ProviderError,
            > {
                unreachable!()
            }
            fn provider_id(&self) -> String {
                "openai".to_string()
            }
        }
        assert!(!NoProvider::is(&Other));
    }
}
