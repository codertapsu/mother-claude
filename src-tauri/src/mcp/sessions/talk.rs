//! Reading, messaging, asking and starting sessions (`session_read`,
//! `session_send`, `session_ask`, `session_start`): here through what the
//! dashboard uses, on a paired computer through its `/api/sessions/*`
//! routes.
//!
//! **Waiting for an answer.** A session Mother Claude runs here (Claude's or
//! ChatGPT's) says when its turn ends ([`super::turn_ended`]), and its last
//! message with it. Any other session is watched: its status (busy,
//! then not) and its transcript from where it ended before the message
//! (for a conversation that starts with the message, a continued fork or a
//! new session: after its last prompt).

use std::path::Path;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::approve::{self, Action, Allowed, Card};
use super::format::{self, Kind};
use super::target::{self, Me, Place, Reach, Target, CALL};
use super::Gone;
use crate::chatgpt::{self, elsewhere};
use crate::claude::model::{Access, Assistant, Delivery, MessageReceipt, TranscriptPage, UiEvent};
use crate::claude::owned::{self, ContinueRequest, SpawnRequest};
use crate::claude::{paths, uievents};
use crate::machines::grants::Grant;
use crate::mcp::ToolError;
use crate::server::context::{ClientContext, Principal};
use crate::server::error::ApiError;
use crate::state::AppState;

/// Continuing or starting a session on a paired computer.
const START_CALL: Duration = Duration::from_secs(90);
/// How often a session here, or there, is looked at while waiting.
const POLL_HERE: Duration = Duration::from_millis(500);
const POLL_THERE: Duration = Duration::from_secs(3);
/// Pages a read goes back at most.
const PAGES: usize = 5;

fn api_err(e: ApiError) -> ToolError {
    ToolError::new(e.code, e.message)
}

fn internal(e: impl std::fmt::Display) -> ToolError {
    ToolError::new("internal", e.to_string())
}

// ─── transcripts ───────────────────────────────────────────────────────────────

#[derive(Default)]
struct Page {
    events: Vec<UiEvent>,
    before: Option<String>,
    tail: String,
    reset: bool,
}

/// A page of a ChatGPT conversation here.
async fn chatgpt_page(
    state: &AppState,
    id: &str,
    asked: chatgpt::transcript::Asked,
) -> Result<Page, ToolError> {
    let p: TranscriptPage = chatgpt::transcript::page(state, id, asked)
        .await
        .map_err(api_err)?;
    Ok(Page {
        events: p.events,
        before: p.before,
        tail: p.tail,
        reset: p.reset == Some(true),
    })
}

/// Mother Claude runs `id` here and hears how its turns end: a Claude
/// session of its own, or a ChatGPT conversation.
fn runs_here(state: &AppState, id: &str) -> bool {
    owned::has_handle(state, id) || state.chatgpt.threads.has(id)
}

/// A page's events as another computer sent them, each read on its own (one
/// a newer build added is skipped, not the page).
fn page_of(v: &Value) -> Page {
    let s = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_string);
    Page {
        events: v
            .get("events")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|e| serde_json::from_value::<UiEvent>(e.clone()).ok())
            .collect(),
        before: s("before"),
        tail: s("tail").unwrap_or_default(),
        reset: v.get("reset").and_then(Value::as_bool).unwrap_or(false),
    }
}

/// A page of `id`'s main transcript ending before `before` (or at its end).
async fn page(
    state: &AppState,
    place: &Place,
    id: &str,
    before: Option<&str>,
    limit: usize,
) -> Result<Page, ToolError> {
    match place {
        Place::Here if state.chatgpt.threads.has(id) => {
            let asked = chatgpt::transcript::Asked {
                before: before.and_then(uievents::parse_cursor),
                limit,
                ..Default::default()
            };
            chatgpt_page(state, id, asked).await
        }
        Place::Here => {
            let Some(path) = state.transcript_path(id).await else {
                return Ok(Page {
                    tail: "0".into(),
                    ..Default::default()
                });
            };
            let before = before.and_then(uievents::parse_cursor);
            let sid = id.to_string();
            let p = tokio::task::spawn_blocking(move || {
                uievents::read_page_opts(
                    &sid,
                    &path,
                    uievents::PageOpts {
                        before,
                        limit,
                        agent: None,
                    },
                )
            })
            .await
            .map_err(internal)?
            .map_err(|e| {
                ToolError::new("unreadable", format!("Could not read its transcript: {e}"))
            })?;
            Ok(Page {
                events: p.events,
                before: p.before,
                tail: p.tail,
                reset: false,
            })
        }
        Place::Peer { id: machine, .. } => {
            let mut path = format!("/api/sessions/{id}/transcript?limit={limit}");
            if let Some(b) = before {
                let b: String = url::form_urlencoded::byte_serialize(b.as_bytes()).collect();
                path.push_str(&format!("&before={b}"));
            }
            let (s, v) = target::peer_call(state, machine, "GET", &path, None, false, CALL).await?;
            if !(200..300).contains(&s) {
                return Err(target::refused(state, machine, s, &v));
            }
            Ok(page_of(&v))
        }
    }
}

