//! Multi-agent group chat (`Room`) roster and deterministic floor control ([ADR-0050]).
//!
//! A Room is a regular durable thread with a persisted multi-agent roster
//! (`2..=8` members). Any built-in role or installed Agent plugin can join a
//! room without writing bespoke group-chat plugin code.

use serde::{Deserialize, Serialize};
use std::collections::HashSet;

pub const MIN_ROOM_MEMBERS: usize = 2;
pub const MAX_ROOM_MEMBERS: usize = 8;
pub const DEFAULT_MAX_TURNS_PER_ROUND: u8 = 4;
pub const MAX_TURNS_PER_ROUND: u8 = 8;
pub const MAX_ROOM_NAME_BYTES: usize = 64;

fn default_max_turns_per_round() -> u8 {
    DEFAULT_MAX_TURNS_PER_ROUND
}

/// One agent participating in a multi-agent group chat room.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomMember {
    /// Canonical agent definition/runtime ID (e.g. `"developer"`, `"philosophist"`, `"auditor"`).
    pub id: String,
    /// Human-readable display name shown in headers and speaker badges.
    pub name: String,
}

impl RoomMember {
    pub fn new(id: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
        }
    }

    /// Display label, preferring non-empty trimmed `name` and falling back to `id`.
    #[must_use]
    pub fn display_label(&self) -> &str {
        let trimmed = self.name.trim();
        if trimmed.is_empty() {
            self.id.as_str()
        } else {
            trimmed
        }
    }
}

/// Deterministic floor-control rule governing which members respond to a user prompt.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FloorMode {
    /// If the prompt `@mentions` specific members, only those members speak (in
    /// mention order). Otherwise all members speak in roster order (up to
    /// `max_turns_per_round`).
    #[default]
    MentionOrRoundRobin,
    /// Only explicitly `@mentioned` members speak; if nobody is mentioned, only
    /// the lead (first) member responds.
    MentionOnly,
}

impl FloorMode {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::MentionOrRoundRobin => "round-robin",
            Self::MentionOnly => "mention-only",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "round-robin" | "round_robin" | "mention_or_round_robin" | "all" => {
                Some(Self::MentionOrRoundRobin)
            }
            "mention-only" | "mention_only" | "mention" => Some(Self::MentionOnly),
            _ => None,
        }
    }
}

/// Persisted multi-agent room configuration attached to a durable thread.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RoomConfig {
    /// Optional human-authored group title (e.g. `"Arch Council"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Ordered roster of participating agents (`2..=8` distinct IDs).
    pub members: Vec<RoomMember>,
    /// Deterministic floor-control mode.
    #[serde(default)]
    pub mode: FloorMode,
    /// Hard upper bound on agent speaker turns per user prompt (`1..=8`).
    #[serde(default = "default_max_turns_per_round")]
    pub max_turns_per_round: u8,
}

impl RoomConfig {
    /// Construct a validated room with default floor mode and turn cap.
    pub fn new(members: Vec<RoomMember>) -> Result<Self, String> {
        let cfg = Self {
            name: None,
            members,
            mode: FloorMode::default(),
            max_turns_per_round: DEFAULT_MAX_TURNS_PER_ROUND,
        };
        cfg.validate()?;
        Ok(cfg)
    }

    /// Validate member count, IDs, uniqueness, optional name, and turn cap.
    pub fn validate(&self) -> Result<(), String> {
        if !(MIN_ROOM_MEMBERS..=MAX_ROOM_MEMBERS).contains(&self.members.len()) {
            return Err(format!(
                "a room requires between {MIN_ROOM_MEMBERS} and {MAX_ROOM_MEMBERS} distinct agents"
            ));
        }
        if !(1..=MAX_TURNS_PER_ROUND).contains(&self.max_turns_per_round) {
            return Err(format!(
                "max_turns_per_round must be between 1 and {MAX_TURNS_PER_ROUND}"
            ));
        }
        if let Some(name) = &self.name {
            let trimmed = name.trim();
            if trimmed.is_empty()
                || name.len() > MAX_ROOM_NAME_BYTES
                || name.chars().any(char::is_control)
            {
                return Err(format!(
                    "room name must be non-empty, at most {MAX_ROOM_NAME_BYTES} bytes, and free of control characters"
                ));
            }
        }
        let mut seen = HashSet::new();
        for member in &self.members {
            if !crate::is_valid_agent_definition_id(&member.id) || member.id == "title" {
                return Err(format!("invalid room member agent id '{}'", member.id));
            }
            if !seen.insert(member.id.as_str()) {
                return Err(format!("duplicate room member '{}'", member.id));
            }
            if member.name.chars().any(char::is_control) || member.name.len() > 96 {
                return Err(format!(
                    "invalid display name for room member '{}'",
                    member.id
                ));
            }
        }
        Ok(())
    }

