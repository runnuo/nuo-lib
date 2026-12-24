//! Declarative tool presentation metadata ([`ToolDisplaySpec`]) and pure
//! summary template evaluation.
//!
//! Tool Plugins declare a [`ToolDisplaySpec`] in their descriptor metadata so
//! clients (CLI and Desktop) can render rich collapsed headers, pre-result
//! summaries (while arguments are streaming or executing), and Settings
//! disclosure defaults with zero hardcoded tool-name registries.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::is_false;

fn default_true() -> bool {
    true
}

fn is_true(value: &bool) -> bool {
    *value
}

/// Declarative display metadata for a tool, declared by the Tool Plugin or
/// kernel tool and delivered to clients in `ThreadSnapshot::tool_display`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolDisplaySpec {
    /// Optional recommendations supplied by the admitted package.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ui: Option<crate::ToolUi>,
    /// Optional semantic hint for a call that has not produced a view yet
    /// (e.g. "terminal", "diff", "code", "list" or "markdown"). Clients may
    /// use it for local disclosure preferences. The result itself determines
    /// rendering and unknown hints always use the generic presentation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    /// Short imperative verb shown when arguments are empty (e.g. `"Read"`,
    /// `"Edit"`, `"Run"`, `"Search"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verb: Option<String>,
    /// Template string with `{arg_key}` placeholders for collapsed headers
    /// (e.g. `"Read {path}"`, `"Run {command}"`, `"Search \"{query}\" in {path}"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary_template: Option<String>,
    /// Primary argument key used as a fallback when no template is declared or
    /// template interpolation produces nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub primary_arg: Option<String>,
    /// Whether this tool's inline body should expand by default before user
    /// overrides.
    #[serde(default, skip_serializing_if = "is_false")]
    pub default_expanded: bool,
    /// Whether an expanded body without an explicit `UiView` should render its
    /// call arguments as `key: value` rows (useful for generic/MCP tools).
    #[serde(default, skip_serializing_if = "is_false")]
    pub show_arguments: bool,
    /// Whether this tool renders an inline expandable body in the transcript
    /// (`false` for subagent delegations that drill into a child scene).
    #[serde(default = "default_true", skip_serializing_if = "is_true")]
    pub has_inline_body: bool,
}

impl Default for ToolDisplaySpec {
    fn default() -> Self {
        Self {
            ui: None,
            category: None,
            verb: None,
            summary_template: None,
            primary_arg: None,
            default_expanded: false,
            show_arguments: false,
            has_inline_body: true,
        }
    }
}

impl ToolDisplaySpec {
    /// Render a clean single-line collapsed summary for a tool invocation using
    /// this display specification and an argument lookup function.
    ///
    /// Never returns an empty string: falls back to `verb`, then to a prettified
    /// form of `tool_name`, then `"Tool"`.
    pub fn format_summary(
        &self,
        tool_name: &str,
        lookup: impl Fn(&str) -> Option<String>,
        workspace_root: Option<&Path>,
    ) -> String {
        if let Some(template) = self.summary_template.as_deref()
            && let Some(rendered) = interpolate_template(template, &lookup, workspace_root)
        {
            return rendered;
        }

        if let Some(primary_key) = self.primary_arg.as_deref()
            && let Some(val) = resolve_arg(primary_key, &lookup, workspace_root)
        {
            let head = self
                .verb
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| prettify_tool_name(tool_name));
            return sanitize_single_line(&format!("{head} {val}"));
        }

        if let Some(verb) = self
            .verb
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            return sanitize_single_line(verb);
        }

        prettify_tool_name(tool_name)
    }
}

/// Sanitize a string to guarantee single-line presentation: collapses newlines,
/// carriage returns, and consecutive whitespace into single spaces, and strips
/// non-printable control characters.
pub fn sanitize_single_line(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_whitespace = false;
    for ch in s.chars() {
        if ch == '\n' || ch == '\r' || ch.is_whitespace() {
            if !in_whitespace && !out.is_empty() {
                out.push(' ');
                in_whitespace = true;
            }
        } else if !ch.is_control() {
            out.push(ch);
            in_whitespace = false;
        }
    }
    if out.ends_with(' ') {
        out.pop();
    }
    out
}

