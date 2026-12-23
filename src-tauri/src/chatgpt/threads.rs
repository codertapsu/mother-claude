//! The ChatGPT conversations Mother Claude runs (docs/CHATGPT.md): starting
//! and resuming them, what is sent to them, their turns, and how they show
//! in the session list.
//!
//! * **The conversation is Codex's.** Mother Claude keeps which ones are its
//!   own and how they are set (`chatgpt.json`); what was said is read from
//!   Codex ([`super::transcript`]).
//! * **Open in Codex only while it is used**: the first message resumes one,
//!   and it is let go ([`RELEASE_AFTER`] without a turn, or stopped), since
//!   Codex lets one process write a conversation: the ChatGPT app can then
//!   go on with it.
//! * **A message during a turn** goes to that turn at once (`turn/steer`):
//!   ChatGPT reads it at its next step. It waits in the list until Codex
//!   says it took it; one an interrupt left behind starts the next turn, so
//!   none is lost. *Send now* is that interrupt.
//! * **What it may do** ([`Access`]) is Codex's own sandbox, and what goes
//!   beyond is asked here ([`super::approvals`]), of the person — never of
//!   Codex's own automatic reviewer.
//! * Its own hands stay off: the ChatGPT app's browser and computer control
//!   ([`OWN_HANDS`]), and a folder is never made trusted in Codex by us.
//!
//! One thing at a time is sent to a conversation (its `gate`); what Codex
//! tells comes in on the reader, which never waits for a call.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::Mutex as AsyncMutex;

use super::routes::rpc_error;
use super::rpc::RpcError;
use super::{events, transcript};
use crate::claude::activity::tool_activity;
use crate::claude::model::{
    Access, Activity, ActivityKind, ApproveVia, Assistant, AttachCap, ContextFill, ControlCaps,
    ControlChannel, Delivery, ImageInput, InterruptCap, LastError, LifecycleCaps, MessageCap,
    MessageReceipt, ModelInfo, PendingPreview, QueueStatus, QueueVia, QueuedMessage, RenameCap,
    SessionDetail, SessionStatus, SessionSummary, StreamFrame, StreamKind, Surface, Todo,
    TodoStatus, TodoSummary, UiEvent, UiKind, UiRole, Usage,
};
use crate::server::error::{ApiError, ApiResult};
use crate::server::ws;
use crate::state::AppState;

/// A conversation nobody writes to is let go after this long.
pub const RELEASE_AFTER: Duration = Duration::from_secs(10 * 60);
/// One nobody wrote to for this long is not *in use* any more.
const CLOSE_AFTER_MS: i64 = 24 * 60 * 60_000;
/// How often that is looked at.
const SWEEP: Duration = Duration::from_secs(20);
/// At most this many conversations are remembered; the oldest go first (from
/// Mother Claude's list only).
const KEEP: usize = 1000;
/// The longest message taken.
pub const TEXT_MAX: usize = 1024 * 1024;
/// The longest name.
const NAME_MAX: usize = 120;
/// Live text goes out in pieces at least this far apart.
const DELTA_GAP: Duration = Duration::from_millis(50);

/// The ChatGPT app's own ways into the browser and the computer: its
/// plugins, and the servers it adds to Codex's settings.
pub(super) const OWN_HANDS: [&str; 3] = [
    "browser@openai-bundled",
    "computer-use@openai-bundled",
    "unified-computer-use@openai-bundled",
];
const OWN_HANDS_SERVERS: [&str; 2] = ["node_repl", "computer-use"];

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

fn clip(s: &str, max: usize) -> String {
    let s = s.trim();
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max - 1).collect();
    out.push('…');
    out
}

impl Access {
    fn sandbox_mode(self) -> &'static str {
        match self {
            Self::Read => "read-only",
            Self::Folder => "workspace-write",
            Self::Full => "danger-full-access",
        }
    }

    fn sandbox_policy(self) -> Value {
        match self {
            Self::Read => json!({ "type": "readOnly", "networkAccess": false }),
            Self::Folder => json!({
                "type": "workspaceWrite", "writableRoots": [], "networkAccess": false,
                "excludeTmpdirEnvVar": false, "excludeSlashTmp": false,
            }),
            Self::Full => json!({ "type": "dangerFullAccess" }),
        }
    }

    /// Whether Codex asks before it goes beyond its sandbox.
    fn approval_policy(self) -> &'static str {
        match self {
            Self::Read | Self::Folder => "on-request",
            Self::Full => "never",
        }
    }
}

/// What Mother Claude keeps of a conversation (`chatgpt.json`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Kept {
    pub id: String,
    pub cwd: String,
    /// Its name, when someone (or Codex) gave it one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Chosen here; none: what the person's Codex uses.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
    pub access: Access,
    pub created_at: i64,
    pub active_at: i64,
    /// In use: listed among the running sessions.
    pub open: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_prompt: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_prompt: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_message: Option<String>,
    pub messages: u64,
    pub usage: Usage,
    /// Brought in from the ChatGPT app.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub brought: bool,
}

/// A message Codex has not taken into a turn yet.
#[derive(Debug, Clone)]
struct Waiting {
    id: String,
    text: String,
    images: Vec<ImageInput>,
    at: i64,
    /// Codex has it (a steer); else it waits here for the turn's end.
    given: bool,
}

#[derive(Debug, Clone)]
struct Turn {
    id: String,
    started: Instant,
    started_at: i64,
}

/// Live text on its way out.
#[derive(Debug)]
struct Delta {
    frame: StreamFrame,
    since: Instant,
}

/// One conversation.
#[derive(Debug, Default)]
struct Conversation {
    kept: Kept,
    /// The Codex process it is open in.
    open_in: Option<u64>,
    turn: Option<Turn>,
    /// The turn that ended last (its start may be heard of later).
    ended_turn: Option<String>,
    activity: Option<Activity>,
    waiting: Vec<Waiting>,
    /// What Codex says it runs with.
    model: Option<String>,
    effort: Option<String>,
    context: Option<ContextFill>,
    todos: Vec<Todo>,
    error: Option<LastError>,
    delta: Option<Delta>,
    /// Items that began and have not ended, by id (approvals name them).
    running: HashMap<String, Value>,
    /// The last message of the turn that runs, and the pictures made in it:
    /// its answer to a session that asked (`mcp::sessions`).
    said: Option<String>,
    made: Vec<String>,
    log: Option<transcript::Log>,
    /// Nothing happened in it since.
    quiet_since: Option<Instant>,
    /// Sends to it, one at a time.
    gate: Arc<AsyncMutex<()>>,
    /// Reads of its history, one at a time.
    reading: Arc<AsyncMutex<()>>,
}

/// The conversations (`state.chatgpt.threads`).
#[derive(Debug, Default)]
pub struct Threads {
    all: Mutex<HashMap<String, Conversation>>,
    /// Agents a conversation started: their thread, and whose it is.
    agents: Mutex<HashMap<String, String>>,
    /// The questions of Codex that wait as cards.
    pub(super) cards: Cards,
}

/// Which card answers which question of Codex.
#[derive(Debug, Default)]
pub(super) struct Cards {
    by_question: Mutex<HashMap<String, String>>,
}

impl Cards {
    pub(super) fn put(&self, asked: &super::rpc::Asked, card: String) {
        lock(&self.by_question).insert(asked.key(), card);
    }

    pub(super) fn take(&self, asked: &super::rpc::Asked) {
        lock(&self.by_question).remove(&asked.key());
    }

    /// The card of the question with this id.
    pub(super) fn take_request(&self, id: &Value) -> Option<String> {
        lock(&self.by_question).remove(&id.to_string())
    }
}

