//! Wire 52 transport envelopes, frame limits and native codec.
mod rules;
use crate::{
    AgentRequest, AgentResponse, MonitorAction, MonitorEvent, MonitorSnapshot, PersistenceHealth,
    ThreadOverview, ThreadPhase, human_request,
};
pub use crate::{
    ControlRequest, PROTOCOL_VERSION, ServerEndpointsReport, ServerInitStage, ServerPhase,
    StorageInitDetail, ThreadInitOptions, ThreadTarget, discovery, version,
};
use bytes::{Buf, BufMut, BytesMut};
pub use rules::{Generations, HelloError, ServerHelloInfo};
use serde::{Deserialize, Serialize};
use std::io;
use tokio_util::codec::{Decoder, Encoder};
/// The unified wire envelope on every connection.
///
/// Payloads are **nested** (`{"type":"Response","response":{…}}`), never
/// flattened into the envelope. `#[serde(flatten)]` forces the decoder to
/// buffer the frame into an intermediate map before it can name the inner
/// enum, which is a per-frame allocation and copy on the stream hot path —
/// the one place a frame is measured in tens of microseconds. A nested field
/// decodes straight into its type.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
#[allow(clippy::large_enum_variant)]
pub enum Wire {
    /// Session-free handshake frame declaring protocol version, posture, and
    /// optional server-observability subscription ( `[INV-SRVPHASE-02]`).
    Hello {
        /// The wire protocol this client speaks. **Required.**
        protocol: u32,
        /// The product build, advisory identity only.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        version: Option<String>,
        posture: human_request::HumanChannelPosture,
        /// When `Some`, includes an initial [`MonitorSnapshot`] in
        /// [`Wire::ServerHello`] and (if `watch: true`) streams live
        /// [`MonitorEvent`] updates over this same connection.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        monitor: Option<MonitorAction>,
    },
    /// Immediate server-level handshake acknowledgement ( `[INV-SRVPHASE-02]`).
    ///
    /// Sent as soon as protocol compatibility is verified — before any thread
    /// is claimed and regardless of whether `phase` is `Initializing`, `Ready`,
    /// `Reloading`, `Draining`, or `Failed`.
    ServerHello {
        server_id: String,
        protocol: u32,
        version: String,
        started_at: u64,
        phase: ServerPhase,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        persistence_health: Option<PersistenceHealth>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        monitor: Option<MonitorSnapshot>,
    },
    /// Subscribe this connection to a thread (create new, attach, or picker)
    /// without tearing down existing subscriptions.
    Subscribe {
        request_id: u64,
        target: ThreadTarget,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        project: Option<std::path::PathBuf>,
    },
    /// Server acknowledgement for [`Wire::Subscribe`], preceding that thread's
    /// authoritative [`AgentResponse::ThreadSnapshot`] and `ThreadPhase::Ready`.
    Subscribed {
        request_id: u64,
        #[serde(deserialize_with = "thread_address")]
        thread_id: String,
        #[serde(deserialize_with = "positive_generation")]
        generation: u64,
        phase: ThreadPhase,
    },
    /// Server response to an ambiguous auto-attach [`Wire::Subscribe`].
    Pick {
        request_id: u64,
        threads: Vec<ThreadOverview>,
    },
    /// Detach a subscribed thread from this connection, releasing its
    /// `HumanChannel` hold and stopping event forwarding.
    Unsubscribe {
        #[serde(deserialize_with = "thread_address")]
        thread_id: String,
    },
    /// Full-duplex client agent request envelope.
    Request {
        #[serde(deserialize_with = "thread_address")]
        thread_id: String,
        request: AgentRequest,
    },
    /// Full-duplex server agent response envelope.
    Response {
        #[serde(deserialize_with = "thread_address")]
        thread_id: String,
        response: AgentResponse,
        #[serde(deserialize_with = "positive_generation")]
        generation: u64,
    },
    /// Dedicated owner IPC stream for a single voice session.
    Voice {
        #[serde(deserialize_with = "crate::strict_payload::object")]
        request: crate::voice::Request,
    },
    /// An audio, credit, or lifecycle event on that same connection.
    VoiceEvent {
        #[serde(deserialize_with = "crate::strict_payload::object")]
        event: crate::voice::Event,
    },
    /// Dedicated owner IPC for a single isolated computer surface.
    Computer {
        #[serde(deserialize_with = "crate::strict_payload::object")]
        request: crate::computer::Request,
    },
    /// Reviews and authoritative surface updates on the same connection.
    ComputerEvent {
        #[serde(deserialize_with = "crate::strict_payload::object")]
        event: crate::computer::Event,
    },
    /// Session-free control-plane verb over the unified connection.
    Control {
        request_id: u64,
        request: ControlRequest,
    },
    /// Reply to a [`Wire::Control`] verb.
    ControlReply {
        request_id: u64,
        ok: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        thread_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        code: Option<String>,
        /// the verb's JSON-encoded result. Data-bearing verbs
        /// (`ListThreads`, `StopThreads`, `PurgeThreads`, usage/endpoint
        /// reports, Archivist answers) carry their answer here; verbs without
        /// a result leave it `None`. The `error` field is errors only.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        payload: Option<String>,
    },
    /// Server lifecycle & observability event envelope.
    Monitor { event: MonitorEvent },
    /// Connection-level or request-correlated error envelope.
    Error {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        request_id: Option<u64>,
        message: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        code: Option<String>,
    },
}

