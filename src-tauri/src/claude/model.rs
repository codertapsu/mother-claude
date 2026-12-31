//! The dashboard API contract (design §4): every type the REST API and the
//! WebSocket serve, serialized as camelCase JSON. The TypeScript mirror lives
//! in `src/app/core/models.ts`.
//!
//! These are *output* types built by the data layer; they are not parsed from
//! `~/.claude` (that is `schema.rs`). All of them implement `Default` so a
//! producer can fill what it knows and leave the rest empty, and all of them
//! also `Deserialize` (tolerantly) so tests and clients can round-trip them.
//!
//! Owner: foundation. Extending a type with a new OPTIONAL field is fine for
//! any agent; renaming or removing a field is a contract change.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

// ───────────────────────────── 4.1 SessionSummary ─────────────────────────────

/// Coarse lifecycle state shown as the status pill.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SessionStatus {
    Working,
    Waiting,
    /// No turn runs, but the session resumes by itself: background work it
    /// started still runs (`activity.kind` `background`), or a `/loop`
    /// wakeup or cron job will wake it (`scheduled`). Not done, and it takes
    /// input like an idle session.
    Background,
    #[default]
    Idle,
    Starting,
    Ended,
    Failed,
    Stopped,
}

/// Where the session runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Surface {
    Vscode,
    Terminal,
    Tmux,
    Desktop,
    Jetbrains,
    Background,
    MotherClaude,
    /// A ChatGPT conversation Mother Claude runs (docs/CHATGPT.md).
    #[serde(rename = "chatgpt")]
    ChatGpt,
    Sdk,
    #[default]
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ActivityKind {
    Thinking,
    Tool,
    Waiting,
    Delegating,
    Background,
    /// Between turns, waiting for a `/loop` wakeup or a cron job
    /// (`resumes_at`).
    Scheduled,
    Compacting,
    Retrying,
    #[default]
    Idle,
    Starting,
    Ended,
}

/// "What is it doing right now" (design §3.5).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Activity {
    pub kind: ActivityKind,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// Epoch ms the current activity started.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub since: Option<i64>,
    /// `scheduled`: epoch ms of the earliest known run of what wakes the
    /// session (absent for a recurring job whose next run is unknown).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resumes_at: Option<i64>,
}

impl Activity {
    pub fn new(kind: ActivityKind, label: impl Into<String>) -> Self {
        Self {
            kind,
            label: label.into(),
            ..Default::default()
        }
    }
}

/// Token counts (de-duplicated by message id in the v2 index).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Usage {
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thinking: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ContextFill {
    pub used: u64,
    pub window: u64,
    /// 0–100.
    pub pct: f64,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TodoSummary {
    pub total: u32,
    pub done: u32,
    pub in_progress: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active_form: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AgentCounts {
    pub running: u32,
    pub total: u32,
    pub workflows_running: u32,
    pub background_running: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ControlChannel {
    Owned,
    Hooks,
    Tmux,
    Pty,
    #[default]
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MessageCap {
    Direct,
    /// Delivered through a hook or tmux.
    Relay,
    #[default]
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum InterruptCap {
    Immediate,
    NextTool,
    #[default]
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SetModeCap {
    Any,
    OnPrompt,
    #[default]
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LifecycleCaps {
    pub stop: bool,
    pub respawn: bool,
    pub rm: bool,
}

/// The button a [`CapLimit`] offers (design §10, ControlCaps v1.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LimitAction {
    InstallForeignControl,
    ReloadPlugins,
    ContinueOwned,
    Fork,
    OpenTerminal,
    OpenOnDesktop,
}

/// One limitation of a session's control channel, with the action that lifts
/// it (if any). `code` is stable for the UI; `text` is the one-line reason.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CapLimit {
    pub code: String,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub action: Option<LimitAction>,
}

/// How a rename reaches the session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RenameCap {
    /// The session itself is renamed (owned `rename_session`, tmux `/rename`).
    Sync,
    /// Only a Mother Claude alias.
    Alias,
    #[default]
    None,
}

/// How attachments reach the session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AttachCap {
    /// Image content blocks (owned).
    Inline,
    /// Uploaded file paths inserted as `@path` text.
    Path,
    #[default]
    None,
}

/// Where a pending approval can be answered from here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ApproveVia {
    /// Owned control protocol (`can_use_tool`).
    Control,
    /// A held `PermissionRequest` hook.
    Hook,
    /// Keys typed into the session's terminal (tmux).
    Keys,
    #[default]
    None,
}

/// What the dashboard can do with a session (design §4.1, computed in
/// `claude::caps`). The UI must be honest about these.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ControlCaps {
    pub channel: ControlChannel,
    pub message: MessageCap,
    pub approve: bool,
    pub answer: bool,
    pub interrupt: InterruptCap,
    pub set_model: bool,
    pub set_mode: SetModeCap,
    pub set_effort: bool,
    pub slash_commands: bool,
    pub attach_images: bool,
    pub stop_task: bool,
    pub fork: bool,
    pub continue_owned: bool,
    pub lifecycle: LifecycleCaps,
    /// A hook event or wake poll arrived from the session's current process
    /// (process-scoped: never decays while the process lives).
    pub hooks_active: bool,
    /// A `/hooks/wait` wake listener is connected right now: a message to an
    /// idle session goes out at once instead of at the next tool call.
    pub wake: bool,
    /// How a rename reaches the session.
    pub rename: RenameCap,
    /// A terminal view is available (`GET /sessions/{id}/terminal`).
    pub terminal: bool,
    /// Keys can be sent (`POST /sessions/{id}/keys`, tmux only).
    pub keys: bool,
    /// How attachments reach the session.
    pub attach: AttachCap,
    /// Where approvals are answered from here.
    pub approve_via: ApproveVia,
    /// Ultracode can be switched here (`POST /sessions/{id}/ultracode`): a
    /// live owned Path B session whose model and workspace can run it.
    pub set_ultracode: bool,
    /// Thinking can be switched here (`POST /sessions/{id}/thinking`): a live
    /// owned Path B session.
    pub set_thinking: bool,
    /// An earlier run of Mother Claude started this live process (before an
    /// update or a restart): nothing reaches it now, but it can be taken
    /// over in place (`POST /sessions/{id}/take-over`: the old process stops,
    /// the same session goes on here). Absent when false.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub take_over: bool,
    /// Machine-readable limits with the action that lifts each one.
    pub limits: Vec<CapLimit>,
    /// Human-readable reasons/limits for the UI (the `text` of each limit;
    /// kept for clients that predate `limits`).
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ModelInfo {
    /// Model id as the CLI reports it (e.g. `claude-opus-4-8`).
    pub id: String,
    /// Display label (e.g. `Opus 4.8`).
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context_window: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PrLink {
    pub number: u64,
    pub url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repo: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LastError {
    pub kind: String,
    pub text: String,
    pub at: i64,
}

/// Where a session's `effort` comes from (design2 §1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EffortSource {
    /// An owned session's `get_settings.applied.effort`: what the CLI sends.
    Applied,
    /// The last main-thread hook report or transcript record.
    Observed,
    /// What Mother Claude asked an owned session for (not confirmed yet).
    Requested,
    /// The process's `--effort` argument.
    Launch,
}

/// A session's ultracode state (absent = unknown).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum UltracodeState {
    On,
    Off,
    /// Requested, but the model or workspace cannot run it (owned only).
    Unavailable,
}

/// Why a session's `ultracode` is not known.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum UltracodeUnknown {
    /// No message sent yet: Claude Code notes ultracode only then.
    NoPrompt,
    /// The session restarted since its last message: a restart turns
    /// ultracode off (VS Code doesn't switch it back on), so what it was
    /// before (`ultracodeBefore`) says nothing about now.
    Restarted,
    /// The transcript is still being read.
    Reading,
    /// A manual `/compact` may have hidden what Claude Code noted.
    Compacted,
    /// The session's Claude Code version doesn't note ultracode.
    Unsupported,
}

/// Where a session's `ultracode` comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum UltracodeSource {
    /// An owned session's `get_settings.applied`.
    Applied,
    /// The transcript, as of the last message sent: the marker Claude Code
    /// wrote after it, or, without one, what its earlier markers said.
    Transcript,
    /// The process's `--effort ultracode` / inline `--settings`.
    Launch,
    /// What Mother Claude asked an owned session for, not confirmed by the
    /// CLI yet (after a switch, or a model change that may leave it unable
    /// to run).
    Requested,
}