impl Threads {
    /// What `chatgpt.json` holds, read entry by entry.
    pub(super) fn load(kept: Option<&Value>) -> Self {
        let all = kept
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|v| serde_json::from_value::<Kept>(v.clone()).ok())
            .filter(|k| crate::claude::ids::is_session_id(&k.id) && !k.cwd.is_empty())
            .map(|kept| {
                (
                    kept.id.clone(),
                    Conversation {
                        kept,
                        ..Conversation::default()
                    },
                )
            })
            .collect();
        Self {
            all: Mutex::new(all),
            ..Self::default()
        }
    }

    /// What is kept, the most recent first, at most [`KEEP`].
    pub(super) fn kept(&self) -> Vec<Kept> {
        let mut kept: Vec<Kept> = lock(&self.all).values().map(|c| c.kept.clone()).collect();
        kept.sort_by_key(|k| (std::cmp::Reverse(k.active_at), k.id.clone()));
        kept.truncate(KEEP);
        kept
    }

    fn with<R>(&self, id: &str, f: impl FnOnce(&mut Conversation) -> R) -> Option<R> {
        lock(&self.all).get_mut(id).map(f)
    }

    /// It is one of ours.
    pub fn has(&self, id: &str) -> bool {
        lock(&self.all).contains_key(id)
    }

    pub fn get(&self, id: &str) -> Option<Kept> {
        self.with(id, |c| c.kept.clone())
    }

    /// The conversation a Codex thread belongs to: itself, or the one whose
    /// agent it is.
    pub(super) fn owner_of(&self, thread: &str) -> Option<String> {
        if self.has(thread) {
            return Some(thread.to_string());
        }
        lock(&self.agents).get(thread).cloned()
    }

    /// Some conversation is open in Codex: it must keep running.
    pub fn any_open(&self) -> bool {
        lock(&self.all).values().any(|c| c.open_in.is_some())
    }

    /// An item that has begun and not ended.
    pub(super) fn running_item(&self, id: &str, item: &str) -> Option<Value> {
        self.with(id, |c| c.running.get(item).cloned()).flatten()
    }

    pub(super) fn cwd_of(&self, id: &str) -> Option<String> {
        self.with(id, |c| c.kept.cwd.clone())
    }

    /// Its history here, for [`transcript`].
    pub(super) fn with_log<R>(
        &self,
        id: &str,
        f: impl FnOnce(&mut Option<transcript::Log>) -> R,
    ) -> Option<R> {
        self.with(id, |c| f(&mut c.log))
    }

    pub(super) fn reading(&self, id: &str) -> Option<Arc<AsyncMutex<()>>> {
        self.with(id, |c| c.reading.clone())
    }

    /// The messages that wait, as the queue shows them.
    pub fn queued(&self, id: &str) -> Vec<QueuedMessage> {
        self.with(id, |c| {
            c.waiting
                .iter()
                .map(|w| QueuedMessage {
                    id: w.id.clone(),
                    text: w.text.clone(),
                    created_at: w.at,
                    via: QueueVia::Owned,
                    status: QueueStatus::Queued,
                    // Codex cannot give one back.
                    cancellable: !w.given,
                })
                .collect()
        })
        .unwrap_or_default()
    }

    pub fn todos(&self, id: &str) -> Vec<Todo> {
        self.with(id, |c| c.todos.clone()).unwrap_or_default()
    }
}

/// `404` for one that is not ours.
fn no_such(id: &str) -> ApiError {
    ApiError::no_such_session(id)
}

// ─────────────────────────────── in the list ────────────────────────────────

/// What can be done with one here.
fn caps(open: bool) -> ControlCaps {
    ControlCaps {
        channel: ControlChannel::Owned,
        message: MessageCap::Direct,
        approve: true,
        answer: true,
        interrupt: InterruptCap::Immediate,
        set_model: true,
        set_effort: true,
        attach_images: true,
        fork: true,
        lifecycle: LifecycleCaps {
            stop: open,
            // Out of the list here: ChatGPT keeps it.
            rm: true,
            respawn: false,
        },
        rename: RenameCap::Sync,
        attach: AttachCap::Inline,
        approve_via: ApproveVia::Control,
        ..ControlCaps::default()
    }
}

fn name_of(kept: &Kept) -> String {
    kept.name
        .clone()
        .or_else(|| {
            kept.first_prompt
                .as_deref()
                .map(|p| clip(first_line(p), 80))
        })
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| "ChatGPT".into())
}

fn first_line(s: &str) -> &str {
    s.lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("")
}

fn summary_of(c: &Conversation, model_name: &dyn Fn(&str) -> Option<String>) -> SessionSummary {
    let k = &c.kept;
    let name = name_of(k);
    let working = c.turn.is_some();
    let status = match (working, k.open) {
        (true, _) => SessionStatus::Working,
        (false, true) => SessionStatus::Idle,
        (false, false) => SessionStatus::Ended,
    };
    let activity = if working {
        c.activity
            .clone()
            .unwrap_or_else(|| Activity::new(ActivityKind::Thinking, "Thinking"))
    } else {
        crate::claude::summaries::activity_for::<PendingPreview>(status, &[])
    };
    let model = c.model.clone().or_else(|| k.model.clone());
    let done = c
        .todos
        .iter()
        .filter(|t| t.status == TodoStatus::Completed)
        .count() as u32;
    SessionSummary {
        id: k.id.clone(),
        assistant: Some(Assistant::ChatGpt),
        access: Some(k.access),
        title: Some(name.clone()),
        name,
        project_name: crate::claude::paths::last_component(&k.cwd)
            .unwrap_or(&k.cwd)
            .to_string(),
        cwd: k.cwd.clone(),
        surface: Surface::ChatGpt,
        owned: true,
        live: k.open || working,
        status,
        activity,
        model: model.map(|id| ModelInfo {
            label: model_name(&id).unwrap_or_else(|| id.clone()),
            context_window: c.context.map(|x| x.window),
            id,
        }),
        effort: k.effort.clone().or_else(|| c.effort.clone()),
        // What every check for a session that asks nobody reads.
        permission_mode: (k.access == Access::Full).then(|| "bypassPermissions".to_string()),
        started_at: Some(k.created_at),
        last_activity_at: Some(k.active_at),
        usage: k.usage,
        context: c.context,
        message_count: k.messages,
        last_prompt: k.last_prompt.clone(),
        last_message: k.last_message.clone(),
        todos: (!c.todos.is_empty()).then(|| TodoSummary {
            total: c.todos.len() as u32,
            done,
            in_progress: c
                .todos
                .iter()
                .filter(|t| t.status == TodoStatus::InProgress)
                .count() as u32,
            active_form: None,
        }),
        queued: c.waiting.len() as u32,
        last_error: c.error.clone(),
        control: caps(k.open),
        ..SessionSummary::default()
    }
}

/// Each conversation as the session list shows it.
pub fn summaries(state: &AppState) -> Vec<SessionSummary> {
    let models = state.chatgpt.models.names();
    let mut all: Vec<SessionSummary> = lock(&state.chatgpt.threads.all)
        .values()
        .map(|c| summary_of(c, &|id| models.get(id).cloned()))
        .collect();
    for s in &mut all {
        dress(state, s);
    }
    all
}

/// What the rest of Mother Claude knows of it: its scheduled prompts, its
/// browser tabs, its cards — and that it waits for them.
fn dress(state: &AppState, s: &mut SessionSummary) {
    s.scheduled = state.schedules.summary(&s.id);
    s.browser = crate::extension::session_view::summary(state, &s.id);
    s.pending = state
        .pending
        .list(&s.id)
        .iter()
        .map(PendingPreview::from)
        .collect();
    if s.pending.iter().any(|p| p.answerable) {
        s.status = SessionStatus::Waiting;
        s.activity = crate::claude::summaries::activity_for(s.status, &s.pending);
    }
}

/// `GET /api/sessions/{id}`: with its queue, its plan and its cards.
pub fn detail(state: &AppState, summary: SessionSummary) -> SessionDetail {
    let threads = &state.chatgpt.threads;
    SessionDetail {
        todos_detail: threads.todos(&summary.id),
        queued_messages: threads.queued(&summary.id),
        pending_detail: state.pending.list(&summary.id),
        summary,
        ..SessionDetail::default()
    }
}

/// Show how one stands now, to everyone.
pub async fn publish(state: &AppState, id: &str) {
    let models = state.chatgpt.models.names();
    let summary = state
        .chatgpt
        .threads
        .with(id, |c| summary_of(c, &|m| models.get(m).cloned()));
    let Some(mut summary) = summary else {
        return;
    };
    dress(state, &mut summary);
    ws::upsert_session(state, summary).await;
}

