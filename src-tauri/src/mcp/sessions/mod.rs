//! Sessions working together (docs/MCP.md "Sessions working together"): the
//! `session_*` tools let a Claude Code session or a ChatGPT conversation
//! find the user's other sessions — on this computer and on the paired
//! computers that show theirs here — read what one said, message it, ask it
//! something and wait for its answer, or start a new one in a project.
//!
//! * `session_list {computer?, query?, live_only?, limit?, projects?}` —
//!   who else there is: id, name, project, folder, computer, live, status,
//!   last activity, how a message reaches it, its permission mode (and, with
//!   `projects`, the folders a session can start in). No approval for a
//!   Claude session; a ChatGPT conversation asks, and gets no folders.
//! * `session_read {session, computer?, last?, include_tools?}` — its last
//!   messages, read only.
//! * `session_send {session, computer?, message, start_if_ended?}` — a
//!   message, attributed ([`format::message`]); an ended session is
//!   continued as an owned one unless `start_if_ended` is false.
//! * `session_ask {session, computer?, question, wait?, timeout_s?,
//!   start_if_ended?}` — the same, then waits for that session's turn to end
//!   and answers what it said (on a timeout, what is known so far); with
//!   `wait: false` it returns at once, and the answer comes to the calling
//!   session as a message ([`later`]).
//! * `session_start {folder? | project?, computer?, assistant?, prompt,
//!   model?, wait?, timeout_s?}` — a new session Mother Claude runs, Claude's
//!   or ChatGPT's, here or on a paired computer.
//! * `image_create {prompt, references?, folder?, name?, size?}` — a picture
//!   from ChatGPT, saved into the calling Claude session's folder
//!   ([`picture`]); listed only while ChatGPT is turned on.
//! * `image_save {name?, folder?, which?, replace?, size?}` — a picture a
//!   ChatGPT conversation made, as a file in its folder; for those only.
//!
//! **Approvals.** Reading, messaging, asking and starting each raise a card
//! (`PendingSource::Session`, on the calling session) unless a permission
//! covers it (`RuleKind::Sessions`, "talking to other sessions": from this
//! session, its project or any session here, or between this session and
//! the target, both ways; `pending::rules`). A target that runs without
//! permission prompts (`bypassPermissions`, `dontAsk`) makes the card
//! dangerous: only someone with the dangerous right may allow it, and only
//! a permission that says it covers such sessions (`ungated`, saved with
//! that right) covers it. Between Claude and ChatGPT the card says whose
//! words go to whom ([`approve::Card::crosses`]).
//!
//! **Delivery.** Here, through what the dashboard's composer uses
//! (`routes::control::deliver_message`: an owned session, an HTTP API
//! conversation, tmux, the hooks relay); an ended one through
//! `owned::continue_as` (a fork when another process holds it). On another
//! computer, through its `/api/sessions/*` routes over the Machines link,
//! with the `view` or `control` grant it gave this one and `X-MC-Acting:
//! machine` — dangerous only after a dangerous approval here, intersected
//! there with its own `dangerous` grant.
//!
//! **Never itself.** A session never reads, messages or asks itself (nor a
//! copy of its own conversation on another computer).
//!
//! **Records.** Each read, send, ask and start is audited (`session.read`,
//! `session.send`, `session.ask`, `session.start`), and an answer that came by
//! itself (`session.answer`), with the ids, the computer and the text's
//! SHA-256 — never the text.

mod approve;
/// Raise a card and wait for a person: who allowed it.
pub(crate) use approve::ask as ask_person;
mod format;
pub mod later;
mod picture;
mod talk;
pub(crate) mod target;
#[cfg(test)]
mod tests;
mod wait;

use std::collections::{HashMap, VecDeque};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use serde_json::{json, Value};

use super::{Registry, ToolAnnotations, ToolCtx, ToolDef, ToolError, ToolOutput};
use crate::chatgpt::fit::{Size, SIDES};
use crate::claude::model::{Assistant, PendingItem};
use crate::state::AppState;

