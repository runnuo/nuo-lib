//! The external model wire substrate: protocol identity, shared decoders, and the
//! vocabulary shared across providers, routing, and the harness.
//!
//! This crate is deliberately not a codec suite. Provider packages construct
//! their own requests and parse their own responses; only the pieces that have a
//! live consumer outside this crate remain here.
//!
//! | Symbol | Consumer |
//! | --- | --- |
//! | [`WireProtocol`] | provider specs, route derivation, capability registry |
//! | [`find_balanced_object`] | harness tool-call parsing and stream parsers |
//! | [`loop_detector`] | harness stream governance |
//! | [`token_classification::TokenBreakdown`] | provider pricing |
//! | [`protocol::google_interactions`] | Google Interactions provider adapter |
//!
//! The crate performs no network I/O and has no async runtime dependency.

pub mod generative;

pub use generative::{
    DegeneratePattern, StreamLoopDetector, TokenBreakdown, WireProtocol, find_balanced_object,
};
pub use generative::{json, loop_detector, protocol, token_classification, wire_protocol};