// ──────────────────────────────── starting ─────────────────────────────────

/// A new conversation.
#[derive(Debug, Clone, Default)]
pub struct Start {
    /// Checked by the caller ([`crate::claude::owned::launch_cwd`]).
    pub cwd: String,
    pub prompt: String,
    pub images: Vec<ImageInput>,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub access: Access,
    pub name: Option<String>,
}

/// An effort as Codex names them (`low` … `ultra`): a word, since a newer
/// Codex may add one.
pub fn check_effort(effort: &str) -> ApiResult<String> {
    let e = effort.trim();
    let ok = !e.is_empty()
        && e.len() <= 32
        && e.bytes()
            .all(|b| b.is_ascii_lowercase() || b == b'-' || b == b'_');
    ok.then(|| e.to_string())
        .ok_or_else(|| ApiError::unprocessable("invalid_effort", "Name an effort level."))
}

/// How Codex opens a conversation here: its folder, what it may do, who
/// answers for more, and the person's settings but for the app's own hands —
/// with Mother Claude's tools, called with `secret` ([`super::tools`]).
async fn settings(state: &AppState, kept: &Kept, secret: &str) -> Result<Value, RpcError> {
    let own = state
        .chatgpt
        .rpc
        .call(
            state,
            "config/read",
            json!({ "cwd": kept.cwd, "excludeOrigins": true }),
        )
        .await?;
    let own = own.get("config").unwrap_or(&Value::Null);
    let tools = super::tools::server_for(state, secret);
    let told = tools.is_some().then(|| super::tools::instructions(own));
    let mut params = json!({
        "cwd": kept.cwd,
        "approvalPolicy": kept.access.approval_policy(),
        "approvalsReviewer": "user",
        "sandbox": kept.access.sandbox_mode(),
        "config": config_for(own, kept, tools),
    });
    if let Some(told) = told {
        params["developerInstructions"] = json!(told);
    }
    if let Some(model) = &kept.model {
        params["model"] = json!(model);
    }
    Ok(params)
}

/// The settings of one conversation over the person's own (`own`), with
/// Mother Claude's tools (`ours`).
fn config_for(own: &Value, kept: &Kept, ours: Option<Value>) -> Value {
    let has = |table: &str, key: &str| own.get(table).and_then(|t| t.get(key)).is_some();
    let off = json!({ "enabled": false });
    let plugins: serde_json::Map<String, Value> = OWN_HANDS
        .iter()
        .map(|p| (p.to_string(), off.clone()))
        .collect();
    let mut config = json!({ "plugins": plugins });
    // Only one that is there: Codex takes an unknown one for a new server
    // without an address.
    let servers: serde_json::Map<String, Value> = OWN_HANDS_SERVERS
        .iter()
        .filter(|s| has("mcp_servers", s))
        .map(|s| (s.to_string(), off.clone()))
        .chain(ours.map(|s| (super::tools::SERVER.to_string(), s)))
        .collect();
    if !servers.is_empty() {
        config["mcp_servers"] = Value::Object(servers);
    }
    // Codex trusts a folder by itself, for good, when a conversation that
    // may write starts in it, and runs that project's own settings from
    // then on. That is the person's to say, in Codex.
    let mut folders = vec![kept.cwd.clone()];
    if let Ok(real) = crate::claude::paths::canonicalize(Path::new(&kept.cwd)) {
        let real = real.to_string_lossy().into_owned();
        if real != kept.cwd {
            folders.push(real);
        }
    }
    if !folders.iter().any(|f| has("projects", f)) {
        let untrusted: serde_json::Map<String, Value> = folders
            .into_iter()
            .map(|f| (f, json!({ "trust_level": "untrusted" })))
            .collect();
        config["projects"] = Value::Object(untrusted);
    }
    if let Some(effort) = &kept.effort {
        config["model_reasoning_effort"] = json!(effort);
    }
    config
}

/// Start a conversation, with its first message when it has one; its id.
pub async fn start(state: &AppState, req: Start) -> ApiResult<String> {
    // Codex writes a conversation down with its first turn: one nobody said
    // anything in is gone as soon as it is let go.
    if req.prompt.trim().is_empty() && req.images.is_empty() {
        return Err(ApiError::unprocessable(
            "message_needed",
            "A ChatGPT conversation begins with a message: say what you want first.",
        ));
    }
    let now = now_ms();
    let mut kept = Kept {
        cwd: req.cwd,
        name: req
            .name
            .map(|n| clip(&n, NAME_MAX))
            .filter(|n| !n.is_empty()),
        model: req.model,
        effort: req.effort,
        access: req.access,
        created_at: now,
        active_at: now,
        open: true,
        ..Kept::default()
    };
    let (process, answer, id) = open_new(state, &kept, |params| {
        params["serviceName"] = json!("mother_claude");
        ("thread/start", rpc_error)
    })
    .await?;
    kept.id = id.clone();
    let name = kept.name.clone();
    lock(&state.chatgpt.threads.all).insert(
        id.clone(),
        Conversation {
            kept,
            open_in: Some(process),
            log: Some(transcript::Log::new()),
            quiet_since: Some(Instant::now()),
            ..Conversation::default()
        },
    );
    note_settings(state, &id, &answer);
    if let Some(name) = name {
        // Its name in the ChatGPT app too.
        let _ = state
            .chatgpt
            .rpc
            .call(
                state,
                "thread/name/set",
                json!({ "threadId": id, "name": name }),
            )
            .await;
    }
    state.chatgpt.save_soon(state);
    publish(state, &id).await;
    if let Err(e) = send(state, &id, &req.prompt, &req.images).await {
        // Nothing was said in it: nobody misses it.
        forget(state, &id).await;
        return Err(e);
    }
    Ok(id)
}

/// Take one into the list (its history is read when it is opened).
pub(super) async fn add(state: &AppState, kept: Kept) {
    let id = kept.id.clone();
    lock(&state.chatgpt.threads.all).insert(
        id.clone(),
        Conversation {
            kept,
            ..Conversation::default()
        },
    );
    state.chatgpt.save_soon(state);
    publish(state, &id).await;
}

/// Go on in a copy: a conversation of its own with everything said so far.
/// This is what to do with one the ChatGPT app has open.
pub async fn copy(state: &AppState, id: &str) -> ApiResult<String> {
    let kept = state.chatgpt.threads.get(id).ok_or_else(|| no_such(id))?;
    let (process, answer, new) = open_new(state, &kept, |params| {
        params["threadId"] = json!(id);
        params["excludeTurns"] = json!(true);
        ("thread/fork", open_error)
    })
    .await?;
    let now = now_ms();
    let name = clip(&format!("{} (copy)", name_of(&kept)), NAME_MAX);
    add(
        state,
        Kept {
            id: new.clone(),
            name: Some(name.clone()),
            created_at: now,
            active_at: now,
            open: true,
            ..kept
        },
    )
    .await;
    state.chatgpt.threads.with(&new, |c| {
        c.open_in = Some(process);
        c.quiet_since = Some(Instant::now());
    });
    note_settings(state, &new, &answer);
    let _ = state
        .chatgpt
        .rpc
        .call(
            state,
            "thread/name/set",
            json!({ "threadId": new, "name": name }),
        )
        .await;
    publish(state, &new).await;
    Ok(new)
}