/// Thinking mode of a session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ThinkingMode {
    /// On, the model decides how much (adaptive-capable models).
    Adaptive,
    /// On with a token budget (`budget`).
    On,
    Off,
}

/// Where a session's `thinking` comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ThinkingSource {
    /// What Mother Claude set on an owned session (spawn option or toggle).
    Control,
    /// The process's launch arguments (later in-app toggles are invisible).
    Launch,
    /// The CLI default for the model and the user's `alwaysThinkingEnabled`.
    Default,
}

/// A session's thinking setting, with where it comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThinkingInfo {
    pub mode: ThinkingMode,
    pub source: ThinkingSource,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub budget: Option<u32>,
}

/// Whose session it is, when it is not Claude's (docs/CHATGPT.md).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Assistant {
    #[serde(rename = "chatgpt")]
    ChatGpt,
}

impl Assistant {
    /// By name, `claude` or nothing being Claude (`None`); an error for a
    /// name this build does not know, which is never taken for Claude.
    pub fn named(name: Option<&str>) -> Result<Option<Self>, String> {
        match name.map(str::trim) {
            None | Some("" | "claude") => Ok(None),
            Some("chatgpt") => Ok(Some(Self::ChatGpt)),
            Some(other) => Err(format!(
                "{other:?} is no assistant Mother Claude knows (claude, chatgpt)."
            )),
        }
    }
}

/// What a ChatGPT conversation may do on this computer (`chatgpt::threads`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Access {
    /// Look at its folder and change nothing; it asks for more.
    Read,
    /// Work in its folder; it asks for more.
    #[default]
    Folder,
    /// Everything, asking nobody.
    Full,
}

/// One row of the session list (design §4.1).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SessionSummary {
    pub id: String,
    pub name: String,
    /// Absent: Claude's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assistant: Option<Assistant>,
    /// A ChatGPT conversation's: what it may do.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub access: Option<Access>,
    /// It is a role of a team: that access is not anybody's to change, as
    /// its team's guard answers what it asks to change.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub access_fixed: bool,
    /// A ChatGPT conversation's: the Claude session it went on in when its plan
    /// was used up (docs/CHATGPT.md).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub went_on: Option<WentOn>,
    /// The role it plays in a team that runs on this computer
    /// (docs/TEAMS.md): stopped, it goes on as that role. Absent for any
    /// other, and for a role that runs here for another computer's team.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<SessionRole>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub project_name: String,
    pub cwd: String,
    pub surface: Surface,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entrypoint: Option<String>,
    pub owned: bool,
    pub live: bool,
    pub status: SessionStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub waiting_for: Option<String>,
    pub activity: Activity,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<ModelInfo>,
    /// The best-known effort level (see `effort_source`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    /// Where `effort` comes from. `applied` without an `effort`: the CLI
    /// says the model has no effort levels (Haiku); both absent: unknown.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effort_source: Option<EffortSource>,
    /// Absent = unknown (see `ultracode_unknown`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ultracode: Option<UltracodeState>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ultracode_source: Option<UltracodeSource>,
    /// `transcript`: epoch ms of the last message sent, as of which
    /// `ultracode` holds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ultracode_at: Option<i64>,
    /// Why `ultracode` is unknown (absent when it is known).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ultracode_unknown: Option<UltracodeUnknown>,
    /// `restarted`: the value as of the last message before the running
    /// process started, and when that was.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ultracode_before: Option<UltracodeState>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ultracode_before_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thinking: Option<ThinkingInfo>,
    /// Epoch ms of the last thinking block in the main transcript.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_thinking_at: Option<i64>,
    /// `Some(true)` only when fast mode was observed or applied.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fast: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub permission_mode: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub git_branch: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pr_link: Option<PrLink>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub started_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_activity_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pid: Option<u32>,
    /// Short background job id (for `claude stop|respawn|rm|logs|attach`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub job_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tmux_pane: Option<String>,
    pub usage: Usage,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost_usd: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost_final: Option<bool>,
    /// Priced cost of what was written since local midnight (main + subagent
    /// files; absent when nothing priced happened today).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost_today: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context: Option<ContextFill>,
    pub message_count: u64,
    /// ≤ 240 chars.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_prompt: Option<String>,
    /// ≤ 240 chars.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub todos: Option<TodoSummary>,
    pub agents: AgentCounts,
    pub queued: u32,
    /// Light previews of what needs a human (design §10 B2): the full items
    /// come from `GET /inbox`, `GET /sessions/{id}` (`pendingDetail`) and the
    /// `pending{item}` WS frame.
    pub pending: Vec<PendingPreview>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_error: Option<LastError>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remote_control: Option<bool>,
    pub control: ControlCaps,
    /// `costUsd` is an estimate: some usage was priced with the standard
    /// table although it ran in a different speed tier, or had no known price.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost_estimated: Option<bool>,
    /// Lifetime usage/cost are still being computed (a live transcript was
    /// bootstrapped from its tail; the full pass runs in the background).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usage_partial: Option<bool>,
    /// Pidfile `name` (the CLI's own session name, e.g. `mother-claude-25`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cli_name: Option<String>,
    /// The Claude account the session runs (or ran) under; absent while only
    /// the Default account exists (docs/ACCOUNTS.md §4.4).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<AccountRef>,
    /// The id of the account it is switching to, while a switch waits for
    /// its turn to end or is under way (docs/ACCOUNTS.md §15.1); absent
    /// otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub switching_to: Option<String>,
    /// The other computer it lives on now, when its lease names one
    /// (docs/PLAN-MACHINES.md §5.7): this machine's copy is read only and
    /// it runs there. Absent while it lives here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lives_on: Option<LivesOn>,
    /// Its browser tabs (docs/BROWSER.md): the browser its lease is in, how
    /// many tabs, whether that browser is connected — or that the user
    /// stopped it. Absent when it never used the browser here; the tabs
    /// themselves are `GET /api/sessions/{id}/browser`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub browser: Option<SessionBrowser>,
    /// Its scheduled prompts (`claude::schedule`): how many will send, the
    /// soonest, whether one waits. Absent when none will.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scheduled: Option<ScheduledSummary>,
    /// How a pause holds it (`claude::usage_guard`): near a plan limit, or
    /// paused by hand. Absent while nothing does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paused: Option<PausedSummary>,
    /// It was running when the computer or Mother Claude restarted, and
    /// nobody has continued or dismissed it since (`claude::restarts`): it
    /// stays in the list until then. Absent otherwise, and always while it
    /// runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restart: Option<RestartStop>,
}