/// How long an approval waits for someone to answer.
pub(crate) const APPROVAL_TIMEOUT: Duration = Duration::from_secs(10 * 60);
/// The longest message, question or prompt (bytes).
pub(crate) const MAX_MESSAGE: usize = 100_000;
const READ_DEFAULT: usize = 10;
const READ_MAX: usize = 50;
const ASK_DEFAULT_SECS: u64 = 300;
const ASK_MAX_SECS: u64 = 1800;
const LIST_DEFAULT: usize = 30;
const LIST_MAX: usize = 100;
/// A call that waits for an approval, then delivers.
const TALK_LIMIT: Duration = Duration::from_secs(12 * 60);
/// A call that waits for an approval, then for an answer.
const ASK_LIMIT: Duration = Duration::from_secs(42 * 60);
/// A call that waits for an approval, then for a picture.
const PICTURE_LIMIT: Duration = Duration::from_secs(16 * 60);
/// `image_create`: offered only while ChatGPT is turned on.
pub const IMAGE_TOOL: &str = "image_create";
/// `image_save`: only a ChatGPT conversation has pictures of its own.
pub const SAVE_TOOL: &str = "image_save";
/// `image_show`: Claude Code reads pictures itself, whatever their size.
pub const SHOW_TOOL: &str = "image_show";
/// Sessions whose turn ends are kept (the newest), and how many of each.
const TURNS_KEPT: usize = 256;
const ENDS_KEPT: usize = 4;
/// Messages of one session no turn answers that are remembered (the newest).
const GONE_KEPT: usize = 32;

// ─── the turns our sessions end ───────────────────────────────────────────────

/// How a turn of a session Mother Claude runs ended (an owned session's
/// `result`, a ChatGPT conversation's last message).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TurnEnd {
    /// Which one it was, counted since Mother Claude started
    /// ([`Turns::over`]).
    pub count: u64,
    /// The turn's last message.
    pub text: Option<String>,
    /// What it had answered to messages (by id) before it took another one:
    /// `text` is for the later ones.
    pub earlier: HashMap<String, String>,
    /// The pictures ChatGPT made in it: their files here.
    pub pictures: Vec<String>,
    pub is_error: bool,
    /// The messages it did not take: they start the next turn at once.
    pub left: Vec<String>,
    /// ChatGPT's plan was used up on it, and Claude goes on with what it was
    /// asked: the answer comes there.
    pub went_on: Option<PassedOn>,
}

/// Where what a session was asked went on.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PassedOn {
    pub session: String,
    /// How many of its turns were over as the message went in, and its id.
    pub after: u64,
    pub message: String,
}

/// Why no turn answers a message that waited in a session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gone {
    /// Somebody took it back, or it may not go in any more.
    TakenBack,
    /// A pause holds it: the session gets it when it goes on.
    Held,
}

/// The turns one session ended.
#[derive(Debug, Default)]
struct Ended {
    /// How many are over.
    count: u64,
    /// How the newest [`ENDS_KEPT`] ended.
    ends: VecDeque<TurnEnd>,
    /// The messages none of them answers.
    gone: VecDeque<(String, Gone)>,
    /// When something was noted here last (ms).
    at: i64,
}

/// The turns those sessions ended, for `session_ask` and a waiting
/// `session_start` (`McpState::turns`): of the newest [`TURNS_KEPT`].
///
/// A turn is counted ([`Turns::over`]) at the moment its session stops
/// counting it as running, and under the same lock by which it takes a
/// message: so a message went in before a turn was over, or after it, and
/// [`Turns::count`] read then says which turn is its answer. How the turn
/// ended is told after that ([`Turns::note`]).
#[derive(Debug, Default)]
pub struct Turns {
    ended: Mutex<HashMap<String, Ended>>,
}

