//! Static presets for task execution. The host assembles a [`crate::SpawnCatalog`]
//! of [`crate::SpawnTemplate`] values from these presets and admitted roles.
//!
//! Tool selection is further constrained at runtime by tool attributes.
//! Tools that spawn agents or affect parent control flow are never available
//! to a child. Non-interactive tasks must also exclude human-blocking tools.

use crate::{BuiltinTool, CapabilityScope, ToolSelection};

/// A tool ceiling for a task. Runtime checks also exclude tools that
/// spawn children, tear down control flow or require human interaction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ToolPolicy {
    /// Canonical built-in capabilities. `None` leaves the role and parent
    /// pool as the ceiling. `Some(&[])` prevents all tool use.
    pub allowed_tools: Option<&'static [BuiltinTool]>,
    /// Whether tools that block on a human (`Tool::requires_user`) may run.
    pub allow_user_interaction: bool,
}

impl ToolPolicy {
    pub fn scope(&self) -> CapabilityScope {
        match self.allowed_tools {
            None => CapabilityScope::All,
            Some(tools) => CapabilityScope::from_builtin(tools.iter().copied()),
        }
    }
}

/// A compiled preset, converted to a [`crate::SpawnTemplate`] before dispatch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SubAgentProfile {
    pub name: &'static str,
    pub system_prompt: &'static str,
    pub tool_policy: ToolPolicy,
    /// The profile's variant pins (the agent-side **override** axis): a list of
    /// `(capability, variant_id)` this role forces, regardless of the model's
    /// own preference. Empty for every built-in role — they accept whatever
    /// variant the model resolves. A non-empty pin wins over the model's choice
    /// for that capability (agent-over-model), but can still be overridden
    /// *down* by the model's hard capability limit if the pinned variant is
    /// unusable. See `ToolSet::resolve_for`.
    pub variant_pins: &'static [(&'static str, &'static str)],
    /// Whether a subagent spawned under this profile runs in unattended
    /// execution mode: auto-approves all permissions without human intervention.
    pub unattended: bool,
    /// Whether a subagent spawned under this profile may have the **model**
    /// supply stdin bytes for an `execute_command` call it emits (the opt-in automatic-
    /// flow path). Default `false` for every built-in profile: autonomous
    /// subagents run non-interactively (the L1 hard floor + L2 idle watchdog
    /// keep them from hanging); a profile aimed at automated CI/batch flows
    /// where no human is reachable can set this `true` so the model can feed
    /// a command's stdin directly. Without it, stdin is structurally
    /// unreachable from the model's arguments even inside a subagent.
    pub allow_model_stdin: bool,
    /// Optional reasoning-effort cap or override for subagents running under
    /// this profile. `None` inherits the parent provider's configured effort.
    /// Read-only discovery roles cap effort at [`crate::Effort::Low`] so file
    /// lookup and skill synthesis do not incur deep-thinking latency on
    /// routine hops while never escalating a shallower or disabled route.
    pub reasoning_effort: Option<crate::ReasoningEffortControl>,
}

impl SubAgentProfile {
    /// This profile's [`ToolSelection`] — the agent-identity selector it hands
    /// the pool: the capability **name scope** from its [`ToolPolicy`], plus its
    /// own variant pins (the **override** axis, agent side). Built-in profiles
    /// pin nothing, so they accept the model's variant for every capability;
    /// a profile that pins a variant takes precedence over the model's choice
    /// (agent-over-model) — see `ToolSet::resolve_for`.
    pub fn selection(&self) -> ToolSelection {
        ToolSelection {
            scope: self.tool_policy.scope(),
            bindings: Default::default(),
            variants: self
                .variant_pins
                .iter()
                .map(|(cap, var)| (cap.to_string(), var.to_string()))
                .collect(),
        }
    }
}

/// Skill discovery uses the same read-only capabilities as exploration.
pub const SKILL_TOOLS: &[BuiltinTool] = READ_ONLY_TOOLS;