/// What stopped a session that was running when the computer or Mother
/// Claude restarted (`claude::restarts`), and the settings it ran with, so
/// its *Continue* goes on as it ran.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RestartStop {
    /// When Mother Claude found it stopped (epoch ms): its first look after
    /// the restart.
    pub at: i64,
    pub cause: RestartCause,
    /// Its model, effort and permission mode when it last ran.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission_mode: Option<String>,
}

/// What restarted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RestartCause {
    /// The computer: every session it ran stopped.
    Computer,
    /// Mother Claude (quit, updated, crashed): the sessions it ran stopped
    /// with it.
    App,
}

/// How a pause holds a session, as the session list and its page show it
/// (`claude::usage_guard::paused_summary`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PausedSummary {
    /// The pause (`up_…`).
    pub pause: String,
    /// `limit` (near a plan limit) or `manual` (someone paused it).
    pub kind: String,
    /// `pausing` (it waits for a safe moment), `stopped` (its work was
    /// stopped), `held` (its scheduled run waits) or `paused` (between
    /// turns, nothing stopped).
    pub state: String,
    /// When it paused (or was asked to).
    pub since: i64,
    /// When it resumes by itself (a limit's reset plus the buffer); absent:
    /// it waits for someone.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resume_at: Option<i64>,
    /// A limit's: the window's use then, its key and label.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pct: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub window: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Paused by hand: by whom.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    /// Pausing: the step it waits for, since when; `nextTool`: through the
    /// plugin's hooks it stops at its next tool call.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step_since: Option<i64>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub next_tool: bool,
    /// What stopped (the turn, agents, workflows), in Mother Claude's words.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub doing: Vec<String>,
    /// Held: its scheduled run, when due.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub run: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub run_at: Option<i64>,
    /// Paused by hand: its background agents and workflows finish their
    /// work (`wait`) or stopped with it (`stop`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
    /// Messages that were queued behind its turn, held until it goes on.
    #[serde(skip_serializing_if = "is_zero")]
    pub messages: u32,
    /// Mother Claude keeps it paused: a resume reached nothing, so what it
    /// was to carry waits for *Resume* or a message (`usage_guard::
    /// keep_unreached`).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub kept: bool,
    /// Why its last resume reached nothing, if one did not.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// A session's scheduled prompts, as the session list and its page show
/// them.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ScheduledSummary {
    /// The ones that will send (on, with a next time).
    pub count: u32,
    /// The soonest (epoch ms).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_at: Option<i64>,
    /// One is due and waits (for the turn to end, or a usage pause).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub waiting: bool,
    /// The paused ones that keep a time (sent nothing until resumed).
    #[serde(skip_serializing_if = "is_zero")]
    pub paused: u32,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

/// A session's browser use, as the session list and its page show it.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SessionBrowser {
    /// The tabs of its groups the desktop knows a page of, in every browser
    /// it works in.
    pub tabs: u32,
    /// The name of the browser it works in now (Browser › its row): where
    /// its commands without a tab go.
    pub browser: String,
    /// Its tab group's colour there (Chrome's names: blue, green, …); empty
    /// while stopped.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub color: String,
    /// That browser is connected now.
    pub connected: bool,
    /// The user stopped it: its browser actions are refused until then (ms).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stopped_until: Option<i64>,
    /// The other browsers it has tabs in, by name.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub others: Vec<String>,
    /// How many of its tabs are in private (incognito, InPrivate) windows.
    #[serde(skip_serializing_if = "is_zero")]
    pub private_tabs: u32,
}

/// The computer a session lives on, when it is not this one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LivesOn {
    /// Its machine id.
    pub machine: String,
    /// Its name as this computer shows it.
    pub name: String,
    /// Since when (ms).
    pub since: i64,
    /// The lease's epoch.
    pub epoch: u64,
}

/// An account as a chip on a session, a conversation or a job.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountRef {
    pub id: String,
    pub name: String,
    pub color: String,
    pub kind: crate::claude::accounts::AccountKind,
}

impl SessionSummary {
    /// Claude's own: what reads Claude Code's files, accounts and limits is
    /// for these only.
    pub fn is_claude(&self) -> bool {
        self.assistant.is_none()
    }

    /// Whether the session is in the `active` scope: live, waiting on a human,
    /// or active within the last 24 h.
    pub fn in_active_scope(&self, now_ms: i64) -> bool {
        const DAY_MS: i64 = 24 * 60 * 60 * 1000;
        self.live
            || !self.pending.is_empty()
            || self.restart.is_some()
            || self
                .last_activity_at
                .or(self.started_at)
                .is_some_and(|t| now_ms - t < DAY_MS)
    }

    /// Waiting on a person: a question, an approval (the list's "Needs you").
    pub fn needs_you(&self) -> bool {
        self.status == SessionStatus::Waiting || !self.pending.is_empty()
    }

    /// The session list's search: `q` (lower case) appears in its title,
    /// name, project, folder, branch, last prompt, model, effort (and the
    /// words its chips use for it), its ultracode, fast and thinking-off
    /// chips, or its id — what the list's search box matches in the client
    /// (`sessionMatches`), so a search over earlier sessions finds the same.
    pub fn matches_search(&self, q: &str) -> bool {
        let effort_words: &[&str] = match self.effort.as_deref() {
            Some("low") => &["low"],
            Some("medium") => &["medium", "med"],
            Some("high") => &["high"],
            Some("xhigh") => &["extra high", "x-high"],
            Some("max") => &["max"],
            _ => &[],
        };
        let thinking_off = self
            .thinking
            .as_ref()
            .is_some_and(|t| t.mode == ThinkingMode::Off);
        let texts = [
            self.title.as_deref(),
            Some(self.name.as_str()),
            Some(self.project_name.as_str()),
            Some(self.cwd.as_str()),
            self.git_branch.as_deref(),
            self.last_prompt.as_deref(),
            self.model.as_ref().map(|m| m.label.as_str()),
            self.model.as_ref().map(|m| m.id.as_str()),
            self.effort.as_deref(),
            (self.ultracode == Some(UltracodeState::On)).then_some("ultracode"),
            (self.fast == Some(true)).then_some("fast"),
            thinking_off.then_some("thinking off"),
            (!self.is_claude()).then_some("chatgpt"),
            Some(self.id.as_str()),
        ];
        texts
            .into_iter()
            .flatten()
            .chain(effort_words.iter().copied())
            .any(|t| t.to_lowercase().contains(q))
    }
}

