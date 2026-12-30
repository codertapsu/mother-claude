//! The hook dispatcher's state machine: pure, synchronous, unit-tested.
//!
//! Per session it tracks the process the hooks come from, the turn state, the
//! recent PreToolUse calls (to give a PermissionRequest — which carries no
//! `tool_use_id` — its tool call), the relay queue, the single wake waiter and
//! the subagents. Across sessions it tracks the held PermissionRequests.
//!
//! The async glue in `server/hooks.rs` feeds events in and carries out the
//! [`Outcome`]s (withdrawals in the pending store, timeline entries, push).
//!
//! Rules (design §5.2 with the §10 review amendments):
//!
//! * **Turn state.** A main-thread UserPromptSubmit with a new `prompt_id`
//!   starts a turn; a main-thread Stop/StopFailure ends it; as a fallback, the
//!   pidfile turning `idle` ends it. A main-thread PreToolUse/PostToolUse is
//!   also evidence of a running turn. pidfile `busy` alone is not (background
//!   tasks keep it busy).
//! * **Relay queue, one atomic claim.** A main-thread PostToolUse or Stop with
//!   a non-empty queue claims every message into its `additionalContext` (the
//!   turn stays active). The wake waiter is released only when the session is
//!   idle, with every queued message in one text. So a message is handed over
//!   exactly once.
//! * **Correlation.** A PermissionRequest takes the oldest unmatched PreToolUse
//!   with the same (agent, tool, canonical input); failing that, the oldest
//!   unmatched one with the same (agent, tool) from the last 5 s.
//! * **Withdrawal of held prompts.** The matching PostToolUse /
//!   PostToolUseFailure / PermissionDenied; for main-thread items Stop,
//!   StopFailure or a new-prompt UserPromptSubmit; for an agent's items its
//!   SubagentStop; SessionEnd for all; and a pidfile transition
//!   waiting → busy/idle (confirmed 300 ms later) whose `statusUpdatedAt` is
//!   later than the item.
//! * **Interrupt.** A flag answered with `continue:false` by the next
//!   main-thread PreToolUse/PostToolUse; a held main-thread prompt is denied
//!   with `interrupt:true` at once. Cleared by Stop, StopFailure, a new prompt
//!   or the pidfile going idle, so it can never kill the next turn.
//! * **Relays and interrupts attach only to main-thread events** (an
//!   `agent_id` event's output goes to the subagent).

use std::collections::{HashMap, VecDeque};

use serde_json::Value;
use tokio::sync::oneshot;

use super::relay;
use crate::claude::model::{QueueStatus, QueueVia, QueuedMessage};

/// Recent PreToolUse records kept per session.
const PRE_TOOL_CAP: usize = 256;
/// How long a PreToolUse stays matchable.
const PRE_TOOL_TTL_MS: i64 = 10 * 60 * 1000;
/// The loose (agent, tool) correlation window.
pub const FALLBACK_WINDOW_MS: i64 = 5_000;
/// `wake` stays true this long after a waiter's poll ended (it re-polls at
/// once), so the capability does not flap every 50 s.
const WAKE_GRACE_MS: i64 = 5_000;
/// How long a finished tool call is remembered (a PermissionRequest for it
/// may still be on its way to `hold`, answered at the desk meanwhile).
const FINISHED_TTL_MS: i64 = 10_000;
/// Finished tool calls remembered per session.
const FINISHED_CAP: usize = 64;
/// A pidfile transition must hold this long before it withdraws prompts.
const LEAVE_CONFIRM_MS: i64 = 300;
/// The pidfile must have been idle this long before it ends a turn.
const IDLE_CONFIRM_MS: i64 = 1_000;
/// Delivered/cancelled ids remembered (for `409` on a late cancel).
const HISTORY_CAP: usize = 64;
/// Queued messages per session.
pub const QUEUE_CAP: usize = 20;
/// A relay not handed over within this long is dropped (failed), never
/// delivered into a context the user has long forgotten (a resume days
/// later).
pub const RELAY_TTL_MS: i64 = 30 * 60 * 1000;
/// The mode in which nobody approves tool calls.
const BYPASS: &str = "bypassPermissions";

/// What a parked `/hooks/wait` waiter is told.
#[derive(Debug, PartialEq, Eq)]
pub enum WaitSignal {
    /// Print this on stderr and exit 2 (wakes the session).
    Release(String),
    /// A newer waiter took over (410).
    Superseded,
    /// The session ended or foreign control was turned off (410).
    Gone,
}

#[derive(Debug)]
struct Waiter {
    id: u64,
    tx: oneshot::Sender<WaitSignal>,
}

#[derive(Debug, Clone)]
struct PreTool {
    tool_use_id: String,
    agent_id: Option<String>,
    tool_name: String,
    input_key: u64,
    at_ms: i64,
    matched: bool,
}

/// A tool call that finished (PostToolUse / PostToolUseFailure /
/// PermissionDenied).
#[derive(Debug, Clone)]
struct Finished {
    tool_use_id: String,
    agent_id: Option<String>,
    tool_name: Option<String>,
    input_key: Option<u64>,
    at_ms: i64,
}

/// The tool call a PermissionRequest was about already finished: it was
/// answered at the desk while the request made its way to `hold`.
#[derive(Debug, PartialEq, Eq)]
pub struct AlreadyFinished;

/// A tool call between its PreToolUse and PostToolUse.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InFlight {
    pub tool_name: String,
    pub agent_id: Option<String>,
    pub since_ms: i64,
}

/// A subagent seen through SubagentStart/SubagentStop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Subagent {
    pub agent_type: String,
    pub started_ms: i64,
    pub running: bool,
}

#[derive(Debug, Clone)]
struct Queued {
    msg: QueuedMessage,
    /// The sender may cause unapproved execution (it could have messaged a
    /// bypassPermissions session directly).
    sender_may_dangerous: bool,
}

/// Why a queued relay was dropped instead of delivered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DropReason {
    /// Not handed over within [`RELAY_TTL_MS`].
    Expired,
    /// The session ended with it still queued.
    SessionEnded,
    /// The session switched to bypassPermissions and the sender may not
    /// cause unapproved execution.
    Bypass,
}

/// Why a message could not be queued.
#[derive(Debug, PartialEq, Eq)]
pub enum EnqueueError {
    Full,
    Ended,
}

/// One session's hook state.
#[derive(Debug, Default)]
pub struct SessionHooks {
    /// The claude pid the hooks come from (`X-MC-Pid`, the wake `pid`).
    pub pid: Option<u32>,
    /// Any hook event or wake poll arrived from the current process.
    pub seen: bool,
    /// SessionEnd arrived.
    pub ended: bool,
    pub last_event_ms: i64,
    /// Latest `permission_mode` a hook reported.
    pub permission_mode: Option<String>,
    pub turn_active: bool,
    pub turn_started_ms: i64,
    last_prompt_id: Option<String>,
    pub interrupt: bool,
    /// When the interrupt last landed (a tool call answered `continue:false`,
    /// a held prompt answered deny + interrupt).
    pub interrupt_landed_ms: i64,
    /// When someone last typed a prompt in it: a new main-thread
    /// UserPromptSubmit that is neither a background task's result nor a
    /// relay (0: none since its hooks were heard). A session paused by hand
    /// tells a turn someone typed from one that started by itself with it.
    pub typed_prompt_ms: i64,
    /// The per-session relay marker.
    pub marker: String,
    /// The marker explanation reached the session (SessionStart context or a
    /// first relay).
    pub marker_announced: bool,
    pre_tools: VecDeque<PreTool>,
    finished: VecDeque<Finished>,
    pub in_flight: HashMap<String, InFlight>,
    queue: Vec<Queued>,
    history: VecDeque<(String, QueueStatus)>,
    waiter: Option<Waiter>,
    last_waiter_end_ms: i64,
    pub subagents: HashMap<String, Subagent>,
    pid_status: Option<String>,
    left_waiting_at: Option<i64>,
    /// Relays whose delivery a later UserPromptSubmit confirmed.
    pub confirmed_relays: u64,
    /// Queued relays dropped since the glue last looked (for a notice).
    dropped: Vec<(QueuedMessage, DropReason)>,
}

impl SessionHooks {
    fn new(marker: String) -> Self {
        Self {
            marker,
            ..Default::default()
        }
    }

    /// A new claude process now speaks for this session id (a resume, a new
    /// window): forget everything that belonged to the old process. The queue
    /// stays (it is addressed to the session, not the process).
    fn reset_process(&mut self) {
        if let Some(w) = self.waiter.take() {
            let _ = w.tx.send(WaitSignal::Gone);
        }
        self.turn_active = false;
        self.interrupt = false;
        self.marker_announced = false;
        self.last_prompt_id = None;
        self.pre_tools.clear();
        self.finished.clear();
        self.in_flight.clear();
        self.subagents.clear();
        self.pid_status = None;
        self.left_waiting_at = None;
        self.ended = false;
    }

    fn start_turn(&mut self, now: i64) {
        if !self.turn_active {
            self.turn_active = true;
            self.turn_started_ms = now;
        }
    }

    fn prune_pre(&mut self, now: i64) {
        while self
            .pre_tools
            .front()
            .is_some_and(|p| now - p.at_ms > PRE_TOOL_TTL_MS)
            || self.pre_tools.len() > PRE_TOOL_CAP
        {
            self.pre_tools.pop_front();
        }
        while self
            .finished
            .front()
            .is_some_and(|f| now - f.at_ms > FINISHED_TTL_MS)
            || self.finished.len() > FINISHED_CAP
        {
            self.finished.pop_front();
        }
    }