/// `id`'s events after the cursor `from`.
async fn after(state: &AppState, place: &Place, id: &str, from: &str) -> Result<Page, ToolError> {
    match place {
        Place::Here if state.chatgpt.threads.has(id) => {
            let asked = chatgpt::transcript::Asked {
                after: Some(uievents::parse_cursor(from).unwrap_or(0)),
                ..Default::default()
            };
            chatgpt_page(state, id, asked).await
        }
        Place::Here => {
            let Some(path) = state.transcript_path(id).await else {
                return Ok(Page {
                    tail: from.to_string(),
                    ..Default::default()
                });
            };
            let from_at = uievents::parse_cursor(from).unwrap_or(0);
            let sid = id.to_string();
            let r = tokio::task::spawn_blocking(move || {
                uievents::read_range(&sid, &path, from_at, None, None)
            })
            .await
            .map_err(internal)?
            .map_err(|e| {
                ToolError::new("unreadable", format!("Could not read its transcript: {e}"))
            })?;
            Ok(Page {
                events: r.events,
                before: None,
                tail: r.tail.to_string(),
                reset: r.reset,
            })
        }
        Place::Peer { id: machine, .. } => {
            let f: String = url::form_urlencoded::byte_serialize(from.as_bytes()).collect();
            let path = format!("/api/sessions/{id}/transcript?after={f}");
            let (s, v) = target::peer_call(state, machine, "GET", &path, None, false, CALL).await?;
            if !(200..300).contains(&s) {
                return Err(target::refused(state, machine, s, &v));
            }
            Ok(page_of(&v))
        }
    }
}

/// The lines of `t`'s last pages, enough for `last` messages.
async fn recent_lines(
    state: &AppState,
    t: &Target,
    last: usize,
    tools: bool,
) -> Result<Vec<format::Line>, ToolError> {
    let mut before: Option<String> = None;
    let mut lines: Vec<format::Line> = Vec::new();
    for _ in 0..PAGES {
        let p = page(
            state,
            &t.place,
            &t.id,
            before.as_deref(),
            uievents::PAGE_MAX,
        )
        .await?;
        let mut older = format::lines(&p.events, tools);
        older.append(&mut lines);
        lines = older;
        if lines.iter().filter(|l| l.message).count() >= last {
            break;
        }
        match p.before {
            Some(b) => before = Some(b),
            None => break,
        }
    }
    Ok(lines)
}

// ─── status ────────────────────────────────────────────────────────────────────

/// How a session stands while it is waited for.
#[derive(Clone, Debug, Default)]
struct Status {
    status: String,
    waiting_for: Option<String>,
    /// Its turn runs (an HTTP API conversation's own record, else its
    /// status).
    busy: bool,
}

async fn status_of(state: &AppState, place: &Place, id: &str) -> Option<Status> {
    match place {
        Place::Here => {
            let s = state.find_session(id).await?;
            let t = target::from_summary(state, &s).await;
            let api_turn = if t.reach == Reach::Api {
                state
                    .bridge
                    .thread(id)
                    .await
                    .map(|th| th.active_turn.is_some())
            } else {
                None
            };
            Some(Status {
                busy: api_turn.unwrap_or_else(|| t.busy()),
                status: t.status,
                waiting_for: t.waiting_for,
            })
        }
        Place::Peer { id: machine, .. } => {
            let (s, v) = target::peer_call(
                state,
                machine,
                "GET",
                &format!("/api/sessions/{id}"),
                None,
                false,
                CALL,
            )
            .await
            .ok()?;
            if !(200..300).contains(&s) {
                return None;
            }
            let t = target::from_value(&v, machine, "")?;
            Some(Status {
                busy: t.busy(),
                status: t.status,
                waiting_for: t.waiting_for,
            })
        }
    }
}

// ─── delivering ────────────────────────────────────────────────────────────────

/// How a message went.
#[derive(Clone, Debug)]
pub(crate) struct Delivered {
    /// `sent`, `queued`, `relayed` or `started` (an ended session continued
    /// with it).
    pub delivery: &'static str,
    /// The session that has it: a continued fork's new id.
    pub session: String,
    pub forked: bool,
    /// For a session that runs here: how many of its turns were over as the
    /// message went in, and the message's id.
    pub went_in: Option<(u64, String)>,
}

fn delivery_word(d: Delivery) -> &'static str {
    match d {
        Delivery::Sent => "sent",
        Delivery::Queued => "queued",
        Delivery::Relayed => "relayed",
    }
}

fn ended(t: &Target) -> ToolError {
    ToolError::new(
        "ended",
        format!(
            "“{}” has ended. Pass start_if_ended: true to continue it with the message.",
            t.name
        ),
    )
}

/// The user paused `t` in Mother Claude: no session's message starts its
/// work again (theirs, or their *Resume*, does).
pub(super) fn paused_by_hand(t: &Target) -> Option<ToolError> {
    t.paused_by_hand.then(|| {
        ToolError::new(
            "paused",
            format!(
                "The user paused “{}” in Mother Claude: it takes no messages from other sessions \
                 until they resume it. Tell the user what you wanted it to do instead.",
                t.name
            ),
        )
    })
}