// ─────────────────────────── 4.2 PendingItem & respond ─────────────────────────

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct QuestionOption {
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Question {
    pub question: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub header: Option<String>,
    pub options: Vec<QuestionOption>,
    pub multi_select: bool,
}

/// One "always allow …" option offered with a permission prompt.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PermissionSuggestion {
    pub index: usize,
    pub label: String,
    /// `addRules` | `setMode` | `addDirectories` | … (the raw `type`).
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub destination: Option<String>,
    /// Outlives this request (written to settings, bypass mode, new dirs):
    /// dangerous ⇒ local or allowDangerous device only.
    pub standing: bool,
    /// The CLI's own `PermissionUpdate`, echoed back verbatim when chosen.
    pub raw: Value,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PendingKind {
    #[default]
    Permission,
    Question,
    Plan,
    Elicitation,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PendingSource {
    /// Path B stream-json control request.
    #[default]
    Owned,
    /// Foreign session via the hooks plugin (held PermissionRequest).
    Hook,
    /// The HTTP bridge's Agent SDK host.
    Bridge,
    /// The Path A sidecar.
    Sidecar,
    /// Seen on disk, not answerable here.
    Observed,
    /// A browser action waiting for approval (`extension::actions`).
    Browser,
    /// A command a session asks to run on another computer
    /// (`machines::work`, docs/PLAN-MACHINES.md Phase 4).
    Machine,
    /// A session asks to read, message, ask or start another session
    /// through Mother Claude's MCP tools (`mcp::sessions`, docs/MCP.md
    /// "Sessions working together").
    Session,
    /// What a ChatGPT conversation asks before it goes beyond what it may
    /// do (`chatgpt::approvals`).
    #[serde(rename = "chatgpt")]
    ChatGpt,
}

/// Something a human must act on (design §4.2).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PendingItem {
    pub id: String,
    pub session_id: String,
    pub kind: PendingKind,
    pub source: PendingSource,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_use_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent_type: Option<String>,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub questions: Option<Vec<Question>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plan: Option<String>,
    pub suggestions: Vec<PermissionSuggestion>,
    pub dangerous: bool,
    /// Why the server classified the item as dangerous (B3,
    /// `pending::classify_dangerous`), for the card's red-border reason.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dangerous_reason: Option<String>,
    pub answerable: bool,
    pub created_at: i64,
    /// When it is answered with a no unless somebody answers it before
    /// (epoch ms; `orchestration::unanswered`). Absent: it waits.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub declines_at: Option<i64>,
    /// What Mother Claude can remember of an answer to it (`pending::rules`,
    /// docs/PERMISSIONS.md): absent when nothing can be.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grant: Option<GrantOffer>,
    /// Its input was too large to keep: only what tells the call is left of
    /// it, and nothing is allowed by what it seems to say.
    #[serde(skip)]
    pub input_cut: bool,
    /// The permission mode its session runs in as Claude Code asks, as far as
    /// the channel knows it (`pending::unasked`).
    #[serde(skip)]
    pub asked_in: Option<String>,
    /// What has a person asked, as far as the channel knows it.
    #[serde(skip)]
    pub asked_by: Option<AskedBy>,
    /// Why it asks although its user never wants to be asked: a word of
    /// `pending::unasked::still_asks`, which a page puts in its own.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub still_asks: Option<String>,
}

/// What has a person asked about a tool's call in a mode that otherwise asks
/// nobody: Claude Code's own safety check, or somebody who said so on purpose.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AskedBy {
    /// Claude Code's safety check (`rm -rf "$DIR"/*`).
    Check,
    /// An *ask* rule in Claude Code's settings.
    Rule,
    /// A hook: the user's, a plugin's, or the guard's of a team.
    Hook,
    /// The setting that closes what is outside of the session's folders.
    Folders,
    /// The tool: a person has to answer on its own card.
    Tool,
    /// Something else it says, or nothing: an organization's limit, a file's
    /// first way to a connector, a message to another computer.
    Other,
}

/// What a permission rule allows (`pending::rules`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RuleKind {
    /// A session's tool call: a tool family (`Bash`, `Edit`, `Read`,
    /// `WebFetch`, …) or one exact tool.
    #[default]
    Tool,
    /// A command a session runs on another computer (`machine_run`).
    Run,
    /// A task a session hands to another computer (`machine_task`).
    Task,
    /// Talking to other sessions (`session_read`, `session_send`,
    /// `session_ask`, `session_start`): here or on another computer.
    Sessions,
    /// *Never ask*: what Claude Code itself still asks a session that runs in
    /// Bypass permissions, dangerous or not (`pending::unasked`).
    Unasked,
}

/// What a rule's patterns name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PatternKind {
    /// The first words of a command (`cargo test` covers `cargo test --lib`).
    Command,
    /// Files, as globs relative to the session's folder (`src/**`).
    Path,
    /// Sites (`docs.rs`, `*.github.com`).
    Domain,
    /// Sessions, by id: talking to other sessions between this one and
    /// those, both ways.
    Session,
}

/// Where a rule applies.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RuleScope {
    /// One session.
    #[default]
    Session,
    /// Every session in one project folder.
    Project,
    /// Everywhere on the computer (for runs and tasks: the computer they
    /// run on).
    Computer,
}

/// A card's offer to remember its answer (`PendingItem.grant`): what a rule
/// made from it would name.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GrantOffer {
    pub kind: RuleKind,
    /// `kind: tool`: the tool family (`pending::rules::family_of`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool: Option<String>,
    /// What a pattern names here; absent: this kind takes none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub patterns: Option<PatternKind>,
    /// Patterns to start from (`cargo test`, `src/app/**`, `docs.rs`).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub suggested: Vec<String>,
    pub session: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_name: Option<String>,
    /// The project folder (absent: the session has none).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project_name: Option<String>,
    /// `kind: run | task`: the computer it runs on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub machine: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub machine_name: Option<String>,
    /// Why nothing can be remembered (a dangerous action): only *Allow once*.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blocked: Option<String>,
    /// `kind: sessions`, on a card that is dangerous because the session it
    /// talks to runs without permission prompts: what it remembers covers
    /// those sessions too, so every choice needs the dangerous right.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub ungated: bool,
    /// `kind: sessions`, on a card between Claude and ChatGPT: what it
    /// remembers covers words that go from one to the other too.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub crossing: bool,
    /// `kind: sessions`: the session the card talks to, on this computer —
    /// offered as *with this session only* (both ways).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub with: Option<TalkWith>,
    /// Claude Code's own check asked it of a session in Bypass permissions:
    /// its session, or its project's, can go on without being asked at all
    /// (`remember.never`), also when nothing else about it can be remembered.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub unasked: bool,
    /// … and so can the team here its session plays a role in.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub team: Option<OfferTeam>,
}