/// Convert a raw tool name (including namespaced `ns:tool` or MCP
/// `mcp__server__tool` spellings) into a readable label.
pub fn prettify_tool_name(name: &str) -> String {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return "Tool".to_string();
    }
    if let Some(rest) = trimmed.strip_prefix("mcp__") {
        let parts: Vec<&str> = rest.split("__").filter(|p| !p.is_empty()).collect();
        if !parts.is_empty() {
            return format!("⚡ {}", parts.join(" "));
        }
    }
    if trimmed.contains("__") {
        let parts: Vec<&str> = trimmed.split("__").filter(|p| !p.is_empty()).collect();
        if !parts.is_empty() {
            return parts.join(" / ");
        }
    }
    let base = trimmed.split_once(':').map(|(_, b)| b).unwrap_or(trimmed);
    sanitize_single_line(base)
}

fn is_path_key(key: &str) -> bool {
    matches!(
        key,
        "path" | "file_path" | "filename" | "file" | "dir" | "directory" | "root" | "target"
    )
}

fn resolve_arg(
    key: &str,
    lookup: &impl Fn(&str) -> Option<String>,
    workspace_root: Option<&Path>,
) -> Option<String> {
    let raw = lookup(key).or_else(|| {
        if key == "path" {
            lookup("file_path")
                .or_else(|| lookup("filename"))
                .or_else(|| lookup("file"))
        } else {
            None
        }
    })?;
    // For command arguments, keep only the first line for compact header readability.
    let first_line = if key == "command" {
        raw.lines().next().unwrap_or(&raw)
    } else {
        raw.as_str()
    };
    let clean = sanitize_single_line(first_line);
    if clean.is_empty() {
        return None;
    }
    if is_path_key(key)
        && let Some(root) = workspace_root
        && let Ok(rel) = Path::new(&clean).strip_prefix(root)
    {
        let rel_str = rel.to_string_lossy();
        if !rel_str.is_empty() {
            return Some(rel_str.into_owned());
        }
        return Some(".".to_string());
    }
    Some(clean)
}

/// Interpolate `{key}` placeholders in `template`.
///
/// Returns `None` if the template contains placeholders and *none* of them
/// resolved to a non-empty value (so the caller falls back cleanly to `verb` or
/// tool name rather than showing `"Read "` or `"Search \"\" in "`).
fn interpolate_template(
    template: &str,
    lookup: &impl Fn(&str) -> Option<String>,
    workspace_root: Option<&Path>,
) -> Option<String> {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    let mut placeholder_count = 0usize;
    let mut resolved_count = 0usize;

    while let Some(open) = rest.find('{') {
        let prefix = &rest[..open];
        let after_open = &rest[open + 1..];
        let Some(close) = after_open.find('}') else {
            out.push_str(rest);
            rest = "";
            break;
        };
        let key = after_open[..close].trim();
        rest = &after_open[close + 1..];
        placeholder_count += 1;

        if let Some(val) = resolve_arg(key, lookup, workspace_root) {
            out.push_str(prefix);
            out.push_str(&val);
            resolved_count += 1;
        } else {
            // Strip dangling connectors like `" in "` or surrounding quotes if
            // the placeholder was empty/missing.
            let stripped = strip_dangling_connector(prefix);
            if prefix.ends_with('"') && rest.starts_with('"') {
                rest = &rest[1..];
                out.push_str(strip_dangling_connector(
                    prefix.strip_suffix('"').unwrap_or(prefix),
                ));
            } else {
                out.push_str(stripped);
            }
        }
    }
    out.push_str(rest);

    if placeholder_count > 0 && resolved_count == 0 {
        return None;
    }

    let cleaned = sanitize_single_line(&out);
    if cleaned.is_empty() {
        None
    } else {
        Some(cleaned)
    }
}

fn strip_dangling_connector(prefix: &str) -> &str {
    for suffix in [" in ", " at ", " for ", " on ", " from ", " to ", ": "] {
        if let Some(trimmed) = prefix.strip_suffix(suffix) {
            return trimmed;
        }
    }
    prefix.trim_end()
}
