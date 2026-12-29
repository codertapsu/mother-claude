//! Switching a session's Claude account (docs/ACCOUNTS.md §15.1),
//! `POST /api/sessions/{id}/account {account, when?}`.
//!
//! * **A session Mother Claude runs** goes on under the other account in
//!   place: same id, same transcript, never a fork. Its process is closed to
//!   new messages and stopped first (never two writers on one transcript);
//!   into another directory the conversation then moves there (the transfer
//!   engine's move, an undo job, behind the account pair's copy consent as
//!   "continue on"); and it is resumed (`--resume <id>`) with the other
//!   account's environment and the settings it ran with — model, effort,
//!   thinking, ultracode, permission mode: always explicit, and only a mode
//!   the caller may launch. A move that fails resumes it where it was, under
//!   its own account, and the answer says so. Busy with a turn, `when: idle`
//!   waits for the turn to end (a pending switch, `switchingTo` on the
//!   summary, cancellable with `DELETE`); `when: now` takes back what is
//!   queued behind the turn, interrupts it, and hands the queued messages to
//!   the resumed process.
//! * **A conversation of the API** (a bridge thread), between turns: closed
//!   in the host (its stream ended before anything else), moved when the
//!   directory changes, and opened again under the same id with the other
//!   account's environment and the options it was opened with. During a turn
//!   `409 turn_running`; one an `accountOnly` server made stays that
//!   account's (`403 account_not_served`).
//! * **A session nobody runs**: its next continue runs under the other
//!   account — recorded as that account's within the shared folder (an
//!   assign), moved into another directory.
//! * **A session another process runs** cannot change accounts:
//!   `409 session_not_owned` (the UI offers *Continue on*).
//!
//! Background tasks a stopped process started stop with it.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tokio::sync::Notify;

use super::accounts::{AccountEnv, DEFAULT_ID};
use super::control::{CloseRefused, Closing, Driver, OwnedLive, OwnedThinking, QueuedContent};
use super::owned::{self, Caller};
use super::transfer::ops::{self, ContinueCopyError};
use super::ClaudeHome;
use crate::claude::model::NoticeLevel;
use crate::server::context::ClientContext;
use crate::server::error::{ApiError, ApiResult};
use crate::server::ws;
use crate::state::AppState;

/// How long a stopped process may take to end (SIGTERM, a grace, SIGKILL).
const STOP_WAIT: Duration = Duration::from_secs(20);
/// How long an interrupted turn may take to end before the process stops
/// anyway.
const INTERRUPT_WAIT: Duration = Duration::from_secs(10);
/// How often a pending switch looks at its session's turn (it is also woken
/// when it is cancelled or replaced).
const POLL: Duration = Duration::from_millis(200);
/// How long the bridge host may take to end a closed conversation's stream.
const HOST_CLOSE_WAIT: Duration = Duration::from_secs(10);

/// When a busy session switches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum When {
    /// As soon as its turn ends (the default).
    #[default]
    Idle,
    /// Now: the turn is interrupted first.
    Now,
}

impl When {
    /// `idle` (or nothing) | `now`; anything else is `422 invalid_when`.
    pub fn parse(value: Option<&str>) -> ApiResult<Self> {
        match value.map(str::trim) {
            None | Some("") | Some("idle") => Ok(Self::Idle),
            Some("now") => Ok(Self::Now),
            Some(other) => Err(ApiError::unprocessable(
                "invalid_when",
                format!("Unknown `when` {other:?} (expected \"idle\" or \"now\")."),
            )),
        }
    }
}

/// `POST /api/sessions/{id}/account` body.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SwitchBody {
    /// The account to go on under.
    pub account: String,
    /// `idle` (default) | `now`.
    pub when: Option<String>,
}

/// What a switch did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// It runs — or, ended, will next run — under `account`; `moved` into
    /// its directory by the data job `job` (which can be undone).
    Switched {
        account: String,
        moved: bool,
        job: Option<String>,
    },
    /// Busy: it switches to `account` when its turn ends.
    Pending { account: String },
}

// ───────────────────────────── the registry ─────────────────────────────

/// Where a switch stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// Waiting for the session's turn to end; cancellable.
    Waiting,
    /// Stopping, moving, resuming: nothing reaches the session meanwhile.
    Underway,
}

#[derive(Debug, Default)]
struct Signal {
    /// Cancelled, or replaced by another request.
    cancelled: AtomicBool,
    /// Wakes a waiting switch at once.
    wake: Notify,
    /// The bridge host ended a conversation closed for the switch.
    host_closed: AtomicBool,
    closed: Notify,
}

#[derive(Debug, Clone)]
struct Entry {
    seq: u64,
    from: String,
    to: String,
    phase: Phase,
    /// A restart with other settings ([`close_for_restart`]), always under
    /// way: no account changes, but nothing else reaches the session either.
    restart: bool,
    signal: Arc<Signal>,
}

/// The account switches waiting for a turn to end or under way, and the
/// restarts with other settings under way, by session id
/// (`state.control.switches`). The summary's `switchingTo` and the gates
/// that keep a second writer away while a session is between its stop and
/// its resume read it.
#[derive(Debug, Default)]
pub struct Switches {
    map: Mutex<HashMap<String, Entry>>,
    seq: AtomicU64,
}

impl Switches {
    fn lock(&self) -> MutexGuard<'_, HashMap<String, Entry>> {
        self.map.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// The account a session is switching to, while a switch waits or is
    /// under way (a restart keeps the account it runs under).
    pub fn target(&self, id: &str) -> Option<String> {
        self.lock()
            .get(id)
            .filter(|e| !e.restart)
            .map(|e| e.to.clone())
    }

    /// Where a session's switch stands, if it has one.
    pub fn phase(&self, id: &str) -> Option<Phase> {
        self.lock().get(id).map(|e| e.phase)
    }

    /// A switch is stopping, moving or resuming the session right now, or a
    /// restart is.
    pub fn is_underway(&self, id: &str) -> bool {
        self.phase(id) == Some(Phase::Underway)
    }

    /// The session is being restarted with other settings right now.
    pub fn is_restarting(&self, id: &str) -> bool {
        self.lock().get(id).is_some_and(|e| e.restart)
    }