/// The team whose role a card's session plays (`GrantOffer::team`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct OfferTeam {
    pub id: String,
    pub label: String,
}

/// The other session of a permission between two sessions
/// (`GrantOffer::with`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TalkWith {
    pub id: String,
    pub name: String,
    /// One of the two runs without permission prompts: remembering it
    /// covers that, and needs the dangerous right.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub ungated: bool,
}

/// Quick answers offered on a list card (single single-select question with
/// at most four options).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct QuickOptions {
    pub options: Vec<String>,
}

/// What `SessionSummary.pending` carries: just enough for list cards and
/// quick actions. Never contains the tool input, plan or question bodies.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PendingPreview {
    pub id: String,
    pub kind: PendingKind,
    pub source: PendingSource,
    pub title: String,
    /// ≤ 240 chars.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent_id: Option<String>,
    pub dangerous: bool,
    pub answerable: bool,
    pub created_at: i64,
    pub question_count: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub quick: Option<QuickOptions>,
}

/// Longest `PendingPreview.detail`.
pub const PREVIEW_DETAIL_MAX: usize = 240;

fn clip_chars(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

impl From<&PendingItem> for PendingPreview {
    fn from(p: &PendingItem) -> Self {
        let questions = p.questions.as_deref().unwrap_or_default();
        let quick = match (p.kind, questions) {
            (PendingKind::Question, [q])
                if !q.multi_select && (1..=4).contains(&q.options.len()) =>
            {
                Some(QuickOptions {
                    options: q.options.iter().map(|o| o.label.clone()).collect(),
                })
            }
            _ => None,
        };
        let detail = p
            .detail
            .clone()
            .or_else(|| questions.first().map(|q| q.question.clone()))
            .or_else(|| {
                p.plan
                    .as_deref()
                    .map(|t| t.lines().next().unwrap_or("").to_string())
            })
            .filter(|d| !d.trim().is_empty())
            .map(|d| clip_chars(&d, PREVIEW_DETAIL_MAX));
        PendingPreview {
            id: p.id.clone(),
            kind: p.kind,
            source: p.source,
            title: clip_chars(&p.title, PREVIEW_DETAIL_MAX),
            detail,
            tool_name: p.tool_name.clone(),
            agent_id: p.agent_id.clone(),
            dangerous: p.dangerous,
            answerable: p.answerable,
            created_at: p.created_at,
            question_count: questions.len() as u32,
            quick,
        }
    }
}

/// How a pending item left the store (`pendingResolved` frame).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PendingOutcome {
    Allowed,
    Denied,
    Answered,
    #[default]
    Withdrawn,
    Expired,
    Cancelled,
}

