//! ChatGPT in Mother Claude (docs/CHATGPT.md, docs/PLAN-CHATGPT.md): its
//! conversations beside Claude's, through Codex's *app-server*, which the
//! ChatGPT app brings.
//!
//! This module is the *only* place that knows Codex's protocol, as
//! `crate::claude` is for Claude Code: everything above it works with our own
//! types, and what a newer Codex adds is passed over.
//!
//! * **Off until it is turned on** (*Use ChatGPT in Mother Claude*, the
//!   desktop only), and then Codex runs only while something needs it.
//! * **The person's own ChatGPT**: their sign-in, their data folder, their
//!   plan. Nothing here reads Codex's sign-in file or writes into its folder,
//!   and no API key is ever used.
//! * **On this computer only**: never through an API server, the Claude API
//!   or `mother-claude-server`. OpenAI permits this sign-in for a local
//!   application, not for a service.
//! * **No test starts the real one**: Codex is looked for only once the app
//!   says so ([`ChatGpt::enable_for_real`]); a test names its stand-in
//!   ([`ChatGpt::use_program`], `tests/fixtures/fake-codex.py`).

pub mod account;
pub mod approvals;
pub mod bring;
pub mod draw;
pub mod elsewhere;
pub mod events;
pub mod fallback;
pub mod fit;
pub mod home;
pub mod images;
pub mod install;
pub mod models;
pub mod routes;
pub mod rpc;
pub mod show;
pub mod threads;
pub mod tools;
pub mod transcript;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};

use serde_json::{json, Value};
use tokio::sync::Mutex as AsyncMutex;

use self::install::{Candidate, Found, Install, Place, Platform};
use self::rpc::{Asked, RpcError};
use crate::server::error::{ApiError, ApiResult};
use crate::state::AppState;

/// What Mother Claude keeps (0600, in the app data dir).
pub const FILE: &str = "chatgpt.json";
/// A change is written after this long, with the ones that follow it.
const SAVE_AFTER: std::time::Duration = std::time::Duration::from_millis(400);
/// Where Codex is, is looked up again after this long.
const FOUND_FOR_MS: i64 = 5 * 60_000;

/// Variables a child of ours must not have, besides the ones Claude's
/// children lose: keys that would be paid for, and the marks of a Codex
/// session Mother Claude may itself run in. `CODEX_HOME` stays: it is the
/// person's own choice.
const SCRUBBED: [&str; 9] = [
    "OPENAI_API_KEY",
    "CODEX_API_KEY",
    "CODEX_ACCESS_TOKEN",
    "OPENAI_BASE_URL",
    "CODEX_THREAD_ID",
    "CODEX_TOOL_CALL_ID",
    "CODEX_SANDBOX",
    "CODEX_SANDBOX_NETWORK_DISABLED",
    "CODEX_CI",
];

/// Which Codex may be used.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
enum Source {
    /// None: a test, or a server without a desktop.
    #[default]
    None,
    /// The one installed on this computer.
    Installed,
    /// This one (a test's stand-in).
    Program(PathBuf),
}