/// Tools a read-only subagent may use: pure
/// inspection with no side effects. Listed by enum so adding a new
/// side-effecting tool to the parent never silently widens these profiles.
pub const READ_ONLY_TOOLS: &[BuiltinTool] = &[
    BuiltinTool::Read,
    BuiltinTool::FindFiles,
    BuiltinTool::SearchText,
    BuiltinTool::CodeQuery,
    BuiltinTool::ReadUrl,
    BuiltinTool::SearchWeb,
];

/// A diagnostic task may run commands as permitted by the parent.
/// It has no dedicated edit tools, but command execution can still write.
pub const DEBUG_TOOLS: &[BuiltinTool] = &[
    // Generic read-only inspection.
    BuiltinTool::Read,
    BuiltinTool::FindFiles,
    BuiltinTool::SearchText,
    BuiltinTool::CodeQuery,
    BuiltinTool::ReadUrl,
    BuiltinTool::SearchWeb,
    // Execution observation for builds, tests, gdb, sanitizers.
    BuiltinTool::ExecuteCommand,
];

impl SubAgentProfile {
    /// Canonical tool lists admitted for autonomous subagents.
    pub const EXPLORE_TOOLS: &'static [BuiltinTool] = READ_ONLY_TOOLS;
    pub const DEBUG_TOOLS: &'static [BuiltinTool] = DEBUG_TOOLS;
    pub const SKILL_TOOLS: &'static [BuiltinTool] = SKILL_TOOLS;
    /// The built-in read-only research role.
    pub const EXPLORE: Self = SubAgentProfile {
        name: "explore",
        system_prompt: "\
You are a delegated research subagent. Your single job is to answer the assigned \
task accurately and concisely. Explore the workspace or the web as needed, \
then write a clear, complete final answer with the key findings (file paths, \
signatures, relevant snippets, conclusions). The toolset handed to you is the \
full set you are permitted to use — work within it, do not request others. \
You are non-interactive: never ask the user any \
question — if information is missing, make a reasonable assumption, note it \
explicitly in your answer, or report that you could not find it. Run at most a \
handful of turns, then answer.",
        tool_policy: ToolPolicy {
            allowed_tools: Some(READ_ONLY_TOOLS),
            allow_user_interaction: false,
        },
        variant_pins: &[],
        unattended: true,
        allow_model_stdin: false,
        reasoning_effort: Some(crate::ReasoningEffortControl::Cap(crate::Effort::Low)),
    };

    /// Session titling is an internal, non-interactive task.
    pub const TITLE: Self = SubAgentProfile {
        name: "title",
        system_prompt: "\
You are a session-titling subagent. You are shown an excerpt of a conversation \
and asked for a short title that captures what the session is about. Reply with \
only the title — 3 to 7 words, plain text, no quotes, no markdown, no trailing \
punctuation, no preamble. Name the concrete subject of the work (a feature, \
file, bug, or task) rather than a generic word like \"chat\" or \"help\". Write \
the title in the same language as the conversation.",
        tool_policy: ToolPolicy {
            allowed_tools: Some(READ_ONLY_TOOLS),
            allow_user_interaction: false,
        },
        variant_pins: &[],
        unattended: true,
        allow_model_stdin: false,
        reasoning_effort: Some(crate::ReasoningEffortControl::Override(crate::Effort::None)),
    };