/// Why a session (that runs) can't be reached, and what would reach it.
fn unreachable(t: &Target) -> ToolError {
    ToolError::new(
        "unreachable",
        format!(
            "“{}” runs in another app and Mother Claude can't reach it: install Mother Claude's \
             plugin for Claude Code (the session then takes messages at its next step), run it \
             in tmux, or wait until it ends — then a message continues it.",
            t.name
        ),
    )
}

/// Delivers `text` to `t` — one that has ended goes on with it only with
/// `start_if_ended` (`dangerous`: a dangerous approval was allowed).
async fn deliver(
    state: &AppState,
    t: &Target,
    text: &str,
    start_if_ended: bool,
    dangerous: bool,
) -> Result<Delivered, ToolError> {
    // One that has ended goes on with a message by itself when it can (a
    // ChatGPT conversation, a role of a team): only when that was asked for.
    if !t.live && !start_if_ended {
        return Err(ended(t));
    }
    let resting = t.assistant.is_some() && !t.live;
    let d = match &t.place {
        Place::Here => deliver_here(state, t, text, dangerous).await,
        Place::Peer { id, .. } => deliver_there(state, id, t, text, dangerous).await,
    }?;
    Ok(Delivered {
        delivery: if resting { "started" } else { d.delivery },
        ..d
    })
}

async fn deliver_here(
    state: &AppState,
    t: &Target,
    text: &str,
    dangerous: bool,
) -> Result<Delivered, ToolError> {
    let mut ctx = ClientContext::unknown();
    // A session never holds the dangerous right; a dangerous card was
    // allowed by someone who does (`pending::resolve` checks it), and the
    // delivery acts with that right — as `machine_run`'s `dangerous=1`.
    ctx.principal = if dangerous {
        Principal::Desktop
    } else {
        Principal::Mcp
    };
    match crate::server::routes::control::deliver_message(state, &ctx, &t.id, text).await {
        // A role that had stopped goes on with it (`launcher::wake`).
        Ok(MessageReceipt {
            session: Some(session),
            ..
        }) => Ok(Delivered {
            delivery: "started",
            forked: session != t.id,
            session,
            went_in: None,
        }),
        Ok(r) => Ok(Delivered {
            delivery: delivery_word(r.delivery),
            session: t.id.clone(),
            forked: false,
            went_in: r.after.map(|n| (n, r.message_id)),
        }),
        Err(e) if e.code == "no_channel" && !t.live => {
            let id = owned::continue_as(
                state,
                owned::Caller {
                    may_dangerous: dangerous,
                    desktop: false,
                },
                &t.id,
                &t.cwd,
                ContinueRequest {
                    prompt: Some(text.to_string()),
                    ..Default::default()
                },
            )
            .await
            .map_err(api_err)?;
            Ok(Delivered {
                delivery: "started",
                forked: id != t.id,
                session: id,
                went_in: None,
            })
        }
        Err(e) if e.code == "no_channel" => Err(unreachable(t)),
        Err(e) => Err(api_err(e)),
    }
}

async fn deliver_there(
    state: &AppState,
    machine: &str,
    t: &Target,
    text: &str,
    dangerous: bool,
) -> Result<Delivered, ToolError> {
    let (s, v) = target::peer_call(
        state,
        machine,
        "POST",
        &format!("/api/sessions/{}/message", t.id),
        Some(&json!({ "text": text })),
        dangerous,
        CALL,
    )
    .await?;
    if (200..300).contains(&s) {
        // A role that had stopped goes on with it there.
        let went_on = v.get("session").and_then(Value::as_str);
        if let Some(session) = went_on.filter(|i| crate::claude::ids::is_session_id(i)) {
            return Ok(Delivered {
                delivery: "started",
                forked: session != t.id,
                session: session.to_string(),
                went_in: None,
            });
        }
        let delivery = match v.get("delivery").and_then(Value::as_str) {
            Some("queued") => "queued",
            Some("relayed") => "relayed",
            _ => "sent",
        };
        return Ok(Delivered {
            delivery,
            session: t.id.clone(),
            forked: false,
            went_in: None,
        });
    }
    let code = v
        .pointer("/error/code")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if code != "no_channel" {
        return Err(target::refused(state, machine, s, &v));
    }
    if t.live {
        return Err(unreachable(t));
    }
    let (s, v) = target::peer_call(
        state,
        machine,
        "POST",
        &format!("/api/sessions/{}/continue", t.id),
        Some(&json!({ "prompt": text })),
        dangerous,
        START_CALL,
    )
    .await?;
    if !(200..300).contains(&s) {
        return Err(target::refused(state, machine, s, &v));
    }
    let id = v
        .get("id")
        .and_then(Value::as_str)
        .filter(|i| crate::claude::ids::is_session_id(i))
        .unwrap_or(&t.id)
        .to_string();
    Ok(Delivered {
        delivery: "started",
        forked: id != t.id,
        session: id,
        went_in: None,
    })
}

/// Whether the calling session runs without permission prompts — then what
/// another session says back to it is dangerous, as messaging such a
/// session is (*these two sessions* on a card covers both ways).
async fn me_unprompted(state: &AppState, me: &Me) -> bool {
    if owned::runs_unapproved(state, &me.session).await {
        return true;
    }
    let mode = state
        .find_session(&me.session)
        .await
        .and_then(|s| s.permission_mode);
    owned::is_dangerous_mode(mode.as_deref())
}