    /// What a gate answers while a switch or a restart is under way (`409
    /// switching_account`, `409 session_restarting`): between its stop and
    /// its resume nothing holds the session, and starting it then would make
    /// two writers.
    pub fn holding(&self, id: &str) -> Option<ApiError> {
        match self.lock().get(id) {
            Some(e) if e.restart => Some(owned::session_restarting()),
            Some(e) if e.phase == Phase::Underway => Some(owned::switching_account()),
            _ => None,
        }
    }

    /// The bridge host ended the stream of a conversation closed for a
    /// switch: the switch may open it again. `false` when no switch is under
    /// way for it (the conversation is gone, as usual).
    pub fn note_host_closed(&self, id: &str) -> bool {
        let map = self.lock();
        match map
            .get(id)
            .filter(|e| e.phase == Phase::Underway && !e.restart)
        {
            Some(e) => {
                e.signal.host_closed.store(true, Ordering::SeqCst);
                e.signal.closed.notify_one();
                true
            }
            None => false,
        }
    }

    /// Register a switch. One under way refuses (its phase is returned); one
    /// waiting is replaced (and its task told).
    fn begin(&self, id: &str, from: &str, to: &str, phase: Phase) -> Result<Entry, Phase> {
        let mut map = self.lock();
        if let Some(old) = map.get(id) {
            if old.phase == Phase::Underway {
                return Err(Phase::Underway);
            }
            old.signal.cancelled.store(true, Ordering::SeqCst);
            old.signal.wake.notify_one();
        }
        let entry = Entry {
            seq: self.seq.fetch_add(1, Ordering::Relaxed) + 1,
            from: from.to_string(),
            to: to.to_string(),
            phase,
            restart: false,
            signal: Arc::new(Signal::default()),
        };
        map.insert(id.to_string(), entry.clone());
        Ok(entry)
    }

    /// Register a restart, under way at once. Refused while a switch waits
    /// or runs, or another restart does (`Err(true)`): a restart replaces
    /// nothing.
    pub(crate) fn begin_restart(&self, id: &str) -> Result<u64, bool> {
        let mut map = self.lock();
        if let Some(old) = map.get(id) {
            return Err(old.restart);
        }
        let seq = self.seq.fetch_add(1, Ordering::Relaxed) + 1;
        let entry = Entry {
            seq,
            from: String::new(),
            to: String::new(),
            phase: Phase::Underway,
            restart: true,
            signal: Arc::new(Signal::default()),
        };
        map.insert(id.to_string(), entry);
        Ok(seq)
    }

    /// Whether the switch `seq` is still the session's and not cancelled.
    fn is_current(&self, id: &str, seq: u64) -> bool {
        self.lock()
            .get(id)
            .is_some_and(|e| e.seq == seq && !e.signal.cancelled.load(Ordering::SeqCst))
    }

    /// Move the switch `seq` to `phase`; `false` when it is no longer the
    /// session's (cancelled or replaced).
    fn set_phase(&self, id: &str, seq: u64, phase: Phase) -> bool {
        match self.lock().get_mut(id) {
            Some(e) if e.seq == seq && !e.signal.cancelled.load(Ordering::SeqCst) => {
                e.phase = phase;
                true
            }
            _ => false,
        }
    }

    /// Forget the switch `seq` (done, failed or given up).
    fn finish(&self, id: &str, seq: u64) {
        let mut map = self.lock();
        if map.get(id).is_some_and(|e| e.seq == seq) {
            map.remove(id);
        }
    }

    /// Cancel a switch that waits for its turn. `Err(Some(Underway))` when
    /// it is under way already, `Err(None)` when there is none.
    fn cancel_waiting(&self, id: &str) -> Result<Entry, Option<Phase>> {
        let mut map = self.lock();
        match map.get(id).map(|e| e.phase) {
            Some(Phase::Waiting) => {
                let e = map.remove(id).ok_or(None)?;
                e.signal.cancelled.store(true, Ordering::SeqCst);
                e.signal.wake.notify_one();
                Ok(e)
            }
            Some(Phase::Underway) => Err(Some(Phase::Underway)),
            None => Err(None),
        }
    }
}

// ───────────────────────────── errors ─────────────────────────────

/// `409 session_not_owned`: another process runs it.
pub fn session_not_owned() -> ApiError {
    ApiError::conflict(
        "session_not_owned",
        "Another process runs this session (a terminal, an editor), and a running process \
         cannot change accounts. Continue it on the other account instead: a new session from \
         where it stands, while this one keeps running.",
    )
}

/// `409 switch_underway`: too late to cancel or change.
fn switch_underway() -> ApiError {
    ApiError::conflict(
        "switch_underway",
        "This session is switching accounts right now; it comes back under the other account \
         in a moment.",
    )
}

/// What a new switch or restart answers while one is under way: `409
/// session_restarting` for a restart, else `409 switch_underway`.
fn underway(state: &AppState, id: &str) -> ApiError {
    if state.control.switches.is_restarting(id) {
        owned::session_restarting()
    } else {
        switch_underway()
    }
}

/// `409 copy_consent_required`, as "continue on" answers it.
fn consent_required(from: &str, to: &str) -> ApiError {
    ApiError::conflict(
        "copy_consent_required",
        "That account keeps its own directory: the conversation has to move there. Allow \
         copies between these two accounts (on the desktop), then try again.",
    )
    .with("from", from.to_string())
    .with("to", to.to_string())
}

fn move_error(e: ContinueCopyError, from: &str, to: &str) -> ApiError {
    match e {
        ContinueCopyError::ConsentRequired => consent_required(from, to),
        ContinueCopyError::Transfer(e) => crate::server::routes::transfers::transfer_error(e),
    }
}

fn unknown_account(id: &str) -> ApiError {
    ApiError::unprocessable("unknown_account", format!("No account {id:?}."))
}

// ───────────────────────────── switching ─────────────────────────────

