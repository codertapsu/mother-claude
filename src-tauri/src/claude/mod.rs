//! Adapter layer over `~/.claude`.
//!
//! This module is the *only* place that knows the on-disk layout and formats of
//! Claude Code's research-preview internals. Everything above it works with the
//! tolerant types defined here, so a single module absorbs version churn.

pub mod accounts;
pub mod activity;
pub mod agents;
pub mod auth;
pub mod backup;
pub mod browser;
pub mod caps;
pub mod control;
pub mod disk;
#[cfg(feature = "experimental")]
pub mod experimental;
pub mod git;
pub mod home;
pub mod hooks;
pub mod ids;
pub mod index;
pub mod live;
pub mod model;
pub mod owned;
pub mod paths;
pub mod plugins;
pub mod pricing;
pub mod registry;
pub mod restarts;
pub mod reveal;
pub mod schedule;
pub mod schema;
pub mod secrets;
pub mod settings;
pub mod summaries;
pub mod switch;
pub mod takeover;
pub mod tmux;
pub mod transcript;
pub mod transfer;
pub mod uievents;
pub mod usage;
pub mod usage_guard;
pub mod watcher;

/// Resolve the Claude Code binary: `$MOTHER_CLAUDE_CLI` if set, else `claude`.
pub fn claude_bin() -> String {
    std::env::var("MOTHER_CLAUDE_CLI")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "claude".to_string())
}

pub use auth::{status as auth_status, AuthStatus};
pub use control::{foreign_injection_enabled, ControlRegistry, OwnedSessionMeta, SpawnOptions};
pub use git::{
    file_patch, overview as git_overview, CommitInfo, FileChange, GitOverview, WorktreeInfo,
};
pub use home::{best_effort_decode, encode_cwd, user_home_dir, ClaudeHome};
pub use registry::{
    build_registry, query_agents, read_state_jsons, stored_transcript, summarize_transcript,
    PendingInput, PendingKind, QuestionOption, RegistryInputs, Session, SessionState, Surface,
    TranscriptSummary, UsageSummary,
};
pub use schema::{
    parse_transcript, parse_transcript_line, AgentEntry, ContentBlock, Message, MessageContent,
    Roster, StateJson, TranscriptEvent, Usage,
};
pub use settings::{read_launch_defaults, LaunchDefaults, ModelOption};
pub use transcript::{read_all as read_transcript, TranscriptTailer};
pub use watcher::{FsWatcher, WatchSender};