/// Why messaging `t` is dangerous: it runs without permission prompts, so
/// whatever it is told runs with nobody approving it.
async fn unapproved(state: &AppState, t: &Target) -> Option<String> {
    let bypass = match &t.place {
        Place::Here => owned::runs_unapproved(state, &t.id).await,
        Place::Peer { .. } => false,
    } || owned::is_dangerous_mode(t.permission_mode.as_deref());
    bypass.then(|| {
        format!(
            "“{}” runs without permission prompts ({}): whatever it is told runs with nobody \
             approving it.",
            approve::clip(&t.name, 60),
            t.permission_mode.as_deref().unwrap_or("bypassPermissions")
        )
    })
}

fn note_for(d: &Delivered, t: &Target) -> String {
    match d.delivery {
        "sent" => "It has the message now.".to_string(),
        "queued" if t.reach == Reach::Owned => {
            "It is in the middle of a turn: it takes the message at its next step.".to_string()
        }
        "queued" => "It takes the message when it next runs a tool or its turn ends.".to_string(),
        "relayed" => "It has the message now.".to_string(),
        _ if d.forked => format!(
            "It had ended and another process holds it: Mother Claude continued it as a new \
             session, {}, with the message.",
            d.session
        ),
        _ => "It had ended: Mother Claude continued it with the message.".to_string(),
    }
}

fn delivered_json(t: &Target, d: &Delivered, a: &Allowed) -> Value {
    approve::strip_nulls(json!({
        "delivered": d.delivery,
        "session": d.session,
        "name": t.name,
        "computer": t.computer,
        "forked": d.forked.then_some(true),
        "approvedBy": a.by,
        "note": note_for(d, t),
    }))
}

/// The card for a read, a message or a question to `t`.
async fn card<'a>(
    state: &AppState,
    action: Action,
    me: &'a Me,
    t: &'a Target,
    message: Option<&'a str>,
    last: Option<usize>,
    dangerous: Option<String>,
) -> Card<'a> {
    let caller_unprompted = t.place.is_here() && me_unprompted(state, me).await;
    Card {
        action,
        me,
        target: Some(t),
        to: t.assistant,
        computer: t.computer.clone(),
        machine: t.place.machine().map(str::to_string),
        folder: Some(t.cwd.clone()).filter(|c| !c.is_empty()),
        project_name: Some(t.project_name.clone()).filter(|p| !p.is_empty()),
        message,
        last,
        tools: false,
        dangerous,
        caller_unprompted,
    }
}

/// A paired computer that must let this one see (`View`) or drive
/// (`Control`) its sessions, checked before anyone is asked.
fn may(state: &AppState, t: &Target, grant: Grant) -> Result<(), ToolError> {
    if let Some(m) = t.place.machine() {
        if let Some(why) = target::why_not(state, m, grant) {
            return Err(ToolError::new("not_allowed", why));
        }
    }
    Ok(())
}

// ─── the tools ─────────────────────────────────────────────────────────────────

/// `session_read`.
pub(crate) async fn read(
    state: &AppState,
    me: &Me,
    wanted: &str,
    computer: Option<&str>,
    last: usize,
    tools: bool,
) -> Result<String, ToolError> {
    let t = target::resolve(state, me, wanted, computer, false).await?;
    may(state, &t, Grant::View).map_err(|e| me.hears(e))?;
    let mut c = card(state, Action::Read, me, &t, None, Some(last), None).await;
    c.tools = tools;
    approve::approve(state, c).await?;
    let lines = recent_lines(state, &t, last, tools).await?;
    approve::audit(
        state,
        "session.read",
        me,
        Some(&t.id),
        t.place.machine(),
        None,
        json!({ "last": last, "tools": tools }),
    );
    Ok(format::render(&t, &lines, last, me.assistant))
}

/// `session_send`.
pub(crate) async fn send(
    state: &AppState,
    me: &Me,
    wanted: &str,
    computer: Option<&str>,
    message: &str,
    start_if_ended: bool,
) -> Result<Value, ToolError> {
    let t = target::resolve(state, me, wanted, computer, true).await?;
    may(state, &t, Grant::Control).map_err(|e| me.hears(e))?;
    if let Some(e) = paused_by_hand(&t) {
        return Err(me.hears(e));
    }
    let dangerous = unapproved(state, &t).await;
    let c = card(state, Action::Send, me, &t, Some(message), None, dangerous).await;
    let allowed = approve::approve(state, c).await?;
    let text = format::message(me, Kind::Message, message);
    let d = deliver(state, &t, &text, start_if_ended, allowed.dangerous).await?;
    approve::audit(
        state,
        "session.send",
        me,
        Some(&t.id),
        t.place.machine(),
        Some(message),
        json!({
            "delivery": d.delivery,
            "session": d.session,
            "dangerous": allowed.dangerous,
            "rule": allowed.rule,
        }),
    );
    Ok(delivered_json(&t, &d, &allowed))
}

/// Where an answer will show, taken before the message goes.
struct Mark {
    /// Turns the owned session here ended so far.
    turns: u64,
    /// Its transcript's end.
    tail: Option<String>,
}