/// Switch session `id` to the account `body` names on behalf of `ctx` (the
/// route audits it). Refusals change nothing.
pub async fn switch(
    state: &AppState,
    ctx: &ClientContext,
    id: &str,
    body: &SwitchBody,
) -> ApiResult<Outcome> {
    if !owned::is_uuid(id) {
        return Err(ApiError::unprocessable(
            "invalid_session_id",
            "Only Claude Code sessions (UUID ids) change accounts.",
        ));
    }
    let when = When::parse(body.when.as_deref())?;
    let to = body.account.trim();
    if to.is_empty() || !state.accounts.is_usable(to) {
        return Err(unknown_account(to));
    }
    // A token account whose token is not on this machine: refused now, never
    // a fallback to another sign-in later.
    state.accounts.env(to).map_err(owned::account_error)?;
    let caller = Caller::of(ctx);
    if let Some(record) = state.bridge.thread(id).await {
        return switch_bridge(state, ctx, caller, record, to).await;
    }
    if owned::has_handle(state, id) {
        return switch_owned(state, ctx, caller, id, to, when).await;
    }
    if let Some(e) = state.control.switches.holding(id) {
        return Err(e);
    }
    // Its files here are a copy while it lives on another computer.
    crate::machines::lease::require_here(state, id)?;
    if owned::live_elsewhere(state, id).await {
        return Err(session_not_owned());
    }
    switch_ended(state, id, to).await
}

/// Cancel the switch session `id` waits to make; returns the account it
/// stays on.
pub async fn cancel(state: &AppState, id: &str) -> ApiResult<String> {
    match state.control.switches.cancel_waiting(id) {
        Ok(entry) => {
            publish_switching(state, id).await;
            Ok(entry.from)
        }
        // A restart is no switch: there is none to cancel.
        Err(Some(_)) if !state.control.switches.is_restarting(id) => Err(switch_underway()),
        Err(_) => Err(ApiError::conflict(
            "switch_not_pending",
            "This session is not waiting to switch accounts.",
        )),
    }
}

/// Forget a switch a session waits to make because the session is being
/// stopped or removed: nothing should start it again later. `Err` while one
/// is under way, or a restart is.
pub async fn drop_waiting(state: &AppState, id: &str) -> ApiResult<()> {
    match state.control.switches.cancel_waiting(id) {
        Ok(_) => {
            publish_switching(state, id).await;
            Ok(())
        }
        Err(Some(_)) => Err(state
            .control
            .switches
            .holding(id)
            .unwrap_or_else(owned::switching_account)),
        Err(None) => Ok(()),
    }
}

/// What a switch found it can do, checked before anything changes.
#[derive(Debug, Clone, Copy)]
struct Prepared {
    /// Both accounts keep their data in the same directory: nothing moves.
    same_dir: bool,
}

fn same_dir(a: &ClaudeHome, b: &ClaudeHome) -> bool {
    super::paths::same_dir(a.base(), b.base())
}

/// The refusals of resuming `id` (in `cwd`) under `to` instead of `from`
/// that need nothing to change first: the folder's trust in the target
/// account (headless runs show no trust dialog), and for another directory
/// the pair's copy consent, a target without this conversation, no other
/// data job running.
fn check_target(
    state: &AppState,
    caller: Caller,
    id: &str,
    from: &str,
    to: &str,
    cwd: &str,
) -> ApiResult<Prepared> {
    let to_home = state.accounts.home(to).ok_or_else(|| unknown_account(to))?;
    let from_home = state
        .accounts
        .home(from)
        .unwrap_or_else(|| state.home.clone());
    owned::launch_cwd(&to_home, cwd, caller)?;
    let same_dir = same_dir(&from_home, &to_home);
    if !same_dir {
        if !state.accounts.has_copy_consent(from, to) {
            return Err(consent_required(from, to));
        }
        if !super::transfer::transcripts_of(&to_home, id).is_empty() {
            return Err(ApiError::conflict(
                "already_exists",
                "That account has this conversation already (a copy): continue that one there \
                 instead.",
            ));
        }
        if state.jobs.lock.try_lock().is_err() {
            return Err(crate::server::routes::transfers::transfer_error(
                super::transfer::TransferError::Busy,
            ));
        }
    }
    Ok(Prepared { same_dir })
}

/// An owned session: in place now, or when its turn ends.
async fn switch_owned(
    state: &AppState,
    ctx: &ClientContext,
    caller: Caller,
    id: &str,
    to: &str,
    when: When,
) -> ApiResult<Outcome> {
    let from = state
        .control
        .account_of(id)
        .unwrap_or_else(|| DEFAULT_ID.to_string());
    if from == to {
        // There already; a switch that waited is no longer wanted.
        if state.control.switches.cancel_waiting(id).is_ok() {
            publish_switching(state, id).await;
        }
        return Ok(Outcome::Switched {
            account: to.to_string(),
            moved: false,
            job: None,
        });
    }
    let live = owned::live_state(state, id).ok_or_else(|| ApiError::no_such_session(id))?;
    // It is resumed in the mode it runs in.
    let mode = live.permission_mode.as_deref().unwrap_or("default");
    if owned::is_dangerous_mode(Some(mode)) {
        crate::server::auth::require_dangerous(
            ctx,
            "Switching the account of a session that runs without permission prompts",
        )?;
    }
    let cwd = state.control.cwd_of(id).unwrap_or_default();
    let prepared = check_target(state, caller, id, &from, to, &cwd)?;
    let entry = state
        .control
        .switches
        .begin(id, &from, to, Phase::Underway)
        .map_err(|_| underway(state, id))?;
    publish_switching(state, id).await;
    match state.control.close_for_switch(id, when == When::Idle) {
        Ok(closing) => {
            let result = run_owned(state, caller, id, &from, to, when, prepared, closing).await;
            state.control.switches.finish(id, entry.seq);
            publish_switching(state, id).await;
            announce(state, id, to, &result).await;
            result
        }
        Err(CloseRefused::Busy) => {
            state
                .control
                .switches
                .set_phase(id, entry.seq, Phase::Waiting);
            tokio::spawn(wait_then_switch(
                state.clone(),
                caller,
                id.to_string(),
                from,
                to.to_string(),
                entry,
            ));
            Ok(Outcome::Pending {
                account: to.to_string(),
            })
        }
        Err(CloseRefused::Gone) => {
            // Its process ended just now: a session nobody runs.
            state.control.switches.finish(id, entry.seq);
            publish_switching(state, id).await;
            switch_ended(state, id, to).await
        }
    }
}