    /// Compact human-readable header label shared by CLI and Desktop.
    #[must_use]
    pub fn header_label(&self) -> String {
        if let Some(name) = self
            .name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            return format!("{name} ({})", self.members.len());
        }
        let labels: Vec<&str> = self
            .members
            .iter()
            .take(3)
            .map(RoomMember::display_label)
            .collect();
        if self.members.len() > 3 {
            format!("Room · {}, +{}", labels.join(", "), self.members.len() - 3)
        } else {
            format!("Room · {}", labels.join(", "))
        }
    }

    /// Deterministically select the ordered list of speakers for a user prompt.
    ///
    /// Rules:
    /// - Scans `@<token>` mentions preceded by start-of-string or whitespace /
    ///   opening punctuation (never matches email addresses like `user@example.com`).
    /// - `@all` or `@everyone` selects all members in roster order.
    /// - Explicit `@<id>` (or `@<name>` single-token match) selects matching
    ///   members in mention order without duplicates.
    /// - When no member is mentioned:
    ///   - `FloorMode::MentionOrRoundRobin` selects all members in roster order.
    ///   - `FloorMode::MentionOnly` selects only the lead (first) member.
    /// - Always bounded by `max_turns_per_round` (clamped to `1..=MAX_TURNS_PER_ROUND`).
    #[must_use]
    pub fn select_speakers(&self, prompt: &str) -> Vec<&RoomMember> {
        let cap = usize::from(self.max_turns_per_round.clamp(1, MAX_TURNS_PER_ROUND));
        if self.members.is_empty() {
            return Vec::new();
        }
        let tokens = extract_at_mentions(prompt);
        let mut mention_all = false;
        let mut selected: Vec<&RoomMember> = Vec::new();
        let mut seen: HashSet<&str> = HashSet::new();

        for token in tokens {
            let lower = token.to_ascii_lowercase();
            if lower == "all" || lower == "everyone" {
                mention_all = true;
                break;
            }
            if let Some(member) = self.members.iter().find(|m| {
                m.id.eq_ignore_ascii_case(&lower) || m.display_label().eq_ignore_ascii_case(&lower)
            }) && seen.insert(member.id.as_str())
            {
                selected.push(member);
                if selected.len() >= cap {
                    break;
                }
            }
        }

        if mention_all {
            return self.members.iter().take(cap).collect();
        }
        if !selected.is_empty() {
            return selected;
        }
        match self.mode {
            FloorMode::MentionOrRoundRobin => self.members.iter().take(cap).collect(),
            FloorMode::MentionOnly => self.members.iter().take(1).collect(),
        }
    }
}

/// Extract `@token` mentions while ignoring email addresses (`foo@bar.com`).
fn extract_at_mentions(prompt: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let bytes = prompt.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'@' {
            let boundary_before = i == 0 || {
                let prev = prompt[..i].chars().next_back().unwrap_or(' ');
                prev.is_whitespace()
                    || matches!(prev, '(' | '[' | '{' | '"' | '\'' | '，' | '。' | '：')
            };
            if boundary_before {
                let start = i + 1;
                let mut end = start;
                for (offset, ch) in prompt[start..].char_indices() {
                    if ch.is_alphanumeric() || matches!(ch, '-' | '_') {
                        end = start + offset + ch.len_utf8();
                    } else {
                        break;
                    }
                }
                if end > start {
                    out.push(&prompt[start..end]);
                    i = end;
                    continue;
                }
            }
        }
        let ch_len = prompt[i..].chars().next().map_or(1, char::len_utf8);
        i += ch_len;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_room() -> RoomConfig {
        RoomConfig::new(vec![
            RoomMember::new("developer", "Developer"),
            RoomMember::new("philosophist", "Philosophist"),
            RoomMember::new("operator", "Operator"),
        ])
        .unwrap()
    }

    #[test]
    fn validates_member_bounds_duplicates_and_names() {
        assert!(RoomConfig::new(vec![RoomMember::new("developer", "Developer")]).is_err());
        assert!(
            RoomConfig::new(vec![
                RoomMember::new("developer", "Developer"),
                RoomMember::new("developer", "Dup"),
            ])
            .is_err()
        );
        assert!(
            RoomConfig::new(vec![
                RoomMember::new("developer", "Developer"),
                RoomMember::new("title", "Title"),
            ])
            .is_err()
        );
        let mut room = sample_room();
        room.name = Some("Arch Council".into());
        assert!(room.validate().is_ok());
        assert_eq!(room.header_label(), "Arch Council (3)");
        room.name = Some("bad\nname".into());
        assert!(room.validate().is_err());
    }

    #[test]
    fn floor_control_routes_mentions_all_round_robin_and_ignores_emails() {
        let mut room = sample_room();

        // Explicit @mentions honor mention order and deduplicate.
        fn ids<'a>(prompt: &str, r: &'a RoomConfig) -> Vec<&'a str> {
            r.select_speakers(prompt)
                .into_iter()
                .map(|m| m.id.as_str())
                .collect()
        }
        assert_eq!(
            ids(
                "@operator please check, then @developer and @operator!",
                &room
            ),
            vec!["operator", "developer"]
        );

        // Email address does NOT trigger a mention; falls back to round-robin.
        assert_eq!(
            ids("Contact admin@operator.example.com about logs", &room),
            vec!["developer", "philosophist", "operator"]
        );

        // MentionOnly defaults to lead member when nobody is mentioned.
        room.mode = FloorMode::MentionOnly;
        assert_eq!(ids("What do we think?", &room), vec!["developer"]);
        assert_eq!(
            ids("Hey @Philosophist weigh in", &room),
            vec!["philosophist"]
        );
        assert_eq!(
            ids("@all let us align", &room),
            vec!["developer", "philosophist", "operator"]
        );

        // Hard turn cap bounds speakers even on @all.
        room.max_turns_per_round = 2;
        assert_eq!(ids("@all align", &room), vec!["developer", "philosophist"]);
    }
}
