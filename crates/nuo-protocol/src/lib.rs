//! Pure bottom-layer domain types, session events, model wire vocabulary,
//! and optional Wire 54 transport framing (`wire` feature) for Nuo.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

use serde::{Deserialize, Serialize};

pub use async_trait::async_trait;
pub use nuo_ui_view::{ToolUi, valid_contract, valid_extension_id};

// ── Core domain primitives & model wire vocabulary ──────────────────────────

pub mod acp;
pub mod inference;
pub use inference::{DegeneratePattern, StreamLoopDetector, TokenBreakdown, find_balanced_object};
#[cfg(feature = "wire")]
pub mod wire;

pub mod access;
pub mod builtin;
pub mod commit_turn;
pub mod completion;
pub mod computer;
pub mod document;
pub mod effect;
pub mod envelope;
pub mod exposure;
pub mod guard;
pub mod hazard;
pub mod media;
pub mod mention;
pub mod message;
pub mod preview;
pub mod residency;
pub mod risk;
pub mod room;
pub mod scope;
pub mod stream;
mod strict_payload;
pub mod todos;
pub mod tokenizer;
pub mod tool_events;
pub mod tool_output;
pub mod tool_result;
pub mod untrusted;
pub mod usage;
pub mod vfs;
pub mod voice;
pub mod workspace_effects;

pub use access::{ToolAccess, ToolAccesses, ToolFileAccessOperation, normalize_access_path};
pub use builtin::BuiltinTool;
pub use commit_turn::CommitTurn;
pub use completion::{
    CommandAlias, CommandCatalog, CommandEffect, CommandExample, CommandSpec,
    CommandSubcommandSpec, CommandSuggestion, ComposerCompletion, ComposerCompletionKind,
    InputCompletion, InputCompletionKind,
};
pub use document::{DocumentError, DocumentExtractor, ExtractedDocument, PageRange};
pub use effect::{EffectClass, reconciling};
pub use envelope::{
    Attribute, Envelope, ParsedEnvelope, PromptTag, Tag, escape_attribute, file_loaded,
    file_rejected, parse as parse_envelope, parse_with_body as parse_envelope_with_body,
    prompt_block, subagent_result, unescape_attribute,
};
pub use exposure::ToolExposure;
pub use guard::TrajectoryGuardConfig;
pub use hazard::{HazardLevel, ToolPermissionPayload, ToolPermissionSubmission};
pub use media::{ImageNormalizer, NormalizedImage};
pub use mention::*;
pub use message::{
    HookEventKind, ImagePart, InjectionKind, InjectionOrigin, Message, Role, SubagentMeta,
    ToolCall, ToolResult,
};
pub use preview::{PREVIEW_TIMEOUT, PreviewResult};
pub use residency::{CaptureEligibility, classify as classify_capture_eligibility};
pub use risk::RiskProfile;
pub use room::{FloorMode, RoomConfig, RoomMember};
pub use scope::{ScopeTarget, ToolScope};
pub use stream::{
    InputContract, InputExpectation, InputHandler, InputPrompt, ShellLine, ShellStream,
    ShellTermination, ToolProgress, ToolStream,
};
pub use todos::{MAX_TODOS, TodoId, TodoItem, TodoList, TodoStatus, unix_now};
pub use tokenizer::{StreamingCounter, Tokenizer, count_tokens, truncate_to_tokens};
pub use tool_events::{NoticeKind, user_question_view};
pub use workspace_effects::{JournalOp, WorkspaceEffect, WorkspaceEffectReversal};
pub mod tool_selection;
pub use tool_selection::{CapabilityScope, ToolSelection};
pub mod spawn;
pub use spawn::{SpawnCatalog, SpawnTemplate};
pub mod subagent;
pub use subagent::{SubAgentProfile, ToolPolicy};
pub use tool_output::{
    PatchOp, ToolOutput, WebSearchHit, normalize_carriage_returns, truncate_utf8,
};
pub use tool_result as tool_result_header;
pub use untrusted as untrusted_content;
pub use usage::TokenUsage;
pub use vfs::{
    VFS_ROOT_PREFIX, VirtualFileResolver, extract_salient_signatures, extract_virtual_handle,
    is_virtual_path, resolve_physical_spool_path, spool_canonical_path, spool_root_dir,
    vfs_canonical_path, vfs_root_dir, vfs_short_hash,
};