async fn mark(state: &AppState, t: &Target) -> Mark {
    Mark {
        turns: state.mcp.turns().count(&t.id),
        // One that says how its turns end is not read for it.
        tail: if t.place.is_here() && t.assistant.is_some() {
            None
        } else {
            page(state, &t.place, &t.id, None, 1)
                .await
                .ok()
                .map(|p| p.tail)
        },
    }
}

/// What came of waiting.
#[derive(Debug, Default)]
struct Answer {
    finished: bool,
    text: Option<String>,
    /// Pictures it made: their files on this computer.
    pictures: Vec<String>,
    status: Option<Status>,
    note: Option<String>,
}

impl Answer {
    fn json(self, waited: Duration) -> Value {
        let (status, waiting_for) = match &self.status {
            Some(s) => (Some(s.status.clone()), s.waiting_for.clone()),
            None => (None, None),
        };
        approve::strip_nulls(json!({
            "finished": self.finished,
            "answer": self.text,
            "pictures": Some(self.pictures).filter(|p| !p.is_empty()),
            "status": status,
            "waitingFor": waiting_for,
            "waitedSeconds": waited.as_secs(),
            "note": self.note,
        }))
    }
}

/// What a session that asked hears when no turn takes its question.
fn unread(why: Gone) -> &'static str {
    match why {
        Gone::TakenBack => "Your message was taken back before it was read: no answer comes.",
        Gone::Held => {
            "The session was paused before it read your message, and gets it when it goes on: \
             session_read shows its answer then."
        }
    }
}

/// A session Mother Claude runs here: until the turn that took `message`
/// (after number `base`) ends, none will, it stops, or `deadline`.
async fn wait_owned(
    state: &AppState,
    id: &str,
    base: u64,
    message: Option<&str>,
    deadline: Instant,
) -> Answer {
    loop {
        if let Some(why) = message.and_then(|m| state.mcp.turns().why_gone(id, m)) {
            return Answer {
                finished: false,
                status: status_of(state, &Place::Here, id).await,
                note: Some(unread(why).into()),
                ..Default::default()
            };
        }
        if let Some(end) = state.mcp.turns().after(id, base, message) {
            let silent = end.pictures.is_empty();
            let (text, note) = match (end.is_error, end.text) {
                (true, t) => (
                    None,
                    Some(format!(
                        "Its turn ended with an error: {}",
                        approve::clip(t.as_deref().unwrap_or("unknown"), 500)
                    )),
                ),
                (false, Some(t)) if !t.trim().is_empty() => {
                    (Some(format::keep_end(t.trim(), format::ANSWER_MAX)), None)
                }
                _ => (
                    None,
                    silent.then(|| "It finished its turn without writing an answer.".to_string()),
                ),
            };
            return Answer {
                finished: true,
                text,
                pictures: end.pictures,
                status: status_of(state, &Place::Here, id).await,
                note,
            };
        }
        if !runs_here(state, id) {
            return Answer {
                finished: false,
                status: status_of(state, &Place::Here, id).await,
                note: Some("It stopped before it answered.".into()),
                ..Default::default()
            };
        }
        if Instant::now() >= deadline {
            return timed_out(state, &Place::Here, id, None).await;
        }
        tokio::time::sleep(POLL_HERE).await;
    }
}

async fn timed_out(state: &AppState, place: &Place, id: &str, partial: Option<String>) -> Answer {
    let status = status_of(state, place, id).await;
    let doing = match &status {
        Some(s) if s.status == "waiting" => format!(
            "It is waiting for its user{}.",
            s.waiting_for
                .as_deref()
                .map(|w| format!(" ({w})"))
                .unwrap_or_default()
        ),
        Some(s) if s.busy => "It is still working.".to_string(),
        _ => "It has not answered yet.".to_string(),
    };
    Answer {
        finished: false,
        text: partial,
        status,
        pictures: Vec::new(),
        note: Some(format!(
            "{doing} session_read shows its answer later; session_ask can wait longer."
        )),
    }
}

/// Any other session: its transcript from `from` (`None`: after its last
/// prompt) until its turn has run and ended, or `deadline`.
async fn wait_transcript(
    state: &AppState,
    place: &Place,
    id: &str,
    from: Option<String>,
    deadline: Instant,
) -> Answer {
    let poll = if place.is_here() {
        POLL_HERE * 2
    } else {
        POLL_THERE
    };
    let mut cursor = from;
    let mut said: Vec<UiEvent> = Vec::new();
    let mut seen_busy = false;
    loop {
        match &cursor {
            Some(c) => {
                if let Ok(p) = after(state, place, id, c).await {
                    if p.reset {
                        // Too much to read at once: what follows its last
                        // prompt will do.
                        if let Ok(last) = page(state, place, id, None, uievents::PAGE_MAX).await {
                            said = format::after_last_prompt(last.events);
                            cursor = Some(last.tail);
                        }
                    } else {
                        said.extend(p.events);
                        cursor = Some(p.tail);
                    }
                }
            }
            None => {
                if let Ok(p) = page(state, place, id, None, 100).await {
                    said = format::after_last_prompt(p.events);
                }
            }
        }
        let status = status_of(state, place, id).await;
        let busy = status.as_ref().is_some_and(|s| s.busy);
        let waiting = status.as_ref().is_some_and(|s| s.status == "waiting");
        seen_busy |= busy;
        let answer = format::answer_of(&said);
        if (seen_busy || answer.is_some()) && !busy && !waiting {
            let made = format::pictures_in(&said);
            let pictures = match place.machine() {
                Some(m) if !made.is_empty() => elsewhere::bring(state, m, id, &made).await,
                _ => Vec::new(),
            };
            let note = match (made.len() - pictures.len(), &answer) {
                (0, None) if made.is_empty() => {
                    Some("It finished its turn without writing an answer.".to_string())
                }
                (0, _) => None,
                (n, _) => Some(format!(
                    "It made {n} {} only in its conversation on {}.",
                    if n == 1 {
                        "picture that is"
                    } else {
                        "pictures that are"
                    },
                    place.name(state)
                )),
            };
            return Answer {
                finished: true,
                text: answer,
                pictures,
                status,
                note,
            };
        }
        if Instant::now() >= deadline {
            return timed_out(state, place, id, answer).await;
        }
        tokio::time::sleep(poll).await;
    }
}