fn thread_address<'de, D: serde::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    let id = String::deserialize(d)?;
    if id.trim().is_empty() {
        return Err(serde::de::Error::custom("thread address cannot be blank"));
    }
    Ok(id)
}

fn positive_generation<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u64, D::Error> {
    std::num::NonZeroU64::deserialize(d).map(std::num::NonZeroU64::get)
}

/// Maximum wire frame payload length: 64 MiB (aligned with WebSocket's 64 MiB
/// default ceiling so long hydrated transcripts never fail native IPC framing).
pub const MAX_WIRE_FRAME_SIZE: usize = 64 * 1024 * 1024;

/// One successfully de-framed item read off a wire stream.
///
/// The distinction this type exists for: **an undecodable payload is a fact
/// about one frame, not about the connection.**
///
/// Both transports are self-delimiting — native IPC carries a 4-byte length
/// prefix, WebSocket carries message boundaries — so by the time a payload
/// fails to parse, its bytes have already been consumed and the stream is
/// still *aligned* on the next frame. A peer one protocol revision away (a
/// server binary replaced on disk under a running process, a variant deleted
/// here but still emitted there) sends exactly this: a well-framed envelope
/// naming a variant this build does not model.
///
/// Encoding that as `Err` made it indistinguishable from a dead socket, so
/// every consumer was forced to treat "I don't know this frame" as "the link
/// is gone" — and the TUI, lacking any other terminal signal, closed the
/// window.
///
/// So the decoder reports it here and keeps going. `Err` from the codec now
/// means *only* that framing itself broke (an impossible length prefix), i.e.
/// something that genuinely cannot be resynchronized.
// A `Wire` payload is inherently large; the same exemption the envelope itself
// carries, for the same reason.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone)]
pub enum WireFrame {
    /// A fully modelled envelope.
    Wire(Wire),
    /// A frame whose bytes were consumed but whose payload names something
    /// this build does not model. The stream stays usable; the caller's job is
    /// to *disclose* the skew, never to interpret it as a disconnect.
    Undecodable {
        /// The envelope's own `type` discriminator, when the payload is
        /// well-formed JSON (`"Request"`, `"Response"`, …). Named separately
        /// because serde's message for a `#[serde(flatten)]`ed variant reports
        /// only the *inner* enum, which leaves an operator unable to tell which
        /// direction of the connection drifted.
        envelope: Option<String>,
        /// The decoder's message, carrying the offending tag and the variants
        /// this build does expect.
        detail: String,
    },
}

/// Parse one payload (already de-framed) into a [`WireFrame`].
///
/// Shared by every transport so the "undecodable is not fatal" rule has
/// exactly one implementation rather than one per codec.
pub fn decode_wire_payload(payload: &[u8]) -> WireFrame {
    match serde_json::from_slice::<Wire>(payload) {
        Ok(wire) => WireFrame::Wire(wire),
        Err(error) => WireFrame::Undecodable {
            // Best effort, and only ever used for the disclosure: the payload
            // is valid JSON whenever the failure is a *shape* mismatch, which
            // is the whole case this arm exists for.
            envelope: serde_json::from_slice::<serde_json::Value>(payload)
                .ok()
                .and_then(|value| {
                    value
                        .get("type")
                        .and_then(|tag| tag.as_str())
                        .map(str::to_string)
                }),
            detail: error.to_string(),
        },
    }
}

/// Length-delimited JSON codec for native IPC streams.
#[derive(Debug, Default, Clone, Copy)]
pub struct NativeWireCodec;

impl Decoder for NativeWireCodec {
    type Item = WireFrame;
    type Error = io::Error;