impl Turns {
    fn lock(&self) -> MutexGuard<'_, HashMap<String, Ended>> {
        self.ended.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// What is kept of `id`, as the newest: the oldest makes room for it.
    fn of<'a>(m: &'a mut HashMap<String, Ended>, id: &str) -> &'a mut Ended {
        if m.len() >= TURNS_KEPT && !m.contains_key(id) {
            if let Some(oldest) = m.iter().min_by_key(|(_, t)| t.at).map(|(k, _)| k.clone()) {
                m.remove(&oldest);
            }
        }
        let e = m.entry(id.to_string()).or_default();
        e.at = crate::claude::registry::now_ms();
        e
    }

    /// A turn of `id` is over: which one.
    pub fn over(&self, id: &str) -> u64 {
        let mut m = self.lock();
        let e = Self::of(&mut m, id);
        e.count += 1;
        e.count
    }

    /// `message` left the queue of `id` unread: said under the lock by which
    /// a turn would have taken it.
    pub fn gone(&self, id: &str, message: &str, why: Gone) {
        let mut m = self.lock();
        let e = Self::of(&mut m, id);
        e.gone.push_back((message.to_string(), why));
        if e.gone.len() > GONE_KEPT {
            e.gone.pop_front();
        }
    }

    /// Why no turn answers `message`, if none does.
    pub fn why_gone(&self, id: &str, message: &str) -> Option<Gone> {
        let m = self.lock();
        let mut gone = m.get(id)?.gone.iter();
        gone.find(|(g, _)| g == message).map(|(_, why)| *why)
    }

    /// How many are over.
    pub fn count(&self, id: &str) -> u64 {
        self.lock().get(id).map_or(0, |e| e.count)
    }

    /// How the turn ended that answers `message`: the first after number `n`
    /// that did not leave it waiting (without one: that left none).
    pub(crate) fn after(&self, id: &str, n: u64, message: Option<&str>) -> Option<TurnEnd> {
        let took = |e: &&TurnEnd| match message {
            Some(m) => !e.left.iter().any(|l| l == m),
            None => e.left.is_empty(),
        };
        let m = self.lock();
        let ends = m.get(id)?.ends.iter();
        let first = ends.filter(|e| e.count > n).filter(took);
        let mut end = first.min_by_key(|e| e.count)?.clone();
        if let Some(said) = message.and_then(|m| end.earlier.remove(m)) {
            // Answered, however the turn went on.
            end.text = Some(said);
            end.is_error = false;
        }
        Some(end)
    }

    /// Whether `message` waited until a turn after number `n` was over, and began
    /// the next one.
    fn waited(&self, id: &str, n: u64, message: &str) -> bool {
        let m = self.lock();
        let mut ends = m.get(id).into_iter().flat_map(|e| &e.ends);
        ends.any(|e| e.count > n && e.left.iter().any(|l| l == message))
    }

    /// Turn `end.count` of `id` ended so.
    pub fn note(&self, id: &str, end: TurnEnd) {
        if let Some(e) = self.lock().get_mut(id) {
            e.ends.push_back(end);
            if e.ends.len() > ENDS_KEPT {
                e.ends.pop_front();
            }
        }
    }
}

/// What a message says, without the line on which session it comes from.
pub fn words_of(text: &str) -> &str {
    format::words_of(text)
}

/// Whether a card of these tools ([`approve::item`]) is between Claude and
/// ChatGPT.
pub fn crosses(item: &PendingItem) -> bool {
    let who = |k: &str| item.input.as_ref().and_then(|i| i.get(k)).cloned();
    who("assistant") != who("fromAssistant")
}

/// Whether a tool is in the list a session asks for now.
pub fn listed(state: &AppState, tool: &str) -> bool {
    use crate::chatgpt::elsewhere;
    match tool {
        IMAGE_TOOL => state.chatgpt.is_on() || elsewhere::any(state, elsewhere::Use::Picture),
        crate::pages::TOOL => state.pages.can_read(),
        _ => true,
    }
}

// ─── the tools ─────────────────────────────────────────────────────────────────

fn def(name: &str, title: &str, description: &str, schema: Value, a: ToolAnnotations) -> ToolDef {
    ToolDef {
        name: name.into(),
        title: Some(title.into()),
        description: description.into(),
        input_schema: schema,
        annotations: Some(a),
    }
}

/// A string argument, trimmed, `None` when absent or empty.
fn text(v: &Value, key: &str) -> Option<String> {
    v.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// A string argument kept as written (a message), `None` when absent or
/// blank.
fn body(v: &Value, key: &str) -> Option<String> {
    v.get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string)
}

fn flag(v: &Value, key: &str) -> Option<bool> {
    v.get(key).and_then(Value::as_bool)
}