/// Waits for the turn `d` started in `t` (or the conversation it continued
/// into) to end.
async fn wait(
    state: &AppState,
    t: &Target,
    d: &Delivered,
    mark: Mark,
    deadline: Instant,
) -> Answer {
    let same = d.session == t.id;
    if t.place.is_here() && runs_here(state, &d.session) {
        // The turns that were over as it went in, not as we began to send it.
        let (base, message) = match &d.went_in {
            Some((n, message)) => (*n, Some(message.as_str())),
            None if same => (mark.turns, None),
            None => (0, None),
        };
        return wait_owned(state, &d.session, base, message, deadline).await;
    }
    // A relay waiting for a session that runs nothing: it reaches it only
    // when it next runs a tool or ends a turn.
    if d.delivery == "queued" && t.reach != Reach::Owned && !t.busy() {
        return Answer {
            finished: false,
            note: Some(
                "The message waits for it: it takes it when it next runs a tool or ends a turn. \
                 session_read shows its answer later."
                    .into(),
            ),
            ..Default::default()
        };
    }
    let from = if same && d.delivery != "started" {
        mark.tail
    } else {
        None
    };
    wait_transcript(state, &t.place, &d.session, from, deadline).await
}

/// `session_ask`.
pub(crate) async fn ask(
    state: &AppState,
    me: &Me,
    wanted: &str,
    computer: Option<&str>,
    question: &str,
    timeout: Duration,
    start_if_ended: bool,
) -> Result<Value, ToolError> {
    let t = target::resolve(state, me, wanted, computer, true).await?;
    may(state, &t, Grant::Control).map_err(|e| me.hears(e))?;
    if let Some(e) = paused_by_hand(&t) {
        return Err(me.hears(e));
    }
    let dangerous = unapproved(state, &t).await;
    let c = card(state, Action::Ask, me, &t, Some(question), None, dangerous).await;
    if t.paused && approve::team_may_ask(state, &c).is_some() {
        // A question would end the pause, and nobody is asked about it.
        return Err(me.hears(ToolError::new(
            "session_paused",
            format!(
                "“{}” is paused near a limit of the user's plan, and a question would start it \
                 again. Go on without it, or ask it once it runs again (session_list says so).",
                t.name
            ),
        )));
    }
    let allowed = approve::approve(state, c).await?;
    let m = mark(state, &t).await;
    let text = format::message(me, Kind::Question, question);
    let d = deliver(state, &t, &text, start_if_ended, allowed.dangerous).await?;
    approve::audit(
        state,
        "session.ask",
        me,
        Some(&t.id),
        t.place.machine(),
        Some(question),
        json!({
            "delivery": d.delivery,
            "session": d.session,
            "dangerous": allowed.dangerous,
            "rule": allowed.rule,
        }),
    );
    let began = Instant::now();
    let answer = wait(state, &t, &d, m, began + timeout).await;
    let mut out = delivered_json(&t, &d, &allowed);
    if let (Some(o), Value::Object(a)) = (out.as_object_mut(), answer.json(began.elapsed())) {
        // With the answer here, that it has the question is no news.
        if a["finished"] == true && !matches!(d.delivery, "started") {
            o.remove("note");
        }
        o.extend(a);
    }
    Ok(out)
}

/// What `session_start` asks.
pub(crate) struct StartArgs {
    pub folder: Option<String>,
    pub project: Option<String>,
    pub computer: Option<String>,
    /// Whose session (absent: Claude's).
    pub assistant: Option<Assistant>,
    pub prompt: String,
    pub model: Option<String>,
    pub wait: bool,
    pub timeout: Duration,
}

/// The projects of a computer: name and folder.
async fn projects_at(state: &AppState, place: &Place) -> Result<Vec<(String, String)>, ToolError> {
    let Place::Peer { id, .. } = place else {
        let here = crate::server::routes::data::project_list(state).await;
        return Ok(here.into_iter().map(|p| (p.name, p.path)).collect());
    };
    let (s, v) = target::peer_call(state, id, "GET", "/api/projects", None, false, CALL).await?;
    if !(200..300).contains(&s) {
        return Err(target::refused(state, id, s, &v));
    }
    let projects = v.get("projects").and_then(Value::as_array);
    let named = projects.into_iter().flatten().filter_map(|p| {
        let path = p.get("path")?.as_str()?.to_string();
        let name = p.get("name").and_then(Value::as_str);
        let name = name.map(str::to_string);
        Some((name.unwrap_or_else(|| folder_name(&path)), path))
    });
    Ok(named.collect())
}