/// A pending switch: wait for the turn to end (or the switch to be
/// cancelled or replaced), check again, then switch.
async fn wait_then_switch(
    state: AppState,
    caller: Caller,
    id: String,
    from: String,
    to: String,
    entry: Entry,
) {
    loop {
        if !state.control.switches.is_current(&id, entry.seq) {
            return;
        }
        match state.control.is_idle(&id) {
            None => {
                state.control.switches.finish(&id, entry.seq);
                publish_switching(&state, &id).await;
                let name = session_name(&state, &id).await;
                ws::publish_notice(
                    &state,
                    NoticeLevel::Warning,
                    format!(
                        "{name} ended before its turn did, so it was not switched to {}.",
                        account_name(&state, &to)
                    ),
                    Some(&id),
                );
                return;
            }
            Some(true) => {
                let cwd = state.control.cwd_of(&id).unwrap_or_default();
                let result = match check_target(&state, caller, &id, &from, &to, &cwd) {
                    Err(e) => Err(e),
                    Ok(prepared) => {
                        if !state
                            .control
                            .switches
                            .set_phase(&id, entry.seq, Phase::Underway)
                        {
                            return;
                        }
                        match state.control.close_for_switch(&id, true) {
                            Ok(closing) => {
                                run_owned(
                                    &state,
                                    caller,
                                    &id,
                                    &from,
                                    &to,
                                    When::Idle,
                                    prepared,
                                    closing,
                                )
                                .await
                            }
                            // A message got in first: wait for that turn too.
                            Err(CloseRefused::Busy) => {
                                state
                                    .control
                                    .switches
                                    .set_phase(&id, entry.seq, Phase::Waiting);
                                continue;
                            }
                            Err(CloseRefused::Gone) => continue,
                        }
                    }
                };
                state.control.switches.finish(&id, entry.seq);
                publish_switching(&state, &id).await;
                announce(&state, &id, &to, &result).await;
                return;
            }
            Some(false) => {}
        }
        let _ = tokio::time::timeout(POLL, entry.signal.wake.notified()).await;
    }
}