/// Have Codex make a conversation: with `kept`'s settings, what `how` adds
/// to them and the call it names. The process it is open in, Codex's answer
/// and the new one's id.
async fn open_new(
    state: &AppState,
    kept: &Kept,
    how: impl FnOnce(&mut Value) -> (&'static str, fn(RpcError) -> ApiError),
) -> ApiResult<(u64, Value, String)> {
    let tools = &state.chatgpt.tools;
    let secret = tools.secret_for(None);
    let opened = async {
        let mut params = settings(state, kept, &secret).await.map_err(rpc_error)?;
        params["threadSource"] = json!("user");
        let (method, refused) = how(&mut params);
        let (process, answer) = state
            .chatgpt
            .rpc
            .call_at(state, method, params)
            .await
            .map_err(refused)?;
        let id = thread_id(&answer)?;
        Ok((process, answer, id))
    }
    .await;
    match &opened {
        Ok((_, _, id)) => tools.bind(&secret, id),
        Err(_) => tools.discard(&secret),
    }
    opened
}

/// The conversation an answer is about.
pub(super) fn thread_id(answer: &Value) -> ApiResult<String> {
    answer
        .get("thread")
        .and_then(|t| t.get("id"))
        .and_then(Value::as_str)
        .filter(|id| crate::claude::ids::is_session_id(id))
        .map(str::to_string)
        .ok_or_else(|| {
            ApiError::new(
                axum::http::StatusCode::BAD_GATEWAY,
                "chatgpt_answer",
                "Codex started no conversation.",
            )
        })
}

/// The model and effort Codex opened it with.
fn note_settings(state: &AppState, id: &str, answer: &Value) {
    let text = |k: &str| {
        answer
            .get(k)
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty() && s.len() <= 128)
            .map(str::to_string)
    };
    state.chatgpt.threads.with(id, |c| {
        c.model = text("model").or(c.model.take());
        c.effort = text("reasoningEffort").or(c.effort.take());
    });
}

/// Drop one from the list (it stays in the ChatGPT app).
pub async fn forget(state: &AppState, id: &str) {
    if lock(&state.chatgpt.threads.all).remove(id).is_none() {
        return;
    }
    lock(&state.chatgpt.threads.agents).retain(|_, owner| owner != id);
    state.chatgpt.tools.forget(id);
    state.chatgpt.save_soon(state);
    crate::pending::withdraw_session(state, id, "session ended").await;
    ws::remove_session(state, id).await;
}

// ───────────────────────────────── opening ─────────────────────────────────

/// The Codex process it is open in, resuming it when it is in none.
async fn open(state: &AppState, id: &str) -> ApiResult<u64> {
    let (kept, open_in) = state
        .chatgpt
        .threads
        .with(id, |c| (c.kept.clone(), c.open_in))
        .ok_or_else(|| no_such(id))?;
    if let Some(process) = open_in.filter(|p| state.chatgpt.rpc.process() == Some(*p)) {
        return Ok(process);
    }
    let secret = state.chatgpt.tools.secret_for(Some(id));
    let mut params = settings(state, &kept, &secret).await.map_err(rpc_error)?;
    params["threadId"] = json!(id);
    params["excludeTurns"] = json!(true);
    let (process, answer) = state
        .chatgpt
        .rpc
        .call_at(state, "thread/resume", params)
        .await
        .map_err(open_error)?;
    state.chatgpt.threads.with(id, |c| {
        c.open_in = Some(process);
        c.turn = None;
        c.quiet_since = Some(Instant::now());
    });
    note_settings(state, id, &answer);
    Ok(process)
}

/// Why a conversation does not open.
fn open_error(e: RpcError) -> ApiError {
    let RpcError::Refused { message, .. } = &e else {
        return rpc_error(e);
    };
    if message.contains("active writer") {
        return ApiError::conflict(
            "chatgpt_open_elsewhere",
            "The ChatGPT app has this conversation open, and only one of the two can write in \
             it. Close it there, or go on in a copy.",
        );
    }
    if message.contains("not found") || message.contains("no rollout") {
        return ApiError::conflict(
            "chatgpt_conversation_gone",
            "ChatGPT does not have this conversation any more: it was deleted there.",
        );
    }
    if message.contains("archived") {
        return ApiError::conflict(
            "chatgpt_conversation_archived",
            "This conversation is archived in the ChatGPT app. Bring it back there first.",
        );
    }
    rpc_error(e)
}

/// Let go of it: the ChatGPT app may write in it now.
async fn release(state: &AppState, id: &str) {
    let process = state
        .chatgpt
        .threads
        .with(id, |c| c.open_in.take())
        .flatten();
    if let Some(process) = process {
        let _ = state
            .chatgpt
            .rpc
            .call_in(process, "thread/unsubscribe", json!({ "threadId": id }))
            .await;
    }
}

// ───────────────────────────────── sending ─────────────────────────────────

pub(super) fn input_of(text: &str, images: &[ImageInput]) -> Vec<Value> {
    let mut input = Vec::new();
    if !text.trim().is_empty() {
        input.push(json!({ "type": "text", "text": text, "text_elements": [] }));
    }
    input.extend(images.iter().map(
        |i| json!({ "type": "image", "url": format!("data:{};base64,{}", i.media_type, i.data) }),
    ));
    input
}

/// Send a message: it starts a turn, or goes to the one that runs.
pub async fn send(
    state: &AppState,
    id: &str,
    text: &str,
    images: &[ImageInput],
) -> ApiResult<MessageReceipt> {
    let images = crate::claude::owned::validate_images(images)?;
    if text.trim().is_empty() && images.is_empty() {
        return Err(ApiError::unprocessable("empty_message", "Send some text."));
    }
    if text.len() > TEXT_MAX {
        return Err(ApiError::unprocessable(
            "message_too_long",
            "The message is too long.",
        ));
    }
    let gate = state
        .chatgpt
        .threads
        .with(id, |c| c.gate.clone())
        .ok_or_else(|| no_such(id))?;
    let message = Waiting {
        id: uuid::Uuid::new_v4().to_string(),
        text: text.to_string(),
        images,
        at: now_ms(),
        given: false,
    };
    let message_id = message.id.clone();
    let _one = gate.lock().await;
    let delivery = deliver(state, id, message).await?;
    drop(_one);
    state.chatgpt.threads.with(id, |c| {
        let k = &mut c.kept;
        k.open = true;
        k.active_at = now_ms();
        if !text.trim().is_empty() {
            k.last_prompt = Some(clip(text, 240));
            // What names it: not the line on which session asked.
            k.first_prompt
                .get_or_insert_with(|| clip(crate::mcp::sessions::words_of(text), 240));
        }
        c.quiet_since = Some(Instant::now());
    });
    state.chatgpt.save_soon(state);
    publish(state, id).await;
    Ok(MessageReceipt {
        delivery,
        message_id,
    })
}

