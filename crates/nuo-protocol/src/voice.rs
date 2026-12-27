//! One owner-IPC connection carries one consented, full-duplex voice session.
//! Input and output sequence numbers start at zero and advance independently.
//! Each direction permits one outstanding frame until its peer acknowledges it.
use crate::strict_payload::empty_payload;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use std::fmt;

/// Signed little-endian 16-bit mono PCM in fixed 20 ms frames.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Format {
    #[serde(rename = "pcm16_16000")]
    Pcm16Khz,
    #[serde(rename = "pcm16_24000")]
    Pcm24Khz,
}

impl Format {
    pub const fn rate(self) -> u32 {
        match self {
            Self::Pcm16Khz => 16_000,
            Self::Pcm24Khz => 24_000,
        }
    }

    pub const fn frame_bytes(self) -> usize {
        self.rate() as usize / 50 * size_of::<i16>()
    }
}

fn validate_formats(formats: &[Format]) -> Result<(), String> {
    match formats {
        [_] => Ok(()),
        [a, b] if a != b => Ok(()),
        _ => Err("voice requires a nonempty list of distinct PCM formats".into()),
    }
}

/// The installed provider declares a single exact voice target. The host
/// separately checks the owner's grant for the provider and its endpoint.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VoiceModel {
    pub model: String,
    pub formats: Vec<Format>,
}

impl VoiceModel {
    pub fn validate(&self) -> Result<(), String> {
        if !crate::provider_plugin::is_exact_model_id(&self.model) {
            return Err("voice requires an exact model identifier".into());
        }
        validate_formats(&self.formats)
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    Open {
        provider: String,
        consent: bool,
        formats: Vec<Format>,
    },
    Audio {
        seq: u64,
        pcm: String,
    },
    /// Release exactly one frame of playback credit.
    Played {
        seq: u64,
    },
    /// End capture and wait for the provider to finish playback.
    #[serde(deserialize_with = "empty_payload")]
    Finish,
    #[serde(deserialize_with = "empty_payload")]
    Interrupt,
    #[serde(deserialize_with = "empty_payload")]
    Cancel,
}

impl Request {
    /// Stateful checks (negotiated format, sequence and credit) belong to the
    /// session. No client may supply a model, endpoint, or device path.
    pub fn validate(&self) -> Result<(), String> {
        match self {
            Self::Open {
                provider,
                consent,
                formats,
            } => {
                if !consent {
                    return Err("voice capture requires explicit consent".into());
                }
                if provider.len() > 128 || !crate::is_valid_provider_id(provider) {
                    return Err("invalid voice provider ID".into());
                }
                validate_formats(formats)
            }
            Self::Audio { pcm, .. } => {
                let format = if pcm.len() == encoded_len(Format::Pcm16Khz) {
                    Format::Pcm16Khz
                } else {
                    Format::Pcm24Khz
                };
                decode(format, pcm).map(|_| ())
            }
            Self::Played { .. } | Self::Finish | Self::Interrupt | Self::Cancel => Ok(()),
        }
    }
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case", deny_unknown_fields)]
pub enum Event {
    Ready {
        format: Format,
    },
    /// Release exactly one frame of capture credit.
    Ack {
        seq: u64,
    },
    Audio {
        seq: u64,
        pcm: String,
    },
    #[serde(deserialize_with = "empty_payload")]
    Ended,
    #[serde(deserialize_with = "empty_payload")]
    Interrupted,
    #[serde(deserialize_with = "empty_payload")]
    Cancelled,
    Error {
        code: String,
    },
}

// Outer Wire frames derive Debug. Never include samples in diagnostics.
impl fmt::Debug for Request {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Open {
                provider,
                consent,
                formats,
            } => f
                .debug_struct("Open")
                .field("provider", provider)
                .field("consent", consent)
                .field("formats", formats)
                .finish(),
            Self::Audio { seq, .. } => f
                .debug_struct("Audio")
                .field("seq", seq)
                .finish_non_exhaustive(),
            Self::Played { seq } => f.debug_struct("Played").field("seq", seq).finish(),
            Self::Finish => f.write_str("Finish"),
            Self::Interrupt => f.write_str("Interrupt"),
            Self::Cancel => f.write_str("Cancel"),
        }
    }
}

impl fmt::Debug for Event {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Ready { format } => f.debug_struct("Ready").field("format", format).finish(),
            Self::Ack { seq } => f.debug_struct("Ack").field("seq", seq).finish(),
            Self::Audio { seq, .. } => f
                .debug_struct("Audio")
                .field("seq", seq)
                .finish_non_exhaustive(),
            Self::Ended => f.write_str("Ended"),
            Self::Interrupted => f.write_str("Interrupted"),
            Self::Cancelled => f.write_str("Cancelled"),
            Self::Error { code } => f.debug_struct("Error").field("code", code).finish(),
        }
    }
}

fn encoded_len(format: Format) -> usize {
    format.frame_bytes().div_ceil(3) * 4
}

/// Require canonical padded standard base64. Check size before allocating
/// decoder output, then check the decoded length for the negotiated format.
pub fn decode(format: Format, pcm: &str) -> Result<Vec<u8>, String> {
    if pcm.len() != encoded_len(format) {
        return Err("invalid encoded voice frame length".into());
    }
    let bytes = STANDARD
        .decode(pcm)
        .map_err(|_| "invalid voice frame encoding")?;
    if bytes.len() != format.frame_bytes() {
        return Err("voice frame does not match the negotiated format".into());
    }
    Ok(bytes)
}

pub fn encode(pcm: &[u8]) -> String {
    STANDARD.encode(pcm)
}

#[cfg(test)]
mod tests;