/// ChatGPT's state (`state.chatgpt`).
#[derive(Debug, Default)]
pub struct ChatGpt {
    source: Mutex<Source>,
    enabled: AtomicBool,
    path: Option<PathBuf>,
    /// Where a conversation without a project works, when the desktop chose
    /// one ([`home`]).
    folder: Mutex<Option<PathBuf>>,
    /// How Claude goes on once the plan is used up.
    fallback: Mutex<fallback::Fallback>,
    /// What was found, and when.
    found: Mutex<Option<(i64, Found)>>,
    /// One look at a time.
    looking: AsyncMutex<()>,
    /// What is kept changed and waits to be written.
    unsaved: AtomicBool,
    pub rpc: rpc::Rpc,
    pub account: account::AccountState,
    pub models: models::Models,
    /// The conversations Mother Claude runs.
    pub threads: threads::Threads,
    /// Their way to Mother Claude's own tools.
    pub tools: tools::Tools,
    /// Pictures being made for Claude's sessions.
    pub drawing: draw::Drawing,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

impl ChatGpt {
    /// Reads what is kept (`data_dir: None`: in memory only).
    pub fn load(data_dir: Option<&Path>) -> Self {
        let path = data_dir.map(|d| d.join(FILE));
        let kept = path.as_deref().and_then(crate::persist::read_json::<Value>);
        let enabled = kept
            .as_ref()
            .and_then(|v| v.get("enabled"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let folder = kept
            .as_ref()
            .and_then(|v| v.get("folder"))
            .and_then(Value::as_str)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute());
        let fallback = kept.as_ref().and_then(|v| v.get("fallback"));
        let refused = kept
            .as_ref()
            .and_then(|v| v.get("refused").cloned())
            .and_then(|v| serde_json::from_value(v).ok());
        Self {
            enabled: AtomicBool::new(enabled),
            path,
            folder: Mutex::new(folder),
            fallback: Mutex::new(fallback.map(fallback::Fallback::read).unwrap_or_default()),
            account: account::AccountState::with_refusals(refused.unwrap_or_default()),
            threads: threads::Threads::load(kept.as_ref().and_then(|v| v.get("conversations"))),
            ..Self::default()
        }
    }

    /// From now on, look for the Codex installed here (the app, at startup).
    pub fn enable_for_real(&self) {
        *lock(&self.source) = Source::Installed;
    }

    /// Use this program (tests).
    pub fn use_program(&self, program: impl Into<PathBuf>) {
        *lock(&self.source) = Source::Program(program.into());
        lock(&self.found).take();
    }

    /// It is turned on, and this computer may use it.
    pub fn is_on(&self) -> bool {
        self.enabled.load(Ordering::SeqCst) && *lock(&self.source) != Source::None
    }

    /// How Claude goes on once the plan is used up.
    pub fn fallback(&self) -> fallback::Fallback {
        lock(&self.fallback).clone()
    }

    /// Codex must keep running.
    pub fn is_needed(&self) -> bool {
        self.account.is_signing_in() || self.threads.any_open() || self.drawing.any()
    }

    /// Where Codex is and which one (`fresh`: look again now).
    pub async fn found(&self, fresh: bool) -> Found {
        self.found_within(if fresh { 0 } else { FOUND_FOR_MS })
            .await
    }

    /// [`Self::found`], as it was looked for within `max_ms`.
    pub async fn found_within(&self, max_ms: i64) -> Found {
        let known = |g: MutexGuard<'_, Option<(i64, Found)>>, since: i64| {
            g.as_ref()
                .filter(|(at, _)| *at >= since)
                .map(|(_, f)| f.clone())
        };
        let asked = now_ms();
        if max_ms > 0 {
            if let Some(f) = known(lock(&self.found), asked - max_ms) {
                return f;
            }
        }
        let _one = self.looking.lock().await;
        // Someone looked while this one waited.
        if let Some(f) = known(lock(&self.found), asked) {
            return f;
        }
        let source = lock(&self.source).clone();
        let candidates = match source {
            Source::None => return Found::Missing,
            Source::Program(program) => vec![Candidate {
                place: Place::Setting,
                program,
            }],
            Source::Installed => install::candidates(
                Platform::current(),
                &|key| std::env::var_os(key),
                crate::claude::user_home_dir().as_deref(),
            ),
        };
        let found = install::find(candidates).await;
        *lock(&self.found) = Some((now_ms(), found.clone()));
        found
    }

    /// The Codex to start.
    async fn usable(&self) -> Result<Install, RpcError> {
        if !self.is_on() {
            return Err(RpcError::Off);
        }
        match self.found(false).await {
            Found::Ready(i) => Ok(i),
            other => Err(RpcError::Unavailable(
                other.problem().unwrap_or_else(|| "No Codex.".into()),
            )),
        }
    }

    fn save(&self) -> std::io::Result<()> {
        self.unsaved.store(false, Ordering::SeqCst);
        match &self.path {
            Some(p) => crate::persist::write_json_private(
                p,
                &json!({
                    "enabled": self.enabled.load(Ordering::SeqCst),
                    "folder": *lock(&self.folder),
                    "fallback": *lock(&self.fallback),
                    "refused": self.account.refusals(),
                    "conversations": self.threads.kept(),
                }),
            ),
            None => Ok(()),
        }
    }