    /// Whether the call a PermissionRequest that arrived at `arrived_ms` is
    /// about has finished already: its correlated `tool_use_id`, or (it
    /// being uncorrelated or mis-correlated) the same agent, tool and input
    /// finishing after the request arrived.
    fn finished_after(&self, h: &Held) -> bool {
        self.finished.iter().any(|f| {
            h.tool_use_id.as_deref() == Some(f.tool_use_id.as_str())
                || (f.agent_id == h.agent_id
                    && f.tool_name.as_deref() == Some(h.tool_name.as_str())
                    && f.input_key == Some(h.input_key)
                    && f.at_ms >= h.created_ms)
        })
    }

    fn remember(&mut self, id: &str, status: QueueStatus) {
        self.history.push_back((id.to_string(), status));
        while self.history.len() > HISTORY_CAP {
            self.history.pop_front();
        }
    }

    /// Drop the queued messages `which` selects, as `reason` (never
    /// delivered, no longer cancellable, reported to the glue).
    fn drop_queued(&mut self, reason: DropReason, which: impl Fn(&Queued) -> bool) {
        let (gone, keep): (Vec<Queued>, Vec<Queued>) =
            std::mem::take(&mut self.queue).into_iter().partition(which);
        self.queue = keep;
        for q in gone {
            let mut m = q.msg;
            m.status = match reason {
                DropReason::Bypass => QueueStatus::Cancelled,
                DropReason::Expired | DropReason::SessionEnded => QueueStatus::Failed,
            };
            m.cancellable = false;
            self.remember(&m.id, m.status);
            self.dropped.push((m, reason));
        }
    }

    /// What may never be handed over now: messages past their TTL, and —
    /// the session being in bypassPermissions *now* — messages whose sender
    /// may not cause unapproved execution (they were queued before the
    /// switch; the gate at enqueue time no longer covers them).
    fn prune_queue(&mut self, now: i64) {
        self.drop_queued(DropReason::Expired, |q| {
            now - q.msg.created_at > RELAY_TTL_MS
        });
        if self.permission_mode.as_deref() == Some(BYPASS) {
            self.drop_queued(DropReason::Bypass, |q| !q.sender_may_dangerous);
        }
    }

    /// Hand the queued messages over, oldest first, as many whole ones as
    /// fit in one `additionalContext` (the rest stay queued and cancellable
    /// for the next hand-over): marks them delivered and returns the relay
    /// text plus the messages. Expired messages, and those a session now in
    /// bypassPermissions may not take, are dropped first.
    fn claim_raw(&mut self, now: i64) -> Option<(String, Vec<Queued>)> {
        self.prune_queue(now);
        if self.queue.is_empty() {
            return None;
        }
        let queued: Vec<QueuedMessage> = self.queue.iter().map(|q| q.msg.clone()).collect();
        let take = relay::fitting(&self.marker, &queued, !self.marker_announced);
        let mut taken: Vec<Queued> = self.queue.drain(..take).collect();
        for q in &mut taken {
            q.msg.status = QueueStatus::Delivered;
            q.msg.cancellable = false;
        }
        for q in &taken {
            self.remember(&q.msg.id, QueueStatus::Delivered);
        }
        let msgs: Vec<QueuedMessage> = taken.iter().map(|q| q.msg.clone()).collect();
        let text = relay::build(&self.marker, &msgs, !self.marker_announced);
        self.marker_announced = true;
        Some((text, taken))
    }

    fn claim(&mut self, now: i64) -> Option<(String, Vec<QueuedMessage>)> {
        self.claim_raw(now)
            .map(|(text, taken)| (text, taken.into_iter().map(|q| q.msg).collect()))
    }

    /// Undo a claim whose delivery failed (the waiter vanished).
    fn unclaim(&mut self, taken: Vec<Queued>, announced_before: bool) {
        let ids: Vec<String> = taken.iter().map(|q| q.msg.id.clone()).collect();
        self.history.retain(|(id, _)| !ids.contains(id));
        let mut back: Vec<Queued> = taken
            .into_iter()
            .map(|mut q| {
                q.msg.status = QueueStatus::Queued;
                q.msg.cancellable = true;
                q
            })
            .collect();
        back.append(&mut self.queue);
        self.queue = back;
        self.marker_announced = announced_before;
    }

    /// Release the waiter when the session is idle with queued messages.
    fn try_release(&mut self, now: i64) -> Vec<QueuedMessage> {
        if self.turn_active || self.queue.is_empty() || self.waiter.is_none() {
            return Vec::new();
        }
        let announced_before = self.marker_announced;
        let Some((text, taken)) = self.claim_raw(now) else {
            return Vec::new();
        };
        let Some(w) = self.waiter.take() else {
            self.unclaim(taken, announced_before);
            return Vec::new();
        };
        match w.tx.send(WaitSignal::Release(text)) {
            Ok(()) => {
                self.last_waiter_end_ms = now;
                // The wake starts a turn; nothing else may be handed over
                // until it ends.
                self.turn_active = true;
                self.turn_started_ms = now;
                taken.into_iter().map(|q| q.msg).collect()
            }
            Err(_) => {
                self.unclaim(taken, announced_before);
                Vec::new()
            }
        }
    }

    /// A queued (undelivered) message by id.
    pub fn queued(&self) -> Vec<QueuedMessage> {
        self.queue.iter().map(|q| q.msg.clone()).collect()
    }

    /// How message `id` fared: still waiting, handed over, taken back or dropped
    /// (`None`: it was never here, or is forgotten).
    pub fn status_of(&self, id: &str) -> Option<QueueStatus> {
        if self.queue.iter().any(|q| q.msg.id == id) {
            return Some(QueueStatus::Queued);
        }
        let known = self.history.iter().rev().find(|(h, _)| h == id);
        known.map(|(_, status)| *status)
    }

    /// Whether a wake listener is connected (or just re-polling).
    pub fn wake(&self, now: i64) -> bool {
        self.waiter.is_some()
            || (self.last_waiter_end_ms > 0 && now - self.last_waiter_end_ms < WAKE_GRACE_MS)
    }

    pub fn has_waiter(&self) -> bool {
        self.waiter.is_some()
    }

    #[cfg(test)]
    fn interrupt_pending_for_test(&self) -> bool {
        self.interrupt
    }
}

/// A held PermissionRequest.
#[derive(Debug)]
pub struct Held {
    pub session: String,
    pub agent_id: Option<String>,
    pub tool_use_id: Option<String>,
    pub tool_name: String,
    pub input_key: u64,
    pub created_ms: i64,
    /// Fired to answer the held request with deny + interrupt.
    pub interrupt: Option<oneshot::Sender<()>>,
}

/// One hook event, as the state machine sees it.
#[derive(Debug, Clone, Copy, Default)]
pub struct Event<'a> {
    pub name: &'a str,
    pub session: &'a str,
    pub agent_id: Option<&'a str>,
    pub agent_type: Option<&'a str>,
    pub tool_use_id: Option<&'a str>,
    pub tool_name: Option<&'a str>,
    pub input_key: Option<u64>,
    pub prompt_id: Option<&'a str>,
    pub prompt: Option<&'a str>,
    pub permission_mode: Option<&'a str>,
    /// SessionStart's `source`: `startup|resume|clear|compact|fork`.
    pub source: Option<&'a str>,
    pub pid: Option<u32>,
}

/// What processing an event asks the glue to do.
#[derive(Debug)]
pub struct Outcome {
    /// The hook's stdout JSON.
    pub response: Value,
    /// Pending ids to withdraw, with the reason.
    pub withdraw: Vec<(String, &'static str)>,
    /// Relay messages handed over by this event (timeline).
    pub delivered: Vec<QueuedMessage>,
    /// A turn ended after this long (push "finished").
    pub turn_finished_ms: Option<u64>,
    /// The turn ended with an error (push "failed").
    pub turn_failed: bool,
    /// hooksActive / wake may have changed (refresh the caps).
    pub caps_changed: bool,
}

impl Default for Outcome {
    fn default() -> Self {
        Self {
            response: relay::empty(),
            withdraw: Vec::new(),
            delivered: Vec::new(),
            turn_finished_ms: None,
            turn_failed: false,
            caps_changed: false,
        }
    }
}

/// Result of arming a wake waiter.
#[derive(Debug)]
pub enum Arm {
    /// Deliver at once (the session is idle with queued messages).
    Immediate(String, Vec<QueuedMessage>),
    /// Park until released, superseded or timed out.
    Parked(u64, oneshot::Receiver<WaitSignal>),
}

/// Why a queued message could not be cancelled.
#[derive(Debug, PartialEq, Eq)]
pub enum CancelError {
    NotFound,
    AlreadyDelivered,
}

/// Every session's hook state plus the held prompts.
#[derive(Debug)]
pub struct Hub {
    sessions: HashMap<String, SessionHooks>,
    held: HashMap<String, Held>,
    next_waiter: u64,
    /// Key of the per-session relay markers ([`relay::marker_for`]).
    secret: Vec<u8>,
}

impl Default for Hub {
    fn default() -> Self {
        Self::with_secret(crate::server::auth::random_bytes(32))
    }
}

/// A prompt Claude Code submits for a background task that finished (its
/// `<task-notification>`), not one someone typed.
fn is_task_result(prompt: &str) -> bool {
    prompt.trim_start().starts_with("<task-notification>")
}

fn session_mut<'a>(
    sessions: &'a mut HashMap<String, SessionHooks>,
    secret: &[u8],
    id: &str,
) -> &'a mut SessionHooks {
    sessions
        .entry(id.to_string())
        .or_insert_with(|| SessionHooks::new(relay::marker_for(secret, id)))
}