// ── Domain & wire contract modules (consolidated from `nuo-contracts`) ──────

pub mod endpoint;
pub use endpoint::LocalEndpoint;
pub mod discovery;
pub use discovery::Discovery;
pub mod version;
pub use version::{
    ERR_PROTOCOL_MISMATCH, ERR_SERVER_DRAINING, ERR_SERVER_FAILED, ERR_SERVER_NOT_READY,
    ERR_SESSION_GONE, ERR_SESSION_UNRESUMABLE, protocol_accepts,
};
pub mod brand_typography;
pub mod cache;
pub use cache::{
    CachePlan, CacheResolutionError, CacheRetention, PromptCacheCapabilities, PromptCacheMode,
    PromptCacheModePreference, PromptCachePreference, PromptCacheSpec, PromptCacheUsage,
    ResolvedCachePolicy, read_prompt_cache_usage,
};
pub mod request_projection;
pub use request_projection::RequestProjection;
pub mod budget;
pub use budget::{BudgetPeriod, ConnectionBudget};
pub mod pricing;
pub use pricing::{ModelPricing, NanoUsd, PricingTier, TurnCost};

pub mod error;
pub use error::{
    HarnessError, ProviderError, ProviderErrorKind, RetryDisposition, RetryProfile, RetryVerdict,
    TransportDiagnostic,
};

pub mod transcript;
pub use transcript::{
    CompactionMeta, DirectiveKind, DirectivePayload, EntryKind, EntryOrigin, EntryPayload,
    ImageBlobRef, MessagePayload, ProjectionDirective, PrunedMediaOutput, PrunedToolOutput,
    StatePayload, SubagentRef, Transcript, TranscriptEntry, checkpoint_message,
};

pub mod context;
pub mod instructions;
pub mod language;
pub use context::{
    BaselineDrift, BaselineOrigin, Budget, ContextMeasurement, ContextNotice, ContextPlan,
    ContextPlanView, DriftBasis, Elision, FROZEN_INPUT_KEYS, InputDigestRecord, Overflow,
    PlannedBlock, PlannedBlockRecord, PlannedBlockView, Position, PrefixDrift, RULE_BEARING_KEYS,
    Rank, Resume, Stability, ThreadContextBaseline, Topic, WorkspaceContextSnapshot,
    content_digest,
};
pub use language::{MAX_LANGUAGE_TAG_LEN, ResponseLanguage};
pub mod observation;
pub mod request_builder;
pub mod thread;
pub mod thread_view;
pub use instructions::{
    Block, Boundary, InstructionRoute, InstructionSelector, InstructionSource, InstructionText,
    ScopedInstruction, render_blocks,
};

pub mod action;
pub mod command;
pub use command::{
    ChangedFile, CommandRecord, CommandResult, CommandStatus, ReviewStatus, ReviewVerdict,
    SearchHit, UndoRefusal,
};
pub use observation::{
    InvalidationReason, ObservationLifecycle, ObservationMetrics, TerminationReason, Trust,
};
pub use request_builder::{RequestBuilder, RequestContext};
pub use thread::{
    BlobRef, BranchId, BranchPolicy, BranchState, FactContext, FactId, FactKind, FactPayload,
    THREAD_SCHEMA_VERSION, Thread, ThreadError, ThreadFact, ThreadGraph, ThreadId, ThreadRevision,
    ThreadState, ThreadStatus,
};
pub use thread_view::{FactSummary, FoldReason, FoldRecord, RequestView, ThreadWindow};

pub mod auth;
pub use auth::{
    AccountScopeAuthMetadata, CredentialSource, ExtensionMap, GoogleAuthMetadata,
    PreflightValidator, ResolvedAuth, SessionAffinityAuthMetadata, StaticCredentialSource,
    static_credential,
};