/// Give one message to Codex. Call with the conversation's gate held.
async fn deliver(state: &AppState, id: &str, message: Waiting) -> ApiResult<Delivery> {
    let mut last = RpcError::Timeout;
    for _ in 0..4 {
        let process = open(state, id).await?;
        let input = input_of(&message.text, &message.images);
        let turn = state
            .chatgpt
            .threads
            .with(id, |c| c.turn.as_ref().map(|t| t.id.clone()))
            .ok_or_else(|| no_such(id))?;
        // It counts as waiting before it is sent: Codex may say that it took
        // it before it answers.
        state.chatgpt.threads.with(id, |c| {
            c.waiting.retain(|w| w.id != message.id);
            c.waiting.push(Waiting {
                given: true,
                ..message.clone()
            });
        });
        let sent = match &turn {
            Some(turn) => {
                state
                    .chatgpt
                    .rpc
                    .call_in(
                        process,
                        "turn/steer",
                        json!({
                            "threadId": id, "expectedTurnId": turn,
                            "clientUserMessageId": message.id, "input": input,
                        }),
                    )
                    .await
            }
            None => {
                let mut params = turn_settings(state, id).ok_or_else(|| no_such(id))?;
                params["threadId"] = json!(id);
                params["clientUserMessageId"] = json!(message.id);
                params["input"] = json!(input);
                state
                    .chatgpt
                    .rpc
                    .call_in(process, "turn/start", params)
                    .await
            }
        };
        match (sent, turn) {
            (Ok(_), Some(_)) => return Ok(Delivery::Queued),
            (Ok(answer), None) => {
                let started = answer
                    .get("turn")
                    .and_then(|t| t.get("id"))
                    .and_then(Value::as_str);
                if let Some(turn) = started {
                    begin(state, id, turn);
                }
                return Ok(Delivery::Sent);
            }
            // A turn that takes nothing (it compacts, it reviews): after it.
            (Err(RpcError::Refused { message: why, .. }), Some(turn))
                if is_running(state, id, &turn) && !why.contains("active turn") =>
            {
                state.chatgpt.threads.with(id, |c| {
                    for w in &mut c.waiting {
                        if w.id == message.id {
                            w.given = false;
                        }
                    }
                });
                return Ok(Delivery::Queued);
            }
            // The turn ended (or another began) meanwhile: once Codex said so.
            (Err(e @ RpcError::Refused { .. }), Some(turn)) => {
                last = e;
                for _ in 0..40 {
                    if !is_running(state, id, &turn) {
                        break;
                    }
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
                // It never said: that turn is over.
                if is_running(state, id, &turn) {
                    state.chatgpt.threads.with(id, |c| c.turn = None);
                }
            }
            // That Codex ended: another opens the conversation.
            (Err(e @ RpcError::Gone(_)), _) => {
                last = e;
                state.chatgpt.threads.with(id, |c| {
                    if c.open_in == Some(process) {
                        c.open_in = None;
                        c.turn = None;
                    }
                });
            }
            (Err(e), _) => {
                last = e;
                break;
            }
        }
    }
    state
        .chatgpt
        .threads
        .with(id, |c| c.waiting.retain(|w| w.id != message.id));
    Err(rpc_error(last))
}

/// What each turn starts with: the settings as they are now.
fn turn_settings(state: &AppState, id: &str) -> Option<Value> {
    state.chatgpt.threads.with(id, |c| {
        let k = &c.kept;
        let mut p = json!({
            "approvalPolicy": k.access.approval_policy(),
            "approvalsReviewer": "user",
            "sandboxPolicy": k.access.sandbox_policy(),
        });
        if let Some(model) = &k.model {
            p["model"] = json!(model);
        }
        if let Some(effort) = &k.effort {
            p["effort"] = json!(effort);
        }
        p
    })
}

fn is_running(state: &AppState, id: &str, turn: &str) -> bool {
    state
        .chatgpt
        .threads
        .with(id, |c| c.turn.as_ref().is_some_and(|t| t.id == turn))
        .unwrap_or(false)
}

/// Its turn `turn` runs, unless it has ended already.
fn begin(state: &AppState, id: &str, turn: &str) {
    state.chatgpt.threads.with(id, |c| {
        let known = c.turn.as_ref().is_some_and(|t| t.id == turn);
        if known || c.ended_turn.as_deref() == Some(turn) {
            return;
        }
        c.turn = Some(Turn {
            id: turn.to_string(),
            started: Instant::now(),
            started_at: now_ms(),
        });
        c.error = None;
        c.said = None;
        c.made.clear();
        c.activity = Some(since_now(Activity::new(ActivityKind::Thinking, "Thinking")));
    });
}

fn since_now(mut a: Activity) -> Activity {
    a.since = Some(now_ms());
    a
}

/// Send what the last turn left behind.
async fn flush(state: &AppState, id: &str) {
    let Some(gate) = state.chatgpt.threads.with(id, |c| c.gate.clone()) else {
        return;
    };
    let _one = gate.lock().await;
    // A message sent meanwhile started the next turn, after which these go.
    let left = state
        .chatgpt
        .threads
        .with(id, |c| std::mem::take(&mut c.waiting))
        .unwrap_or_default();
    let mut rest = left.into_iter();
    while let Some(message) = rest.next() {
        if let Err(e) = deliver(state, id, message.clone()).await {
            tracing::warn!(session = %id, code = %e.code, "a message to ChatGPT waits: it could not be sent");
            // Kept, in their order, where they can be seen and taken back.
            state.chatgpt.threads.with(id, |c| {
                for w in std::iter::once(message).chain(rest) {
                    c.waiting.push(Waiting { given: false, ..w });
                }
            });
            break;
        }
    }
    drop(_one);
    publish(state, id).await;
}

/// Stop the turn that runs.
pub async fn interrupt(state: &AppState, id: &str) -> ApiResult<()> {
    let (process, turn) = state
        .chatgpt
        .threads
        .with(id, |c| (c.open_in, c.turn.as_ref().map(|t| t.id.clone())))
        .ok_or_else(|| no_such(id))?;
    let (Some(process), Some(turn)) = (process, turn) else {
        return Ok(());
    };
    let done = state
        .chatgpt
        .rpc
        .call_in(
            process,
            "turn/interrupt",
            json!({ "threadId": id, "turnId": turn }),
        )
        .await;
    match done {
        // Its end comes as Codex tells it; one that is over already said so.
        Ok(_) | Err(RpcError::Refused { .. } | RpcError::Gone(_)) => Ok(()),
        Err(e) => Err(rpc_error(e)),
    }
}

/// *Send now*: the turn stops, and the messages that wait start the next.
pub async fn send_now(state: &AppState, id: &str, message: &str) -> ApiResult<()> {
    let waits = state
        .chatgpt
        .threads
        .with(id, |c| c.waiting.iter().any(|w| w.id == message))
        .ok_or_else(|| no_such(id))?;
    if !waits {
        return Err(ApiError::conflict(
            "not_queued",
            "ChatGPT has this message already.",
        ));
    }
    let running = state
        .chatgpt
        .threads
        .with(id, |c| c.turn.is_some())
        .unwrap_or(false);
    if running {
        interrupt(state, id).await
    } else {
        flush(state, id).await;
        Ok(())
    }
}

/// Take a message back that waits here.
pub async fn cancel(state: &AppState, id: &str, message: &str) -> ApiResult<()> {
    let taken = state
        .chatgpt
        .threads
        .with(id, |c| {
            let Some(at) = c.waiting.iter().position(|w| w.id == message) else {
                return Err(ApiError::not_found(
                    "not_queued",
                    "This message does not wait any more.",
                ));
            };
            if c.waiting[at].given {
                return Err(ApiError::conflict(
                    "not_cancellable",
                    "ChatGPT has this message and reads it at its next step.",
                ));
            }
            c.waiting.remove(at);
            Ok(())
        })
        .ok_or_else(|| no_such(id))?;
    taken?;
    publish(state, id).await;
    Ok(())
}

/// Stop using it here: its turn ends, and the ChatGPT app may go on with it.
pub async fn stop(state: &AppState, id: &str) -> ApiResult<()> {
    if !state.chatgpt.threads.has(id) {
        return Err(no_such(id));
    }
    // What waits is not sent after a stop.
    let left = state
        .chatgpt
        .threads
        .with(id, |c| std::mem::take(&mut c.waiting).len())
        .unwrap_or(0);
    interrupt(state, id).await?;
    for _ in 0..60 {
        let running = state.chatgpt.threads.with(id, |c| c.turn.is_some());
        if running != Some(true) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    // The commands it left running.
    let process = state.chatgpt.threads.with(id, |c| c.open_in).flatten();
    if let Some(process) = process {
        let _ = state
            .chatgpt
            .rpc
            .call_in(
                process,
                "thread/backgroundTerminals/clean",
                json!({ "threadId": id }),
            )
            .await;
    }
    release(state, id).await;
    state.chatgpt.threads.with(id, |c| {
        c.turn = None;
        c.kept.open = false;
    });
    crate::pending::withdraw_session(state, id, "session ended").await;
    if left > 0 {
        ws::publish_notice(
            state,
            crate::claude::model::NoticeLevel::Warning,
            format!("{left} message(s) to ChatGPT were not sent: the conversation was stopped."),
            Some(id),
        );
    }
    state.chatgpt.save_soon(state);
    publish(state, id).await;
    Ok(())
}

/// Use it again here (without a message: it opens with the next one).
pub async fn reopen(state: &AppState, id: &str) -> ApiResult<()> {
    state
        .chatgpt
        .threads
        .with(id, |c| {
            c.kept.open = true;
            c.kept.active_at = now_ms();
        })
        .ok_or_else(|| no_such(id))?;
    state.chatgpt.save_soon(state);
    publish(state, id).await;
    Ok(())
}

// ───────────────────────────────── settings ────────────────────────────────

/// The model, the effort and what it may do hold from its next turn on.
pub async fn set_model(state: &AppState, id: &str, model: &str) -> ApiResult<()> {
    let model = crate::claude::owned::validate_model(model)?;
    let models = &state.chatgpt.models;
    change(state, id, |c| {
        // Another model may not take the effort chosen: its own usual one,
        // said, since Codex would keep the last it was told.
        if c.kept
            .effort
            .as_deref()
            .is_some_and(|e| !models.takes(&model, e))
        {
            c.kept.effort = models.usual_effort(&model);
        }
        c.model = Some(model.clone());
        c.kept.model = Some(model);
    })
    .await
}

pub async fn set_effort(state: &AppState, id: &str, effort: &str) -> ApiResult<()> {
    let effort = check_effort(effort)?;
    change(state, id, |c| c.kept.effort = Some(effort)).await
}

/// The caller has checked the dangerous right for [`Access::Full`].
pub async fn set_access(state: &AppState, id: &str, access: Access) -> ApiResult<()> {
    change(state, id, |c| c.kept.access = access).await
}

async fn change(state: &AppState, id: &str, f: impl FnOnce(&mut Conversation)) -> ApiResult<()> {
    state
        .chatgpt
        .threads
        .with(id, f)
        .ok_or_else(|| no_such(id))?;
    state.chatgpt.save_soon(state);
    publish(state, id).await;
    Ok(())
}

/// Its name, in the ChatGPT app too.
pub async fn rename(state: &AppState, id: &str, name: &str) -> ApiResult<()> {
    let name = clip(
        &name.split_whitespace().collect::<Vec<_>>().join(" "),
        NAME_MAX,
    );
    if name.is_empty() {
        return Err(ApiError::unprocessable(
            "invalid_name",
            "Name must not be empty.",
        ));
    }
    state
        .chatgpt
        .rpc
        .call(
            state,
            "thread/name/set",
            json!({ "threadId": id, "name": name }),
        )
        .await
        .map_err(open_error)?;
    change(state, id, |c| c.kept.name = Some(name)).await
}

// ─────────────────────────────── what Codex tells ──────────────────────────

/// One notification about a conversation. On the reader: nothing here waits
/// for a call to Codex.
pub async fn told(state: &AppState, method: &str, params: &Value) {
    if method == "thread/started" {
        note_agent(state, params);
        return;
    }
    let Some(thread) = params.get("threadId").and_then(Value::as_str) else {
        return;
    };
    // An agent's own steps stay its own: only the conversation's show.
    if !state.chatgpt.threads.has(thread) {
        return;
    }
    let id = thread;
    if !matches!(
        method,
        "item/agentMessage/delta" | "item/reasoning/summaryTextDelta" | "item/plan/delta"
    ) {
        flush_delta(state, id);
    }
    match method {
        "item/agentMessage/delta" => delta(state, id, StreamKind::Text, params),
        "item/reasoning/summaryTextDelta" => delta(state, id, StreamKind::Thinking, params),
        "item/plan/delta" => delta(state, id, StreamKind::Text, params),
        "turn/started" => {
            if let Some(turn) = turn_id(params) {
                begin(state, id, turn);
                publish(state, id).await;
            }
        }
        "turn/completed" => turn_ended(state, id, params).await,
        "item/started" => item_started(state, id, params).await,
        "item/completed" => item_ended(state, id, params),
        "turn/plan/updated" => {
            let todos = todos_of(params);
            state.chatgpt.threads.with(id, |c| c.todos = todos);
            publish(state, id).await;
        }
        "thread/tokenUsage/updated" => note_usage(state, id, params),
        "thread/name/updated" => {
            let name = params
                .get("threadName")
                .and_then(Value::as_str)
                .map(|n| clip(n, NAME_MAX))
                .filter(|n| !n.is_empty());
            if name.is_some() {
                state.chatgpt.threads.with(id, |c| c.kept.name = name);
                state.chatgpt.save_soon(state);
                publish(state, id).await;
            }
        }
        "thread/settings/updated" => {
            let s = params.get("threadSettings").unwrap_or(&Value::Null);
            let text = |k: &str| {
                s.get(k)
                    .and_then(Value::as_str)
                    .filter(|v| !v.is_empty() && v.len() <= 128)
                    .map(str::to_string)
            };
            state.chatgpt.threads.with(id, |c| {
                c.model = text("model").or(c.model.take());
                c.effort = text("effort").or(c.effort.take());
            });
        }
        "error" if params.get("willRetry").and_then(Value::as_bool) == Some(true) => {
            state.chatgpt.threads.with(id, |c| {
                c.activity = Some(since_now(Activity::new(ActivityKind::Retrying, "Retrying")));
            });
            publish(state, id).await;
        }
        "model/rerouted" => {
            let to = params.get("toModel").and_then(Value::as_str).unwrap_or("");
            say(
                state,
                id,
                "rerouted",
                UiKind::Notice,
                format!("Answered by {to} this time."),
            );
        }
        "thread/closed" => {
            state.chatgpt.threads.with(id, |c| {
                c.open_in = None;
                c.turn = None;
            });
            publish(state, id).await;
        }
        _ => {}
    }
}

/// An agent a conversation started has a thread of its own.
fn note_agent(state: &AppState, params: &Value) {
    let thread = params.get("thread").unwrap_or(&Value::Null);
    let text = |k: &str| thread.get(k).and_then(Value::as_str);
    if let (Some(id), Some(parent)) = (text("id"), text("parentThreadId")) {
        if let Some(owner) = state.chatgpt.threads.owner_of(parent) {
            lock(&state.chatgpt.threads.agents).insert(id.to_string(), owner);
        }
    }
}

fn turn_id(params: &Value) -> Option<&str> {
    params
        .get("turn")
        .and_then(|t| t.get("id"))
        .and_then(Value::as_str)
}

/// Live text: gathered for a moment, then sent to who watches.
fn delta(state: &AppState, id: &str, kind: StreamKind, params: &Value) {
    let (Some(item), Some(text)) = (
        params.get("itemId").and_then(Value::as_str),
        params.get("delta").and_then(Value::as_str),
    ) else {
        return;
    };
    let writing = kind == StreamKind::Text;
    let mut out = Vec::new();
    let changed = state.chatgpt.threads.with(id, |c| {
        let same = c
            .delta
            .as_ref()
            .is_some_and(|d| d.frame.kind == kind && d.frame.message_id.as_deref() == Some(item));
        if !same {
            out.extend(c.delta.take().map(|d| d.frame));
            c.delta = Some(Delta {
                frame: StreamFrame {
                    kind,
                    message_id: Some(item.to_string()),
                    index: Some(0),
                    delta: Some(String::new()),
                    ..StreamFrame::default()
                },
                since: Instant::now(),
            });
        }
        if let Some(d) = &mut c.delta {
            if let Some(t) = &mut d.frame.delta {
                t.push_str(text);
            }
            if d.since.elapsed() >= DELTA_GAP {
                out.extend(c.delta.take().map(|d| d.frame));
            }
        }
        let doing = if writing {
            (ActivityKind::Thinking, "Writing")
        } else {
            (ActivityKind::Thinking, "Thinking")
        };
        let now = c.activity.as_ref().map(|a| (a.kind, a.label.as_str()));
        if now == Some(doing) {
            false
        } else {
            c.activity = Some(since_now(Activity::new(doing.0, doing.1)));
            true
        }
    });
    for frame in out {
        ws::publish_stream(state, id, frame);
    }
    if changed == Some(true) {
        let (state, id) = (state.clone(), id.to_string());
        tokio::spawn(async move { publish(&state, &id).await });
    }
}

fn flush_delta(state: &AppState, id: &str) {
    let frame = state
        .chatgpt
        .threads
        .with(id, |c| c.delta.take().map(|d| d.frame))
        .flatten();
    if let Some(frame) = frame {
        ws::publish_stream(state, id, frame);
    }
}

/// What an item that began means for "what is it doing", and the tool a live
/// row names.
fn doing(item: &Value) -> Option<(Activity, Option<Value>)> {
    let text = |k: &str| {
        item.get(k)
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
    };
    let tool = |name: &str, summary: &str| {
        let summary = clip(first_line(summary), 200);
        (
            tool_activity(name, Some(&summary)),
            Some(json!({ "id": events::id_of(item), "name": name, "summary": summary })),
        )
    };
    Some(match events::kind_of(item) {
        "reasoning" => (Activity::new(ActivityKind::Thinking, "Thinking"), None),
        "agentMessage" | "plan" => (Activity::new(ActivityKind::Thinking, "Writing"), None),
        "commandExecution" => tool(
            "Bash",
            &events::plain_command(text("command").unwrap_or("")),
        ),
        "fileChange" => {
            let path = item
                .get("changes")
                .and_then(Value::as_array)
                .and_then(|c| c.first())
                .and_then(|c| c.get("path"))
                .and_then(Value::as_str)
                .unwrap_or("");
            tool("Edit", path)
        }
        "mcpToolCall" => tool(&events::tool_name(item), ""),
        "dynamicToolCall" => tool(text("tool").unwrap_or("Tool"), ""),
        "webSearch" => tool("WebSearch", text("query").unwrap_or("")),
        "imageGeneration" => {
            let (mut a, live) = tool("ImageGeneration", "");
            a.label = "Making a picture".into();
            (a, live)
        }
        "collabAgentToolCall" => tool("Agent", text("prompt").unwrap_or("")),
        "contextCompaction" => (Activity::new(ActivityKind::Compacting, "Compacting"), None),
        _ => return None,
    })
}

async fn item_started(state: &AppState, id: &str, params: &Value) {
    let item = params.get("item").unwrap_or(&Value::Null);
    let Some(item_id) = events::id_of(item) else {
        return;
    };
    took(state, id, item);
    let doing = doing(item);
    let live = doing.as_ref().and_then(|(_, tool)| tool.clone());
    state.chatgpt.threads.with(id, |c| {
        c.running.insert(item_id.to_string(), item.clone());
        if let Some((activity, _)) = doing {
            c.activity = Some(since_now(activity));
        }
    });
    if let Some(tool) = live {
        ws::publish_stream(
            state,
            id,
            StreamFrame {
                kind: StreamKind::Tool,
                message_id: Some(item_id.to_string()),
                index: Some(0),
                tool: Some(tool),
                ..StreamFrame::default()
            },
        );
    }
    publish(state, id).await;
}

/// Codex took one of our messages into a turn.
fn took(state: &AppState, id: &str, item: &Value) {
    if events::kind_of(item) != "userMessage" {
        return;
    }
    let client = item.get("clientId").and_then(Value::as_str);
    let text = item
        .get("content")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|p| p.get("text").and_then(Value::as_str))
        .collect::<Vec<_>>()
        .join("\n");
    state.chatgpt.threads.with(id, |c| {
        let at = c.waiting.iter().position(|w| match client {
            Some(client) => w.id == client,
            None => w.given && w.text.trim() == text.trim(),
        });
        if let Some(at) = at {
            c.waiting.remove(at);
        }
    });
}

fn item_ended(state: &AppState, id: &str, params: &Value) {
    let item = params.get("item").unwrap_or(&Value::Null);
    let Some(item_id) = events::id_of(item) else {
        return;
    };
    took(state, id, item);
    let turn = params.get("turnId").and_then(Value::as_str).unwrap_or("");
    let cwd = state.chatgpt.threads.cwd_of(id);
    let shown = events::events_of(id, turn, item, cwd.as_deref());
    let said = (events::kind_of(item) == "agentMessage")
        .then(|| item.get("text").and_then(Value::as_str))
        .flatten()
        .filter(|t| !t.trim().is_empty());
    state.chatgpt.threads.with(id, |c| {
        c.running.remove(item_id);
        if matches!(events::kind_of(item), "agentMessage" | "userMessage") {
            c.kept.messages += 1;
        }
        if let Some(said) = said {
            c.kept.last_message = Some(clip(said, 240));
            c.said = Some(said.to_string());
        }
        c.made.extend(events::made_at(item).map(str::to_string));
        c.kept.active_at = now_ms();
        c.quiet_since = Some(Instant::now());
    });
    transcript::append(state, id, shown);
}

/// A line of Mother Claude's own in the conversation (gone when its history
/// is read again).
fn say(state: &AppState, id: &str, what: &str, kind: UiKind, text: String) {
    let now = now_ms();
    transcript::append(
        state,
        id,
        vec![UiEvent {
            id: format!("mc-{what}-{now}"),
            ts: Some(now),
            role: UiRole::System,
            kind,
            text: Some(text),
            ..UiEvent::default()
        }],
    );
}

fn note_usage(state: &AppState, id: &str, params: &Value) {
    let usage = params.get("tokenUsage").unwrap_or(&Value::Null);
    let n = |of: &str, k: &str| {
        usage
            .get(of)
            .and_then(|u| u.get(k))
            .and_then(Value::as_u64)
            .unwrap_or(0)
    };
    let total = Usage {
        input: n("total", "inputTokens").saturating_sub(n("total", "cachedInputTokens")),
        output: n("total", "outputTokens"),
        cache_read: n("total", "cachedInputTokens"),
        cache_write: n("total", "cacheWriteInputTokens"),
        thinking: Some(n("total", "reasoningOutputTokens")).filter(|t| *t > 0),
    };
    let window = usage
        .get("modelContextWindow")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let used = n("last", "totalTokens");
    state.chatgpt.threads.with(id, |c| {
        c.kept.usage = total;
        if window > 0 {
            c.context = Some(ContextFill {
                used,
                window,
                pct: ((used as f64 / window as f64) * 1000.0).round() / 10.0,
            });
        }
    });
}

fn todos_of(params: &Value) -> Vec<Todo> {
    params
        .get("plan")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|s| {
            Some(Todo {
                content: s.get("step")?.as_str()?.to_string(),
                status: match s.get("status").and_then(Value::as_str) {
                    Some("completed") => TodoStatus::Completed,
                    Some("inProgress") => TodoStatus::InProgress,
                    _ => TodoStatus::Pending,
                },
                active_form: None,
            })
        })
        .collect()
}

