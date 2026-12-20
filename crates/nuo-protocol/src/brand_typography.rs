//! Display typography for model ids.
//!
//! A relay publishes raw ids (`deepseek-v4.1-flash`, `gemini-3.8-flash`), and a
//! picker has to show them as `DeepSeek V4.1 Flash`. That transformation needs a
//! table: "DeepSeek" is not derivable from "deepseek", and the core has never
//! heard of the surface that published the id.
//!
//! This module is therefore the one place a vendor *word* legitimately appears in
//! a runtime crate, and it is deliberately quarantined:
//!
//! - it holds no routing decision, no endpoint, and no behaviour — every entry
//!   maps a lowercase token to its published capitalization;
//! - it is consulted only when formatting a label, never when choosing a route,
//!   an auth flow, or a price;
//! - a surface that wants a different spelling adds an entry here, which is a
//!   presentation change, not a code change in a decision path.
//!
//! `governance::provider_vocabulary` exempts this file for exactly that reason,
//! and its only exemption is this one.

/// Brand tokens that lead a model id ( [INV-CATALOGPIPE-02]).
///
/// Shared by the casing pass ([`capitalize_token`]) and the
/// namespace-redundancy test in `format_structural_tokens`, so "does the tail
/// already name the vendor?" and "how is that vendor spelled?" cannot answer
/// differently.
pub const BRAND_LEXICON: &[(&str, &str)] = &[
    ("deepseek", "DeepSeek"),
    ("glm", "GLM"),
    ("qwen", "Qwen"),
    ("claude", "Claude"),
    ("gpt", "GPT"),
    ("openai", "OpenAI"),
    ("gemini", "Gemini"),
    ("grok", "Grok"),
    ("mimo", "MiMo"),
    ("minimax", "MiniMax"),
    ("kimi", "Kimi"),
    ("mistral", "Mistral"),
    ("llama", "Llama"),
    ("hy", "HY"),
    ("step", "Step"),
    ("longcat", "LongCat"),
    ("omen", "Omen"),
    ("qoder", "Qoder"),
    ("bocha", "Bocha"),
];

/// Tier keywords that are title-cased inside a model name.
pub const TIER_LEXICON: &[&str] = &[
    "flash", "pro", "max", "plus", "lite", "turbo", "exp", "mini", "ultra", "nano", "code", "chat",
    "preview", "latest", "vision", "reasoner", "distill", "instruct",
];

/// Title-case one hyphen-and-dot separated identifier fragment.
pub fn capitalize_token(token: &str) -> String {
    let lower = token.to_ascii_lowercase();
    if let Some((_, canonical)) = BRAND_LEXICON.iter().find(|(brand, _)| *brand == lower) {
        return (*canonical).to_string();
    }
    if let Some(canonical) = TIER_LEXICON
        .iter()
        .find(|tier| **tier == lower)
        .map(|tier| {
            let mut chars = tier.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        })
    {
        return canonical;
    }
    let stripped = lower
        .strip_prefix('v')
        .filter(|rest| rest.chars().next().is_some_and(|c| c.is_ascii_digit()))
        .map(|rest| format!("V{rest}"));
    if let Some(model) = stripped {
        return model;
    }
    for (prefix, emitter) in [("k", "K"), ("m", "M")] {
        if let Some(rest) = lower
            .strip_prefix(prefix)
            .filter(|rest| rest.chars().next().is_some_and(|c| c.is_ascii_digit()))
        {
            return format!("{emitter}{rest}");
        }
    }
    // A brand immediately followed by a digit (`qwen3.8-max`) is one word in the
    // source and two in typography; the brand comes from the lexicon, so a new
    // brand needs no change here.
    for (brand, canonical) in BRAND_LEXICON {
        if let Some(rest) = lower
            .strip_prefix(brand)
            .filter(|rest| rest.chars().next().is_some_and(|c| c.is_ascii_digit()))
        {
            return format!("{canonical} {rest}");
        }
    }
    let mut chars = token.chars();
    match chars.next() {
        Some(first) => {
            let mut res = first.to_uppercase().to_string();
            res.extend(chars);
            res
        }
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brands_are_spelled_as_published() {
        assert_eq!(capitalize_token("deepseek"), "DeepSeek");
        assert_eq!(capitalize_token("GLM"), "GLM");
        assert_eq!(capitalize_token("qwen"), "Qwen");
    }

    #[test]
    fn a_brand_glued_to_a_version_splits_into_two_words() {
        assert_eq!(capitalize_token("qwen3.8"), "Qwen 3.8");
        assert_eq!(capitalize_token("glm5.3"), "GLM 5.3");
        assert_eq!(capitalize_token("v4"), "V4");
        assert_eq!(capitalize_token("k3"), "K3");
    }

    #[test]
    fn unknown_tokens_are_simply_capitalized() {
        assert_eq!(capitalize_token("acme"), "Acme");
        assert_eq!(capitalize_token(""), "");
    }
}