pub mod capability;
pub mod connection_auth;
pub mod connection_detail;
pub mod dialects;
pub mod model_providers;
pub mod provider_state;
pub mod wire_cascade;
pub use wire_cascade::WireCascadeState;
/// Default user agent this project sends to providers.
pub const NUO_USER_AGENT: &str = concat!("nuo/", env!("CARGO_PKG_VERSION"));
pub mod effort;
pub use effort::{COMMON_LADDER, Effort, EffortLevel, ReasoningEffortControl};
pub mod tuning;
pub use tuning::{EFFORT_KNOB, THINKING_KNOB, TunableSetting, TunableSettings};
pub mod reasoning;
pub use reasoning::{ReasoningMode, ReasoningSupport};
pub mod dynamic;
pub mod events;
pub use events::{
    AgentEvent, AgentNotice, AgentOp, AgentRequest, AgentResponse, CatalogSyncFailure,
    ConnectStatus, ConnectionTemplateSpec, ContextTokenSnapshot, ContextTokenSource, EventClass,
    HarnessSnapshot, ImagePause, LoopStatus, McpConnectionFailure, McpServerInfo, McpServerState,
    ModelInfo, NoticeSeverity, NoticeSource, PermissionDecision, PermissionRequest,
    PermissionRuleInfo, PluginConfigUpdate, PluginSecretUpdate, PrepareStage, ProviderModelInfo,
    ProviderPickerRow, ProviderPickerSnapshot, QueueMode, QueuedMessage, RetryPoint, RoundEvent,
    RoundInterrupt, RoundInterruptReason, RoundScope, RoundSummary, SkillInfo, SkillPreview,
    StateDelta, StdinReply, StdinRequest, SubagentEvent, ThreadContextSnapshot, ThreadDetail,
    ThreadOrigin, ThreadOverview, ThreadPhase, ThreadPhaseUpdate, ThreadSnapshot, ToolInfo,
    TrustDecision, TurnContext, UserQuestion, UserQuestionOption, UserQuestionReply,
    UserQuestionRequest,
};
pub mod agent_definition;
pub mod agent_relation;
pub mod cognitive;
pub mod execution_policy;
pub mod hooks;
pub mod job;
pub mod model;
pub use agent_definition::{
    AgentDefinition, AgentRuntimeConfig, AgentSelection, ThreadAgentSnapshot,
};
pub use agent_relation::AgentRelation;
pub use cognitive::{
    CognitiveModelPreference, CognitiveTask, HarnessTask, HarnessTaskModelPreference,
    StreamLoopChannel, StreamLoopReviewInput, StreamLoopReviewerTask, StreamLoopVerdict,
    ThreadDigest, ThreadTitleInput, ThreadTitleTask, TrajectoryLoopReviewInput,
    TrajectoryLoopReviewerTask, TrajectoryLoopVerdict,
};
pub use execution_policy::{ContextLifecycle, ExecutionLimits, ExecutionPolicy, PolicyViolation};
pub mod history;
pub use history::{HISTORY_CAP, HistoryEntry, HistorySearchHit, merge_history};
pub mod human_request;
pub use human_request::{
    AutonomousFallbackPolicy, HumanChannelPosture, HumanReply, HumanRequestKind, ReplyProvenance,
};
pub mod identity;
pub mod pressure;
pub mod token_ledger;
pub use token_ledger::{
    BeginRequestParams, MAX_PLAUSIBLE_STREAM_TPS, MIN_DEFENSIBLE_STREAM_SPAN_US,
    PerformanceTimingSource, RequestPerformance, RequestUsageKey, RequestUsageRecord,
    RequestUsageSource, RequestUsageStatus, StreamTokenSource, TokenSourceLedger,
    TokenSourceReport, TokenSourceRow, TokenSourceTotals, TokenTurn, TransportObservation,
    TransportTelemetry, TransportTimings, TurnPerformanceSnapshot, UsageStatSink,
    latest_turn_performance,
};
pub mod usage_stats;
pub use usage_stats::{
    UsageDayTotals, UsageModelRow, UsageModelTotals, UsageStatRecord, UsageStatsReport,
    aggregate_usage_records, day_key_from_epoch_ms,
};
pub mod execution;
pub mod secret;
pub mod security;
pub mod shared_roots;
pub use execution::{
    DirEntry, ExecutionEnvironment, FsError, FsMetadata, FsProvider, ProcessOutput, ProcessRunner,
    ShellIsolation,
};
pub use security::{TrustDomain, WorkspaceSecuritySnapshot, WorkspaceTrustState};