/// A turn ended: how, what it leaves, and who hears of it.
async fn turn_ended(state: &AppState, id: &str, params: &Value) {
    let turn = params.get("turn").unwrap_or(&Value::Null);
    let ended = turn.get("id").and_then(Value::as_str).unwrap_or("");
    let status = turn.get("status").and_then(Value::as_str);
    let failed = status == Some("failed");
    let error = turn
        .get("error")
        .filter(|e| !e.is_null())
        .and_then(|e| e.get("message"))
        .and_then(Value::as_str)
        .map(|m| clip(m, 600));
    let kind = turn
        .get("error")
        .and_then(|e| e.get("codexErrorInfo"))
        .and_then(Value::as_str)
        .unwrap_or("error")
        .to_string();
    let at = now_ms();
    let ending = state.chatgpt.threads.with(id, |c| {
        c.ended_turn = Some(ended.to_string());
        let ran = match &c.turn {
            Some(t) if t.id == ended => c.turn.take(),
            _ => None,
        };
        c.running.clear();
        c.activity = None;
        c.kept.active_at = at;
        c.quiet_since = Some(Instant::now());
        if failed {
            c.error = Some(LastError {
                kind: kind.clone(),
                text: error.clone().unwrap_or_else(|| "The turn failed.".into()),
                at,
            });
        }
        (
            ran.map(|t| (t.started.elapsed().as_millis() as u64, t.started_at)),
            !c.waiting.is_empty(),
            c.said.take(),
            std::mem::take(&mut c.made),
        )
    });
    let Some((ran, left, said, made)) = ending else {
        return;
    };
    // A session that asked it something hears how it ended.
    let answer = match status {
        Some("failed") => Some(error.clone().unwrap_or_else(|| "The turn failed.".into())),
        Some("interrupted") => Some("It was stopped.".into()),
        _ => said,
    };
    let good = !failed && status != Some("interrupted");
    crate::mcp::sessions::chatgpt_turn_ended(state, id, answer.as_deref(), made, !good, left);
    // The bubble of an answer that was cut off goes.
    ws::publish_stream(
        state,
        id,
        StreamFrame {
            kind: StreamKind::Status,
            status: Some("turn_end".into()),
            ..StreamFrame::default()
        },
    );
    if failed {
        let text = error.unwrap_or_else(|| "The turn failed.".into());
        say(state, id, "error", UiKind::Error, text.clone());
        crate::server::push::on_session_failed(state, id, &text);
    } else if !left {
        crate::server::push::on_turn_finished(state, id, ran.map_or(0, |(ms, _)| ms));
    }
    crate::pending::withdraw_session(state, id, "turn ended").await;
    state.chatgpt.save_soon(state);
    publish(state, id).await;
    if left {
        let (state, id) = (state.clone(), id.to_string());
        tokio::spawn(async move { flush(&state, &id).await });
    }
}