/// Who (or what) resolved a pending item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ResolverKind {
    /// A paired device (`name` = the device name).
    Device,
    /// This computer (`name` = "Mac" or "PC", `paths::machine_noun`).
    Desktop,
    /// The session's own host answered or dropped it (VS Code, the terminal,
    /// the CLI cancelling, the process exiting).
    #[default]
    Host,
    /// Nobody answered in time.
    Timeout,
    /// A permission the user gave (`name`: what it allows,
    /// `pending::rules`).
    Permission,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ResolvedBy {
    pub kind: ResolverKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

/// A pending item was answered or withdrawn (WS `pendingResolved`, and the
/// `resolution` of a `409 already_decided`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PendingResolved {
    /// The pending item id.
    pub id: String,
    pub session: String,
    pub outcome: PendingOutcome,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub by: Option<ResolvedBy>,
    /// Epoch ms.
    pub at: i64,
    /// One human line for toasts / the timeline, e.g. "Allowed by Marcus's
    /// iPhone · Always allow Bash(npm test:*) in this session".
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

// ─────────────────────────────────── 4.3 Agents ───────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AgentKind {
    #[default]
    Subagent,
    WorkflowAgent,
    Bash,
    Monitor,
    Teammate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AgentStatus {
    Running,
    Done,
    Failed,
    Stopped,
    #[default]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AgentInfo {
    pub id: String,
    pub kind: AgentKind,
    pub session_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<String>,
    pub depth: u32,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub agent_type: Option<String>,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub phase: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workflow_run_id: Option<String>,
    pub status: AgentStatus,
    pub background: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub started_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_activity_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub activity: Option<Activity>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tokens: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_uses: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub worktree: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_use_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub task_id: Option<String>,
    pub can_stop: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WorkflowStatus {
    #[default]
    Running,
    Completed,
    Failed,
    Killed,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WorkflowPhase {
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WorkflowAgentCounts {
    pub total: u32,
    pub running: u32,
    pub done: u32,
    pub failed: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WorkflowRun {
    pub run_id: String,
    pub name: String,
    pub status: WorkflowStatus,
    pub phases: Vec<WorkflowPhase>,
    pub agents: WorkflowAgentCounts,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub started_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub task_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_tokens: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TodoStatus {
    #[default]
    Pending,
    InProgress,
    Completed,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Todo {
    pub content: String,
    pub status: TodoStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active_form: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum BackgroundTaskKind {
    #[default]
    Bash,
    Agent,
    Workflow,
    Monitor,
    /// A command run on another computer (`machines::work`).
    Machine,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BackgroundTask {
    pub id: String,
    pub kind: BackgroundTaskKind,
    pub label: String,
    /// `running` | `completed` | `failed` | `killed` | … (free text).
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub started_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<i64>,
    pub output_available: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum QueueVia {
    #[default]
    Owned,
    HookBusy,
    HookIdle,
    Tmux,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum QueueStatus {
    #[default]
    Queued,
    Delivered,
    Cancelled,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct QueuedMessage {
    pub id: String,
    pub text: String,
    pub created_at: i64,
    pub via: QueueVia,
    pub status: QueueStatus,
    /// The message can still be taken back (`DELETE /queue/{id}`).
    pub cancellable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FileChanged {
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub added: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub removed: Option<u64>,
}

/// Where a conversation is on disk (`SessionDetail.files`, docs/ACCOUNTS.md
/// §14.1): absolute paths, from the index.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ConversationFiles {
    /// The main transcript the index uses (an id in two directories: the
    /// most recently written copy).
    pub transcript: String,
    /// Its `projects/<enc>/<id>/` folder (subagents, tool results).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
    /// `file-history/<id>/` (the `/rewind` snapshots).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_history: Option<String>,
    /// The account whose directory holds them (`default` for the shared
    /// folder, which token accounts use too).
    pub account: String,
}

/// `GET /api/sessions/{id}`: the summary plus everything the detail view needs.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SessionDetail {
    #[serde(flatten)]
    pub summary: SessionSummary,
    pub agents_detail: Vec<AgentInfo>,
    pub workflows: Vec<WorkflowRun>,
    pub tasks: Vec<BackgroundTask>,
    pub todos_detail: Vec<Todo>,
    pub queued_messages: Vec<QueuedMessage>,
    pub files_changed: Vec<FileChanged>,
    /// The full pending items (store items first, then observed ones).
    pub pending_detail: Vec<PendingItem>,
    /// Where it is on disk; left out while it has no transcript.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub files: Option<ConversationFiles>,
}

/// One session's running agents for `GET /api/agents` and the `fleet` frame.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FleetSession {
    pub session_id: String,
    pub name: String,
    /// Running agents: subagents, workflow agents, background shells and
    /// monitors.
    pub agents: Vec<AgentInfo>,
    /// Running workflow runs of the session.
    pub workflows: Vec<WorkflowRun>,
    /// The session's account (absent while only the Default exists).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<AccountRef>,
}

/// Cross-session counts for the fleet header (`GET /agents`, `fleet` frame).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FleetSummary {
    /// Live sessions currently working.
    pub working: u32,
    /// Live sessions between turns that resume by themselves (status
    /// `background`: background work, a scheduled wakeup or job).
    pub background: u32,
    /// Running subagents + workflow agents across sessions.
    pub agents_running: u32,
    /// Running workflow runs.
    pub workflows_running: u32,
    /// Running background shells / monitors.
    pub background_running: u32,
    /// Sessions with an answerable pending item.
    pub need_you: u32,
    /// Priced cost written since local midnight, across sessions (the sum
    /// of their `costToday`, not of their lifetime `costUsd`).
    pub cost_today: f64,
    /// The same per account (absent while only the Default exists).
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub accounts: std::collections::BTreeMap<String, AccountFleet>,
}

/// One account's part of the fleet header.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AccountFleet {
    pub working: u32,
    pub background: u32,
    pub need_you: u32,
    pub live: u32,
    pub cost_today: f64,
}

// ────────────────────────────────── 4.4 UiEvent ───────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum UiRole {
    User,
    #[default]
    Assistant,
    System,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum UiKind {
    Prompt,
    #[default]
    Text,
    Thinking,
    Tool,
    Result,
    Image,
    Notice,
    Compact,
    Error,
    Task,
    Relayed,
    Todos,
    Question,
    Plan,
    /// A pending item was resolved (who allowed/denied what; timeline row).
    Decision,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct UiTool {
    pub id: String,
    pub name: String,
    pub summary: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub input: Option<Value>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct UiPatch {
    pub path: String,
    pub hunks: Vec<Value>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct UiResult {
    pub tool_use_id: String,
    pub is_error: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub patch: Option<UiPatch>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub truncated: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct UiImage {
    pub media_type: String,
    /// `/api/sessions/<id>/media/<uuid>/<blockIdx>` — never inline base64.
    #[serde(rename = "ref")]
    pub reference: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct UiQuestion {
    pub questions: Vec<Question>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub answers: Option<BTreeMap<String, String>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct UiPlan {
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct UiTask {
    pub task_id: String,
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
}

/// One normalised transcript entry (design §4.4).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct UiEvent {
    /// Stable across reads (the record uuid plus block index), so clients can
    /// dedupe REST pages against live WS appends.
    pub id: String,
    /// `message.id` of the API message this block belongs to (the client drops
    /// a live `stream` bubble when a UiEvent with the same messageId arrives).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ts: Option<i64>,
    pub role: UiRole,
    pub kind: UiKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Whether the assistant ended its turn with these words, or went on after
    /// them; absent when nothing says so.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ends_turn: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool: Option<UiTool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<UiResult>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image: Option<UiImage>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub todos: Option<Vec<Todo>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub question: Option<UiQuestion>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plan: Option<UiPlan>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub task: Option<UiTask>,
}

/// `GET /api/sessions/{id}/transcript` page: newest-last.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TranscriptPage {
    pub events: Vec<UiEvent>,
    /// Cursor for the previous page (opaque byte offset), absent at the start.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub before: Option<String>,
    /// Cursor for `sub{since}` / live appends (opaque byte offset of EOF).
    pub tail: String,
    /// `after=` asked for more than one bounded read can return: refetch the
    /// last page instead.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reset: Option<bool>,
}

// ─────────────────────────────── 4.6 live frames ──────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum StreamKind {
    #[default]
    Text,
    Thinking,
    Tool,
    Status,
}

/// An owned session's live delta (`stream` WS frame).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct StreamFrame {
    pub kind: StreamKind,
    /// The API message id (`message_start.message.id`) the delta belongs to;
    /// the client drops its live bubble once a transcript UiEvent with the
    /// same `messageId` arrives.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message_id: Option<String>,
    /// The content block index within that message.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub index: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delta: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum NoticeLevel {
    #[default]
    Info,
    Success,
    Warning,
    Error,
}

// ───────────────────────────────────── misc ───────────────────────────────────

/// `GET /api/me` and the `me` of the WS `hello` frame.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Me {
    /// `desktop` | `device` | `local-script`.
    pub principal: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// `loopback` | `lan` | `tunnel` | `bridge-loopback`.
    pub ingress: String,
    pub local: bool,
    /// Whether THIS request may perform dangerous actions.
    pub allow_dangerous: bool,
    /// The ingress used for policy: `tunnel` for anything proxied (B1).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effective_ingress: Option<String>,
    /// Device platform as given at pairing (B1).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub platform: Option<String>,
    /// When this device was paired, epoch ms (B1).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub paired_at: Option<i64>,
    /// The device's LAN dangerous grant (B1).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allow_dangerous_lan: Option<bool>,
    /// The device's internet dangerous grant (B1).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allow_dangerous_internet: Option<bool>,
    /// The client address this server sees (non-local callers only) (B1).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub client_ip: Option<String>,
    /// The system the desktop runs (`macos`, `windows`, `linux`): a folder
    /// typed for it follows its rules, and a phone shows hints in its form.
    pub host_os: String,
}

// ─────────────────────────── plan usage (design2 §3) ──────────────────────────

/// Where the shown plan usage came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PlanUsageSource {
    /// An active `get_usage` read (through an owned session or the helper).
    Live,
    /// An owned session's `rate_limit_event` (5-hour and weekly only).
    Stream,
    /// The CLI's own last-known snapshot in `~/.claude.json` (≤ 1 h old).
    Cache,
}

/// The CLI's severity of a limit row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PlanSeverity {
    Normal,
    Warning,
    Critical,
}

/// One plan-usage window (5-hour session, weekly, weekly per model).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PlanWindow {
    /// Stable id: `five_hour`, `seven_day`, `seven_day_<model>`.
    pub key: String,
    pub label: String,
    /// Percent used, 0–100 (can exceed 100). 0 once `resetsAt` has passed.
    pub pct: f64,
    /// Epoch ms the window resets.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resets_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub severity: Option<PlanSeverity>,
}

/// Paid usage beyond the plan.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ExtraUsage {
    pub enabled: bool,
    /// Used this month, in minor units of `currency` (`decimals` places).
    pub used_minor: i64,
    /// Monthly limit in minor units, when one is set.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit_minor: Option<i64>,
    /// ISO 4217 code (`USD`) as the CLI sent it; absent when it sent none
    /// or something else — amounts then have no known currency.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub currency: Option<String>,
    pub decimals: u32,
    /// Percent of the limit used, 0–100.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub utilization: Option<f64>,
}

/// The claude.ai plan's usage limits (`GET /api/usage`, `planUsage` frame).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PlanUsage {
    /// `false`: no claude.ai plan usage (API key, third-party provider, a
    /// token without the profile scope) — hide the UI.
    pub available: bool,
    /// Ordered for display.
    pub windows: Vec<PlanWindow>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extra_usage: Option<ExtraUsage>,
    /// Epoch ms the shown data was produced: the last full read (a live read
    /// or the CLI's snapshot), or the first stream update when there was
    /// none yet.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fetched_at: Option<i64>,
    /// Where `fetched_at`'s data came from (`stream` only for data that
    /// came from the stream alone).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<PlanUsageSource>,
    /// Epoch ms a running owned session last updated the 5-hour and weekly
    /// windows (`rate_limit_event`), when that is newer than `fetched_at`;
    /// the other windows and extra usage are as of `fetched_at`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stream_at: Option<i64>,
    /// An active read is running.
    pub refreshing: bool,
    /// Epoch ms of the next scheduled active read, the 30-minute one while
    /// nothing is active included (absent when reads are manual only,
    /// nobody is connected, or the account has no plan usage).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_refresh_at: Option<i64>,
    /// `0` (manual only) | `180` | `300` (default) | `600`.
    pub interval_secs: u32,
    /// The last failure, as short human text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// `GET /api/sessions/{id}/commands` entry.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CommandInfo {
    pub name: String,
    pub description: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub argument_hint: Option<String>,
}

/// `GET /api/projects` entry (spawn picker).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ProjectInfo {
    pub path: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_activity_at: Option<i64>,
    /// The CLI's workspace-trust dialog was accepted for this path.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trusted: Option<bool>,
    /// Number of known sessions in this directory.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sessions: Option<u32>,
}

/// An image attached to a message or spawn (`images?: [{mediaType, data}]`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ImageInput {
    /// `image/png` | `image/jpeg` | `image/gif` | `image/webp`.
    pub media_type: String,
    /// Base64 (no data: prefix).
    pub data: String,
}

/// How `POST /sessions/{id}/message` delivered the text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Delivery {
    /// Written to an owned session now.
    #[default]
    Sent,
    /// Accepted but waiting (owned session busy / hook relay pending).
    Queued,
    /// Handed to a foreign session through tmux or a hook.
    Relayed,
}

/// The role a session plays in a team that runs on its computer.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SessionRole {
    /// The team's id and label.
    pub team: String,
    pub label: String,
    /// The role's id and title.
    pub role: String,
    pub title: String,
}

/// Where a ChatGPT conversation went on while its plan was used up.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WentOn {
    /// The Claude session.
    pub session: String,
    pub at: i64,
    /// When ChatGPT's plan opens again, as it was known then.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub until: Option<i64>,
    /// Until when that session knows what was said (epoch ms).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub told_at: Option<i64>,
    /// ChatGPT went on with it itself since: the next time it goes on in another
    /// one.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub over: bool,
    /// What is said to the conversation goes there now (as it is looked at).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub now: bool,
}