pub mod knowledge;
pub mod workflow;
pub mod workspace;
pub use workspace::{ThreadFilter, ThreadRemovalReport, ThreadRemovalSkip, WorkspaceBinding};

pub mod session_title;

pub mod session_tree;
pub use session_tree::{
    CompactionPayload, ThreadEntry, ThreadEntryId, ThreadEntryKind, ThreadTree,
};
pub use shared_roots::{SharedAdditionalRoots, SharedConfinement};
pub mod plugin_config;
pub use capability::{
    ModelRequest, Provider, ProviderEventStream, ProviderPromptHints, ProviderStreamEvent,
    ProviderTextStream, ProviderTurnContext, ToolSpec, VariantSelection, empty_variant_selection,
};
pub use connection_auth::{ConnectionAuth, Entitlement, LoginMethod, WirePlacement};
pub use connection_detail::{
    BalanceQuota, ConnectionDetail, ConnectionQuotaEntry, ConnectionUsageState,
    ModelAvailabilityRule, PeriodicQuota, ProviderQuotaData, ProviderQuotaSnapshot, ProviderUsage,
    QuotaWindowBucket, QuotaWindowKind, RateLimitSpec, UsageMetric,
};
pub use dialects::{
    AnthropicMessagesDialect, Channel, GoogleGenerateContentDialect, GoogleInteractionsDialect,
    OpenAiChatDialect, OpenAiResponsesDialect, ProviderDialect, ProviderEntry, Transport,
};
pub use dynamic::DynamicCatalog;
pub use plugin_config::{
    PluginConfigCondition, PluginConfigField, PluginConfigFieldKind, PluginConfigGroup,
    PluginConfigOption, PluginConfigSchema, PluginConfigView, PluginRuntimeConfig,
    PluginSecretState, SharedPluginConfig,
};
pub use provider_state::{
    CONTINUATION_ARTIFACT_KEY, ContextRelation, ContextRevision, ContinuationCursor,
    ContinuationMode, CursorInvalidationReason, EnvelopeRevision, OPENAI_RESPONSE_ID_ARTIFACT_KEY,
    OPENAI_RESPONSE_OUTPUT_ARTIFACT_KEY, ProviderArtifacts, ProviderCompletion,
    ProviderCompletionMeta, ProviderCursorState, RequestDelivery, RouteFingerprint,
    read_continuation_cursor, request_envelope_fingerprint, request_prefix_fingerprint,
    select_request_delivery, semantic_context_head, write_continuation_cursor,
};
pub mod monitor;
pub use dialects::{
    DiscoveredModel, ModelListError, ResponsesState, clean_model_display_name,
    format_model_display_name,
};
pub use hooks::{Hook, HookContext, HookEvent, HookOutcome, HookStartSource, RestorePoint};
pub use identity::AgentIdentity;
pub use job::{
    AdoptionInfo, BackgroundJobInfo, BackgroundJobOutcome, BackgroundJobService, CrateChildBridge,
    JobId, JobKind, JobSpec, JobState, Readiness, RestartPolicy,
};
pub use model::{
    Availability, BaselineModels, CapabilityOverrides, ConnectionFilterPolicy, DeclaredModel,
    FittedModel, Model, ModelCapabilities, ModelCapabilityPatch, ModelScopeConfig,
    ModelTargetScope, NamedFilterPolicy, RemoteModelMetadata, WireEntityResolution, WireProtocol,
    baseline_models, model_by_id, register_fitted_models, resolve as resolve_model,
    sanitize_model_id, simple_glob_matches,
};
pub use monitor::{
    MonitorAction, MonitorEvent, MonitorSnapshot, MonitoredTask, MonitoredThread,
    PersistenceHealth, ServerInitStage, ServerPhase, StorageInitDetail, StoragePressure,
    ThreadActivity, ThreadHosting,
};
pub use pressure::{
    CLEARED_TOOL_PREFIX, CRUISE_HIGH_WATERMARK, CRUISE_LOW_WATERMARK, CompactionPolicy,
    ContextBudget, DEFAULT_REQUEST_BODY_LIMIT_BYTES, LayeredRequestWeights, MediaOffload,
    MediaOffloadOutcome, MessageContentFingerprint, MessageTokenWeights,
    PAYLOAD_KEEP_NEWEST_IMAGES, PAYLOAD_RELIEF_UTILIZATION, PRUNE_QUANTUM_FLOOR_TOKENS,
    PruneOutcome, RequestTokenEstimate, RequestWireSize, TAIL_QUARANTINE_TOKENS, ToolSchemaWeights,
    apply_media_offload, estimate_bytes, estimate_draft_tokens, estimate_message_tokens,
    estimate_semantic_json_tokens, estimate_tokens, estimate_tokens_weighted,
    layered_request_weights, media_allowance, media_bytes, message_wire_bytes,
    payload_relief_target, plan_media_offload, prune_tool_results, request_wire_size,
};
pub use secret::SecretString;
pub use session_title::{
    TITLE_EXCERPT_BUDGET_CHARS, TITLE_MAX_LEN, ThreadTitle, clean_title, transcript_excerpt,
};
pub mod surface;
pub use surface::{
    ApiRoot, CatalogShape, HttpVersion, ProviderTransportSpec, RemoteCatalogSource,
    TransportProfile,
};