fn held_where(
    held: &HashMap<String, Held>,
    session: &str,
    f: impl Fn(&Held) -> bool,
) -> Vec<String> {
    let mut v: Vec<(&String, i64)> = held
        .iter()
        .filter(|(_, h)| h.session == session && f(h))
        .map(|(id, h)| (id, h.created_ms))
        .collect();
    v.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(b.0)));
    v.into_iter().map(|(id, _)| id.clone()).collect()
}

impl Hub {
    /// A hub with a random marker key (markers change with the process).
    pub fn new() -> Self {
        Self::default()
    }

    /// A hub whose relay markers derive from `secret` (persisted, so a
    /// session keeps its marker across restarts).
    pub fn with_secret(secret: Vec<u8>) -> Self {
        Self {
            sessions: HashMap::new(),
            held: HashMap::new(),
            next_waiter: 0,
            secret,
        }
    }

    pub fn session(&self, id: &str) -> Option<&SessionHooks> {
        self.sessions.get(id)
    }

    /// Ids of every session with state.
    pub fn session_ids(&self) -> Vec<String> {
        self.sessions.keys().cloned().collect()
    }

    /// Sessions whose pidfile the watch loop should look at: something is
    /// held, a turn is running, or messages are waiting.
    pub fn watched(&self) -> Vec<String> {
        let mut v: Vec<String> = self
            .sessions
            .iter()
            .filter(|(id, s)| {
                s.turn_active
                    || !s.queue.is_empty()
                    || s.left_waiting_at.is_some()
                    || self.held.values().any(|h| &h.session == *id)
            })
            .map(|(id, _)| id.clone())
            .collect();
        v.sort();
        v
    }

    fn caps_view(&self, id: &str, now: i64) -> (bool, bool, bool) {
        self.sessions
            .get(id)
            .map(|s| (s.seen && !s.ended, s.wake(now), s.pid.is_some()))
            .unwrap_or_default()
    }

    /// Note that `session` sent something (an event or a wake poll) from
    /// `pid`. Returns the session.
    fn touch(&mut self, session: &str, pid: Option<u32>, now: i64) -> &mut SessionHooks {
        let s = session_mut(&mut self.sessions, &self.secret, session);
        if let Some(pid) = pid {
            if s.pid.is_some_and(|old| old != pid) {
                s.reset_process();
            }
            s.pid = Some(pid);
        }
        s.seen = true;
        s.ended = false;
        s.last_event_ms = now;
        s
    }

    /// Record traffic without an event (legacy `HookHub::touch`).
    pub fn mark_seen(&mut self, session: &str, now: i64) {
        self.touch(session, None, now);
    }

    /// Process one event.
    pub fn on_event(&mut self, ev: &Event<'_>, now: i64) -> Outcome {
        let before = self.caps_view(ev.session, now);
        let mut out = Outcome::default();
        let main = ev.agent_id.is_none();
        self.touch(ev.session, ev.pid, now);
        let Hub {
            sessions,
            held,
            secret,
            ..
        } = self;
        let s = session_mut(sessions, secret, ev.session);
        if let Some(m) = ev.permission_mode.filter(|m| !m.is_empty()) {
            s.permission_mode = Some(m.to_string());
        }

        match ev.name {
            "PreToolUse" => {
                if let (Some(id), Some(name)) = (ev.tool_use_id, ev.tool_name) {
                    s.prune_pre(now);
                    s.pre_tools.push_back(PreTool {
                        tool_use_id: id.to_string(),
                        agent_id: ev.agent_id.map(str::to_string),
                        tool_name: name.to_string(),
                        input_key: ev.input_key.unwrap_or_default(),
                        at_ms: now,
                        matched: false,
                    });
                    s.in_flight.insert(
                        id.to_string(),
                        InFlight {
                            tool_name: name.to_string(),
                            agent_id: ev.agent_id.map(str::to_string),
                            since_ms: now,
                        },
                    );
                }
                if main {
                    s.start_turn(now);
                    if s.interrupt {
                        out.response = relay::interrupt_output();
                        s.interrupt_landed_ms = now;
                    }
                }
            }
            "PostToolUse" | "PostToolUseFailure" | "PermissionDenied" => {
                if let Some(id) = ev.tool_use_id {
                    s.in_flight.remove(id);
                    s.pre_tools.retain(|p| p.tool_use_id != id);
                    // A PermissionRequest for this call may still be on its
                    // way to `hold` (process binding, raise): let it see
                    // the call is over.
                    s.prune_pre(now);
                    s.finished.push_back(Finished {
                        tool_use_id: id.to_string(),
                        agent_id: ev.agent_id.map(str::to_string),
                        tool_name: ev.tool_name.map(str::to_string),
                        input_key: ev.input_key,
                        at_ms: now,
                    });
                    let mut ids =
                        held_where(held, ev.session, |h| h.tool_use_id.as_deref() == Some(id));
                    if ids.is_empty() {
                        // An uncorrelated prompt for the same call.
                        if let (Some(name), Some(key)) = (ev.tool_name, ev.input_key) {
                            ids = held_where(held, ev.session, |h| {
                                h.tool_use_id.is_none()
                                    && h.agent_id.as_deref() == ev.agent_id
                                    && h.tool_name == name
                                    && h.input_key == key
                            });
                            ids.truncate(1);
                        }
                    }
                    let reason = match ev.name {
                        "PostToolUse" => "the tool ran (answered elsewhere)",
                        "PostToolUseFailure" => "the tool failed (answered elsewhere)",
                        _ => "denied elsewhere",
                    };
                    out.withdraw.extend(ids.into_iter().map(|id| (id, reason)));
                }
                if main && ev.name == "PostToolUse" {
                    s.start_turn(now);
                    if s.interrupt {
                        out.response = relay::interrupt_output();
                        s.interrupt_landed_ms = now;
                    } else if let Some((text, msgs)) = s.claim(now) {
                        out.response = relay::additional_context("PostToolUse", &text);
                        out.delivered = msgs;
                    }
                }
            }
            "Stop" | "StopFailure" if main => {
                s.interrupt = false;
                out.withdraw.extend(
                    held_where(held, ev.session, |h| h.agent_id.is_none())
                        .into_iter()
                        .map(|id| (id, "the turn ended")),
                );
                if ev.name == "Stop" {
                    if let Some((text, msgs)) = s.claim(now) {
                        // The turn goes on with the relayed message.
                        out.response = relay::additional_context("Stop", &text);
                        out.delivered = msgs;
                        s.start_turn(now);
                        s.turn_started_ms = now;
                    } else {
                        if s.turn_active {
                            out.turn_finished_ms = Some((now - s.turn_started_ms).max(0) as u64);
                        }
                        s.turn_active = false;
                    }
                } else {
                    s.turn_active = false;
                    out.turn_failed = true;
                    out.delivered = s.try_release(now);
                }
            }
            "UserPromptSubmit" if main => {
                let new_prompt = match ev.prompt_id {
                    Some(p) => s.last_prompt_id.as_deref() != Some(p),
                    None => true,
                };
                if new_prompt {
                    out.withdraw.extend(
                        held_where(held, ev.session, |h| {
                            h.agent_id.is_none() && h.created_ms <= now
                        })
                        .into_iter()
                        .map(|id| (id, "a new prompt started")),
                    );
                    s.interrupt = false;
                    s.last_prompt_id = ev.prompt_id.map(str::to_string);
                    s.turn_active = true;
                    s.turn_started_ms = now;
                    if !ev
                        .prompt
                        .is_some_and(|p| is_task_result(p) || relay::contains_marker(p, &s.marker))
                    {
                        s.typed_prompt_ms = now;
                    }
                }
                if ev
                    .prompt
                    .is_some_and(|p| relay::contains_marker(p, &s.marker))
                {
                    s.confirmed_relays += 1;
                }
            }
            "SessionStart" => {
                out.response = relay::additional_context("SessionStart", &relay::notice(&s.marker));
                s.marker_announced = true;
                // Auto-compaction fires SessionStart(compact) in the middle of
                // a turn: the turn, a pending interrupt and the busy state
                // carry on. Every other source starts afresh.
                if ev.source != Some("compact") {
                    s.turn_active = false;
                    s.interrupt = false;
                }
            }
            "SessionEnd" => {
                s.ended = true;
                s.turn_active = false;
                s.interrupt = false;
                s.in_flight.clear();
                // Never carried into a resume, possibly days later.
                s.drop_queued(DropReason::SessionEnded, |_| true);
                if let Some(w) = s.waiter.take() {
                    let _ = w.tx.send(WaitSignal::Gone);
                }
                out.withdraw.extend(
                    held_where(held, ev.session, |_| true)
                        .into_iter()
                        .map(|id| (id, "the session ended")),
                );
            }
            "SubagentStart" => {
                if let Some(a) = ev.agent_id {
                    s.subagents.insert(
                        a.to_string(),
                        Subagent {
                            agent_type: ev.agent_type.unwrap_or_default().to_string(),
                            started_ms: now,
                            running: true,
                        },
                    );
                }
            }
            "SubagentStop" => {
                if let Some(a) = ev.agent_id {
                    if let Some(sub) = s.subagents.get_mut(a) {
                        sub.running = false;
                    }
                    out.withdraw.extend(
                        held_where(held, ev.session, |h| h.agent_id.as_deref() == Some(a))
                            .into_iter()
                            .map(|id| (id, "the subagent finished")),
                    );
                }
            }
            _ => {}
        }
        out.caps_changed = before != self.caps_view(ev.session, now);
        out
    }