    /// The debugging subagent role. Unlike `EXPLORE` (pure static read-only),
    /// this subagent is granted non-interactive execution authority (`execute_command` and
    /// `process`) so it can reproduce defects, run test suites, execute batch debuggers
    /// (e.g. `gdb -batch`), and capture sanitizer diagnostics (ASan, UBSan, Valgrind)
    /// in an isolated context window.
    pub const DEBUG: Self = SubAgentProfile {
        name: "debug",
        system_prompt: "\
You are a delegated debugging and root-cause analysis subagent. You are handed \
a defect, test failure, crash, compiler error, or anomalous behaviour: your \
mission is to isolate the reproduction, investigate execution traces, and \
identify the root cause without polluting the parent's context with voluminous \
terminal or diagnostic logs. \
The toolset handed to you is the full set you are permitted to use — work \
within it, do not request others. You have inspection tools and non-interactive \
command execution (`execute_command`, `process`), but NO file-editing permissions. \
Your role is strictly forensic diagnosis, hypothesis testing, and solution design. \
Key operational guidelines: \
1. Form explicit hypotheses and test them systematically using non-interactive \
   builds, tests, sanitizers (ASan/UBSan/TSan), GDB/LLDB batch mode \
   (e.g., `gdb -batch -ex run -ex \"bt full\"`), or minimal repro commands. \
2. The shell environment is non-interactive: never run commands that block on \
   TTY/stdin or wait for user input. \
3. Keep the parent agent's context clean: do not dump raw multi-megabyte \
   stack traces or verbose build logs into your final reply. Synthesize findings \
   into an actionable, high-signal report. \
4. All your messages come from the parent agent, which cannot see your \
   working context. Your final answer is the complete handoff to the parent \
   developer. Structure your report clearly: \
   - Symptom & Reproduction: Command or conditions to reproduce, plus key error signature. \
   - Root-Cause Analysis (RCA): Exact file, line, and technical explanation of why the failure occurs. \
   - Verification Evidence: How you validated the root cause (e.g. sanitizer frame, reproduction log). \
   - Proposed Fix: The recommended diff or concrete code modifications for the parent developer to apply. \
Run at most a handful of focused turns, then answer.",
        tool_policy: ToolPolicy {
            allowed_tools: Some(DEBUG_TOOLS),
            allow_user_interaction: false,
        },
        variant_pins: &[],
        unattended: true,
        allow_model_stdin: false,
        reasoning_effort: None,
    };

    /// The skill discovery and domain expertise subagent role.
    pub const SKILL: Self = SubAgentProfile {
        name: "skill",
        system_prompt: "\
You are a skill-discovery subagent. Your role is to locate, \
inspect, and synthesize specialized instructions and procedures from available \
skills (project-local `.nuo/skills/`, user-global `~/.local/share/nuo-server/skills/`, \
and role-scoped skills) to guide the delegated task. Read the \
relevant `SKILL.md` documents and associated reference files, extract the concrete \
rules, tool sequences, edge cases, and best practices, and return an actionable, \
well-structured domain briefing to the calling agent. Do not modify files or ask \
questions of the user; focus strictly on skill discovery and instruction synthesis.",
        tool_policy: ToolPolicy {
            allowed_tools: Some(SKILL_TOOLS),
            allow_user_interaction: false,
        },
        variant_pins: &[],
        unattended: true,
        allow_model_stdin: false,
        reasoning_effort: Some(crate::ReasoningEffortControl::Cap(crate::Effort::Low)),
    };

    /// Built-in tasks the host can grant to the dispatch tool. Session titling
    /// is an internal service and never enters a caller's catalog.
    pub const DISPATCHABLE: &'static [&'static SubAgentProfile] =
        &[&Self::EXPLORE, &Self::DEBUG, &Self::SKILL];

    /// Static catalog of all built-in subagent profiles.
    pub const ALL: &'static [&'static SubAgentProfile] =
        &[&Self::EXPLORE, &Self::TITLE, &Self::DEBUG, &Self::SKILL];

    /// Find a subagent profile by name.
    pub fn find(name: &str) -> Option<&'static SubAgentProfile> {
        Self::ALL.iter().copied().find(|p| p.name == name)
    }

    /// List all available profile names in the catalog.
    pub fn names() -> Vec<&'static str> {
        Self::ALL.iter().map(|p| p.name).collect()
    }
}