pub mod context_projection;
pub use context_projection::{
    ContextProjectionCheckpoint, ContextProjectionKind, ContextProjectionResult,
};
pub mod provider_plugin;
pub use provider_plugin::{
    DEFAULT_WASM_MAX_FUEL, DEFAULT_WASM_MAX_MEMORY_BYTES, DEFAULT_WASM_TIMEOUT_MS,
    MAX_PROVIDER_STATE_KEY_BYTES, MAX_PROVIDER_STATE_VALUE_BYTES, MAX_WASM_FUEL,
    MAX_WASM_MEMORY_BYTES, MAX_WASM_TIMEOUT_MS, PROVIDER_PLUGIN_SCHEMA_VERSION, ProtocolRootSpec,
    ProviderDisplayPolicy, ProviderOAuthFlow, ProviderPermissions, ProviderPluginAuthSpec,
    ProviderPluginBaseline, ProviderPluginCatalogMode, ProviderPluginCatalogSpec,
    ProviderPluginManifest, ProviderPluginOAuthSpec, ProviderPluginPricing, ProviderStateScope,
    ProviderStateStore, ProviderWasmHook, ProviderWasmSpec, ResolvedProviderPlugin,
    is_valid_provider_id, supports_hook_on, supports_pipeline_hooks,
};
pub mod agent_manifest;
pub mod extension;
pub mod extension_contract;
pub mod package;
pub use package::{
    BundleReceipt, BundleRequest, PackageBundle, PackageKind, PackageMembers, SkillInstallTarget,
    SkillPackagePlan, SkillPackageRequest,
};
pub mod plugin;
pub use agent_manifest::{
    AGENT_DEFINITION_SCHEMA_VERSION, AgentCapabilities, AgentDefinitionManifest, AgentDependencies,
    AgentMemoryPolicy, AgentMemoryScope, AgentMemoryWrite, AgentPermissions, AgentRetrievalPolicy,
    AgentWorkspace, ResolvedAgentDefinition, is_valid_agent_definition_id, is_valid_tool_name,
    validate_relative_asset_path,
};
pub use plugin::{
    PluginActionReport, PluginAdmission, PluginInventory, PluginInventoryEntry, PluginKind,
};