/// A whole number argument (also given as a string, as models sometimes do).
fn number(v: &Value, key: &str) -> Result<Option<u64>, ToolError> {
    match v.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => n
            .as_u64()
            .or_else(|| n.as_f64().filter(|f| *f >= 0.0).map(|f| f as u64))
            .map(Some)
            .ok_or_else(|| ToolError::invalid(format!("{key} must be a whole number."))),
        Some(Value::String(s)) => s
            .trim()
            .parse()
            .map(Some)
            .map_err(|_| ToolError::invalid(format!("{key} must be a whole number."))),
        Some(_) => Err(ToolError::invalid(format!("{key} must be a whole number."))),
    }
}

/// `session`: required.
fn session_arg(args: &Value) -> Result<String, ToolError> {
    text(args, "session").ok_or_else(|| {
        ToolError::invalid(
            "Name the session: {\"session\": \"<its id>\"} (session_list names them; the first \
             8 characters of an id or a session's exact name do too).",
        )
    })
}

/// A message, question or prompt: required, at most [`MAX_MESSAGE`] bytes.
fn message_arg(args: &Value, key: &str) -> Result<String, ToolError> {
    let m = body(args, key)
        .ok_or_else(|| ToolError::invalid(format!("Write the {key}: {{\"{key}\": \"…\"}}.")))?;
    if m.len() > MAX_MESSAGE || m.contains('\0') {
        return Err(ToolError::invalid(format!(
            "The {key} must be text of at most {MAX_MESSAGE} bytes."
        )));
    }
    Ok(m)
}

/// `assistant`: Claude Code (the default, `None`) or ChatGPT.
fn assistant_arg(args: &Value) -> Result<Option<Assistant>, ToolError> {
    Assistant::named(text(args, "assistant").as_deref())
        .map_err(|_| ToolError::invalid("assistant is \"claude\" or \"chatgpt\"."))
}

/// A list of at most `max` texts, empty when absent.
fn list_arg(args: &Value, key: &str, max: usize) -> Result<Vec<String>, ToolError> {
    let bad = || ToolError::invalid(format!("{key} is a list of at most {max} texts."));
    let list = match args.get(key) {
        None | Some(Value::Null) => return Ok(Vec::new()),
        Some(v) => v.as_array().ok_or_else(bad)?,
    };
    if list.len() > max {
        return Err(bad());
    }
    list.iter()
        .map(|v| v.as_str().map(str::to_string).ok_or_else(bad))
        .collect()
}

/// `size`: the exact size of a picture's file.
fn size_arg(args: &Value) -> Result<Option<Size>, ToolError> {
    let Some(given) = text(args, "size") else {
        return Ok(None);
    };
    Size::parse(&given).map(Some).ok_or_else(|| {
        let (least, most) = (SIDES.start(), SIDES.end());
        ToolError::invalid(format!(
            "size is a width and a height in pixels, such as 1200x630, each {least} to {most}."
        ))
    })
}

/// `timeout_s`: 1 to [`ASK_MAX_SECS`], else the default.
fn timeout_arg(args: &Value) -> Result<Duration, ToolError> {
    let secs = number(args, "timeout_s")?.unwrap_or(ASK_DEFAULT_SECS);
    if secs == 0 || secs > ASK_MAX_SECS {
        return Err(ToolError::invalid(format!(
            "timeout_s is 1 to {ASK_MAX_SECS} seconds (30 minutes)."
        )));
    }
    Ok(Duration::from_secs(secs))
}

const SIZE: &str =
    "The exact size the file must have, in pixels, such as 1200x630. The picture is \
                    scaled until it covers that, and what stands over is cut off, half on each \
                    side; the answer says how much. Without it the file is as large as ChatGPT \
                    made it, which is only near the size it was asked for.";

const COMPUTER: &str = "Which computer: this one (\"here\") or a paired computer's name. Without \
                        it, the session is looked for here and on every paired computer that \
                        shows its sessions here.";