/// Stop the closed session, move it when the directory changes, resume it
/// under `to` (under `from` when the move failed), and hand it what was
/// queued. Before the stop every check is made again, and a refusal opens
/// the session again as it was.
#[allow(clippy::too_many_arguments)]
async fn run_owned(
    state: &AppState,
    caller: Caller,
    id: &str,
    from: &str,
    to: &str,
    when: When,
    prepared: Prepared,
    closing: Closing,
) -> ApiResult<Outcome> {
    let live = &closing.live;
    let ready = owned::launch_mode(
        Some(live.permission_mode.as_deref().unwrap_or("default")),
        caller,
    )
    .and_then(|_| state.accounts.env(to).map_err(owned::account_error));
    if let Err(e) = ready {
        state.control.reopen(id);
        return Err(e);
    }

    // Now: what is queued comes back (it goes to the resumed process), then
    // the turn is interrupted so the transcript ends cleanly.
    let mut held: Vec<(QueuedContent, bool)> = Vec::new();
    if when == When::Now && closing.driver == Driver::Stream {
        for q in &live.queued {
            let Some(content) = closing.queued.get(&q.id) else {
                continue;
            };
            match owned::cancel_queued(state, id, &q.id).await {
                Ok(()) => held.push((content.clone(), live.restricted_queued.contains(&q.id))),
                // Answered meanwhile: the conversation has it.
                Err(e) => tracing::debug!(session = %id, error = %e.message, "queued message kept"),
            }
        }
        if state.control.is_idle(id) == Some(false) {
            if let Err(e) = owned::interrupt(state, id).await {
                tracing::debug!(session = %id, error = %e.message, "interrupt before a switch");
            }
            let deadline = Instant::now() + INTERRUPT_WAIT;
            while state.control.is_idle(id) == Some(false) && Instant::now() < deadline {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        }
    }

    // The process stops (its pending approvals are withdrawn as it goes):
    // only then may the same conversation run again.
    if !state.control.stop_and_wait(id, STOP_WAIT).await {
        return Err(ApiError::new(
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            "switch_failed",
            "The session's process did not stop in time, so it was not switched: a second \
             process on the same conversation would write over it.",
        ));
    }
    crate::pending::withdraw_session(state, id, "switching account").await;
    // The roster without its process, so the move sees nobody running it.
    crate::server::monitor::tick_once(state).await;

    // Into another directory, the conversation moves there first.
    let from_home = state
        .accounts
        .home(from)
        .unwrap_or_else(|| state.home.clone());
    let resume = !super::transfer::transcripts_of(&from_home, id).is_empty();
    let mut job: Option<String> = None;
    let mut failure: Option<ApiError> = None;
    let mut run_as = to.to_string();
    if !prepared.same_dir && resume {
        match ops::move_for_switch(state, from, to, id).await {
            Ok(j) => job = Some(j),
            Err(e) => {
                failure = Some(goes_on_under(
                    state,
                    move_error(e, from, to).with("account", from.to_string()),
                    from,
                ));
                run_as = from.to_string();
            }
        }
    }

    // Resumed in place.
    if let Err(e) = spawn_resumed(state, caller, id, &run_as, &closing, resume).await {
        if run_as == from {
            return Err(nothing_runs(e));
        }
        // It could not start under the other account: back where it was.
        let back = match &job {
            Some(j) => ops::undo(state, j).await.is_ok(),
            None => true,
        };
        if !back
            || spawn_resumed(state, caller, id, from, &closing, resume)
                .await
                .is_err()
        {
            return Err(nothing_runs(e));
        }
        after_resume(state, id, &closing, held).await;
        return Err(goes_on_under(
            state,
            e.with("account", from.to_string()),
            from,
        ));
    }
    after_resume(state, id, &closing, held).await;
    if let Some(e) = failure {
        return Err(e);
    }
    state.teams.ran_under(id, to);
    Ok(Outcome::Switched {
        account: to.to_string(),
        moved: job.is_some(),
        job,
    })
}

/// The error of a switch, or of a restart, that left the session stopped.
pub(crate) fn nothing_runs(mut e: ApiError) -> ApiError {
    e.message = format!(
        "{} The session is stopped: continue it to start it again.",
        e.message.trim_end()
    );
    e
}

/// What starts the closed session `id` again under `account` with what it ran
/// with, in place (`--resume`), or with the same id when it has no transcript
/// yet: its model, effort and thinking, and what its launch gave it for good —
/// a team role stays one, with its charter, its tools and the guard of its
/// files. The caller adds the permission mode and the right it has.
fn started_again(
    state: &AppState,
    closing: &Closing,
    id: &str,
    resume: bool,
    account: &str,
    account_env: AccountEnv,
) -> super::control::SpawnOptions {
    let live = &closing.live;
    let launched = &live.launched;
    // (A cap in dollars goes with an account that pays per token.)
    let budget = match account == closing.account {
        true => launched.max_budget_usd,
        false => crate::orchestration::launcher::budget_under(state, id, account),
    };
    // Claude Code made its worktree (`-w`): that is where it works.
    let made = launched.worktree.as_deref();
    let made = made.map(|name| crate::orchestration::teams::worktree_dir(&closing.cwd, name));
    let made = made.filter(|dir| std::path::Path::new(dir).is_dir());
    super::control::SpawnOptions {
        worktree: launched.worktree.clone().filter(|_| made.is_none()),
        cwd: made.unwrap_or_else(|| closing.cwd.clone()),
        model: carried_model(live),
        effort: carried_effort(live),
        thinking: live.thinking.map(|t| {
            match t {
                OwnedThinking::Off => "off",
                OwnedThinking::On(_) => "on",
            }
            .to_string()
        }),
        resume: resume.then(|| id.to_string()),
        session_id: (!resume).then(|| id.to_string()),
        account: Some(account.to_string()),
        account_env,
        max_budget_usd: budget,
        // The caller says itself where it goes on.
        quiet: true,
        ..(**launched).clone()
    }
}

/// Launch `id` again under `account` with what it ran with
/// ([`started_again`]), in the permission mode it was in.
async fn spawn_resumed(
    state: &AppState,
    caller: Caller,
    id: &str,
    account: &str,
    closing: &Closing,
    resume: bool,
) -> ApiResult<()> {
    let live = &closing.live;
    let mode = owned::launch_mode(
        Some(live.permission_mode.as_deref().unwrap_or("default")),
        caller,
    )?;
    let account_env = state.accounts.env(account).map_err(owned::account_error)?;
    let opts = super::control::SpawnOptions {
        permission_mode: Some(mode),
        // The bypass flag only as the session had it, and only for a caller
        // who may launch with it.
        allow_bypass: live.bypass_available && caller.may_dangerous,
        caller_may_dangerous: caller.may_dangerous,
        ..started_again(state, closing, id, resume, account, account_env)
    };
    state
        .control
        .spawn(state, opts)
        .await
        .map(|_| ())
        .map_err(owned::spawn_error)
}

/// The model it ran: what `get_settings` resolved (unless a change is not
/// confirmed yet), else what the stream reported or we switched to.
pub(crate) fn carried_model(live: &OwnedLive) -> Option<String> {
    live.applied_model()
        .and_then(|a| a.model.clone())
        .or_else(|| live.model.clone())
        .or_else(|| live.applied.as_ref().and_then(|a| a.model.clone()))
        .filter(|m| !crate::claude::pricing::is_synthetic(m))
        .and_then(|m| owned::validate_model(&m).ok())
}

/// The effort it ran at: what was asked for, else what the CLI applied.
pub(crate) fn carried_effort(live: &OwnedLive) -> Option<String> {
    live.effort
        .clone()
        .or_else(|| live.applied_effort().and_then(|a| a.effort.clone()))
        .filter(|e| owned::EFFORT_LEVELS.contains(&e.as_str()))
}

/// What a launch flag cannot carry: ultracode (a session flag), and the
/// messages that were queued behind the interrupted turn.
async fn after_resume(
    state: &AppState,
    id: &str,
    closing: &Closing,
    held: Vec<(QueuedContent, bool)>,
) {
    // What a person set in it stays theirs (`launcher::tune`).
    let by_hand = closing.live.by_hand.clone();
    state.control.update(id, |l| l.by_hand = by_hand);
    if closing.live.ultracode_wanted() {
        if let Err(e) = owned::set_ultracode(state, id, true).await {
            tracing::debug!(session = %id, error = %e.message, "ultracode after a switch");
        }
    }
    for (message, restricted) in held {
        if let Err(e) = owned::send_as(state, !restricted, id, &message.text, &message.images).await
        {
            ws::publish_notice(
                state,
                NoticeLevel::Warning,
                format!(
                    "A message that was queued could not be handed to the resumed session: {}",
                    e.message
                ),
                Some(id),
            );
        }
    }
}

/// A conversation of the API, between turns: closed in the host, moved when
/// the directory changes, opened again under `to`.
async fn switch_bridge(
    state: &AppState,
    ctx: &ClientContext,
    caller: Caller,
    record: crate::bridge::ThreadRecord,
    to: &str,
) -> ApiResult<Outcome> {
    let id = record.thread_id.clone();
    let from = record.account.clone();
    if from == to {
        return Ok(Outcome::Switched {
            account: to.to_string(),
            moved: false,
            job: None,
        });
    }
    // One an API server that runs only as its account made stays that
    // account's: that server must never show it under another.
    if let Some(server) = state.bridge.server(&record.server) {
        if server.only_account().is_some_and(|only| only != to) {
            return Err(ApiError::forbidden(
                "account_not_served",
                format!(
                    "This conversation belongs to the API server \"{}\", which runs only as its \
                     own account.",
                    server.name()
                ),
            )
            .with("server", server.id.clone())
            .with("account", to.to_string()));
        }
    }
    // It opens again in the mode it runs in.
    if owned::is_dangerous_mode(Some(&record.permission_mode)) {
        crate::server::auth::require_dangerous(
            ctx,
            "Switching the account of a conversation without approvals",
        )?;
    }
    let prepared = check_target(state, caller, &id, &from, to, &record.cwd)?;
    let from_home = state
        .accounts
        .home(&from)
        .unwrap_or_else(|| state.home.clone());
    let resume = !super::transfer::transcripts_of(&from_home, &id).is_empty();
    let options = state.bridge.options_of(&id);
    // A fork that has not run yet forks again from a conversation only its
    // own directory has.
    let unstarted_fork = options
        .as_ref()
        .is_some_and(|o| o.get("forkSession").and_then(serde_json::Value::as_bool) == Some(true));
    if !resume && unstarted_fork && !prepared.same_dir {
        return Err(ApiError::conflict(
            "not_supported",
            "This conversation is a fork that has not run yet: send it a first message, then \
             switch its account.",
        ));
    }
    let entry = state
        .control
        .switches
        .begin(&id, &from, to, Phase::Underway)
        .map_err(|_| underway(state, &id))?;
    // During a turn: refused. Registered first, so no turn starts from here
    // on (a turn's start looks for a switch after it registered itself).
    let turn_running = state
        .bridge
        .ops
        .for_thread(&id)
        .iter()
        .any(|op| !op.is_finished());
    if turn_running {
        state.control.switches.finish(&id, entry.seq);
        return Err(ApiError::conflict(
            "turn_running",
            "This conversation is in the middle of a turn: switch its account between turns.",
        ));
    }
    publish_switching(state, &id).await;
    let result = run_bridge(state, &record, &from, to, prepared, resume, options, &entry).await;
    state.control.switches.finish(&id, entry.seq);
    publish_switching(state, &id).await;
    announce(state, &id, to, &result).await;
    result
}

/// Close the conversation, wait for its stream to end, move it when the
/// directory changes, and open it again under `to` (under `from` when the
/// move failed).
#[allow(clippy::too_many_arguments)]
async fn run_bridge(
    state: &AppState,
    record: &crate::bridge::ThreadRecord,
    from: &str,
    to: &str,
    prepared: Prepared,
    resume: bool,
    options: Option<serde_json::Value>,
    entry: &Entry,
) -> ApiResult<Outcome> {
    let id = record.thread_id.as_str();
    state.accounts.env(to).map_err(owned::account_error)?;
    let open = crate::bridge::close_for_switch(state, id).await?;
    if open && !wait_flag(&entry.signal, HOST_CLOSE_WAIT).await {
        // Its stream did not end: opening the same id now could be undone by
        // it. Closed it stays — the next call through the API resumes it.
        crate::bridge::close_thread(state, id).await;
        return Err(ApiError::new(
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            "switch_failed",
            "The bridge host did not end the conversation in time, so it was not switched. It \
             is closed; the next request through the API resumes it.",
        ));
    }
    // Out of the live ones, so the move sees nobody running it; the API
    // servers keep pointing at it.
    state.bridge.take_thread(id).await;
    crate::pending::withdraw_session(state, id, "switching account").await;
    crate::server::monitor::tick_once(state).await;

    let mut job: Option<String> = None;
    let mut failure: Option<ApiError> = None;
    let mut run_as = to.to_string();
    if !prepared.same_dir && resume {
        match ops::move_for_switch(state, from, to, id).await {
            Ok(j) => job = Some(j),
            Err(e) => {
                failure = Some(goes_on_under(
                    state,
                    move_error(e, from, to).with("account", from.to_string()),
                    from,
                ));
                run_as = from.to_string();
            }
        }
    }
    if let Err(e) = reopen(state, record, options.clone(), &run_as, resume).await {
        if run_as == from {
            return Err(closed_now(e));
        }
        // It could not open under the other account: back where it was.
        let back = match &job {
            Some(j) => ops::undo(state, j).await.is_ok(),
            None => true,
        };
        if !back || reopen(state, record, options, from, resume).await.is_err() {
            return Err(closed_now(e));
        }
        return Err(goes_on_under(
            state,
            e.with("account", from.to_string()),
            from,
        ));
    }
    match failure {
        Some(e) => Err(e),
        None => Ok(Outcome::Switched {
            account: to.to_string(),
            moved: job.is_some(),
            job,
        }),
    }
}

/// Open an API conversation again under `account`, with its environment.
async fn reopen(
    state: &AppState,
    record: &crate::bridge::ThreadRecord,
    options: Option<serde_json::Value>,
    account: &str,
    resume: bool,
) -> ApiResult<()> {
    let env = state.accounts.env(account).map_err(owned::account_error)?;
    crate::bridge::reopen_thread(state, record, options, account, &env, resume)
        .await
        .map_err(ApiError::from)
}

/// The error of a switch after which the session runs where it was.
fn goes_on_under(state: &AppState, mut e: ApiError, account: &str) -> ApiError {
    e.message = format!(
        "{} It goes on under {}.",
        e.message.trim_end(),
        account_name(state, account)
    );
    e
}

/// The error of a switch that left an API conversation closed (the next
/// request through the API resumes it).
fn closed_now(mut e: ApiError) -> ApiError {
    e.message = format!(
        "{} The conversation is closed; the next request through the API resumes it.",
        e.message.trim_end()
    );
    e
}

/// Wait until the bridge host reported the conversation's stream ended.
async fn wait_flag(signal: &Signal, wait: Duration) -> bool {
    let deadline = Instant::now() + wait;
    loop {
        if signal.host_closed.load(Ordering::SeqCst) {
            return true;
        }
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return false;
        }
        let _ = tokio::time::timeout(left.min(POLL), signal.closed.notified()).await;
    }
}