/// Current protocol version.
///
/// 20: Command effect classes. Every command declares whether it is an
/// act (`Mutation`, recorded) or a reading (`Reading`, ephemeral); the class
/// rides both `CommandSpec` and `RoundEvent::CommandResult`, so a client files a
/// reply where the server says it belongs instead of inferring it. A mixed pair
/// would disagree about which replies are durable rows, which is the exact
/// asymmetry the field removes — hence a hard floor rather than a tolerant field.
///
/// 23: Tool announcement retraction (`RoundEvent::ToolAnnouncementsRetracted`).
/// When a streamed attempt ends before its announced calls are dispatched, the
/// server names the provisional announcements the frontend must retract. A peer
/// that does not model the frame leaves phantom tool steps in the transcript,
/// so the field is a hard floor: every client at 21 must move with it.
///
/// 24: One call identity. `ToolCallStarted` / `ToolInputProgress`
/// stop carrying a separate announcement token and provider slot; they carry
/// the call id that every later event about the call already used.
/// `ToolAnnouncementsRetracted { announcements: [u64] }` becomes
/// `ToolCallsRetracted { ids: [String] }`, and `ToolCall` loses its
/// `announcement` field. A v23 peer cannot deserialize the new shapes, so the
/// floor moves with the ceiling: this is a clean break, not a compatibility
/// layer.
///
/// 25: A discarded attempt carries its own position.
/// `RoundEvent::StreamDiscard` changes from a unit variant to
/// `{ round: u64, turn: u64 }`. A v24 peer cannot decode the struct variant,
/// and a peer that somehow ignored the fields would sweep by a side channel
/// that re-attachment does not populate. The floor moves with the ceiling.
///
/// 26: Turn-scoped events carry their own context. `Round` gains a
/// `RoundScope::Turn { context, event }` envelope carrying round, 0-indexed
/// turn and the turn's send time; session/round events use
/// `RoundScope::Session`. `TurnStarted` and `StreamDiscard` become unit
/// markers, and the client keeps no per-session position or timestamp map.
/// A v25 peer cannot decode the envelope shape; there is no compatibility
/// lane.
///
/// 27: Role-scoped thread control. `ControlReply` gains an optional
/// `payload` carrying the JSON-encoded result of data-bearing verbs
/// (`ListThreads`, `StopThreads`, `PurgeThreads`, usage/endpoint reports).
/// The envelope shape changes, so the floor moves with the ceiling.
///
/// 30: `AgentResponse` and `RoundEvent` wire shapes updated (background job
/// outbox / measured-usage telemetry).
///
/// 31: Permission negotiation carries a suggested prefix scope and an exact
/// `Always` variant, so a client can choose between a generalized
/// `cargo test *` grant and the literal command. The variant is not decodable
/// by a v30 peer and the new server must not interpret a v30 client's `Always`
/// as the generalized grant it never saw, so the floor moves with the ceiling.
///
/// 32: The measured context plan is a wire surface.
/// `AgentRequest` gains `QueryContextPlan` and `AgentResponse` gains
/// `ContextPlan { thread_id, plan }` carrying the rendered body of every active
/// block; `RequestTokenEstimate` names `instructions_tokens` and
/// `tool_schema_tokens`, and `ContextTokenSnapshot` carries both. A v31 peer
/// cannot decode the new variants and would read the unnamed layers as absent,
/// so the floor moves with the ceiling.
/// 33: Multiplexed thread sessions on a single connection.
/// `Wire::Request` gains an optional `thread_id` target; `Wire` gains
/// `Subscribe`, `Unsubscribe`, and `Subscribed`; `AgentResponse` gains
/// `ThreadSubscribed`. Floor moves with the ceiling.
/// 34: Server-scoped draft catalog reconciliation.
/// `AgentRequest` gains `CheckThreadsExist`; `AgentResponse` gains
/// `ThreadsExistence` and `ThreadDeleted`. Floor moves with the ceiling.
/// 35: Monotonic per-thread generation gating (`ThreadKey { id, generation }`,
/// ).
/// 36: Server lifecycle contract and session-free unified handshake.
/// `Wire::Select`/`Welcome` and `AttachAction` are replaced by `Wire::Hello` ->
/// `Wire::ServerHello` and `ThreadTarget`; `ServerPhase` and
/// `MonitorEvent::ServerPhaseChanged` replace `MonitorEvent::ServerDraining`;
/// `ThreadPhase` retires `Binding` and unproduced `Loading`; `Subscribe`,
/// `Subscribed`, `Pick`, `Control`, `ControlReply`, and `Error` carry
/// `request_id` for unified single-connection multiplexing. Clean break.
/// 37: Observable storage migration progress.
/// `ServerPhase::Initializing` gains optional `detail: Option<StorageInitDetail>`
/// (`BackingUp`, `Migrating`, `Verifying`) and `started_at_ms: Option<u64>`.
/// Clean break.
///
/// 38: The context epoch is a wire fact.
/// `RoundEvent::Notice` carries `NoticeKind::ContextBaseline`, a new variant of
/// an enum that already crosses this wire; the census now covers `NoticeKind`,
/// `NoticeSeverity`, `NoticeSource`, and `AgentNotice` so a future variant cannot
/// slip past the number again. `drift_basis`, `baseline_drift`, and `epoch` reach
/// `ContextPlanView`, a variant payload of `AgentResponse`, with the same
/// consequence. A v37 peer decodes neither the new variant nor the new fields and
/// would report a frozen thread as mismatched, so the floor moves with the
/// ceiling.
/// 40: The workspace-trust *manager*. `AgentRequest::SetWorkspaceTrust` edits one
/// asset domain and touches nothing else, and `AgentRequest::RevokeWorkspaceTrust` drops every
/// grant for the workspace — the two operations that used to be spelled `/trust <domain>` and
/// `/untrust`. `TrustWorkspace` keeps its own, different meaning (settle a review: grant the
/// ticked domains and refuse the remaining candidates), so the two shapes are named apart
/// rather than folded into one variant with an inferred mode.
/// 39: Per-thread model tunings and clean route-default separation.
/// `AgentRequest::EditModelReasoning` is retired in favor of
/// `AgentRequest::EditConnectionModel`. `AgentResponse::ProviderSwitched`,
/// `ThreadSnapshot`, and `StateDelta` now carry the thread's authoritative
/// effective `effort` and `thinking` so clients never derive active effort from
/// the global `ProviderPickerSnapshot`. Clean break.
/// 48: Plugin inventory and owner-only plugin lifecycle controls.
/// 49: Explicit thread routing in both directions, required posture and positive generations.
/// 50: Monitor rows carry `round_started_at_ms` (the cause) instead of the
/// self-changing `elapsed_ms` (the effect), so a row is a diffable fact.
/// 51: Dedicated owner IPC voice requests and events carry one consented
/// audio session per connection, independent of chat transcripts.
/// 52: Dedicated owner IPC for scoped computer observations, one-use
/// approvals and a terminal transfer to manual control.
/// 53: Session skill policy and toggles, private previews and typed MCP status.
/// 54: owner-reviewed skill packages, bundle receipts and conditional plugin changes.
pub const PROTOCOL_VERSION: u32 = 54;