    /// Give a PermissionRequest its tool call (see the module docs).
    pub fn correlate(
        &mut self,
        session: &str,
        agent_id: Option<&str>,
        tool_name: &str,
        input_key: u64,
        now: i64,
    ) -> Option<String> {
        let s = self.sessions.get_mut(session)?;
        s.prune_pre(now);
        let exact = s.pre_tools.iter_mut().find(|p| {
            !p.matched
                && p.agent_id.as_deref() == agent_id
                && p.tool_name == tool_name
                && p.input_key == input_key
        });
        let hit = match exact {
            Some(p) => Some(p),
            None => s.pre_tools.iter_mut().find(|p| {
                !p.matched
                    && p.agent_id.as_deref() == agent_id
                    && p.tool_name == tool_name
                    && now - p.at_ms <= FALLBACK_WINDOW_MS
            }),
        }?;
        hit.matched = true;
        Some(hit.tool_use_id.clone())
    }

    /// Whether a main-thread prompt is (or may be about to be) on the
    /// session's screen: a held main-thread PermissionRequest, or — with
    /// `recent_tool_ms` — an unfinished main-thread tool call that started
    /// that recently (its permission dialog may be opening right now).
    pub fn main_prompt_open(&self, session: &str, now: i64, recent_tool_ms: Option<i64>) -> bool {
        if self
            .held
            .values()
            .any(|h| h.session == session && h.agent_id.is_none())
        {
            return true;
        }
        let Some(window) = recent_tool_ms else {
            return false;
        };
        self.sessions.get(session).is_some_and(|s| {
            s.in_flight
                .values()
                .any(|f| f.agent_id.is_none() && now - f.since_ms <= window)
        })
    }

    #[cfg(test)]
    fn prune_session_for_test(&mut self, session: &str, now: i64) {
        if let Some(s) = self.sessions.get_mut(session) {
            s.prune_pre(now);
        }
    }

    /// Whether an interrupt is pending for the session's main thread.
    pub fn interrupt_pending(&self, session: &str) -> bool {
        self.sessions.get(session).is_some_and(|s| s.interrupt)
    }

    /// When someone last typed a prompt in the session (0: none since its
    /// hooks were heard).
    pub fn typed_prompt_ms(&self, session: &str) -> i64 {
        self.sessions.get(session).map_or(0, |s| s.typed_prompt_ms)
    }

    /// Whether an interrupt landed in the session at `since` or later.
    pub fn interrupt_landed_since(&self, session: &str, since: i64) -> bool {
        self.sessions
            .get(session)
            .is_some_and(|s| s.interrupt_landed_ms > 0 && s.interrupt_landed_ms >= since)
    }

    /// Call off a requested interrupt that has not landed yet (a pause
    /// someone cancelled). Whether one was pending.
    pub fn cancel_interrupt(&mut self, session: &str) -> bool {
        match self.sessions.get_mut(session) {
            Some(s) if s.interrupt => {
                s.interrupt = false;
                true
            }
            _ => false,
        }
    }

    /// Whether the tool call of a PermissionRequest that arrived at
    /// `arrived_ms` already finished (answered at the desk before we got to
    /// it) — checked before raising a card for it.
    pub fn already_finished(
        &self,
        session: &str,
        agent_id: Option<&str>,
        tool_use_id: Option<&str>,
        tool_name: &str,
        input_key: u64,
        arrived_ms: i64,
    ) -> bool {
        self.sessions.get(session).is_some_and(|s| {
            s.finished_after(&Held {
                session: session.to_string(),
                agent_id: agent_id.map(str::to_string),
                tool_use_id: tool_use_id.map(str::to_string),
                tool_name: tool_name.to_string(),
                input_key,
                created_ms: arrived_ms,
                interrupt: None,
            })
        })
    }

    /// Register a held PermissionRequest (`created_ms` = when the request
    /// arrived). If an interrupt for the session's main thread was requested
    /// meanwhile, the interrupt sender comes back so the caller answers at
    /// once. If its tool call finished in the meantime (answered at the
    /// desk), nothing is held: [`AlreadyFinished`].
    pub fn hold(
        &mut self,
        pending_id: String,
        mut h: Held,
    ) -> Result<Option<oneshot::Sender<()>>, AlreadyFinished> {
        if self
            .sessions
            .get(&h.session)
            .is_some_and(|s| s.finished_after(&h))
        {
            return Err(AlreadyFinished);
        }
        let fire = (h.agent_id.is_none() && self.interrupt_pending(&h.session))
            .then(|| h.interrupt.take())
            .flatten();
        if fire.is_some() {
            if let Some(s) = self.sessions.get_mut(&h.session) {
                s.interrupt_landed_ms = h.created_ms.max(1);
            }
        }
        self.held.insert(pending_id, h);
        Ok(fire)
    }

    pub fn unhold(&mut self, pending_id: &str) {
        self.held.remove(pending_id);
    }

    pub fn held_count(&self, session: &str) -> usize {
        self.held.values().filter(|h| h.session == session).count()
    }

    /// Flag an interrupt; returns the senders of the held main-thread prompts
    /// to answer with deny + interrupt.
    pub fn interrupt(&mut self, session: &str, now: i64) -> Vec<oneshot::Sender<()>> {
        let s = session_mut(&mut self.sessions, &self.secret, session);
        s.interrupt = true;
        if s.last_event_ms == 0 {
            s.last_event_ms = now;
        }
        let fired: Vec<oneshot::Sender<()>> = self
            .held
            .values_mut()
            .filter(|h| h.session == session && h.agent_id.is_none())
            .filter_map(|h| h.interrupt.take())
            .collect();
        if !fired.is_empty() {
            // A held prompt is answered deny + interrupt: it lands now.
            if let Some(s) = self.sessions.get_mut(session) {
                s.interrupt_landed_ms = now;
            }
        }
        fired
    }

    /// [`Self::enqueue_from`] for a sender with the dangerous right.
    #[cfg(test)]
    pub fn enqueue(
        &mut self,
        session: &str,
        text: String,
        now: i64,
    ) -> Result<(QueuedMessage, Vec<QueuedMessage>), EnqueueError> {
        self.enqueue_from(session, text, now, true)
    }

    /// Queue a relay message; delivered at once when the session is idle and
    /// a waiter is parked. Returns the message (status `delivered` when it
    /// went out) and everything delivered with it. `sender_may_dangerous`:
    /// whether it may still be delivered should the session switch to
    /// bypassPermissions before it goes out.
    pub fn enqueue_from(
        &mut self,
        session: &str,
        text: String,
        now: i64,
        sender_may_dangerous: bool,
    ) -> Result<(QueuedMessage, Vec<QueuedMessage>), EnqueueError> {
        let s = session_mut(&mut self.sessions, &self.secret, session);
        if s.ended {
            return Err(EnqueueError::Ended);
        }
        s.prune_queue(now);
        let msg = QueuedMessage {
            id: uuid::Uuid::new_v4().to_string(),
            text,
            created_at: now,
            via: if s.turn_active {
                QueueVia::HookBusy
            } else {
                QueueVia::HookIdle
            },
            status: QueueStatus::Queued,
            // Hook-queued messages can be taken back until a hook claims them.
            cancellable: true,
        };
        if s.queue.len() >= QUEUE_CAP {
            return Err(EnqueueError::Full);
        }
        s.queue.push(Queued {
            msg: msg.clone(),
            sender_may_dangerous,
        });
        let delivered = s.try_release(now);
        let msg = delivered
            .iter()
            .find(|m| m.id == msg.id)
            .cloned()
            .unwrap_or(msg);
        Ok((msg, delivered))
    }

    /// A fresher permission mode for the session than its last hook event
    /// carried (the wake poll's Stop payload, the dashboard's effective
    /// mode): it decides what a later hand-over may deliver.
    pub fn note_mode(&mut self, session: &str, mode: &str) {
        if let Some(s) = self.sessions.get_mut(session) {
            if !mode.is_empty() {
                s.permission_mode = Some(mode.to_string());
            }
        }
    }

    /// Queued relays dropped since the last call, per session (for notices).
    pub fn take_dropped(&mut self) -> Vec<(String, QueuedMessage, DropReason)> {
        let mut out = Vec::new();
        for (id, s) in &mut self.sessions {
            out.extend(s.dropped.drain(..).map(|(m, r)| (id.clone(), m, r)));
        }
        out
    }

    /// Take a still-queued message back.
    pub fn cancel(&mut self, session: &str, id: &str) -> Result<QueuedMessage, CancelError> {
        let s = self
            .sessions
            .get_mut(session)
            .ok_or(CancelError::NotFound)?;
        if let Some(pos) = s.queue.iter().position(|q| q.msg.id == id) {
            let mut m = s.queue.remove(pos).msg;
            m.status = QueueStatus::Cancelled;
            m.cancellable = false;
            s.remember(id, QueueStatus::Cancelled);
            return Ok(m);
        }
        match s.history.iter().find(|(h, _)| h == id) {
            Some((_, QueueStatus::Delivered)) => Err(CancelError::AlreadyDelivered),
            _ => Err(CancelError::NotFound),
        }
    }

    /// Whether the message is still queued (for the no-waiter notice).
    pub fn still_queued(&self, session: &str, id: &str) -> bool {
        self.sessions
            .get(session)
            .is_some_and(|s| s.queue.iter().any(|q| q.msg.id == id))
    }