/// A session nobody runs: recorded as `to`'s within the shared folder,
/// moved into another directory; its next continue runs under `to`.
async fn switch_ended(state: &AppState, id: &str, to: &str) -> ApiResult<Outcome> {
    // A switch that waited for its turn is no longer wanted.
    if state.control.switches.cancel_waiting(id).is_ok() {
        publish_switching(state, id).await;
    }
    if state.index.transcript_path(id).is_none() && state.find_session(id).await.is_none() {
        return Err(ApiError::no_such_session(id));
    }
    if super::summaries::session_account(state, id) == to {
        return Ok(Outcome::Switched {
            account: to.to_string(),
            moved: false,
            job: None,
        });
    }
    let from = super::summaries::acting_account(state, id);
    let from_home = state
        .accounts
        .home(&from)
        .unwrap_or_else(|| state.home.clone());
    let to_home = state.accounts.home(to).ok_or_else(|| unknown_account(to))?;
    if same_dir(&from_home, &to_home) {
        if ops::is_live(state, id) {
            return Err(session_not_owned());
        }
        state.accounts.remember_session(id, to);
        let chip = crate::claude::accounts::view::account_ref(state, to);
        ws::patch_session(state, id, move |s| s.account = chip).await;
        return Ok(Outcome::Switched {
            account: to.to_string(),
            moved: false,
            job: None,
        });
    }
    let job = ops::move_for_switch(state, &from, to, id)
        .await
        .map_err(|e| move_error(e, &from, to))?;
    Ok(Outcome::Switched {
        account: to.to_string(),
        moved: true,
        job: Some(job),
    })
}