/// Initial options and postures when creating a thread.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThreadInitOptions {
    /// `--unattended` / unattended execution posture.
    #[serde(default)]
    pub unattended: bool,
    /// Whether workspace filesystem confinement is enforced (default true).
    #[serde(default = "default_confined")]
    pub confined: bool,
    /// Role id to staff this thread with. `None` = default workspace coding principal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    /// Resume the most recent matching thread instead of creating a new one.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub resume: bool,
}

const fn default_confined() -> bool {
    true
}

impl Default for ThreadInitOptions {
    fn default() -> Self {
        Self {
            unattended: false,
            confined: true,
            role: None,
            resume: false,
        }
    }
}

impl ThreadInitOptions {
    pub fn new(unattended: bool, confined: bool) -> Self {
        Self {
            unattended,
            confined,
            role: None,
            resume: false,
        }
    }

    pub fn with_role(mut self, role: Option<String>) -> Self {
        self.role = role;
        self
    }

    pub fn with_resume(mut self, resume: bool) -> Self {
        self.resume = resume;
        self
    }

    pub fn is_default(&self) -> bool {
        !self.unattended && self.confined && self.role.is_none() && !self.resume
    }
}

/// Target for subscribing a connection to a thread (`Wire::Subscribe`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ThreadTarget {
    /// Create a fresh thread in the caller's project.
    New {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        options: Option<ThreadInitOptions>,
    },
    /// Attach to a specific thread by ID, or auto-resolve the caller's project
    /// thread when `id` is `None`.
    Attach {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<String>,
    },
    /// Open a lightweight picker carrier thread for the threads browser.
    Picker {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        options: Option<ThreadInitOptions>,
    },
}

