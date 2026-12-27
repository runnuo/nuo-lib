//! Declared rate cards and the `(provider, model)` → specification resolver.
//!
//! A published price is transcribed once, in the package that publishes it, as a
//! `[[pricing]]` entry in `provider.toml`. This module is the lookup: it holds no
//! rate card, names no vendor, and infers nothing — an id no package prices stays
//! unpriced, which is visible to the caller, rather than inheriting a neighbour's
//! rate and silently under-stating spend.
//!
//! Two rules stay here because they are properties of the *wire*, not of a
//! vendor:
//!
//! - A relay's model id may carry a `vendor/` namespace (`deepseek/deepseek-flash`).
//!   The namespace names which package's cards apply, so a relay route resolves
//!   to the upstream vendor's price without the relay restating it.
//! - A `-free` suffix marks a plan-included lane: the model costs the operator
//!   nothing per token.

use std::collections::BTreeMap;
use std::sync::RwLock;

use super::ModelPricing;

/// Declared cards, keyed by the surface that publishes them.
static DECLARED: RwLock<BTreeMap<String, Vec<crate::provider_plugin::ProviderPluginPricing>>> =
    RwLock::new(BTreeMap::new());

/// Snapshot the same cards used by server-side spend accounting.
pub fn declared_pricing() -> BTreeMap<String, Vec<crate::ProviderPluginPricing>> {
    DECLARED.read().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Replace the declared pricing tier.
///
/// Replaced wholesale on every plugin sync, so uninstalling a package drops its
/// cards instead of leaving a stale price behind a live route.
pub fn set_declared_pricing(
    rows: BTreeMap<String, Vec<crate::provider_plugin::ProviderPluginPricing>>,
) {
    *DECLARED.write().unwrap_or_else(|e| e.into_inner()) = rows;
}

/// Resolve the declared pricing specification for a provider surface and model id.
///
/// The lookup key is the wire id without any relay vendor prefix
/// (`deepseek/deepseek-v4-flash` → `deepseek-v4-flash`), lowercased. Ids carrying
/// a `-free` suffix are plan-included lanes and resolve to a zero card.
///
/// A surface that declares no `[[pricing]]` — every subscription/quota plan — has
/// no per-token rate, which is a property of the package rather than a list of
/// vendor ids the core has to recognize.
pub fn resolve_model_pricing(provider: &str, model: &str) -> Option<ModelPricing> {
    resolve_pricing(provider, model, true)
}

/// Require a published rate, even for a plan-included lane. An unattended
/// workflow must not infer a zero price from a model name alone.
pub fn resolve_declared_model_pricing(provider: &str, model: &str) -> Option<ModelPricing> {
    resolve_pricing(provider, model, false)
}

fn resolve_pricing(provider: &str, model: &str, allow_plan_lane: bool) -> Option<ModelPricing> {
    let (vendor_prefix, id) = split_vendor_and_id(model);
    if id.is_empty() {
        return None;
    }
    // `-free` is a lane marker, not a vendor name: the model is included in a
    // plan and the operator is not billed per token.
    if allow_plan_lane && id.ends_with("-free") {
        return Some(ModelPricing::zero());
    }

    let declared = DECLARED.read().unwrap_or_else(|e| e.into_inner());
    let canonical = crate::model_providers::canonical_provider_id(provider)
        .unwrap_or_else(|| provider.trim().to_ascii_lowercase());

    // The surface's own cards first: a package that prices its models is
    // authoritative for them, even when another package prices a same-named id.
    if let Some(card) = lookup(&declared, &canonical, &id) {
        return Some(card);
    }
    // Then the vendor a relay's namespace points at.
    if let Some(vendor) = vendor_prefix {
        let vendor = crate::model_providers::canonical_provider_id(&vendor)
            .unwrap_or_else(|| vendor.trim().to_ascii_lowercase());
        if vendor != canonical
            && let Some(card) = lookup(&declared, &vendor, &id)
        {
            return Some(card);
        }
    }
    None
}

/// Exact id across every row first, then the declared globs in row order.
///
/// Two passes rather than one interleaved pass: an exact id must win over a
/// pattern declared earlier, so adding `gemini-4-neon` to a package cannot be
/// shadowed by a `gemini-4*` row above it.
fn lookup(
    declared: &BTreeMap<String, Vec<crate::provider_plugin::ProviderPluginPricing>>,
    surface: &str,
    id: &str,
) -> Option<ModelPricing> {
    let rows = declared.get(surface)?;
    if let Some(row) = rows
        .iter()
        .find(|row| row.models.iter().any(|model| model == id))
    {
        return Some(row.card.clone());
    }
    rows.iter()
        .find(|row| {
            row.matches
                .iter()
                .any(|pattern| crate::provider_plugin::glob_matches(pattern, id))
        })
        .map(|row| row.card.clone())
}

/// Lowercase the wire id and split a relay's `vendor/` namespace.
fn split_vendor_and_id(model: &str) -> (Option<String>, String) {
    let lower = model.trim().to_ascii_lowercase();
    match lower.rsplit_once('/') {
        Some((vendor, tail)) if !vendor.is_empty() && !tail.is_empty() => {
            (Some(vendor.to_string()), tail.to_string())
        }
        _ => (None, lower),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use super::*;
    use crate::TokenUsage;
    use crate::pricing::{
        NanoUsd, PeakWindow, PricingTier, RateSchedule, RateWindow, RatingInstant, WeekdayMask,
    };
    use crate::provider_plugin::ProviderPluginPricing;

    /// The declared table is process-wide, so tests that replace it must not
    /// interleave: one test's `declare` would price another's lookup.
    static DECLARED_GUARD: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn guard() -> std::sync::MutexGuard<'static, ()> {
        DECLARED_GUARD.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn tiers() -> Vec<PricingTier> {
        vec![PricingTier {
            context_threshold: None,
            input_standard_nano_per_m: 300_000_000,
            cache_read_nano_per_m: 6_000_000,
            cache_write_nano_per_m: 0,
            output_standard_nano_per_m: 1_200_000_000,
        }]
    }

    fn off_tiers() -> Vec<PricingTier> {
        vec![PricingTier {
            context_threshold: None,
            input_standard_nano_per_m: 150_000_000,
            cache_read_nano_per_m: 3_000_000,
            cache_write_nano_per_m: 0,
            output_standard_nano_per_m: 600_000_000,
        }]
    }

    fn card() -> ModelPricing {
        ModelPricing::single(tiers().remove(0))
    }

    fn scheduled_card() -> ModelPricing {
        ModelPricing::single(tiers().remove(0)).with_off_peak(
            off_tiers(),
            RateSchedule::new(
                8 * 60,
                vec![
                    PeakWindow::new(WeekdayMask::MON_TO_FRI, 9 * 60, 12 * 60),
                    PeakWindow::new(WeekdayMask::MON_TO_FRI, 14 * 60, 18 * 60),
                ],
            ),
        )
    }

    fn declare(rows: &[(&str, ProviderPluginPricing)]) {
        set_declared_pricing(
            rows.iter()
                .map(|(surface, row)| (surface.to_string(), vec![row.clone()]))
                .collect(),
        );
    }

    fn usage() -> TokenUsage {
        TokenUsage {
            prompt_tokens: 1_000_000,
            completion_tokens: 1_000_000,
            total_tokens: 2_000_000,
            cache_creation_input_tokens: 0,
            cache_read_input_tokens: 0,
            cache_miss_input_tokens: 1_000_000,
            reasoning_tokens: 0,
        }
    }

    /// 2026-10-19 (Monday) at `hour:minute` UTC.
    fn utc_monday(hour: u64, minute: u64) -> RatingInstant {
        let monday = 20_745; // 2026-10-19 in days since the epoch
        RatingInstant::from_epoch_ms(
            (monday * 86_400_000 + hour as i64 * 3_600_000 + minute as i64 * 60_000) as u64,
        )
    }

    /// The resolver is a lookup over declarations: an exact id wins, a pattern
    /// covers the spellings a relay invents, and nothing else resolves.
    #[test]
    fn declared_cards_resolve_by_exact_id_then_pattern() {
        let _declared = guard();
        declare(&[(
            "relay",
            ProviderPluginPricing {
                models: vec!["exact-model".to_string()],
                matches: vec!["fleet-*".to_string()],
                card: card(),
            },
        )]);

        assert!(resolve_model_pricing("relay", "exact-model").is_some());
        assert!(resolve_model_pricing("relay", "fleet-alpha").is_some());
        assert!(
            resolve_model_pricing("relay", "fleet-alpha-mini").is_some(),
            "a trailing * spans the rest of the id"
        );
        assert!(
            resolve_model_pricing("relay", "unlisted-model").is_none(),
            "an id no package prices stays unpriced rather than borrowing a neighbour's rate"
        );
        assert!(
            resolve_model_pricing("other-surface", "exact-model").is_none(),
            "a surface's cards are its own"
        );
    }

    /// A relay's `vendor/` namespace resolves to the vendor package's cards, so a
    /// relay route is priced without the relay restating the vendor's prices.
    #[test]
    fn a_relay_namespace_reaches_the_vendor_cards() {
        let _declared = guard();
        declare(&[(
            "deepseek",
            ProviderPluginPricing {
                models: vec!["deepseek-flash".to_string()],
                matches: Vec::new(),
                card: card(),
            },
        )]);
        assert!(
            resolve_model_pricing("opencode-go", "deepseek/deepseek-flash").is_some(),
            "the relay's namespace points at the vendor that publishes the price"
        );
        assert!(
            resolve_model_pricing("deepseek", "deepseek-flash").is_some(),
            "and the vendor's own surface resolves directly"
        );
        set_declared_pricing(BTreeMap::new());
    }

    /// A surface with no declared card has no per-token price — the subscription
    /// plans — and a `-free` lane is plan-included.
    #[test]
    fn undeclared_surfaces_and_free_lanes() {
        let _declared = guard();
        set_declared_pricing(BTreeMap::new());
        assert!(
            resolve_model_pricing("antigravity", "gemini-3.8-flash").is_none(),
            "a surface that declares no rate card is not token-billed"
        );

        declare(&[(
            "relay",
            ProviderPluginPricing {
                models: vec!["fleet-model".to_string()],
                matches: Vec::new(),
                card: card(),
            },
        )]);
        let free = resolve_model_pricing("relay", "fleet-model-free").unwrap();
        assert!(resolve_declared_model_pricing("relay", "fleet-model-free").is_none());
        assert_eq!(
            free.calculate_cost(&usage(), utc_monday(1, 30)).amount,
            NanoUsd::ZERO,
            "a plan-included lane costs the operator nothing"
        );
        declare(&[(
            "relay",
            ProviderPluginPricing {
                models: vec!["fleet-model-free".to_string()],
                matches: Vec::new(),
                card: card(),
            },
        )]);
        assert_eq!(
            resolve_declared_model_pricing("relay", "fleet-model-free"),
            Some(card())
        );
        assert_eq!(
            resolve_model_pricing("relay", "fleet-model-free"),
            Some(free)
        );
    }

    /// A declared card prices the windows its schedule declares.
    #[test]
    fn a_declared_schedule_selects_peak_and_off_peak() {
        let _declared = guard();
        declare(&[(
            "relay",
            ProviderPluginPricing {
                models: vec!["scheduled".to_string()],
                matches: Vec::new(),
                card: scheduled_card(),
            },
        )]);
        let pricing = resolve_model_pricing("relay", "scheduled").unwrap();

        // 01:00 UTC Monday == 09:00 Beijing: inside the morning peak window.
        let peak = pricing.calculate_cost(&usage(), utc_monday(1, 30));
        assert_eq!(peak.window, RateWindow::Peak);
        assert_eq!(peak.amount.0, 1_500_000_000);

        // 14:00 UTC Monday == 22:00 Beijing: after the evening window closes.
        let off = pricing.calculate_cost(&usage(), utc_monday(14, 30));
        assert_eq!(off.window, RateWindow::OffPeak);
        assert_eq!(off.amount.0, 750_000_000);
    }

    /// An off-peak block that does not mirror the base tiers, or a schedule with
    /// no peak window, is rejected at validation rather than priced.
    #[test]
    fn a_malformed_card_is_rejected() {
        let mut shortest = ModelPricing::single(tiers().remove(0));
        shortest.off_peak = Some(crate::pricing::OffPeakPricing {
            tiers: Vec::new(),
            schedule: RateSchedule::new(
                0,
                vec![PeakWindow::new(WeekdayMask::MON_TO_FRI, 9 * 60, 12 * 60)],
            ),
        });
        assert!(
            shortest.validate().is_err(),
            "an empty off-peak mirror must be rejected"
        );

        let no_windows = ModelPricing::single(tiers().remove(0));
        let mut broken = no_windows.clone();
        broken.off_peak = Some(crate::pricing::OffPeakPricing {
            tiers: off_tiers(),
            // Deserialized with no peak windows: the shape a manifest can
            // produce, which `validate` must reject.
            schedule: serde_json::from_value(serde_json::json!({
                "anchor_offset_minutes": 0,
                "peak_windows": [],
            }))
            .expect("an empty schedule deserializes"),
        });
        assert!(
            broken.validate().is_err(),
            "a schedule with no peak window would price the whole day at the discount rate"
        );

        assert!(
            no_windows.validate().is_ok(),
            "a plain card needs no schedule"
        );
    }

    /// Patterns are globs, not regexes: `*` spans any run, everything else is
    /// literal, and an exact pattern matches exactly.
    #[test]
    fn glob_patterns_are_literal_except_for_star() {
        assert!(crate::provider_plugin::glob_matches(
            "gemini-3*",
            "gemini-3.8-flash"
        ));
        assert!(crate::provider_plugin::glob_matches(
            "*haiku*",
            "claude-haiku-4-5"
        ));
        assert!(crate::provider_plugin::glob_matches("*mini", "gpt-mini"));
        assert!(crate::provider_plugin::glob_matches("plain-id", "plain-id"));
        assert!(!crate::provider_plugin::glob_matches(
            "plain-id",
            "plain-id-x"
        ));
        assert!(!crate::provider_plugin::glob_matches("*mini", "mini-x"));
        assert!(
            !crate::provider_plugin::glob_matches("gemini.3*", "gemini-3.8"),
            "a dot is literal, not a wildcard"
        );
    }
}