fn folder_name(path: &str) -> String {
    crate::machines::setup::folders::name_of(path)
}

/// Whether a project of a computer is called so.
fn is_called(project: &(String, String), name: &str) -> bool {
    let (its, path) = project;
    its.to_lowercase() == name || folder_name(path).to_lowercase() == name
}

/// This computer's project folder `own` on the paired computer `place`:
/// where a folder they share puts it, else the only one of its name there.
async fn project_there(state: &AppState, place: &Place, own: &str) -> Option<String> {
    let machine = place.machine()?;
    let there = projects_at(state, place).await.ok()?;
    let same = |a: &str, b: &str| match machine_is_windows(state, machine) {
        true => a
            .replace('/', "\\")
            .eq_ignore_ascii_case(&b.replace('/', "\\")),
        false => a == b,
    };
    let mapped = crate::machines::self_id(state)
        .and_then(|here| crate::machines::roots::map_between(state, &here, machine, own));
    let known = mapped.and_then(|m| there.iter().find(|(_, p)| same(p, &m)));
    if let Some((_, path)) = known {
        return Some(path.clone());
    }
    let name = folder_name(own).to_lowercase();
    let mut called = there.iter().filter(|p| is_called(p, &name));
    let (only, more) = (called.next(), called.next());
    only.filter(|_| more.is_none()).map(|(_, p)| p.clone())
}

/// What `folder` is on the paired computer `place`, which nobody named: this
/// computer's folder there, else one of that computer's own, when it can be
/// none of this one's.
async fn folder_there(state: &AppState, place: &Place, folder: &str) -> Option<String> {
    let home = crate::claude::user_home_dir();
    let own = paths::expand_home(Path::new(folder), home.as_deref())?;
    if let Some(there) = project_there(state, place, &own.to_string_lossy()).await {
        return Some(there);
    }
    let theirs = match machine_is_windows(state, place.machine()?) {
        true => paths::is_windows_absolute(folder),
        false => folder.starts_with('/'),
    };
    (theirs && !own.is_dir()).then(|| folder.to_string())
}

fn machine_is_windows(state: &AppState, machine: &str) -> bool {
    let os = state
        .machines
        .store_read(|f| f.peer(machine).map(|p| p.os.clone()));
    os.as_deref() == Some("windows")
}

/// The folder a start runs in: `folder` as given, else the project by name
/// (the computer's project list), else the calling session's own project,
/// there or here. `None`: a ChatGPT conversation about none of that
/// computer's projects, in the folder it has for those (`chatgpt::home`).
async fn folder_for(
    state: &AppState,
    me: &Me,
    place: &Place,
    a: &StartArgs,
) -> Result<Option<String>, ToolError> {
    if let Some(f) = &a.folder {
        if place.is_here() || a.computer.is_some() {
            return Ok(Some(f.clone()));
        }
        let there = folder_there(state, place, f).await;
        return there.map(Some).ok_or_else(|| {
            let computer = place.name(state);
            ToolError::new(
                "folder_not_there",
                format!(
                    "ChatGPT is on {computer}, which does not have {f}. Leave the folder out for \
                     a conversation about no project, or name the computer and a folder there."
                ),
            )
        });
    }
    let Some(wanted) = a.project.as_deref() else {
        let own = match place {
            Place::Here => me.project.clone(),
            Place::Peer { .. } => match me.project.as_deref() {
                Some(own) => project_there(state, place, own).await,
                None => None,
            },
        };
        let without = a.assistant.is_some()
            && match place.machine() {
                Some(m) => elsewhere::shares(state, m),
                None => state.chatgpt.folder().is_some(),
            };
        if own.is_none() && without {
            return Ok(None);
        }
        return own.map(Some).ok_or_else(|| {
            ToolError::invalid(
                "Name the folder (an absolute path on that computer) or the project.",
            )
        });
    };
    let known = projects_at(state, place).await?;
    let w = wanted.trim().to_lowercase();
    if let Some((_, path)) = known.iter().find(|p| is_called(p, &w)) {
        return Ok(Some(path.clone()));
    }
    let names: Vec<&str> = known.iter().take(20).map(|(n, _)| n.as_str()).collect();
    Err(ToolError::new(
        "unknown_project",
        // The other projects' names are asked for (`session_list`) before
        // they go to ChatGPT.
        if !me.hears_names() {
            format!(
                "No project called {wanted:?} there. session_list with projects: true names them."
            )
        } else if names.is_empty() {
            format!(
                "No project called {wanted:?} on {}. Name its folder instead.",
                place.name(state)
            )
        } else {
            format!(
                "No project called {wanted:?} on {}. Its projects: {}. Or name a folder.",
                place.name(state),
                names.join(", ")
            )
        },
    ))
}

