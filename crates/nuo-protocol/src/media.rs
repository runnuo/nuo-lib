//! Media ingestion and owner-only generation contracts.
//!
//! A tool that returns an image must not depend on the host's image codec
//! stack, and the host must not depend on the filesystem tool crate. This
//! module is the seam: `nuo-tool-filesystem` asks the injected [`ImageNormalizer`] to
//! shrink an image before it enters the durable transcript; `nuo-host` provides
//! the implementation. When no normalizer is installed (unit tests, a
//! deliberately minimal embedding), the tool passes the original bytes through
//! and the request projection still handles them correctly — it just pays the
//! full byte cost.

use crate::knowledge::artifact::{MAX_ARTIFACT_BYTES, MAX_PAGE_BYTES, validate_id};
use serde::{Deserialize, Serialize};

/// One image after boundary normalization.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NormalizedImage {
    /// Encoded image bytes (not base64).
    pub data: Vec<u8>,
    /// MIME type of the encoded bytes.
    pub mime: String,
    /// Pixel width after normalization.
    pub width: u32,
    /// Pixel height after normalization.
    pub height: u32,
}

/// Boundary policy for raster images read from disk.
///
/// Implementations must be deterministic and idempotent: the same input bytes
/// and MIME must produce the same output, and normalizing an already-normalized
/// image must not change it again. Returning `None` means "leave the bytes
/// alone" — the tool then passes them through unchanged.
pub trait ImageNormalizer: Send + Sync {
    fn normalize(&self, data: &[u8], mime: &str) -> Option<NormalizedImage>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Image,
    Video,
}

impl Kind {
    pub fn media_type(self) -> &'static str {
        match self {
            Self::Image => "image/png",
            Self::Video => "video/mp4",
        }
    }
}

/// Explicit generation targets, independent of the provider's chat catalog.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MediaModels {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub video: Option<String>,
}

impl MediaModels {
    pub fn model(&self, kind: Kind) -> Option<&str> {
        match kind {
            Kind::Image => self.image.as_deref(),
            Kind::Video => self.video.as_deref(),
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.image.is_none() && self.video.is_none() {
            return Err("media requires an image or video model".into());
        }
        for id in self.image.iter().chain(&self.video) {
            if !crate::provider_plugin::is_exact_model_id(id) {
                return Err("media requires exact model identifiers".into());
            }
        }
        Ok(())
    }
}

/// The owner assigns a stable job ID. The server resolves the model and
/// returns a separate artifact reference on each authorized read.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    Submit {
        id: String,
        provider: String,
        kind: Kind,
        prompt: String,
    },
    Status {
        id: String,
    },
    Cancel {
        id: String,
    },
    Revoke {
        id: String,
    },
    Read {
        id: String,
        offset: u64,
        limit: u32,
    },
}

impl Request {
    pub fn validate(&self) -> Result<(), String> {
        let id = match self {
            Self::Submit {
                id,
                provider,
                prompt,
                ..
            } => {
                if provider.len() > 128 || !crate::is_valid_provider_id(provider) {
                    return Err("invalid media provider ID".into());
                }
                if prompt.trim().is_empty() || prompt.len() > 8192 || prompt.contains('\0') {
                    return Err(
                        "expected a nonblank media prompt of at most 8192 bytes without NUL".into(),
                    );
                }
                id
            }
            Self::Status { id } | Self::Cancel { id } | Self::Revoke { id } => id,
            Self::Read { id, offset, limit } => {
                if *offset > MAX_ARTIFACT_BYTES || !(1..=MAX_PAGE_BYTES).contains(limit) {
                    return Err("invalid media page range".into());
                }
                id
            }
        };
        validate_id(id)
            .map(|_| ())
            .map_err(|_| "invalid media job ID".into())
    }
}

#[cfg(test)]
mod tests;