/// Codex ended: every turn it ran is over, and what waited waits.
pub async fn codex_ended(state: &AppState, why: Option<&str>) {
    lock(&state.chatgpt.threads.cards.by_question).clear();
    lock(&state.chatgpt.threads.agents).clear();
    let hit: Vec<(String, bool)> = {
        let mut all = lock(&state.chatgpt.threads.all);
        all.iter_mut()
            .filter(|(_, c)| c.open_in.is_some() || c.turn.is_some())
            .map(|(id, c)| {
                c.open_in = None;
                c.running.clear();
                c.activity = None;
                (id.clone(), c.turn.take().is_some())
            })
            .collect()
    };
    for (id, ran) in hit {
        if ran {
            let text = match why {
                Some(w) => format!("Codex ended in the middle of the turn: {}", clip(w, 300)),
                None => "Codex ended in the middle of the turn.".to_string(),
            };
            state.chatgpt.threads.with(&id, |c| {
                c.error = Some(LastError {
                    kind: "stopped".into(),
                    text: text.clone(),
                    at: now_ms(),
                });
            });
            say(state, &id, "error", UiKind::Error, text.clone());
            crate::mcp::sessions::chatgpt_turn_ended(
                state,
                &id,
                Some(&text),
                Vec::new(),
                true,
                false,
            );
            crate::server::push::on_session_failed(state, &id, &text);
            crate::pending::withdraw_session(state, &id, "process exited").await;
        }
        publish(state, &id).await;
    }
}