/// Response of `POST /sessions/{id}/message`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MessageReceipt {
    pub delivery: Delivery,
    pub message_id: String,
    /// For a session Mother Claude runs: how many of its turns were over
    /// when the message went in (`mcp::sessions::Turns`).
    #[serde(skip)]
    pub after: Option<u64>,
    /// The session that has it, when it woke a stopped one: a team's role,
    /// which goes on as itself, or as a new one when its conversation is gone
    /// (`orchestration::launcher::wake`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// The list's search and its "Needs you" on the server: what the client
    /// matches (`sessionMatches`), chip words included.
    #[test]
    fn a_session_matches_the_search_on_what_the_list_shows() {
        let s = SessionSummary {
            id: "e5ecf333-9a45-419a-8c1c-21bd3bab938f".into(),
            name: "xiangqi-ai".into(),
            title: Some("Xiangqi engine: opening book".into()),
            project_name: "games".into(),
            cwd: "/Users/me/dev/games".into(),
            git_branch: Some("feat/elephant".into()),
            last_prompt: Some("make the horse move".into()),
            model: Some(ModelInfo {
                id: "claude-opus-4-8".into(),
                label: "Opus 4.8".into(),
                context_window: None,
            }),
            effort: Some("xhigh".into()),
            ultracode: Some(UltracodeState::On),
            fast: Some(true),
            thinking: Some(ThinkingInfo {
                mode: ThinkingMode::Off,
                source: ThinkingSource::Launch,
                budget: None,
            }),
            ..Default::default()
        };
        for q in [
            "xiangqi",
            "opening book",
            "games",
            "dev/games",
            "elephant",
            "horse",
            "opus 4.8",
            "claude-opus",
            "xhigh",
            "x-high",
            "extra high",
            "ultracode",
            "fast",
            "thinking off",
            "e5ecf333",
        ] {
            assert!(s.matches_search(q), "{q}");
        }
        assert!(!s.matches_search("chess"));
        // Words of chips it does not show do not match.
        let plain = SessionSummary {
            effort: Some("low".into()),
            ..Default::default()
        };
        assert!(!plain.matches_search("ultracode") && !plain.matches_search("fast"));
        assert!(plain.matches_search("low") && !plain.matches_search("x-high"));

        assert!(!plain.needs_you());
        let waiting = SessionSummary {
            status: SessionStatus::Waiting,
            ..Default::default()
        };
        assert!(waiting.needs_you());
        let asking = SessionSummary {
            pending: vec![PendingPreview::default()],
            ..Default::default()
        };
        assert!(asking.needs_you());
    }

    #[test]
    fn detail_flattens_summary_and_renames_detail_fields() {
        let d = SessionDetail {
            summary: SessionSummary {
                id: "s1".into(),
                ..Default::default()
            },
            agents_detail: vec![AgentInfo::default()],
            todos_detail: vec![Todo::default()],
            ..Default::default()
        };
        let v = serde_json::to_value(&d).unwrap();
        assert_eq!(v["id"], "s1");
        assert!(v["agentsDetail"].is_array());
        assert!(v["todosDetail"].is_array());
        assert!(v["queuedMessages"].is_array());
        assert!(v["filesChanged"].is_array());
        assert!(v.get("agents_detail").is_none());
        // Summary fields keep camelCase through the flatten.
        assert!(v.get("projectName").is_some());
        assert!(v.get("messageCount").is_some());
    }

    #[test]
    fn enums_use_the_contract_spellings() {
        assert_eq!(json!(Surface::MotherClaude), json!("mother-claude"));
        assert_eq!(json!(Surface::Vscode), json!("vscode"));
        assert_eq!(json!(InterruptCap::NextTool), json!("next-tool"));
        assert_eq!(json!(SetModeCap::OnPrompt), json!("on-prompt"));
        assert_eq!(json!(AgentKind::WorkflowAgent), json!("workflow-agent"));
        assert_eq!(json!(TodoStatus::InProgress), json!("in_progress"));
        assert_eq!(json!(QueueVia::HookBusy), json!("hook-busy"));
        assert_eq!(json!(SessionStatus::Waiting), json!("waiting"));
        assert_eq!(json!(SessionStatus::Background), json!("background"));
        let mut a = Activity::new(ActivityKind::Scheduled, "Scheduled to resume");
        a.resumes_at = Some(9);
        assert_eq!(
            json!(a),
            json!({"kind": "scheduled", "label": "Scheduled to resume", "resumesAt": 9})
        );
    }

    #[test]
    fn tolerant_deserialize_and_renames() {
        let s: SessionSummary =
            serde_json::from_value(json!({ "id": "x", "unknown": 1, "lastActivityAt": 5 }))
                .unwrap();
        assert_eq!(s.last_activity_at, Some(5));
        let a: AgentInfo = serde_json::from_value(json!({ "type": "Explore" })).unwrap();
        assert_eq!(a.agent_type.as_deref(), Some("Explore"));
        let img = serde_json::to_value(UiImage {
            media_type: "image/png".into(),
            reference: "/r".into(),
        })
        .unwrap();
        assert_eq!(img["ref"], "/r");
        assert_eq!(img["mediaType"], "image/png");
    }

    #[test]
    fn session_settings_use_the_contract_names() {
        let s = SessionSummary {
            id: "x".into(),
            effort: Some("max".into()),
            effort_source: Some(EffortSource::Applied),
            ultracode: Some(UltracodeState::Unavailable),
            ultracode_source: Some(UltracodeSource::Applied),
            ultracode_at: Some(7),
            thinking: Some(ThinkingInfo {
                mode: ThinkingMode::On,
                source: ThinkingSource::Control,
                budget: Some(31_999),
            }),
            last_thinking_at: Some(8),
            fast: Some(true),
            control: ControlCaps {
                set_ultracode: true,
                set_thinking: true,
                ..Default::default()
            },
            ..Default::default()
        };
        let v = serde_json::to_value(&s).unwrap();
        assert_eq!(v["effort"], "max");
        assert_eq!(v["effortSource"], "applied");
        assert_eq!(v["ultracode"], "unavailable");
        assert_eq!(v["ultracodeSource"], "applied");
        assert_eq!(v["ultracodeAt"], 7);
        assert_eq!(
            v["thinking"],
            json!({ "mode": "on", "source": "control", "budget": 31_999 })
        );
        assert_eq!(v["lastThinkingAt"], 8);
        assert_eq!(v["fast"], true);
        assert_eq!(v["control"]["setUltracode"], true);
        assert_eq!(v["control"]["setThinking"], true);
        let back: SessionSummary = serde_json::from_value(v).unwrap();
        assert_eq!(back, s);
        // Why it is unknown, and what it was before a restart.
        let restarted = SessionSummary {
            ultracode_unknown: Some(UltracodeUnknown::Restarted),
            ultracode_before: Some(UltracodeState::On),
            ultracode_before_at: Some(9),
            ..Default::default()
        };
        let v = serde_json::to_value(&restarted).unwrap();
        assert_eq!(v["ultracodeUnknown"], "restarted");
        assert_eq!(v["ultracodeBefore"], "on");
        assert_eq!(v["ultracodeBeforeAt"], 9);
        assert!(v.get("ultracode").is_none());
        for (e, s) in [
            (UltracodeUnknown::NoPrompt, "no-prompt"),
            (UltracodeUnknown::Reading, "reading"),
            (UltracodeUnknown::Compacted, "compacted"),
            (UltracodeUnknown::Unsupported, "unsupported"),
        ] {
            assert_eq!(json!(e), json!(s));
        }
        // Unknown settings are absent, not null.
        let v = serde_json::to_value(SessionSummary::default()).unwrap();
        for k in [
            "effortSource",
            "ultracode",
            "ultracodeSource",
            "ultracodeAt",
            "ultracodeUnknown",
            "ultracodeBefore",
            "ultracodeBeforeAt",
            "thinking",
            "lastThinkingAt",
            "fast",
        ] {
            assert!(v.get(k).is_none(), "{k}");
        }
        for (e, s) in [
            (json!(EffortSource::Observed), "observed"),
            (json!(EffortSource::Requested), "requested"),
            (json!(EffortSource::Launch), "launch"),
            (json!(UltracodeSource::Transcript), "transcript"),
            (json!(UltracodeSource::Requested), "requested"),
            (json!(ThinkingMode::Adaptive), "adaptive"),
            (json!(ThinkingSource::Default), "default"),
            (json!(PlanUsageSource::Cache), "cache"),
            (json!(PlanSeverity::Critical), "critical"),
        ] {
            assert_eq!(e, json!(s));
        }
    }

    #[test]
    fn active_scope() {
        let now = 10 * 24 * 60 * 60 * 1000;
        let mut s = SessionSummary::default();
        assert!(!s.in_active_scope(now));
        s.last_activity_at = Some(now - 1000);
        assert!(s.in_active_scope(now));
        s.last_activity_at = Some(now - 25 * 60 * 60 * 1000);
        assert!(!s.in_active_scope(now));
        // A restart stopped it: it stays until continued or dismissed.
        s.restart = Some(RestartStop {
            at: now - 30 * 24 * 60 * 60 * 1000,
            cause: RestartCause::Computer,
            model: None,
            effort: None,
            permission_mode: None,
        });
        assert!(s.in_active_scope(now));
        s.restart = None;
        s.live = true;
        assert!(s.in_active_scope(now));
    }

    #[test]
    fn a_restart_stop_is_camel_case_and_skips_what_it_lacks() {
        let r = RestartStop {
            at: 5,
            cause: RestartCause::App,
            model: Some("claude-opus-5-5".into()),
            effort: None,
            permission_mode: Some("acceptEdits".into()),
        };
        assert_eq!(
            serde_json::to_value(&r).unwrap(),
            json!({"at": 5, "cause": "app", "model": "claude-opus-5-5", "permissionMode": "acceptEdits"})
        );
        let s = SessionSummary::default();
        assert!(serde_json::to_value(&s).unwrap().get("restart").is_none());
    }
}