pub(crate) fn register(r: &mut Registry) {
    r.add_with_limit(
        def(
            "session_list",
            "List other sessions",
            "List the user's other sessions that Mother Claude knows, on this computer and on \
             the paired computers that show theirs here: Claude Code sessions, and ChatGPT \
             conversations (assistant: chatgpt). Each has an id, a name, its project and \
             folder, the computer, whether it runs now and its status, when it was last active, \
             how a message reaches it, and its permission mode. Without a query: the ones \
             running, waiting or active in the last 24 hours; with one: every session whose \
             name, project, folder, last prompt or id matches. projects: true also lists the \
             projects a new session can start in (session_start). Read-only: no approval for a \
             Claude Code session; a ChatGPT conversation asks the user first.",
            json!({
                "type": "object",
                "properties": {
                    "computer": { "type": "string", "description": COMPUTER },
                    "query": { "type": "string", "description": "Words to look for in a session's name, project, folder, last prompt or id." },
                    "live_only": { "type": "boolean", "description": "Only sessions running now." },
                    "limit": { "type": "integer", "minimum": 1, "maximum": LIST_MAX, "description": "At most this many (default 30)." },
                    "projects": { "type": "boolean", "description": "Also list the project folders on each computer." }
                },
                "additionalProperties": false
            }),
            ToolAnnotations {
                read_only_hint: Some(true),
                idempotent_hint: Some(true),
                open_world_hint: Some(false),
                ..Default::default()
            },
        ),
        Some(TALK_LIMIT),
        |ctx: ToolCtx, args: Value| async move {
            let limit = number(&args, "limit")?
                .map(|n| (n as usize).clamp(1, LIST_MAX))
                .unwrap_or(LIST_DEFAULT);
            let me = target::me_if_known(&ctx.state, &ctx.caller).await;
            if ctx.caller.assistant.is_some() {
                let me = me.as_ref().ok_or_else(target::unknown_caller)?;
                approve::approve(&ctx.state, approve::Card::list(me)).await?;
            }
            let v = target::list(
                &ctx.state,
                me.as_ref(),
                target::ListArgs {
                    computer: text(&args, "computer"),
                    query: text(&args, "query"),
                    live_only: flag(&args, "live_only").unwrap_or(false),
                    limit,
                    projects: flag(&args, "projects").unwrap_or(false),
                },
            )
            .await?;
            Ok(ToolOutput::json(v))
        },
    );

    r.add_with_limit(
        def(
            "session_read",
            "Read another session",
            "Read the last messages of another session (a Claude Code session or a ChatGPT \
             conversation, here or on a paired computer): what its user asked and what it \
             answered, newest last; with include_tools, the tools it ran too. Asks the user's \
             approval in Mother Claude unless a permission covers it.",
            json!({
                "type": "object",
                "properties": {
                    "session": { "type": "string", "description": "Its id (session_list), the first 8 characters of it, or its exact name." },
                    "computer": { "type": "string", "description": COMPUTER },
                    "last": { "type": "integer", "minimum": 1, "maximum": READ_MAX, "description": "How many messages (default 10, at most 50)." },
                    "include_tools": { "type": "boolean", "description": "Also show the tools it ran and their results (shortened)." }
                },
                "required": ["session"],
                "additionalProperties": false
            }),
            ToolAnnotations {
                read_only_hint: Some(true),
                idempotent_hint: Some(true),
                open_world_hint: Some(false),
                ..Default::default()
            },
        ),
        Some(TALK_LIMIT),
        |ctx: ToolCtx, args: Value| async move {
            let session = session_arg(&args)?;
            let last = number(&args, "last")?
                .map(|n| (n as usize).clamp(1, READ_MAX))
                .unwrap_or(READ_DEFAULT);
            let me = target::me(&ctx.state, &ctx.caller).await?;
            talk::read(
                &ctx.state,
                &me,
                &session,
                text(&args, "computer").as_deref(),
                last,
                flag(&args, "include_tools").unwrap_or(false),
            )
            .await
            .map(ToolOutput::text)
        },
    );

    r.add_with_limit(
        def(
            "session_send",
            "Message another session",
            "Send a message to another session (a Claude Code session or a ChatGPT \
             conversation, here or on a paired computer) and return at once. The message starts \
             with a line saying it comes from this session and how to answer (session_send back \
             to this session's id). A session that ended is continued with the message as a \
             session Mother Claude runs, unless start_if_ended is false. Asks the user's \
             approval in Mother Claude unless a permission covers it. When you want an answer, \
             use session_ask: it waits for it, or with wait: false brings it to you by itself.",
            json!({
                "type": "object",
                "properties": {
                    "session": { "type": "string", "description": "Its id (session_list), the first 8 characters of it, or its exact name." },
                    "computer": { "type": "string", "description": COMPUTER },
                    "message": { "type": "string", "description": "What to tell it." },
                    "start_if_ended": { "type": "boolean", "description": "Continue it when it has ended (default true)." }
                },
                "required": ["session", "message"],
                "additionalProperties": false
            }),
            ToolAnnotations {
                read_only_hint: Some(false),
                destructive_hint: Some(false),
                open_world_hint: Some(false),
                ..Default::default()
            },
        ),
        Some(TALK_LIMIT),
        |ctx: ToolCtx, args: Value| async move {
            let session = session_arg(&args)?;
            let message = message_arg(&args, "message")?;
            let me = target::me(&ctx.state, &ctx.caller).await?;
            talk::send(
                &ctx.state,
                &me,
                &session,
                text(&args, "computer").as_deref(),
                &message,
                flag(&args, "start_if_ended").unwrap_or(true),
            )
            .await
            .map(ToolOutput::json)
        },
    );

    r.add_with_limit(
        def(
            "session_ask",
            "Ask another session",
            "Ask another session (a Claude Code session or a ChatGPT conversation, here or on a \
             paired computer) something and wait for its answer: the question goes to it as a \
             message saying it comes from this session, and when that session's turn ends its \
             reply is returned, with the files of any pictures ChatGPT made (pictures). Waits up \
             to timeout_s (default 300, at most 1800); on a timeout \
             it says what it knows and session_read shows the answer later. While it waits you \
             do nothing else: for a question that may take longer than a minute or two, pass \
             wait: false. The call then returns as soon as the question is delivered, you go on \
             or end your turn, and the answer comes to you by itself as a message. A session \
             that ended is continued with the question unless start_if_ended is false. Asks the \
             user's approval in Mother Claude unless a permission covers it.",
            json!({
                "type": "object",
                "properties": {
                    "session": { "type": "string", "description": "Its id (session_list), the first 8 characters of it, or its exact name." },
                    "computer": { "type": "string", "description": COMPUTER },
                    "question": { "type": "string", "description": "What to ask it." },
                    "wait": { "type": "boolean", "description": "false: return at once, and the answer comes to you by itself as a message (default true: wait for it here)." },
                    "timeout_s": { "type": "integer", "minimum": 1, "maximum": ASK_MAX_SECS, "description": "How long to wait here for its answer (default 300)." },
                    "start_if_ended": { "type": "boolean", "description": "Continue it when it has ended (default true)." }
                },
                "required": ["session", "question"],
                "additionalProperties": false
            }),
            ToolAnnotations {
                read_only_hint: Some(false),
                destructive_hint: Some(false),
                open_world_hint: Some(false),
                ..Default::default()
            },
        ),
        Some(ASK_LIMIT),
        |ctx: ToolCtx, args: Value| async move {
            let session = session_arg(&args)?;
            let question = message_arg(&args, "question")?;
            let timeout = match flag(&args, "wait") {
                Some(false) => None,
                _ => Some(timeout_arg(&args)?),
            };
            let me = target::me(&ctx.state, &ctx.caller).await?;
            talk::ask(
                &ctx.state,
                &me,
                &session,
                text(&args, "computer").as_deref(),
                &question,
                timeout,
                flag(&args, "start_if_ended").unwrap_or(true),
            )
            .await
            .map(ToolOutput::json)
        },
    );

    r.add_with_limit(
        def(
            "session_start",
            "Start a session in a project",
            "Start a new session that Mother Claude runs, in a project folder here or on a \
             paired computer, with a first message (saying it comes from this session): a Claude \
             Code session, or with assistant: \"chatgpt\" a ChatGPT conversation, for writing, \
             pictures or a second opinion; it can change files in that folder only. Name the \
             folder (an absolute path on that computer) or the project (its folder's \
             name; session_list with projects: true lists them); without either it starts in \
             this session's own project (the project's folder on that computer, never a copy of \
             it this session works in), or for ChatGPT, where that computer does not have it, in \
             a folder for conversations about none. The folder must be one Claude Code was used \
             in there. \
             Where this computer has no ChatGPT, a conversation with it starts on another of the \
             user's computers that has one. wait: true waits for its first turn to end and returns its \
             answer (up to timeout_s). Asks the user's approval in Mother Claude unless a \
             permission covers it.",
            json!({
                "type": "object",
                "properties": {
                    "folder": { "type": "string", "description": "The project folder, an absolute path on that computer; without `computer`, one of this computer's." },
                    "project": { "type": "string", "description": "Or the project's name (its folder's name)." },
                    "computer": { "type": "string", "description": "Where: a paired computer's name, or \"here\" (default: here; for ChatGPT, where it is)." },
                    "assistant": { "type": "string", "enum": ["claude", "chatgpt"], "description": "Who answers in it (default claude)." },
                    "prompt": { "type": "string", "description": "Its first message." },
                    "model": { "type": "string", "description": "A model id or alias of that assistant (default: the one the user set)." },
                    "wait": { "type": "boolean", "description": "Wait for its first answer (default false)." },
                    "timeout_s": { "type": "integer", "minimum": 1, "maximum": ASK_MAX_SECS, "description": "With wait: how long (default 300)." }
                },
                "required": ["prompt"],
                "additionalProperties": false
            }),
            ToolAnnotations {
                read_only_hint: Some(false),
                destructive_hint: Some(false),
                open_world_hint: Some(false),
                ..Default::default()
            },
        ),
        Some(ASK_LIMIT),
        |ctx: ToolCtx, args: Value| async move {
            let prompt = message_arg(&args, "prompt")?;
            let assistant = assistant_arg(&args)?;
            let wait = flag(&args, "wait").unwrap_or(false);
            let timeout = timeout_arg(&args)?;
            let me = target::me(&ctx.state, &ctx.caller).await?;
            talk::start(
                &ctx.state,
                &me,
                talk::StartArgs {
                    folder: text(&args, "folder"),
                    project: text(&args, "project"),
                    computer: text(&args, "computer"),
                    assistant,
                    prompt,
                    model: text(&args, "model"),
                    wait,
                    timeout,
                },
            )
            .await
            .map(ToolOutput::json)
        },
    );

    r.add_with_limit(
        def(
            IMAGE_TOOL,
            "Make a picture with ChatGPT",
            "Have ChatGPT make a picture from a description and save it into this session's \
             folder, on the user's own ChatGPT plan. Describe what it shows, its style, the exact \
             words in it and its shape (square, portrait, landscape). references: pictures in the \
             project to start from or to keep the look of, such as a logo or a screenshot. \
             Answers the file's path, and as madeFrom the words ChatGPT made of yours. A picture \
             takes from ten seconds to a few minutes and uses \
             the plan as much as several answers do: ask for what is needed, and change the \
             description rather than repeat it. The description and the references go to OpenAI: \
             the user approves that unless a permission covers it. Where this computer has no \
             ChatGPT, the one of another of the user's computers makes it; the picture is saved \
             here all the same.",
            json!({
                "type": "object",
                "properties": {
                    "prompt": { "type": "string", "description": "What to draw." },
                    "references": { "type": "array", "items": { "type": "string" }, "maxItems": picture::REFERENCES_MAX, "description": "Pictures to show ChatGPT: files of this project (PNG, JPEG, GIF or WebP, 5 MB each at most)." },
                    "folder": { "type": "string", "description": "Where to save it, inside this session's folder (default pictures)." },
                    "name": { "type": "string", "description": "Its file name without the ending (default: from the description). Never over a file that is there." },
                    "size": { "type": "string", "description": SIZE },
                    "computer": { "type": "string", "description": "Whose ChatGPT makes it, when the user names a computer (default: this one's, else another computer's that has it)." }
                },
                "required": ["prompt"],
                "additionalProperties": false
            }),
            ToolAnnotations {
                read_only_hint: Some(false),
                destructive_hint: Some(false),
                open_world_hint: Some(true),
                ..Default::default()
            },
        ),
        Some(PICTURE_LIMIT),
        |ctx: ToolCtx, args: Value| async move {
            let prompt = message_arg(&args, "prompt")?;
            let references = list_arg(&args, "references", picture::REFERENCES_MAX)?;
            let me = target::me(&ctx.state, &ctx.caller).await?;
            let asked = picture::Args {
                prompt,
                references,
                folder: text(&args, "folder"),
                name: text(&args, "name"),
                size: size_arg(&args)?,
                computer: text(&args, "computer"),
            };
            picture::create(&ctx.state, &me, asked)
                .await
                .map(ToolOutput::json)
        },
    );

    r.add_with_limit(
        def(
            SAVE_TOOL,
            "Save a picture you made",
            "Save a picture you made in this conversation as a file in its folder, where the \
             user and the other sessions find it: until then it is in this conversation only. \
             Answers the file's path. Call it once the picture is there, in the same turn or a \
             later one.",
            json!({
                "type": "object",
                "properties": {
                    "name": { "type": "string", "description": "Its file name (the ending is the picture's own; default: from its description)." },
                    "folder": { "type": "string", "description": "Where, inside this conversation's folder (default pictures; in a team, a folder of your role's)." },
                    "which": { "type": "integer", "minimum": 1, "description": "Which one, when you made several: 1 is the newest (the default), 2 the one before it." },
                    "size": { "type": "string", "description": SIZE },
                    "replace": { "type": "boolean", "description": "Write over the file of that name, for a new version of it. Without it the new one gets a number." }
                },
                "additionalProperties": false
            }),
            ToolAnnotations {
                read_only_hint: Some(false),
                destructive_hint: Some(false),
                open_world_hint: Some(false),
                ..Default::default()
            },
        ),
        Some(TALK_LIMIT),
        |ctx: ToolCtx, args: Value| async move {
            let which = number(&args, "which")?.unwrap_or(1);
            if which == 0 {
                return Err(ToolError::invalid("which counts from 1, the newest."));
            }
            let me = target::me(&ctx.state, &ctx.caller).await?;
            let asked = picture::Save {
                name: text(&args, "name"),
                folder: text(&args, "folder"),
                nth: usize::try_from(which).unwrap_or(usize::MAX),
                replace: flag(&args, "replace").unwrap_or(false),
                size: size_arg(&args)?,
            };
            picture::save(&ctx.state, &me, asked)
                .await
                .map(ToolOutput::json)
        },
    );

    r.add(
        def(
            SHOW_TOOL,
            "Look at a picture file",
            "See a picture file of this conversation's folder, however large it is: you get a \
             smaller copy of it, and hear how large it is itself. Use it instead of view_image, \
             which shows nothing of a large one. To read small print or check a detail, ask for \
             a part of it.",
            json!({
                "type": "object",
                "properties": {
                    "file": { "type": "string", "description": "The PNG, JPEG or WebP file: its path in this conversation's folder." },
                    "part": {
                        "type": "object",
                        "description": "Only this part of it, in its own pixels from its upper left corner.",
                        "properties": {
                            "x": { "type": "integer", "minimum": 0 },
                            "y": { "type": "integer", "minimum": 0 },
                            "width": { "type": "integer", "minimum": 16 },
                            "height": { "type": "integer", "minimum": 16 }
                        },
                        "required": ["x", "y", "width", "height"],
                        "additionalProperties": false
                    }
                },
                "required": ["file"],
                "additionalProperties": false
            }),
            ToolAnnotations {
                read_only_hint: Some(true),
                idempotent_hint: Some(true),
                open_world_hint: Some(false),
                ..Default::default()
            },
        ),
        |ctx: ToolCtx, args: Value| async move {
            let file = text(&args, "file").filter(|f| !f.trim().is_empty());
            let file = file.ok_or_else(|| {
                ToolError::invalid("Name the picture: {\"file\": \"pictures/launch.png\"}.")
            })?;
            let part = match args.get("part").filter(|p| !p.is_null()) {
                None => None,
                Some(p) => Some(serde_json::from_value(p.clone()).map_err(|_| {
                    ToolError::invalid(
                        "part is {\"x\": 0, \"y\": 0, \"width\": 800, \"height\": 600}, in the \
                         picture's own pixels.",
                    )
                })?),
            };
            let me = target::me(&ctx.state, &ctx.caller).await?;
            picture::show(&ctx.state, &me, file, part).await
        },
    );
}