// ─────────────────────────────── letting go ────────────────────────────────

/// Let go of the conversations nobody uses, now and then, for as long as
/// `state` lives.
pub fn start_sweeping(state: &AppState) {
    let state = Arc::downgrade(state);
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(SWEEP).await;
            let Some(state) = state.upgrade() else {
                return;
            };
            sweep(&state, RELEASE_AFTER).await;
        }
    });
}

/// One round: conversations quiet for `after` are let go, their history here
/// is dropped when nobody looks at it, and one quiet for a day is not in use
/// any more.
pub async fn sweep(state: &AppState, after: Duration) {
    let now = now_ms();
    let mut quiet = Vec::new();
    let mut closed = Vec::new();
    {
        let mut all = lock(&state.chatgpt.threads.all);
        for (id, c) in all.iter_mut() {
            if c.turn.is_some() || !c.waiting.is_empty() {
                continue;
            }
            let long = c.quiet_since.is_none_or(|t| t.elapsed() >= after);
            if long && c.open_in.is_some() {
                quiet.push(id.clone());
            }
            if long && c.log.is_some() && !state.hub.is_subscribed(id, None) {
                c.log = None;
            }
            if c.kept.open && now - c.kept.active_at >= CLOSE_AFTER_MS {
                c.kept.open = false;
                closed.push(id.clone());
            }
        }
    }
    for id in quiet {
        release(state, &id).await;
    }
    if !closed.is_empty() {
        state.chatgpt.save_soon(state);
        for id in closed {
            publish(state, &id).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kept() -> Kept {
        Kept {
            id: "01a2a2ff-6ce1-7232-b145-765a21c1fc48".into(),
            cwd: "/work/app".into(),
            open: true,
            created_at: 5,
            active_at: 9,
            first_prompt: Some("Write a post\nabout it".into()),
            ..Kept::default()
        }
    }

    fn shown(c: &Conversation) -> SessionSummary {
        summary_of(c, &|id| (id == "gpt-6").then(|| "GPT-6".to_string()))
    }

    #[test]
    fn a_conversation_is_a_session_with_a_mark() {
        let mut c = Conversation {
            kept: kept(),
            model: Some("gpt-6".into()),
            ..Conversation::default()
        };
        let s = shown(&c);
        assert_eq!(s.assistant, Some(Assistant::ChatGpt));
        assert_eq!(
            (s.name.as_str(), s.project_name.as_str()),
            ("Write a post", "app")
        );
        assert_eq!(
            (s.owned, s.live, s.status),
            (true, true, SessionStatus::Idle)
        );
        assert_eq!(s.model.unwrap().label, "GPT-6");
        assert_eq!(s.permission_mode, None);
        assert!(!s.control.slash_commands && s.control.lifecycle.stop);

        c.turn = Some(Turn {
            id: "t".into(),
            started: Instant::now(),
            started_at: 0,
        });
        assert_eq!(shown(&c).status, SessionStatus::Working);
        c.turn = None;
        c.kept.open = false;
        c.kept.name = Some("Launch".into());
        let s = shown(&c);
        assert_eq!((s.live, s.status), (false, SessionStatus::Ended));
        assert_eq!(s.name, "Launch");
        assert!(!s.control.lifecycle.stop);
        assert_eq!(
            s.control.message,
            MessageCap::Direct,
            "a message opens it again"
        );
    }

    #[test]
    fn full_access_reads_as_a_session_that_asks_nobody() {
        let c = Conversation {
            kept: Kept {
                access: Access::Full,
                ..kept()
            },
            ..Conversation::default()
        };
        assert_eq!(
            shown(&c).permission_mode.as_deref(),
            Some("bypassPermissions")
        );
        assert_eq!(Access::Full.approval_policy(), "never");
        assert_eq!(Access::Folder.approval_policy(), "on-request");
    }

    #[test]
    fn its_settings_leave_the_persons_own_alone() {
        let own = json!({
            "mcp_servers": { "node_repl": {}, "github": {} },
            "projects": { "/trusted": { "trust_level": "trusted" } },
        });
        let ours = json!({ "url": "http://127.0.0.1:1/mcp" });
        let c = config_for(&own, &kept(), Some(ours.clone()));
        assert_eq!(c["mcp_servers"]["mother_claude"], ours);
        let c = config_for(&own, &kept(), None);
        assert_eq!(c["plugins"]["browser@openai-bundled"]["enabled"], false);
        assert_eq!(
            c["mcp_servers"],
            json!({ "node_repl": { "enabled": false } })
        );
        assert_eq!(c["projects"]["/work/app"]["trust_level"], "untrusted");
        assert_eq!(c.get("model_reasoning_effort"), None);

        // One they trust stays as they set it.
        let c = config_for(
            &own,
            &Kept {
                cwd: "/trusted".into(),
                effort: Some("low".into()),
                ..kept()
            },
            None,
        );
        assert_eq!(c.get("projects"), None);
        assert_eq!(c["model_reasoning_effort"], "low");
        let c = config_for(&Value::Null, &kept(), None);
        assert_eq!(c.get("mcp_servers"), None);
    }

    #[test]
    fn what_is_kept_is_read_entry_by_entry() {
        let good = serde_json::to_value(kept()).unwrap();
        let threads = Threads::load(Some(&json!([
            good, { "id": "../../x", "cwd": "/" }, 7, { "id": kept().id.replace('0', "1") },
        ])));
        assert_eq!(threads.kept(), [kept()]);
        assert!(Threads::load(None).kept().is_empty());
    }

    #[test]
    fn what_it_is_doing_has_words() {
        let label = |item: Value| doing(&item).map(|(a, _)| (a.label, a.detail));
        assert_eq!(
            label(json!({ "type": "commandExecution", "id": "e", "command": "/bin/zsh -lc 'ls'" })),
            Some(("Running Bash".into(), Some("ls".into())))
        );
        assert_eq!(
            label(json!({ "type": "imageGeneration", "id": "e" }))
                .unwrap()
                .0,
            "Making a picture"
        );
        assert_eq!(label(json!({ "type": "userMessage", "id": "u" })), None);
    }

    #[test]
    fn an_effort_is_a_word() {
        assert_eq!(check_effort(" xhigh ").unwrap(), "xhigh");
        for bad in ["", "High", "a b", &"x".repeat(40)] {
            assert!(check_effort(bad).is_err());
        }
    }
}