// ─────────────────── a restart with other settings ───────────────────

/// What an owned session is restarted for, in the words of its refusals.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Restart {
    /// What needs it: "Bypass permissions needs", "Taking a role needs".
    pub needs: &'static str,
    /// What to do again once nothing is in the way: "switch", "give it the
    /// role".
    pub again: &'static str,
    /// Why its approvals are withdrawn as it stops.
    pub withdrawn: &'static str,
}

/// A restart registered with the account switches, from the session's close
/// to its resume: meanwhile nothing else starts, continues, switches or
/// pauses the session (`409 session_restarting`) — between its stop and
/// its resume nobody holds it, and a second process on its conversation
/// would write over it. Dropped, however the restart ends, it lets the
/// session go.
#[must_use = "the session is held only while this lives"]
pub(crate) struct Restarting {
    state: AppState,
    id: String,
    seq: u64,
}

impl Drop for Restarting {
    fn drop(&mut self) {
        self.state.control.switches.finish(&self.id, self.seq);
    }
}

/// Close an owned session to new messages ahead of a restart with other
/// settings, and hold it until the restart is done ([`Restarting`]): only
/// between turns with nothing queued (`409 turn_running`), never while its
/// background work runs — a restart would end it — (`409
/// background_running`), while an account switch waits or runs (`409
/// switch_underway`) or another restart does (`409 session_restarting`). A
/// refusal changes nothing. After `Ok` the caller stops it
/// ([`stop_closed`]) or opens it again (`ControlRegistry::reopen`).
pub(crate) fn close_for_restart(
    state: &AppState,
    id: &str,
    r: &Restart,
) -> ApiResult<(Closing, Restarting)> {
    let seq = state
        .control
        .switches
        .begin_restart(id)
        .map_err(|restart| {
            if restart {
                owned::session_restarting()
            } else {
                switch_underway()
            }
        })?;
    let held = Restarting {
        state: state.clone(),
        id: id.to_string(),
        seq,
    };
    let background = owned::live_state(state, id).is_some_and(|l| {
        l.tasks
            .iter()
            .any(|t| !t.ambient && matches!(t.status.as_str(), "running" | "pending"))
    });
    if background {
        return Err(ApiError::conflict(
            "background_running",
            format!(
                "This session's background work is running. {} the session restarted, which \
                 would stop that work: {} when it ends, or stop it first.",
                r.needs, r.again
            ),
        ));
    }
    match state.control.close_for_restart(id) {
        Ok(c) => Ok((c, held)),
        Err(CloseRefused::Busy) => Err(ApiError::conflict(
            "turn_running",
            format!(
                "Claude is working. {} this session restarted, which would stop its turn: {} \
                 when the turn ends, or interrupt it first.",
                r.needs, r.again
            ),
        )),
        Err(CloseRefused::Gone) => Err(ApiError::no_such_session(id)),
    }
}

/// Stop the process of a session closed for a restart and wait until
/// nothing of it is left (its pending approvals are withdrawn as it goes):
/// only then may the same conversation run again.
pub(crate) async fn stop_closed(state: &AppState, id: &str, r: &Restart) -> ApiResult<()> {
    if !state.control.stop_and_wait(id, STOP_WAIT).await {
        return Err(ApiError::new(
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            "restart_failed",
            "The session's process did not stop in time, so it was not restarted: a second \
             process on the same conversation would write over it.",
        ));
    }
    crate::pending::withdraw_session(state, id, r.withdrawn).await;
    // The roster without its process: nobody runs the conversation now.
    crate::server::monitor::tick_once(state).await;
    Ok(())
}

/// Whether session `id` has a conversation on disk under `account` (else it
/// starts again under its id, with nothing to resume).
pub(crate) fn has_conversation(state: &AppState, account: &str, id: &str) -> bool {
    let home = state
        .accounts
        .home(account)
        .unwrap_or_else(|| state.home.clone());
    !super::transfer::transcripts_of(&home, id).is_empty()
}

/// Start a session stopped for a restart again as it ran when it was closed
/// (`closing`): its account and folder, its model, effort and thinking, its
/// permission mode — only one `caller` may launch — and ultracode. For a
/// restart that could not go through, so that it never leaves the session
/// stopped.
pub(crate) async fn resume_as_it_ran(
    state: &AppState,
    caller: Caller,
    id: &str,
    closing: &Closing,
) -> ApiResult<()> {
    let resume = has_conversation(state, &closing.account, id);
    spawn_resumed(state, caller, id, &closing.account, closing, resume).await?;
    after_resume(state, id, closing, Vec::new()).await;
    Ok(())
}

// ───────────────────────── bypass available ─────────────────────────

/// Switch an owned session launched without bypass available to
/// bypassPermissions. The CLI refuses that live, so the session restarts in
/// place as a switch to its own account would: between turns, closed to new
/// messages, its process stopped and reaped, then resumed (`--resume <id>`)
/// under the same account with bypass available, in bypassPermissions, with
/// the model, effort, thinking and ultracode it ran with — a team's role as
/// that role ([`started_again`]). The caller holds
/// the dangerous right (the mode route checks it). While a turn runs or
/// messages wait: `409 turn_running`; while its background work runs (a
/// restart would end it): `409 background_running`; while an account switch
/// waits or runs: `409 switch_underway`; while another restart runs: `409
/// session_restarting`.
pub async fn restart_for_bypass(state: &AppState, id: &str) -> ApiResult<()> {
    const BYPASS: Restart = Restart {
        needs: "Bypass permissions needs",
        again: "switch",
        withdrawn: "restarting with bypass permissions",
    };
    // Held until it runs again, or runs as before.
    let (closing, _held) = close_for_restart(state, id, &BYPASS)?;
    let account = closing.account.clone();
    let caller = Caller {
        may_dangerous: true,
        desktop: true,
    };
    let ready = owned::launch_mode(Some("bypassPermissions"), caller).and_then(|mode| {
        state
            .accounts
            .env(&account)
            .map(|env| (mode, env))
            .map_err(owned::account_error)
    });
    let (mode, account_env) = match ready {
        Ok(r) => r,
        Err(e) => {
            state.control.reopen(id);
            return Err(e);
        }
    };
    stop_closed(state, id, &BYPASS).await?;
    let resume = has_conversation(state, &account, id);
    let opts = super::control::SpawnOptions {
        permission_mode: Some(mode),
        allow_bypass: true,
        caller_may_dangerous: true,
        ..started_again(state, &closing, id, resume, &account, account_env)
    };
    if let Err(mut e) = state
        .control
        .spawn(state, opts)
        .await
        .map_err(owned::spawn_error)
    {
        // Back as it ran, so a refused flag never leaves the session stopped.
        if resume_as_it_ran(state, caller, id, &closing).await.is_err() {
            return Err(nothing_runs(e));
        }
        e.message = format!(
            "{} It runs again as before, without bypass permissions.",
            e.message.trim_end()
        );
        return Err(e);
    }
    after_resume(state, id, &closing, Vec::new()).await;
    let name = session_name(state, id).await;
    ws::publish_notice(
        state,
        NoticeLevel::Success,
        format!("{name} restarted with Bypass permissions available, and runs in it now."),
        Some(id),
    );
    Ok(())
}