/// Starts a session here in `folder`, which the rules for somebody not at
/// the desktop let it use; without one, a ChatGPT conversation about no
/// project.
async fn start_here(
    state: &AppState,
    folder: Option<&str>,
    text: String,
    a: &StartArgs,
) -> Result<String, ToolError> {
    let caller = owned::Caller {
        may_dangerous: false,
        desktop: false,
    };
    let started = match a.assistant {
        Some(Assistant::ChatGpt) => {
            let start = chatgpt::threads::Start {
                cwd: match folder {
                    Some(f) => owned::launch_cwd(&state.home, f, caller),
                    None => chatgpt::home::ready(state).await,
                }
                .map_err(api_err)?,
                prompt: text,
                model: a
                    .model
                    .as_deref()
                    .map(owned::validate_model)
                    .transpose()
                    .map_err(api_err)?,
                access: Access::Folder,
                ..Default::default()
            };
            chatgpt::threads::start(state, start).await
        }
        None => {
            let spawn = SpawnRequest {
                cwd: folder.unwrap_or_default().to_string(),
                prompt: Some(text),
                model: a.model.clone(),
                ..Default::default()
            };
            owned::spawn_as(state, caller, spawn).await
        }
    };
    started.map_err(api_err)
}

/// `session_start`.
pub(crate) async fn start(state: &AppState, me: &Me, a: StartArgs) -> Result<Value, ToolError> {
    // An API server's client never gets the user's ChatGPT (`bridge`).
    if a.assistant.is_some() {
        me.may_use_chatgpt()?;
    }
    let named = a.computer.as_deref();
    let named = named.map(|c| target::place_for(state, me, c)).transpose()?;
    let place = match a.assistant {
        // Where ChatGPT is, when the user named no computer.
        Some(_) => elsewhere::find(state, named, elsewhere::Use::Talk)
            .await
            .map_err(|e| me.hears(e))?,
        None => named.unwrap_or_default(),
    };
    if let Some(m) = place.machine() {
        if let Some(why) = target::why_not(state, m, Grant::Control) {
            return Err(me.hears(ToolError::new("not_allowed", why)));
        }
    }
    let folder = folder_for(state, me, &place, &a).await;
    let folder = folder.map_err(|e| me.hears(e))?;
    let computer = place.name(state);
    let project_name = match &folder {
        Some(f) => folder_name(f),
        None => chatgpt::home::NAME.to_string(),
    };
    let allowed = approve::approve(
        state,
        Card {
            action: Action::Start,
            me,
            target: None,
            to: a.assistant,
            computer: computer.clone(),
            machine: place.machine().map(str::to_string),
            folder: folder.clone(),
            project_name: Some(project_name.clone()),
            message: Some(&a.prompt),
            last: None,
            tools: false,
            dangerous: None,
            caller_unprompted: false,
        },
    )
    .await?;
    // ChatGPT hears of a folder only what it said itself: also when the
    // start is refused there.
    let told = me.hears_names() || a.folder.is_some();
    let words = |e: ToolError| match folder.as_ref().filter(|_| !told) {
        None => e,
        Some(f) => ToolError::new(e.code, e.message.replace(f, &project_name)),
    };
    let text = format::message(me, Kind::Start, &a.prompt);
    let id = match &place {
        Place::Here => start_here(state, folder.as_deref(), text, &a)
            .await
            .map_err(words)?,
        Place::Peer { id: machine, .. } => {
            let mut body = json!({ "prompt": text });
            if let Some(f) = &folder {
                body["cwd"] = json!(f);
            }
            if let Some(m) = &a.model {
                body["model"] = json!(m);
            }
            if let Some(assistant) = a.assistant {
                body["assistant"] = json!(assistant);
            }
            let (s, v) = target::peer_call(
                state,
                machine,
                "POST",
                "/api/sessions",
                Some(&body),
                false,
                START_CALL,
            )
            .await?;
            if !(200..300).contains(&s) {
                return Err(words(target::refused(state, machine, s, &v)));
            }
            v.get("id")
                .and_then(Value::as_str)
                .filter(|i| crate::claude::ids::is_session_id(i))
                .map(str::to_string)
                .ok_or_else(|| {
                    ToolError::new("machine_refused", format!("{computer} answered oddly."))
                })?
        }
    };
    approve::audit(
        state,
        "session.start",
        me,
        Some(&id),
        place.machine(),
        Some(&a.prompt),
        json!({ "folder": folder, "assistant": a.assistant, "rule": allowed.rule }),
    );
    let mut out = approve::strip_nulls(json!({
        "started": true,
        "session": id,
        "assistant": a.assistant,
        "computer": computer,
        "project": project_name,
        "folder": folder.as_ref().filter(|_| told),
        "approvedBy": allowed.by,
    }));
    if a.wait {
        let began = Instant::now();
        let deadline = began + a.timeout;
        let answer = if place.is_here() {
            wait_owned(state, &id, 0, None, deadline).await
        } else {
            wait_transcript(state, &place, &id, None, deadline).await
        };
        if let (Some(o), Value::Object(more)) = (out.as_object_mut(), answer.json(began.elapsed()))
        {
            o.extend(more);
        }
    } else {
        out["note"] = json!(
            "It is working on it. session_read shows what it says; session_ask asks it more."
        );
    }
    Ok(out)
}
