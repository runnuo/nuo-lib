//! Request construction and transport-neutral request representation.

use std::time::Duration;

use bytes::Bytes;
use http::{HeaderMap, HeaderName, HeaderValue, Method};

use super::error::TransportError;
use nuo_protocol::surface::{HttpVersion, TransportProfile};
use nuo_protocol::token_ledger::TransportTelemetry;

/// A request in transport-neutral form ready for execution.
#[derive(Debug, Clone)]
pub struct RequestParts {
    /// Provider label used for error attribution and retry classification.
    pub label: &'static str,
    pub method: Method,
    /// Absolute URL.
    pub url: String,
    pub headers: HeaderMap,
    pub body: Option<Bytes>,
    /// Whole-request timeout, applied only to non-streaming requests.
    pub timeout: Option<Duration>,
    /// Vendor-neutral `netune` transport profile (HTTP version, TLS/H1 profiles).
    /// Default is `TransportProfile::STANDARD` (auto ALPN, stock rustls).
    pub transport_profile: TransportProfile,
    /// Where this attempt's transport telemetry goes.
    pub telemetry: TransportTelemetry,
}

/// Fluent builder for outbound HTTP requests.
#[derive(Debug, Clone)]
pub struct RequestBuilder {
    method: Method,
    url: String,
    headers: HeaderMap,
    body: Option<Bytes>,
    timeout: Option<Duration>,
    transport_profile: TransportProfile,
    telemetry: TransportTelemetry,
}

impl RequestBuilder {
    pub fn new(method: Method, url: impl Into<String>) -> Self {
        Self {
            method,
            url: url.into(),
            headers: HeaderMap::new(),
            body: None,
            timeout: None,
            transport_profile: TransportProfile::STANDARD,
            telemetry: TransportTelemetry::new(),
        }
    }

    /// Apply a full vendor-neutral [`TransportProfile`] to this request.
    pub fn transport_profile(mut self, profile: TransportProfile) -> Self {
        self.transport_profile = profile;
        self
    }

    /// Present a named `netune` TLS/HTTP2 profile for this request.
    pub fn tls_profile(mut self, profile: impl Into<String>) -> Self {
        self.transport_profile.tls_profile = Some(profile.into());
        self
    }

    /// Set the HTTP wire version policy for this request.
    pub fn http_version(mut self, version: HttpVersion) -> Self {
        self.transport_profile.http_version = version;
        self
    }

    /// Attach the attempt's telemetry handle.
    pub fn with_telemetry(mut self, telemetry: TransportTelemetry) -> Self {
        self.telemetry = telemetry;
        self
    }

    /// Add a header.
    pub fn header<N, V>(mut self, name: N, value: V) -> Self
    where
        N: TryInto<HeaderName>,
        N::Error: std::fmt::Debug,
        V: TryInto<HeaderValue>,
        V::Error: std::fmt::Debug,
    {
        if let (Ok(name), Ok(value)) = (name.try_into(), value.try_into()) {
            self.headers.insert(name, value);
        }
        self
    }

    /// Merge a header map.
    pub fn headers(mut self, headers: HeaderMap) -> Self {
        for (name, value) in headers.iter() {
            self.headers.insert(name.clone(), value.clone());
        }
        self
    }

    /// Set a JSON body and its content type.
    pub fn json(mut self, value: &serde_json::Value) -> Self {
        self.headers.insert(
            http::header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        );
        match serde_json::to_vec(value) {
            Ok(body) => self.body = Some(Bytes::from(body)),
            Err(_) => self.body = None,
        }
        self
    }

    /// Set an already-encoded request and its content type.
    pub fn encoded(mut self, encoded: &crate::EncodedRequest) -> Self {
        self.headers.insert(
            http::header::CONTENT_TYPE,
            HeaderValue::from_static(encoded.content_type),
        );
        self.body = Some(Bytes::from(encoded.body.clone()));
        self
    }

    /// Set a raw body.
    pub fn body(mut self, body: impl Into<Bytes>) -> Self {
        self.body = Some(body.into());
        self
    }

    /// Stamp an overall deadline.
    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = Some(timeout);
        self
    }

    /// Freeze into the transport-neutral request parts.
    pub fn build(self, label: &'static str) -> Result<RequestParts, TransportError> {
        if self.url.is_empty() {
            return Err(TransportError::InvalidRequest {
                label,
                message: "request has no url".to_string(),
            });
        }
        Ok(RequestParts {
            label,
            method: self.method,
            url: self.url,
            headers: self.headers,
            body: self.body,
            timeout: self.timeout,
            transport_profile: self.transport_profile,
            telemetry: self.telemetry,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_json_body_sets_its_content_type_and_encodes() {
        let parts = RequestBuilder::new(Method::POST, "https://example.invalid/v1")
            .header("authorization", "Bearer x")
            .json(&serde_json::json!({ "a": 1 }))
            .build("Test")
            .expect("build");
        assert_eq!(
            parts.headers.get(http::header::CONTENT_TYPE),
            Some(&HeaderValue::from_static("application/json"))
        );
        assert_eq!(parts.headers.get("authorization").unwrap(), "Bearer x");
        assert_eq!(&parts.body.unwrap()[..], b"{\"a\":1}");
        assert!(parts.timeout.is_none());
    }

    #[test]
    fn a_header_map_merges_and_a_deadline_is_carried() {
        let mut map = HeaderMap::new();
        map.insert("x-a", HeaderValue::from_static("1"));
        let parts = RequestBuilder::new(Method::GET, "https://example.invalid/v1")
            .headers(map)
            .timeout(Duration::from_secs(3))
            .build("Test")
            .expect("build");
        assert_eq!(parts.headers.get("x-a").unwrap(), "1");
        assert_eq!(parts.timeout, Some(Duration::from_secs(3)));
        assert!(parts.body.is_none());
    }

    #[test]
    fn a_transport_profile_is_carried_to_the_transport() {
        let parts = RequestBuilder::new(Method::GET, "https://example.invalid/v1")
            .transport_profile(TransportProfile {
                http_version: HttpVersion::Http1Only,
                tls_profile: Some("go-tls".to_string()),
                h1_profile: Some("go-h1".to_string()),
            })
            .build("Test")
            .expect("build");
        assert_eq!(parts.transport_profile.http_version, HttpVersion::Http1Only);
        assert_eq!(
            parts.transport_profile.tls_profile.as_deref(),
            Some("go-tls")
        );
        assert_eq!(parts.transport_profile.h1_profile.as_deref(), Some("go-h1"));
        let plain = RequestBuilder::new(Method::GET, "https://example.invalid/v1")
            .build("Test")
            .expect("build");
        assert!(plain.transport_profile.is_standard());
    }

    #[test]
    fn an_empty_url_is_refused_rather_than_sent() {
        let error = RequestBuilder::new(Method::GET, "")
            .build("Test")
            .expect_err("no url");
        assert!(matches!(error, TransportError::InvalidRequest { .. }));
    }
}