// ───────────────────────────── telling ─────────────────────────────

/// Put the session's `switchingTo` in step with the registry.
async fn publish_switching(state: &AppState, id: &str) {
    let to = state.control.switches.target(id);
    ws::patch_session(state, id, move |s| s.switching_to = to).await;
}

async fn session_name(state: &AppState, id: &str) -> String {
    state
        .find_session(id)
        .await
        .map(|s| s.name)
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| format!("Session {}", id.chars().take(8).collect::<String>()))
}

/// An account's name, else its id.
pub fn account_name(state: &AppState, id: &str) -> String {
    state
        .accounts
        .get(id)
        .map(|a| a.name)
        .unwrap_or_else(|| id.to_string())
}

/// Tell every client how a switch of a running session ended.
async fn announce(state: &AppState, id: &str, to: &str, result: &ApiResult<Outcome>) {
    let name = session_name(state, id).await;
    match result {
        Ok(Outcome::Switched { .. }) => ws::publish_notice(
            state,
            NoticeLevel::Success,
            format!("{name} goes on under {}", account_name(state, to)),
            Some(id),
        ),
        Ok(Outcome::Pending { .. }) => {}
        Err(e) => ws::publish_notice(
            state,
            NoticeLevel::Error,
            format!(
                "{name} could not switch to {}: {}",
                account_name(state, to),
                e.message
            ),
            Some(id),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn when_is_idle_unless_now() {
        assert_eq!(When::parse(None).unwrap(), When::Idle);
        assert_eq!(When::parse(Some(" idle ")).unwrap(), When::Idle);
        assert_eq!(When::parse(Some("now")).unwrap(), When::Now);
        assert_eq!(When::parse(Some("later")).unwrap_err().code, "invalid_when");
    }

    #[test]
    fn a_waiting_switch_is_replaced_or_cancelled_one_under_way_is_not() {
        let s = Switches::default();
        assert_eq!(s.target("a"), None);
        let first = s.begin("a", "default", "acc_1", Phase::Waiting).unwrap();
        assert_eq!(s.target("a").as_deref(), Some("acc_1"));
        assert!(!s.is_underway("a"));
        assert!(
            !s.note_host_closed("a"),
            "only one under way waits for the host"
        );

        // Another request replaces a waiting one, and its task is told.
        let second = s.begin("a", "default", "acc_2", Phase::Waiting).unwrap();
        assert!(first.signal.cancelled.load(Ordering::SeqCst));
        assert!(!s.is_current("a", first.seq) && s.is_current("a", second.seq));
        assert!(!s.set_phase("a", first.seq, Phase::Underway));
        s.finish("a", first.seq);
        assert_eq!(s.target("a").as_deref(), Some("acc_2"), "not the old one's");

        // Under way: neither replaced nor cancelled.
        assert!(s.set_phase("a", second.seq, Phase::Underway));
        assert!(s.is_underway("a"));
        assert_eq!(
            s.begin("a", "default", "acc_3", Phase::Waiting)
                .unwrap_err(),
            Phase::Underway
        );
        assert_eq!(s.cancel_waiting("a").unwrap_err(), Some(Phase::Underway));
        assert!(s.note_host_closed("a"));
        assert!(second.signal.host_closed.load(Ordering::SeqCst));

        // Back to waiting (a message got in first), then cancelled.
        assert!(s.set_phase("a", second.seq, Phase::Waiting));
        let cancelled = s.cancel_waiting("a").unwrap();
        assert_eq!(
            (cancelled.from.as_str(), cancelled.to.as_str()),
            ("default", "acc_2")
        );
        assert!(second.signal.cancelled.load(Ordering::SeqCst));
        assert_eq!(s.target("a"), None);
        assert_eq!(s.cancel_waiting("a").unwrap_err(), None);
    }

    #[test]
    fn a_restart_holds_the_session_keeps_its_account_and_replaces_nothing() {
        let s = Switches::default();
        let seq = s.begin_restart("a").unwrap();
        assert!(s.is_underway("a") && s.is_restarting("a"));
        assert_eq!(s.target("a"), None, "its account does not change");
        assert_eq!(s.holding("a").unwrap().code, "session_restarting");
        assert!(!s.note_host_closed("a"), "no host closes a restart");
        // Nothing else begins meanwhile: a switch, another restart.
        assert_eq!(
            s.begin("a", "default", "acc_1", Phase::Waiting)
                .unwrap_err(),
            Phase::Underway
        );
        assert!(s.begin_restart("a").unwrap_err(), "a restart runs");
        assert_eq!(s.cancel_waiting("a").unwrap_err(), Some(Phase::Underway));
        s.finish("a", seq);
        assert!(s.holding("a").is_none() && !s.is_restarting("a"));

        // Never over a switch, waiting or under way, and never cancelling it.
        let w = s.begin("a", "default", "acc_1", Phase::Waiting).unwrap();
        assert!(!s.begin_restart("a").unwrap_err(), "a switch waits");
        assert!(s.holding("a").is_none(), "a waiting switch holds nothing");
        assert!(s.set_phase("a", w.seq, Phase::Underway));
        assert_eq!(s.holding("a").unwrap().code, "switching_account");
        assert!(!s.begin_restart("a").unwrap_err());
        assert!(!w.signal.cancelled.load(Ordering::SeqCst));
        assert_eq!(s.target("a").as_deref(), Some("acc_1"));
    }
}