    fn decode(&mut self, src: &mut BytesMut) -> Result<Option<Self::Item>, Self::Error> {
        if src.len() < 4 {
            return Ok(None);
        }

        let mut length_bytes = [0u8; 4];
        length_bytes.copy_from_slice(&src[..4]);
        let length = u32::from_be_bytes(length_bytes) as usize;

        if length > MAX_WIRE_FRAME_SIZE {
            // Framing itself is unusable: there is no way to resynchronize a
            // stream whose next length prefix cannot be trusted. This is the
            // *only* remaining fatal decode outcome.
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("Wire frame length {length} exceeds maximum limit {MAX_WIRE_FRAME_SIZE}"),
            ));
        }

        if src.len() < 4 + length {
            src.reserve(4 + length - src.len());
            return Ok(None);
        }

        src.advance(4);
        let payload = src.split_to(length);

        // `split_to` already removed the frame, so the stream is aligned on
        // the next one whatever the payload contains — an unknown variant is
        // reported per frame, not as a dead connection.
        Ok(Some(decode_wire_payload(&payload)))
    }
}

impl Encoder<Wire> for NativeWireCodec {
    type Error = io::Error;

    fn encode(&mut self, item: Wire, dst: &mut BytesMut) -> Result<(), Self::Error> {
        // Serialize straight into the frame buffer behind a reserved length
        // prefix. The previous shape allocated a complete `Vec` per frame and
        // copied it in — two allocations and a full copy for every streamed
        // delta.
        let start = dst.len();
        dst.put_u32(0);
        let serialized = {
            let mut writer = dst.writer();
            serde_json::to_writer(&mut writer, &item)
        };
        if let Err(error) = serialized {
            dst.truncate(start);
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("Failed to serialize Wire payload: {error}"),
            ));
        }

        let length = dst.len() - start - 4;
        if length > MAX_WIRE_FRAME_SIZE {
            dst.truncate(start);
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "Serialized Wire payload length {length} exceeds maximum limit {MAX_WIRE_FRAME_SIZE}"
                ),
            ));
        }
        dst[start..start + 4].copy_from_slice(&(length as u32).to_be_bytes());
        Ok(())
    }
}

#[cfg(test)]
mod readiness_protocol_tests {
    use super::*;
    use crate::*;
    use crate::{CommandCatalog, Role};

    /// `[INV-WIRE-01]`: an envelope naming a variant this build does
    /// not model is a *per-frame* fact, never a dead stream.
    ///
    /// The regression this pins: `RetryResolved` was deleted from the wire
    /// enum without a protocol bump, so a still-running server kept emitting
    /// it. The client's decoder returned `Err`, every consumer read `Err` as
    /// "the link died", and the TUI closed itself mid-round. Because both
    /// transports are self-delimiting the frame had already been consumed —
    /// the stream was still perfectly aligned, and the only thing that broke
    /// was the *typing* of the outcome.
    #[test]
    fn undecodable_frame_is_a_frame_outcome_not_a_stream_error() {
        // A well-framed payload naming a variant that no longer exists here.
        let payload = br#"{"type":"Response","response":{"RetryResolved":{"attempt":1}}}"#;
        let frame = decode_wire_payload(payload);
        match frame {
            WireFrame::Undecodable { envelope, detail } => {
                assert_eq!(
                    envelope.as_deref(),
                    Some("Response"),
                    "the disclosure must name the envelope direction, got: {detail}"
                );
                assert!(
                    detail.contains("RetryResolved"),
                    "the disclosure must name the variant that failed, got: {detail}"
                );
            }
            WireFrame::Wire(other) => {
                panic!("an unknown variant must not decode as a known envelope: {other:?}")
            }
        }
    }

    /// `[INV-WIRE-07]`: a frame that fails to encode leaves the buffer exactly
    /// as it was. A half-written frame would shift every subsequent length
    /// prefix, turning one rejected payload into a dead stream.
    #[test]
    fn an_oversize_frame_is_not_left_in_the_buffer() {
        let mut buf = BytesMut::new();
        buf.extend_from_slice(b"keep");
        let before = buf.len();

        let error = NativeWireCodec
            .encode(
                Wire::Error {
                    request_id: None,
                    message: "x".repeat(MAX_WIRE_FRAME_SIZE + 1),
                    code: None,
                },
                &mut buf,
            )
            .expect_err("an oversize frame must be rejected");
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
        assert_eq!(
            buf.len(),
            before,
            "a failed encode must leave the frame buffer untouched"
        );
        assert_eq!(&buf[..], b"keep");
    }