    /// A wake listener polled: supersede the previous one and either deliver
    /// at once or park.
    pub fn arm_waiter(&mut self, session: &str, pid: Option<u32>, now: i64) -> Arm {
        self.next_waiter += 1;
        let id = self.next_waiter;
        let s = self.touch(session, pid, now);
        if let Some(old) = s.waiter.take() {
            let _ = old.tx.send(WaitSignal::Superseded);
        }
        if !s.turn_active {
            if let Some((text, msgs)) = s.claim(now) {
                s.last_waiter_end_ms = now;
                s.turn_active = true;
                s.turn_started_ms = now;
                return Arm::Immediate(text, msgs);
            }
        }
        let (tx, rx) = oneshot::channel();
        s.waiter = Some(Waiter { id, tx });
        Arm::Parked(id, rx)
    }

    /// A parked waiter's request ended (timeout, disconnect, answered).
    pub fn disarm(&mut self, session: &str, waiter_id: u64, now: i64) {
        if let Some(s) = self.sessions.get_mut(session) {
            if s.waiter.as_ref().is_some_and(|w| w.id == waiter_id) {
                s.waiter = None;
            }
            s.last_waiter_end_ms = now;
        }
    }

    /// Tell every parked waiter to stop (foreign control turned off).
    pub fn release_all_waiters(&mut self) -> usize {
        let mut n = 0;
        for s in self.sessions.values_mut() {
            if let Some(w) = s.waiter.take() {
                let _ = w.tx.send(WaitSignal::Gone);
                n += 1;
            }
        }
        n
    }

    /// The pidfile of `session` says `status` since `updated_at`.
    pub fn observe_pidfile(
        &mut self,
        session: &str,
        status: &str,
        updated_at: i64,
        now: i64,
    ) -> Outcome {
        let before = self.caps_view(session, now);
        let mut out = Outcome::default();
        let Hub { sessions, held, .. } = self;
        let Some(s) = sessions.get_mut(session) else {
            return out;
        };
        let prev = s.pid_status.replace(status.to_string());
        if status == "waiting" {
            s.left_waiting_at = None;
        } else if prev.as_deref() == Some("waiting") && matches!(status, "busy" | "idle") {
            s.left_waiting_at = Some(updated_at);
        }
        if let Some(left) = s.left_waiting_at {
            if status != "waiting" && now - left >= LEAVE_CONFIRM_MS {
                s.left_waiting_at = None;
                out.withdraw.extend(
                    held_where(held, session, |h| h.created_ms < left)
                        .into_iter()
                        .map(|id| (id, "answered at the session")),
                );
            }
        }
        if status == "idle"
            && s.turn_active
            && updated_at > s.turn_started_ms
            && now - updated_at >= IDLE_CONFIRM_MS
        {
            // An Escape interrupt fires no Stop: the pidfile is the only sign.
            s.turn_active = false;
            s.interrupt = false;
            out.delivered = s.try_release(now);
        }
        out.caps_changed = before != self.caps_view(session, now);
        out
    }