/// Single-shot session-management verbs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "verb", rename_all = "snake_case")]
pub enum ControlRequest {
    /// Local owner only. Package management is separate from session skill selection.
    ManageSkillPackage {
        request: SkillPackageRequest,
    },
    /// Keep a local record of the reviewed package set. Never grants capabilities.
    ManageBundle {
        request: BundleRequest,
    },
    /// Private reply for a subscribed local owner. The server resolves the
    /// name from the live session and returns a JSON-encoded [SkillPreview].
    PreviewSkill {
        thread_id: String,
        name: String,
    },
    /// Local owner administration. Reject before dispatch on other transports.
    ManageKnowledge {
        request: Box<knowledge::Request>,
    },
    QueryPluginInventory,
    ActivateExtensionMember {
        digest: String,
        group: String,
        id: String,
    },
    RemovePluginRevision {
        digest: String,
    },
    ListExtensionActions,
    ManageWorkflow {
        request: plugin::management::WorkflowChange,
    },
    QueryWorkflowHistory {
        request: plugin::history::HistoryQuery,
    },
    SetupWorkflow {
        request: plugin::setup::WorkflowSetup,
    },
    InvokeExtension {
        invocation: plugin::bundle::Invocation,
    },
    /// Compare and apply a reviewed native plugin under the owner lifecycle lock.
    ApplyReviewedPlugin {
        kind: PluginKind,
        id: String,
        source: Option<String>,
        digest: String,
        previous_digest: Option<String>,
        previous_admission: Option<PluginAdmission>,
    },
    InstallPlugin {
        source: String,
        #[serde(default)]
        force: bool,
    },
    UninstallPlugin {
        kind: PluginKind,
        id: String,
        #[serde(default)]
        force: bool,
    },
    ApprovePlugin {
        kind: PluginKind,
        id: String,
    },
    RevokePlugin {
        kind: PluginKind,
        id: String,
    },
    ReloadPlugins {
        kind: PluginKind,
    },
    CreateThread {
        /// Optional server-local workspace path. `None` creates an unbound
        /// thread rather than guessing the server daemon's working directory.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        project: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        prompt: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        init_options: Option<ThreadInitOptions>,
    },
    SendPrompt {
        thread_id: String,
        text: String,
    },
    Interrupt {
        thread_id: String,
    },
    ResolvePermission {
        thread_id: String,
        request_id: String,
        decision: PermissionDecision,
    },
    KillThread {
        thread_id: String,
    },
    /// the role-scoped durable history listing. Durable rows merge
    /// with resident drivers; records with no live driver come back as
    /// `ThreadHosting::Dormant`.
    ListThreads {
        filter: ThreadFilter,
    },
    /// stop hosted threads (runtime only). The durable transcript
    /// survives and the next attach lazy-resumes it.
    StopThreads {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        filter: Option<ThreadFilter>,
        ids: Vec<String>,
    },
    /// Fork a branch cursor in a live thread. The branch shares the immutable
    /// fact prefix; no conversation bytes are copied.
    ForkBranch {
        thread_id: String,
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from_fact_id: Option<String>,
    },
    /// List every branch cursor of a thread.
    ListBranches {
        thread_id: String,
    },
    /// Switch the thread's active branch.
    SwitchBranch {
        thread_id: String,
        branch_id: String,
    },
    /// Delete a branch cursor. Facts reachable from another branch survive.
    DeleteBranch {
        thread_id: String,
        branch_id: String,
    },
    /// permanently delete durable thread history. The ids are the
    /// exact snapshot the operator confirmed; `filter` guards the scope.
    PurgeThreads {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        filter: Option<ThreadFilter>,
        ids: Vec<String>,
    },
    SuspendThread {
        thread_id: String,
    },
    AskArchivist {
        text: String,
    },
    /// Read the advertised endpoints without credentials.
    GetServerEndpoints,
    /// [INV-USAGE-01]: Read the cross-session model usage report on
    /// the session-free control plane, independent of any active thread.
    ///
    /// The report aggregates the durable day-partitioned store under
    /// `data/usage/`, which outlives every session that ever wrote to it, so
    /// routing the question through a session's duplex made a global statistic
    /// look thread-scoped: the answer arrived on whichever thread happened to
    /// be attached, and no thread at all meant no answer. The reply's
    /// free-string channel carries the JSON-encoded
    /// [`crate::usage_stats::UsageStatsReport`], the same convention
    /// [`ControlRequest::AskArchivist`] and
    /// [`ControlRequest::GetServerEndpoints`] use for their results.
    GetUsageStats {
        /// How many recent terminal requests to include in the event tail.
        event_cap: usize,
    },
}

/// Dynamic server endpoint state report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerEndpointsReport {
    pub tcp_port: u16,
    pub tcp_active: bool,
    pub local_endpoint: Option<String>,
}

pub mod unavailable;