    /// The frame is consumed either way, so the *next* frame on the same
    /// length-prefixed stream must decode normally. This is what makes
    /// "continue reading" a sound recovery instead of a desynchronized guess.
    #[test]
    fn the_stream_stays_aligned_after_an_undecodable_frame() {
        let unknown = br#"{"type":"Response","response":{"NoSuchVariant":{}}}"#;
        let good = serde_json::to_vec(&Wire::Error {
            request_id: None,
            message: "still here".to_string(),
            code: None,
        })
        .unwrap();

        let mut buf = BytesMut::new();
        NativeWireCodec
            .encode(
                Wire::Error {
                    request_id: None,
                    message: "first".to_string(),
                    code: None,
                },
                &mut buf,
            )
            .unwrap();
        // Hand-frame an undecodable payload exactly as a skewed peer would.
        buf.extend_from_slice(&(unknown.len() as u32).to_be_bytes());
        buf.extend_from_slice(unknown);
        buf.extend_from_slice(&(good.len() as u32).to_be_bytes());
        buf.extend_from_slice(&good);

        let first = NativeWireCodec.decode(&mut buf).unwrap();
        assert!(matches!(first, Some(WireFrame::Wire(Wire::Error { .. }))));

        let second = NativeWireCodec.decode(&mut buf).unwrap();
        assert!(
            matches!(second, Some(WireFrame::Undecodable { .. })),
            "the skewed frame reports itself without killing the codec"
        );

        let third = NativeWireCodec.decode(&mut buf).unwrap();
        assert!(
            matches!(third, Some(WireFrame::Wire(Wire::Error { .. }))),
            "the frame after the skewed one must still decode: alignment survives"
        );
    }

    /// ServerHello is session-free and carries server lifecycle state.
    #[test]
    fn server_hello_is_session_free_and_carries_server_phase() {
        let hello = Wire::ServerHello {
            server_id: "srv-1".to_string(),
            protocol: PROTOCOL_VERSION,
            version: "1.0.0".to_string(),
            started_at: 1_700_000_000,
            phase: ServerPhase::initializing(ServerInitStage::Storage),
            persistence_health: None,
            monitor: None,
        };
        let json = serde_json::to_string(&hello).unwrap();
        assert!(json.contains(r#""type":"ServerHello""#));
        assert!(json.contains(r#""phase":"initializing""#));
        assert!(json.contains(r#""stage":"storage""#));
        assert!(!json.contains("thread_id"));
    }

    /// / Subscribed carries identity and preparing phase only.
    #[test]
    fn subscribed_carries_identity_and_phase_only() {
        let sub = Wire::Subscribed {
            request_id: 7,
            thread_id: "thread-1".to_string(),
            generation: 1,
            phase: ThreadPhase::Preparing {
                stage: PrepareStage::Thread,
            },
        };
        let json = serde_json::to_string(&sub).unwrap();
        assert!(json.contains(r#""type":"Subscribed""#));
        assert!(json.contains(r#""phase":"preparing""#));
        assert!(json.contains(r#""thread_id":"thread-1""#));
        assert!(!json.contains("messages"));
        assert!(!json.contains("command_catalog"));
    }

    /// `[INV-ATTACH-01]` survives into the phase taxonomy: a post-Welcome
    /// failure carries its machine-readable code.
    #[test]
    fn thread_phase_failure_carries_its_code() {
        let phase = ThreadPhase::Failed {
            code: Some(ERR_SESSION_UNRESUMABLE.to_string()),
            message: "could not load".to_string(),
        };
        let json = serde_json::to_string(&phase).unwrap();
        assert!(json.contains(r#""phase":"failed""#));
        assert!(json.contains(r#""code":"session_unresumable""#));
    }

    #[test]
    fn thread_snapshot_is_the_complete_hydration_payload() {
        let snapshot = ThreadSnapshot {
            pricing: Default::default(),
            thread_id: "t".into(),
            round_counter: 3,
            messages: vec![crate::Message::new(Role::User, "hello")],
            provider: "p".into(),
            model: "m".into(),
            effort: Some("low".into()),
            thinking: Some(true),
            todos: Vec::new(),
            context_tokens: None,
            harness_state: None,
            activity: None,
            provider_picker: None,
            provider_keys: None,
            commands: Vec::new(),
            round_interrupts: Vec::new(),
            command_catalog: Some(CommandCatalog::default()),
            tool_display: Default::default(),
            watermark_seq: 0,
        };
        let back: ThreadSnapshot =
            serde_json::from_str(&serde_json::to_string(&snapshot).unwrap()).unwrap();
        assert_eq!(back.thread_id, "t");
        assert_eq!(back.round_counter, 3);
        assert_eq!(back.messages.len(), 1);
        assert!(back.command_catalog.is_some());
    }
    /// The monitor envelope and the health payload both tag their variants with
    /// `kind`; flattening one into the other would emit a duplicate key and
    /// silently drop the outer tag in every JSON parser. Pin the nested shape.
    #[test]
    fn persistence_health_event_nests_its_payload() {
        let wire = Wire::Monitor {
            event: MonitorEvent::PersistenceHealth {
                health: PersistenceHealth::Healthy,
            },
        };
        let text = serde_json::to_string(&wire).unwrap();
        assert_eq!(
            text,
            r#"{"type":"Monitor","event":{"kind":"persistence_health","health":{"kind":"healthy"}}}"#
        );
    }
}
