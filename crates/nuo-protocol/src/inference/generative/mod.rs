//! The wire vocabulary and decoders that shipped code uses:
//!
//! - [`wire_protocol`] — the [`WireProtocol`] identity enum.
//! - [`json`] — `find_balanced_object`, the incremental JSON-boundary scan.
//! - [`loop_detector`] — the degenerate-repetition guard used by the harness.
//! - [`token_classification`] — `TokenBreakdown`, consumed by provider pricing.
//! - [`protocol::google_interactions`] — the shared Google Interactions parser.

pub mod json;
pub mod loop_detector;
pub mod protocol;
pub mod token_classification;
pub mod wire_protocol;

pub use json::find_balanced_object;
pub use loop_detector::{DegeneratePattern, StreamLoopDetector};
pub use token_classification::TokenBreakdown;
pub use wire_protocol::WireProtocol;