    /// Forget sessions that ended an hour ago or went silent for a day with
    /// nothing queued or held.
    pub fn gc(&mut self, now: i64) -> usize {
        const HOUR: i64 = 60 * 60 * 1000;
        for s in self.sessions.values_mut() {
            s.prune_queue(now);
        }
        let held = &self.held;
        let before = self.sessions.len();
        self.sessions.retain(|id, s| {
            let idle_for = now - s.last_event_ms;
            let busy = !s.queue.is_empty()
                || !s.dropped.is_empty()
                || s.waiter.is_some()
                || held.values().any(|h| &h.session == id);
            busy || !((s.ended && idle_for > HOUR) || idle_for > 24 * HOUR)
        });
        before - self.sessions.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const S: &str = "0a1b2c3d-0000-4000-8000-000000000000";

    fn ev<'a>(name: &'a str) -> Event<'a> {
        Event {
            name,
            session: S,
            ..Default::default()
        }
    }

    fn held(hub: &mut Hub, id: &str, agent: Option<&str>, tool_use: Option<&str>, at: i64) {
        let _ = hub.hold(
            id.into(),
            Held {
                session: S.into(),
                agent_id: agent.map(str::to_string),
                tool_use_id: tool_use.map(str::to_string),
                tool_name: "Bash".into(),
                input_key: 7,
                created_ms: at,
                interrupt: None,
            },
        );
    }

    fn ids(out: &Outcome) -> Vec<&str> {
        out.withdraw.iter().map(|(i, _)| i.as_str()).collect()
    }

    /// Like the glue: a withdrawn prompt's handler ends and unholds it.
    fn taken(hub: &mut Hub, out: &Outcome) -> Vec<String> {
        let v: Vec<String> = out.withdraw.iter().map(|(i, _)| i.clone()).collect();
        for id in &v {
            hub.unhold(id);
        }
        v
    }

    fn pre(hub: &mut Hub, id: &str, agent: Option<&str>, key: u64, now: i64) {
        hub.on_event(
            &Event {
                tool_use_id: Some(id),
                tool_name: Some("Bash"),
                agent_id: agent,
                input_key: Some(key),
                ..ev("PreToolUse")
            },
            now,
        );
    }

    #[test]
    fn correlation_prefers_exact_input_then_the_recent_same_tool() {
        let mut hub = Hub::new();
        pre(&mut hub, "t1", None, 1, 100);
        pre(&mut hub, "t2", None, 2, 110);
        pre(&mut hub, "t3", Some("agent1"), 2, 120);
        // Exact key match, in the right agent scope.
        assert_eq!(
            hub.correlate(S, None, "Bash", 2, 130).as_deref(),
            Some("t2")
        );
        assert_eq!(
            hub.correlate(S, Some("agent1"), "Bash", 2, 130).as_deref(),
            Some("t3")
        );
        // Each PreToolUse matches once; the rewrite fallback takes the oldest
        // unmatched one of the same tool within 5 s.
        assert_eq!(
            hub.correlate(S, None, "Bash", 99, 140).as_deref(),
            Some("t1")
        );
        assert_eq!(hub.correlate(S, None, "Bash", 99, 150), None);
        // Identical parallel calls pair up in arrival order.
        pre(&mut hub, "d1", None, 5, 200);
        pre(&mut hub, "d2", None, 5, 201);
        assert_eq!(
            hub.correlate(S, None, "Bash", 5, 210).as_deref(),
            Some("d1")
        );
        assert_eq!(
            hub.correlate(S, None, "Bash", 5, 211).as_deref(),
            Some("d2")
        );
        // Outside the fallback window only an exact match counts.
        pre(&mut hub, "old", None, 8, 1_000);
        assert_eq!(
            hub.correlate(S, None, "Bash", 9, 1_000 + FALLBACK_WINDOW_MS + 1),
            None
        );
        assert_eq!(
            hub.correlate(S, None, "Bash", 8, 1_000 + FALLBACK_WINDOW_MS + 1)
                .as_deref(),
            Some("old")
        );
        // A tool that already ran cannot be matched any more.
        pre(&mut hub, "ran", None, 11, 2_000);
        hub.on_event(
            &Event {
                tool_use_id: Some("ran"),
                tool_name: Some("Bash"),
                input_key: Some(11),
                ..ev("PostToolUse")
            },
            2_010,
        );
        assert_eq!(hub.correlate(S, None, "Bash", 11, 2_020), None);
    }

    #[test]
    fn post_tool_use_withdraws_its_prompt() {
        let mut hub = Hub::new();
        hub.mark_seen(S, 1);
        held(&mut hub, "p1", None, Some("t1"), 10);
        held(&mut hub, "p2", None, Some("t2"), 11);
        let out = hub.on_event(
            &Event {
                tool_use_id: Some("t1"),
                tool_name: Some("Bash"),
                ..ev("PostToolUse")
            },
            20,
        );
        assert_eq!(ids(&out), vec!["p1"]);
        for name in ["PostToolUseFailure", "PermissionDenied"] {
            let out = hub.on_event(
                &Event {
                    tool_use_id: Some("t2"),
                    ..ev(name)
                },
                30,
            );
            assert_eq!(ids(&out), vec!["p2"], "{name}");
        }
        // An uncorrelated prompt is withdrawn by the same (agent, tool, input).
        held(&mut hub, "p3", None, None, 40);
        let out = hub.on_event(
            &Event {
                tool_use_id: Some("t9"),
                tool_name: Some("Bash"),
                input_key: Some(7),
                ..ev("PostToolUse")
            },
            50,
        );
        assert_eq!(ids(&out), vec!["p3"]);
    }

    #[test]
    fn a_prompt_answered_at_the_desk_before_it_was_held_is_not_held() {
        let mut hub = Hub::new();
        hub.mark_seen(S, 1);
        let request = |at, tool_use: Option<&str>| Held {
            session: S.into(),
            agent_id: None,
            tool_use_id: tool_use.map(str::to_string),
            tool_name: "Bash".into(),
            input_key: 7,
            created_ms: at,
            interrupt: None,
        };
        // The PermissionRequest arrives at 50; binding and raising take a
        // while; meanwhile the user presses Enter and the tool runs.
        pre(&mut hub, "t1", None, 7, 40);
        hub.on_event(
            &Event {
                tool_use_id: Some("t1"),
                tool_name: Some("Bash"),
                input_key: Some(7),
                ..ev("PostToolUse")
            },
            100,
        );
        // Correlation now finds nothing; the (agent, tool, input) match
        // after the arrival says the call is over.
        assert_eq!(hub.correlate(S, None, "Bash", 7, 120), None);
        assert!(hub.already_finished(S, None, None, "Bash", 7, 50));
        assert_eq!(
            hub.hold("p1".into(), request(50, None)).unwrap_err(),
            AlreadyFinished
        );
        assert_eq!(hub.held_count(S), 0);
        // Correlated by id, even when it finished before the arrival.
        assert!(hub.hold("p2".into(), request(150, Some("t1"))).is_err());
        // The same command asked again later is a new call: held.
        assert!(!hub.already_finished(S, None, None, "Bash", 7, 200));
        assert!(hub.hold("p3".into(), request(200, None)).is_ok());
        assert_eq!(hub.held_count(S), 1);
        // Forgotten after a while.
        hub.prune_session_for_test(S, 100 + FINISHED_TTL_MS + 1);
        assert!(!hub.already_finished(S, None, Some("t1"), "Bash", 7, 150));
    }

    #[test]
    fn a_hold_stamped_with_its_arrival_meets_the_pidfile_edge() {
        let mut hub = Hub::new();
        hub.mark_seen(S, 1);
        // waiting at 20, the desk answers at 30 (busy); the card is raised
        // at 60 but the request arrived at 25.
        hub.observe_pidfile(S, "waiting", 20, 20);
        hub.observe_pidfile(S, "busy", 30, 40);
        held(&mut hub, "p", None, None, 25);
        let out = hub.observe_pidfile(S, "busy", 30, 400);
        assert_eq!(ids(&out), vec!["p"]);
    }

    #[test]
    fn stop_and_new_prompts_withdraw_main_thread_prompts_only() {
        let mut hub = Hub::new();
        hub.on_event(
            &Event {
                prompt_id: Some("pr1"),
                ..ev("UserPromptSubmit")
            },
            1,
        );
        held(&mut hub, "main", None, Some("t1"), 10);
        held(&mut hub, "sub", Some("agent1"), Some("t2"), 11);
        let out = hub.on_event(&ev("Stop"), 20);
        assert_eq!(taken(&mut hub, &out), vec!["main"]);
        // Same prompt id (a relayed message merged into the turn) → no
        // withdrawal; a new prompt id → main-thread items go.
        held(&mut hub, "main2", None, None, 30);
        let out = hub.on_event(
            &Event {
                prompt_id: Some("pr1"),
                ..ev("UserPromptSubmit")
            },
            31,
        );
        assert!(ids(&out).is_empty());
        let out = hub.on_event(
            &Event {
                prompt_id: Some("pr2"),
                ..ev("UserPromptSubmit")
            },
            32,
        );
        assert_eq!(taken(&mut hub, &out), vec!["main2"]);
        // The subagent's prompt survived all of that and goes with its
        // SubagentStop.
        let out = hub.on_event(
            &Event {
                agent_id: Some("agent1"),
                ..ev("SubagentStop")
            },
            40,
        );
        assert_eq!(taken(&mut hub, &out), vec!["sub"]);
        // SessionEnd takes everything.
        held(&mut hub, "a", None, None, 50);
        held(&mut hub, "b", Some("agent2"), None, 51);
        let out = hub.on_event(&ev("SessionEnd"), 60);
        assert_eq!(taken(&mut hub, &out), vec!["a", "b"]);
        assert!(hub.session(S).unwrap().ended);
        assert_eq!(hub.held_count(S), 0);
    }

    #[test]
    fn pidfile_withdrawal_is_edge_triggered_and_confirmed() {
        let mut hub = Hub::new();
        hub.mark_seen(S, 1);
        // The hook arrives before the pidfile turns waiting: a busy status
        // older than the item must not withdraw it.
        hub.observe_pidfile(S, "busy", 5, 5);
        held(&mut hub, "p1", None, None, 10);
        assert!(ids(&hub.observe_pidfile(S, "busy", 5, 400)).is_empty());
        hub.observe_pidfile(S, "waiting", 12, 412);
        // Answered at the terminal: waiting → busy, confirmed 300 ms later.
        assert!(ids(&hub.observe_pidfile(S, "busy", 500, 500)).is_empty());
        let out = hub.observe_pidfile(S, "busy", 500, 850);
        assert_eq!(taken(&mut hub, &out), vec!["p1"]);
        // A flicker back to waiting cancels the pending withdrawal.
        held(&mut hub, "p2", None, None, 900);
        hub.observe_pidfile(S, "waiting", 901, 901);
        hub.observe_pidfile(S, "busy", 950, 950);
        assert!(ids(&hub.observe_pidfile(S, "waiting", 960, 960)).is_empty());
        assert!(ids(&hub.observe_pidfile(S, "waiting", 960, 1_500)).is_empty());
        // An item created after the transition stays.
        hub.observe_pidfile(S, "idle", 2_000, 2_000);
        held(&mut hub, "p3", None, None, 2_100);
        assert_eq!(
            ids(&hub.observe_pidfile(S, "idle", 2_000, 2_400)),
            vec!["p2"]
        );
    }

    #[test]
    fn relay_goes_out_exactly_once() {
        let mut hub = Hub::new();
        hub.on_event(
            &Event {
                prompt_id: Some("p1"),
                ..ev("UserPromptSubmit")
            },
            1,
        );
        let (m, delivered) = hub.enqueue(S, "run the tests".into(), 2).unwrap();
        assert_eq!(m.status, QueueStatus::Queued);
        assert_eq!(m.via, QueueVia::HookBusy);
        assert!(delivered.is_empty());
        // A subagent's PostToolUse must not carry it.
        let out = hub.on_event(
            &Event {
                agent_id: Some("a1"),
                tool_use_id: Some("x"),
                ..ev("PostToolUse")
            },
            3,
        );
        assert_eq!(out.response, json!({}));
        // The next main-thread PostToolUse claims it.
        let out = hub.on_event(
            &Event {
                tool_use_id: Some("t1"),
                ..ev("PostToolUse")
            },
            4,
        );
        let ctx = out.response["hookSpecificOutput"]["additionalContext"]
            .as_str()
            .unwrap();
        assert_eq!(
            out.response["hookSpecificOutput"]["hookEventName"],
            "PostToolUse"
        );
        assert!(ctx.contains("run the tests"));
        let marker = hub.session(S).unwrap().marker.clone();
        assert!(ctx.contains(&format!("[[MC-RELAY {marker}]]")));
        // Never announced by a SessionStart → the first relay explains it.
        assert!(ctx.starts_with("Messages relayed from the user's phone"));
        assert_eq!(out.delivered.len(), 1);
        assert_eq!(out.delivered[0].status, QueueStatus::Delivered);
        // Nothing left for Stop; the turn ends and reports its duration.
        let out = hub.on_event(&ev("Stop"), 10);
        assert_eq!(out.response, json!({}));
        assert_eq!(out.turn_finished_ms, Some(9));
        assert!(!hub.session(S).unwrap().turn_active);
        assert_eq!(
            hub.cancel(S, &m.id).unwrap_err(),
            CancelError::AlreadyDelivered
        );
    }

    #[test]
    fn stop_claims_the_queue_and_keeps_the_turn_going() {
        let mut hub = Hub::new();
        hub.on_event(&ev("SessionStart"), 0);
        hub.on_event(
            &Event {
                prompt_id: Some("p1"),
                ..ev("UserPromptSubmit")
            },
            1,
        );
        hub.enqueue(S, "one".into(), 2).unwrap();
        hub.enqueue(S, "two".into(), 3).unwrap();
        let out = hub.on_event(&ev("Stop"), 5);
        let ctx = out.response["hookSpecificOutput"]["additionalContext"]
            .as_str()
            .unwrap();
        assert_eq!(out.response["hookSpecificOutput"]["hookEventName"], "Stop");
        assert!(ctx.contains("one") && ctx.contains("two"));
        assert!(
            !ctx.starts_with("Messages relayed"),
            "SessionStart already announced the marker"
        );
        assert_eq!(out.delivered.len(), 2);
        assert!(out.turn_finished_ms.is_none());
        assert!(hub.session(S).unwrap().turn_active);
    }

    #[test]
    fn a_long_queue_is_handed_over_in_parts_that_fit() {
        let mut hub = Hub::new();
        hub.on_event(
            &Event {
                prompt_id: Some("p1"),
                ..ev("UserPromptSubmit")
            },
            1,
        );
        for c in ['a', 'b', 'c'] {
            hub.enqueue(S, c.to_string().repeat(4_000), 2).unwrap();
        }
        let post = |hub: &mut Hub, now| {
            hub.on_event(
                &Event {
                    tool_use_id: Some("t"),
                    ..ev("PostToolUse")
                },
                now,
            )
        };
        let out = post(&mut hub, 3);
        let ctx = out.response["hookSpecificOutput"]["additionalContext"]
            .as_str()
            .unwrap();
        assert!(ctx.chars().count() < 10_000);
        assert_eq!(out.delivered.len(), 2);
        let left = hub.session(S).unwrap().queued();
        assert_eq!(left.len(), 1);
        assert!(left[0].cancellable, "still takeable back");
        let out = post(&mut hub, 4);
        assert_eq!(out.delivered.len(), 1);
        assert!(hub.session(S).unwrap().queued().is_empty());
    }

    #[test]
    fn the_waiter_is_released_only_when_idle_and_newest_wins() {
        let mut hub = Hub::new();
        hub.on_event(
            &Event {
                prompt_id: Some("p1"),
                ..ev("UserPromptSubmit")
            },
            1,
        );
        // Stop and the wake listener arrive together; the listener parks.
        let Arm::Parked(w1, mut rx1) = hub.arm_waiter(S, Some(42), 2) else {
            panic!("should park");
        };
        hub.on_event(&ev("Stop"), 3);
        assert!(hub.session(S).unwrap().wake(3));
        // A newer listener supersedes the old one.
        let Arm::Parked(_w2, mut rx2) = hub.arm_waiter(S, Some(42), 4) else {
            panic!("should park");
        };
        assert_eq!(rx1.try_recv().unwrap(), WaitSignal::Superseded);
        hub.disarm(S, w1, 5); // the old one's cleanup must not touch the new
        assert!(hub.session(S).unwrap().has_waiter());
        // Idle + queued → released with the relay; the message is delivered.
        let (m, delivered) = hub.enqueue(S, "hello".into(), 6).unwrap();
        assert_eq!(m.status, QueueStatus::Delivered);
        assert_eq!(m.via, QueueVia::HookIdle);
        assert_eq!(delivered.len(), 1);
        match rx2.try_recv().unwrap() {
            WaitSignal::Release(t) => assert!(t.contains("hello")),
            other => panic!("unexpected {other:?}"),
        }
        // The wake is a turn: a second message waits for PostToolUse/Stop.
        let (m2, delivered) = hub.enqueue(S, "again".into(), 7).unwrap();
        assert_eq!(m2.status, QueueStatus::Queued);
        assert!(delivered.is_empty());
        let out = hub.on_event(&ev("Stop"), 9);
        assert!(out.response["hookSpecificOutput"]["additionalContext"]
            .as_str()
            .unwrap()
            .contains("again"));
    }

    #[test]
    fn a_waiter_arriving_to_a_queue_takes_it_at_once() {
        let mut hub = Hub::new();
        hub.mark_seen(S, 1);
        let (m, _) = hub
            .enqueue(S, "queued while nobody listened".into(), 2)
            .unwrap();
        assert_eq!(m.status, QueueStatus::Queued);
        match hub.arm_waiter(S, Some(42), 3) {
            Arm::Immediate(text, msgs) => {
                assert!(text.contains("queued while nobody listened"));
                assert_eq!(msgs[0].id, m.id);
            }
            Arm::Parked(..) => panic!("should deliver at once"),
        }
        assert!(hub.session(S).unwrap().turn_active);
    }

    #[test]
    fn a_vanished_waiter_leaves_the_message_queued() {
        let mut hub = Hub::new();
        hub.mark_seen(S, 1);
        let Arm::Parked(_, rx) = hub.arm_waiter(S, Some(42), 2) else {
            panic!("should park");
        };
        drop(rx); // client went away before cleanup ran
        let (m, delivered) = hub.enqueue(S, "keep me".into(), 3).unwrap();
        assert_eq!(m.status, QueueStatus::Queued);
        assert!(delivered.is_empty());
        assert_eq!(hub.session(S).unwrap().queued().len(), 1);
        assert!(!hub.session(S).unwrap().marker_announced);
        assert!(hub.still_queued(S, &m.id));
        let fared = |hub: &Hub| hub.session(S).unwrap().status_of(&m.id);
        assert_eq!(fared(&hub), Some(QueueStatus::Queued));
        assert_eq!(hub.cancel(S, &m.id).unwrap().status, QueueStatus::Cancelled);
        assert_eq!(fared(&hub), Some(QueueStatus::Cancelled));
        assert_eq!(hub.cancel(S, &m.id).unwrap_err(), CancelError::NotFound);
    }

    #[test]
    fn interrupts_apply_once_and_only_to_the_main_thread() {
        let mut hub = Hub::new();
        hub.on_event(
            &Event {
                prompt_id: Some("p1"),
                ..ev("UserPromptSubmit")
            },
            1,
        );
        let (tx_main, mut rx_main) = oneshot::channel();
        let (tx_sub, mut rx_sub) = oneshot::channel();
        let _ = hub.hold(
            "main".into(),
            Held {
                session: S.into(),
                agent_id: None,
                tool_use_id: None,
                tool_name: "Bash".into(),
                input_key: 0,
                created_ms: 2,
                interrupt: Some(tx_main),
            },
        );
        let _ = hub.hold(
            "sub".into(),
            Held {
                session: S.into(),
                agent_id: Some("a1".into()),
                tool_use_id: None,
                tool_name: "Bash".into(),
                input_key: 0,
                created_ms: 2,
                interrupt: Some(tx_sub),
            },
        );
        for tx in hub.interrupt(S, 3) {
            let _ = tx.send(());
        }
        assert!(rx_main.try_recv().is_ok());
        assert!(rx_sub.try_recv().is_err());
        // Subagent tool events are not stopped; main-thread ones are.
        let sub = hub.on_event(
            &Event {
                agent_id: Some("a1"),
                tool_use_id: Some("s"),
                ..ev("PreToolUse")
            },
            4,
        );
        assert_eq!(sub.response, json!({}));
        let pre = hub.on_event(
            &Event {
                tool_use_id: Some("m"),
                tool_name: Some("Bash"),
                ..ev("PreToolUse")
            },
            5,
        );
        assert_eq!(pre.response, relay::interrupt_output());
        let post = hub.on_event(
            &Event {
                tool_use_id: Some("m"),
                ..ev("PostToolUse")
            },
            6,
        );
        assert_eq!(post.response, relay::interrupt_output());
        // A prompt held after the flag was set is answered at once.
        let (tx, _rx) = oneshot::channel();
        let fire = hub.hold(
            "late".into(),
            Held {
                session: S.into(),
                agent_id: None,
                tool_use_id: None,
                tool_name: "Bash".into(),
                input_key: 0,
                created_ms: 7,
                interrupt: Some(tx),
            },
        );
        assert!(fire.unwrap().is_some());
        // Stop clears it: the next turn is not killed.
        hub.on_event(&ev("Stop"), 8);
        assert!(!hub.interrupt_pending(S));
        let pre = hub.on_event(
            &Event {
                tool_use_id: Some("n"),
                ..ev("PreToolUse")
            },
            9,
        );
        assert_eq!(pre.response, json!({}));
        // A new prompt clears it too.
        hub.interrupt(S, 10);
        hub.on_event(
            &Event {
                prompt_id: Some("p2"),
                ..ev("UserPromptSubmit")
            },
            11,
        );
        assert!(!hub.interrupt_pending(S));
    }

    #[test]
    fn the_pidfile_going_idle_ends_a_turn_without_a_stop() {
        let mut hub = Hub::new();
        hub.on_event(
            &Event {
                prompt_id: Some("p1"),
                ..ev("UserPromptSubmit")
            },
            100,
        );
        hub.interrupt(S, 101);
        let Arm::Parked(_, mut rx) = hub.arm_waiter(S, Some(42), 102) else {
            panic!("should park");
        };
        hub.enqueue(S, "after the escape".into(), 103).unwrap();
        // Idle, but not for long enough yet.
        hub.observe_pidfile(S, "busy", 100, 104);
        let out = hub.observe_pidfile(S, "idle", 200, 500);
        assert!(out.delivered.is_empty());
        let out = hub.observe_pidfile(S, "idle", 200, 1_300);
        assert_eq!(out.delivered.len(), 1);
        assert!(matches!(rx.try_recv(), Ok(WaitSignal::Release(_))));
        assert!(!hub.interrupt_pending(S));
    }

    #[test]
    fn a_new_process_resets_the_session() {
        let mut hub = Hub::new();
        let Arm::Parked(_, mut rx) = hub.arm_waiter(S, Some(1000), 1) else {
            panic!("should park");
        };
        hub.on_event(&ev("SessionStart"), 2);
        assert!(hub.session(S).unwrap().marker_announced);
        hub.on_event(
            &Event {
                pid: Some(2000),
                ..ev("PreToolUse")
            },
            3,
        );
        assert_eq!(rx.try_recv().unwrap(), WaitSignal::Gone);
        let s = hub.session(S).unwrap();
        assert_eq!(s.pid, Some(2000));
        assert!(!s.marker_announced);
    }

    #[test]
    fn a_mid_turn_compaction_keeps_the_turn_and_its_interrupt() {
        let mut hub = Hub::new();
        hub.on_event(
            &Event {
                prompt_id: Some("p1"),
                ..ev("UserPromptSubmit")
            },
            1,
        );
        let Arm::Parked(_, mut rx) = hub.arm_waiter(S, Some(42), 2) else {
            panic!("should park");
        };
        hub.interrupt(S, 3);
        let out = hub.on_event(
            &Event {
                source: Some("compact"),
                ..ev("SessionStart")
            },
            4,
        );
        assert!(out.response["hookSpecificOutput"]["additionalContext"]
            .as_str()
            .is_some_and(|t| t.contains("[[MC-RELAY")));
        let s = hub.session(S).unwrap();
        assert!(s.turn_active && s.interrupt_pending_for_test());
        // A message queued now waits for the turn (no wake release).
        let (m, delivered) = hub.enqueue(S, "later".into(), 5).unwrap();
        assert_eq!(m.status, QueueStatus::Queued);
        assert!(delivered.is_empty());
        assert!(rx.try_recv().is_err());
        // The interrupt still lands at the next main-thread tool call.
        let pre = hub.on_event(
            &Event {
                tool_use_id: Some("t"),
                tool_name: Some("Bash"),
                ..ev("PreToolUse")
            },
            6,
        );
        assert_eq!(pre.response, relay::interrupt_output());
        // A fresh start (resume, clear, …) does reset.
        hub.on_event(
            &Event {
                source: Some("resume"),
                ..ev("SessionStart")
            },
            7,
        );
        assert!(!hub.session(S).unwrap().turn_active);
        assert!(!hub.interrupt_pending(S));
    }

    #[test]
    fn session_start_announces_the_marker() {
        let mut hub = Hub::new();
        let out = hub.on_event(&ev("SessionStart"), 1);
        let marker = hub.session(S).unwrap().marker.clone();
        assert_eq!(
            out.response,
            json!({ "hookSpecificOutput": { "hookEventName": "SessionStart",
                "additionalContext": relay::notice(&marker) } })
        );
        assert!(out.caps_changed, "the first event makes hooks active");
        // UserPromptSubmit carrying the marker confirms a delivery.
        hub.on_event(
            &Event {
                prompt: Some(&format!("<x>[[MC-RELAY {marker}]] hi</x>")),
                prompt_id: Some("w"),
                ..ev("UserPromptSubmit")
            },
            2,
        );
        assert_eq!(hub.session(S).unwrap().confirmed_relays, 1);
    }

    #[test]
    fn a_typed_prompt_is_told_from_a_task_result_and_a_relay() {
        let mut hub = Hub::new();
        assert_eq!(hub.typed_prompt_ms(S), 0);
        hub.on_event(&ev("SessionStart"), 1);
        let marker = hub.session(S).unwrap().marker.clone();
        let prompt = |hub: &mut Hub, id: &str, text: &str, at: i64| {
            hub.on_event(
                &Event {
                    prompt: Some(text),
                    prompt_id: Some(id),
                    ..ev("UserPromptSubmit")
                },
                at,
            );
        };
        prompt(&mut hub, "p1", "Fix the failing test", 10);
        assert_eq!(hub.typed_prompt_ms(S), 10);
        // A background task's result and a relay: nobody typed them.
        prompt(
            &mut hub,
            "p2",
            "<task-notification>\n<task-id>b1</task-id>\n<status>completed</status>\n</task-notification>",
            20,
        );
        prompt(&mut hub, "p3", &format!("[[MC-RELAY {marker}]] hi"), 30);
        assert_eq!(hub.typed_prompt_ms(S), 10);
        // The same prompt again (a relay merged into its turn) is no new one.
        prompt(&mut hub, "p3", "Fix the failing test", 40);
        assert_eq!(hub.typed_prompt_ms(S), 10);
        // A subagent's prompt is its own.
        hub.on_event(
            &Event {
                prompt: Some("Look around"),
                prompt_id: Some("a1"),
                agent_id: Some("agent1"),
                ..ev("UserPromptSubmit")
            },
            50,
        );
        assert_eq!(hub.typed_prompt_ms(S), 10);
        prompt(&mut hub, "p4", "And the docs", 60);
        assert_eq!(hub.typed_prompt_ms(S), 60);
    }

    #[test]
    fn messages_queued_before_a_switch_to_bypass_need_a_dangerous_sender() {
        let mut hub = Hub::new();
        hub.on_event(
            &Event {
                prompt_id: Some("p1"),
                permission_mode: Some("default"),
                ..ev("UserPromptSubmit")
            },
            1,
        );
        let (phone, _) = hub
            .enqueue_from(S, "from the phone".into(), 2, false)
            .unwrap();
        let (mac, _) = hub.enqueue_from(S, "from the Mac".into(), 3, true).unwrap();
        // Shift+Tab at the desk: the next hook reports bypassPermissions.
        let out = hub.on_event(
            &Event {
                tool_use_id: Some("t1"),
                permission_mode: Some(BYPASS),
                ..ev("PostToolUse")
            },
            4,
        );
        let ctx = out.response["hookSpecificOutput"]["additionalContext"]
            .as_str()
            .unwrap();
        assert!(ctx.contains("from the Mac") && !ctx.contains("from the phone"));
        assert_eq!(out.delivered.len(), 1);
        assert_eq!(out.delivered[0].id, mac.id);
        let dropped = hub.take_dropped();
        assert_eq!(dropped.len(), 1);
        assert_eq!(dropped[0].1.id, phone.id);
        assert_eq!(dropped[0].1.status, QueueStatus::Cancelled);
        assert_eq!(dropped[0].2, DropReason::Bypass);
        assert!(hub.take_dropped().is_empty(), "reported once");
        assert_eq!(hub.cancel(S, &phone.id).unwrap_err(), CancelError::NotFound);

        // The wake path checks too: the Stop payload's mode is noted first.
        hub.on_event(&ev("Stop"), 5);
        hub.enqueue_from(S, "idle, from the phone".into(), 6, false)
            .unwrap();
        hub.note_mode(S, BYPASS);
        match hub.arm_waiter(S, Some(42), 7) {
            Arm::Parked(..) => {}
            Arm::Immediate(t, _) => panic!("delivered into bypass: {t}"),
        }
        assert_eq!(hub.take_dropped()[0].2, DropReason::Bypass);
    }

    #[test]
    fn stale_relays_expire_and_never_outlive_their_session() {
        let mut hub = Hub::new();
        hub.mark_seen(S, 1);
        let (old, _) = hub.enqueue(S, "deploy to staging".into(), 1).unwrap();
        // Handed over only within the TTL.
        let out = hub.on_event(&ev("Stop"), 2 + RELAY_TTL_MS);
        assert_eq!(out.response, json!({}));
        let dropped = hub.take_dropped();
        assert_eq!(dropped[0].1.id, old.id);
        assert_eq!(dropped[0].1.status, QueueStatus::Failed);
        assert_eq!(dropped[0].2, DropReason::Expired);
        // SessionEnd drops what is still queued, and takes nothing new.
        hub.enqueue(S, "later".into(), 3 + RELAY_TTL_MS).unwrap();
        hub.on_event(&ev("SessionEnd"), 4 + RELAY_TTL_MS);
        assert!(hub.session(S).unwrap().queued().is_empty());
        assert_eq!(hub.take_dropped()[0].2, DropReason::SessionEnded);
        assert_eq!(
            hub.enqueue(S, "too late".into(), 5 + RELAY_TTL_MS)
                .unwrap_err(),
            EnqueueError::Ended
        );
        // A resumed process speaks again: messages are welcome.
        hub.on_event(
            &Event {
                pid: Some(7),
                ..ev("SessionStart")
            },
            6 + RELAY_TTL_MS,
        );
        assert!(hub
            .enqueue(S, "hello again".into(), 7 + RELAY_TTL_MS)
            .is_ok());
        // gc expires forgotten queues too.
        hub.gc(8 + 2 * RELAY_TTL_MS);
        assert!(hub.session(S).unwrap().queued().is_empty());
        assert_eq!(hub.take_dropped()[0].2, DropReason::Expired);
    }

    #[test]
    fn the_queue_is_bounded_and_gc_keeps_busy_sessions() {
        let mut hub = Hub::new();
        for i in 0..QUEUE_CAP {
            hub.enqueue(S, format!("m{i}"), 1).unwrap();
        }
        assert_eq!(
            hub.enqueue(S, "one too many".into(), 1).unwrap_err(),
            EnqueueError::Full
        );
        assert_eq!(hub.gc(RELAY_TTL_MS), 0, "queued messages keep it");
        let other = "1a1b2c3d-0000-4000-8000-000000000000";
        hub.on_event(
            &Event {
                session: other,
                ..ev("SessionEnd")
            },
            1,
        );
        assert_eq!(hub.gc(2 * 60 * 60 * 1000), 1);
        assert!(hub.session(other).is_none());
    }

    #[test]
    fn open_main_thread_prompts_are_reported() {
        let mut hub = Hub::new();
        assert!(!hub.main_prompt_open(S, 0, Some(5_000)));
        pre(&mut hub, "t1", None, 1, 100);
        pre(&mut hub, "s1", Some("agent"), 1, 100);
        // A main-thread tool that just started may be opening a dialog.
        assert!(hub.main_prompt_open(S, 1_000, Some(5_000)));
        assert!(!hub.main_prompt_open(S, 1_000, None));
        assert!(
            !hub.main_prompt_open(S, 10_000, Some(5_000)),
            "long-running"
        );
        held(&mut hub, "sub", Some("agent"), None, 200);
        assert!(
            !hub.main_prompt_open(S, 10_000, None),
            "a subagent's prompt"
        );
        held(&mut hub, "main", None, None, 300);
        assert!(hub.main_prompt_open(S, 10_000, None));
    }

    #[test]
    fn markers_survive_a_restart_with_the_same_secret() {
        let secret = b"persisted".to_vec();
        let mut before = Hub::with_secret(secret.clone());
        before.on_event(&ev("SessionStart"), 1);
        let mut after = Hub::with_secret(secret);
        after.mark_seen(S, 2);
        assert_eq!(
            before.session(S).unwrap().marker,
            after.session(S).unwrap().marker
        );
        assert_ne!(
            Hub::new().session(S).map(|s| s.marker.clone()),
            Some(before.session(S).unwrap().marker.clone())
        );
    }

    #[test]
    fn subagents_are_tracked() {
        let mut hub = Hub::new();
        hub.on_event(
            &Event {
                agent_id: Some("a1"),
                agent_type: Some("Explore"),
                ..ev("SubagentStart")
            },
            1,
        );
        let s = hub.session(S).unwrap();
        assert_eq!(s.subagents["a1"].agent_type, "Explore");
        assert!(s.subagents["a1"].running);
        hub.on_event(
            &Event {
                agent_id: Some("a1"),
                ..ev("SubagentStop")
            },
            2,
        );
        assert!(!hub.session(S).unwrap().subagents["a1"].running);
    }
}