    /// Write what changed in a moment: a turn changes much at once.
    pub(crate) fn save_soon(&self, state: &AppState) {
        if self.path.is_none() || self.unsaved.swap(true, Ordering::SeqCst) {
            return;
        }
        let state = std::sync::Arc::downgrade(state);
        tokio::spawn(async move {
            tokio::time::sleep(SAVE_AFTER).await;
            if let Some(state) = state.upgrade() {
                state.chatgpt.save_now();
            }
        });
    }

    /// Write it now, when something waits (also as the app quits).
    pub fn save_now(&self) {
        if self.unsaved.load(Ordering::SeqCst) {
            if let Err(e) = self.save() {
                tracing::warn!(error = %e, "the ChatGPT conversations could not be saved");
            }
        }
    }
}

/// Turn it on or off. Off ends Codex and forgets the account.
pub async fn set_enabled(state: &AppState, enabled: bool) -> std::io::Result<()> {
    let chatgpt = &state.chatgpt;
    let before = chatgpt.enabled.swap(enabled, Ordering::SeqCst);
    if let Err(e) = chatgpt.save() {
        chatgpt.enabled.store(before, Ordering::SeqCst);
        return Err(e);
    }
    if !enabled {
        chatgpt.rpc.stop().await;
        chatgpt.account.clear();
        chatgpt.models.clear();
        chatgpt.tools.clear();
    }
    publish(state, "status");
    Ok(())
}

/// Set how Claude goes on once the plan is used up (the desktop).
pub fn set_fallback(state: &AppState, to: fallback::Fallback) -> ApiResult<()> {
    let to = to.checked()?;
    let before = std::mem::replace(&mut *lock(&state.chatgpt.fallback), to);
    if let Err(e) = state.chatgpt.save() {
        *lock(&state.chatgpt.fallback) = before;
        return Err(ApiError::internal(format!(
            "Could not save the setting: {e}"
        )));
    }
    publish(state, "status");
    // Roles that wait for ChatGPT look at it again.
    state.teams.nudge();
    Ok(())
}

/// Tell every client that `what` changed (they refetch).
pub fn publish(state: &AppState, what: &str) {
    state.broadcast(crate::server::ws::ServerEvent::ChatGpt {
        what: what.to_string(),
    });
}

/// `409` for one of ChatGPT's conversations: `what` is something only
/// Claude's sessions have.
pub fn claude_only(state: &AppState, id: &str, what: &str) -> ApiResult<()> {
    if state.chatgpt.threads.has(id) {
        return Err(ApiError::conflict(
            "not_supported",
            format!("This is a ChatGPT conversation: {what}"),
        ));
    }
    Ok(())
}

/// What a child of ours does not inherit.
pub(crate) fn scrub(cmd: &mut tokio::process::Command) {
    crate::claude::control::scrub_child_env(cmd, &crate::claude::accounts::AccountEnv::Inherit);
    for key in crate::claude::accounts::ACCOUNT_OVERRIDE_ENV
        .iter()
        .chain(&SCRUBBED)
    {
        cmd.env_remove(key);
    }
}

/// The Codex process `process` tells something. In order, one at a time: this
/// must not wait for a call to Codex.
async fn told(state: &AppState, process: u64, method: &str, params: Value) {
    match method.split('/').next().unwrap_or("") {
        "account" => account::told(state, method, &params),
        "serverRequest" => approvals::resolved(state, process, &params).await,
        _ if state.chatgpt.drawing.told(method, &params) => {}
        _ => threads::told(state, process, method, &params).await,
    }
}

/// Codex asks something and waits for the answer.
async fn asked(state: &AppState, asked: Asked, method: &str, params: Value) {
    approvals::asked(state, asked, method, params).await;
}

/// The Codex process `process` ended, with its last words when it had any.
/// Another one may run by now: what that one does goes on.
async fn ended(state: &AppState, process: u64, why: Option<String>) {
    account::ended(state, process, why.as_deref());
    state.chatgpt.drawing.clear(process);
    threads::codex_ended(state, process, why.as_deref()).await;
}
