//! A question asked in the background (`session_ask {wait: false}`): the call
//! answers as soon as the question is delivered, and what the other session
//! answers comes back to the one that asked as a message of its own.
//!
//! * **Kept** in `<app data>/session-asks.json` (0600, atomic, read entry by
//!   entry) from the moment the question is delivered until its answer is taken,
//!   for a day at most, and one more for a session that cannot take it at once:
//!   after a restart what was said since is read where it was asked.
//! * **The same answer** a call that waits gets ([`super::wait`]), looked for
//!   less often.
//! * **Handing it over**: a message like the composer's, once the session that
//!   asked can take one: it runs and no pause holds it — the stopped session of
//!   a team's role and a ChatGPT conversation go on with it. Any other that has
//!   ended is not started for it: it hears the answer when it goes on. It is
//!   handed over when the session took it, not when it waits behind a turn: with
//!   that turn's process it would be gone. Before it is given once more, it is
//!   looked for in what the session was told.
//! * **Who agreed**: what allowed the question allowed its answer, as for a call
//!   that waits — for the assistant that asked: what Claude was told never goes
//!   to ChatGPT because a role changed hands meanwhile, nor the other way, unless
//!   Claude goes on for a ChatGPT whose plan is used up (`chatgpt::fallback`), as
//!   the user has it. The audit has a line for it, never what it says.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::format;
use super::talk::{self, Delivered, Mark};
use super::target::{self, Me, Place, Reach, Target};
use super::wait::{self, Answer, Asked, Pace};
use crate::chatgpt::fallback;
use crate::claude::model::{Assistant, Delivery, NoticeLevel, QueueStatus};
use crate::claude::owned;
use crate::claude::registry::now_ms;
use crate::mcp::ToolError;
use crate::orchestration::delegation::publish_team;
use crate::orchestration::launcher::wake;
use crate::orchestration::runner;
use crate::server::context::{ClientContext, Principal};
use crate::server::error::NO_SUCH_SESSION;
use crate::server::hooks::{self, RELAY_TEXT_MAX};
use crate::server::routes::control::deliver_message;
use crate::state::AppState;

/// The file, in the app data dir.
pub const FILE: &str = "session-asks.json";
/// How long an answer is waited for, and then for the session that asked.
pub const KEEP_MS: i64 = 24 * 60 * 60 * 1000;
/// Questions one session may have open.
pub const MAX_OPEN: usize = 8;
/// How long a role counts as waiting for an answer rather than as stopped
/// without a result ([`Asks::waits`]).
const WAITS_MS: i64 = 60 * 60 * 1000;
/// How soon the session that asked is tried again while it cannot take the
/// answer: ever later, at most every half minute …
const RETRY: Duration = Duration::from_secs(2);
const RETRY_MAX: Duration = Duration::from_secs(30);
/// … or every hour, when it was refused for a reason that does not pass by
/// itself: each try to go on with a role starts its session, and says so when
/// that fails.
const REFUSED_MAX: Duration = Duration::from_secs(60 * 60);
/// The refusals that pass, besides a role's ([`wake::LATER`]): the session
/// has ended, shows a dialog, or is on its way to another account or computer.
const PASSING: [&str; 9] = [
    "no_channel",
    NO_SUCH_SESSION,
    "session_ended",
    "session_waiting",
    "session_not_foreground",
    "session_restarting",
    "switching_account",
    "session_moving",
    "queue_full",
];

/// A question whose answer goes back by itself.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Open {
    /// `ask_` and 12 hex characters ([`Asked::id`]).
    pub id: String,
    /// The session that asked.
    pub asker: String,
    /// The team and the role it asked as: the answer goes to whoever plays that
    /// role then.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub team: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    /// Or the binding of a role this computer runs for another's team.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub binding: Option<String>,
    /// Who asked: ChatGPT (absent: Claude).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub by: Option<Assistant>,
    pub asked_at: i64,
    /// Whom it asked: its name, its computer (`machine`: a paired one's id).
    pub name: String,
    pub computer: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub machine: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub assistant: Option<Assistant>,
    /// The session that has the question: that one, or the copy of it that went
    /// on with it.
    pub session: String,
    /// The Claude session that goes on with it, where ChatGPT's plan was used up.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub claudes: Option<String>,
    /// Where its transcript ended before the question, when that is known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    /// How it went there ([`Asked::relayed`], [`Asked::shows`], [`Asked::ours`],
    /// [`Asked::into`]).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub relayed: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub shows: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub ours: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub into: bool,
    /// The question's beginning, on one line.
    pub question: String,
    /// What came of it, while that waits to be handed over, and since when.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub answer: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub answered_at: Option<i64>,
    /// It was given to the session once, behind a turn: that may have it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub given: bool,
}

impl Open {
    fn place(&self) -> Place {
        match &self.machine {
            Some(id) => Place::Peer {
                id: id.clone(),
                name: self.computer.clone(),
            },
            None => Place::Here,
        }
    }

    /// The session that answers it.
    fn answers(&self) -> &str {
        self.claudes.as_deref().unwrap_or(&self.session)
    }

    /// Whose that session is.
    fn whose(&self) -> Option<Assistant> {
        self.assistant.filter(|_| self.claudes.is_none())
    }

    /// Its time to be handed over is up.
    fn over(&self, now: i64) -> bool {
        now - self.answered_at.unwrap_or(self.asked_at) >= KEEP_MS
    }

    /// The question, as it is known again where it was asked.
    fn asked(&self) -> Asked {
        Asked {
            id: self.id.clone(),
            at: self.asked_at,
            relayed: self.relayed,
            shows: self.shows,
            ours: self.ours,
            into: self.into,
            // (What waited here for a session of another app, or for ChatGPT, went
            // with the last run of Mother Claude.)
            message: None,
            ended: self.ours && self.whose().is_some(),
        }
    }
}

/// The answer of another session that one waits for, as its team's page shows it
/// of a role ([`Asks::awaited`]).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Awaited {
    /// The other session, and its name.
    pub session: String,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub assistant: Option<Assistant>,
    /// The paired computer it is on (its id) and that one's name; absent: the
    /// computer this is said on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub machine: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub computer: Option<String>,
    /// The question's beginning, on one line.
    pub question: String,
    /// When it was asked (epoch ms).
    pub since: i64,
}

impl Awaited {
    fn of(o: &Open) -> Self {
        Self {
            session: o.answers().to_string(),
            name: o.name.clone(),
            assistant: o.whose(),
            machine: o.machine.clone(),
            computer: o.machine.is_some().then(|| o.computer.clone()),
            question: o.question.clone(),
            since: o.asked_at,
        }
    }

    /// As this computer (`own`) says it to the one whose team the role is in: how
    /// long ago (the two clocks may differ), and which computer by its id.
    pub fn to_lead(&self, own: &str, now: i64) -> Value {
        json!({
            "session": self.session,
            "name": self.name,
            "assistant": self.assistant,
            "machine": self.machine.as_deref().unwrap_or(own),
            "computer": self.computer,
            "question": self.question,
            "sinceMs": (now - self.since).max(0),
        })
    }

    /// What another computer said so, as the one whose id is `own` shows it;
    /// `None`: it names no session.
    pub fn from_peer(v: &Value, own: &str, now: i64) -> Option<Self> {
        let text = |key: &str| {
            let text = v.get(key).and_then(Value::as_str)?;
            let text: String = text.chars().filter(|c| !c.is_control()).collect();
            Some(super::approve::clip(&text, 200)).filter(|t| !t.is_empty())
        };
        let long = v.get("sinceMs").and_then(Value::as_i64).unwrap_or(0);
        let assistant = v.get("assistant").cloned().unwrap_or_default();
        Some(Self {
            session: text("session").filter(|s| crate::claude::ids::is_session_id(s))?,
            name: text("name").unwrap_or_default(),
            assistant: serde_json::from_value(assistant).unwrap_or_default(),
            machine: text("machine").filter(|m| m != own),
            computer: text("computer"),
            question: text("question").unwrap_or_default(),
            since: now.saturating_sub(long.max(0)),
        })
    }
}

/// The open questions (`McpState::asks`).
#[derive(Debug, Default)]
pub struct Asks {
    path: Option<PathBuf>,
    open: Mutex<Vec<Open>>,
    /// The ones a call waits for: with that they are over.
    calls: Mutex<Vec<Open>>,
}

/// A call that waits for an answer, until it is dropped ([`waiting`]).
pub(super) struct Waiting {
    state: AppState,
    id: String,
}

impl Drop for Waiting {
    fn drop(&mut self) {
        let mut calls = self.state.mcp.asks().calls();
        let asker = calls.iter().find(|o| o.id == self.id);
        let asker = asker.map(|o| o.asker.clone());
        calls.retain(|o| o.id != self.id);
        drop(calls);
        if let Some(asker) = asker {
            tell_team(&self.state, &asker);
        }
    }
}

/// Session `asker` waits for another answer, or one less: its team's page shows
/// that of a role.
fn tell_team(state: &AppState, asker: &str) {
    let Some((team, _)) = state.teams.role_here(asker) else {
        return;
    };
    let st = state.clone();
    let told = async move { publish_team(&st, &team.id).await };
    if let Ok(here) = tokio::runtime::Handle::try_current() {
        here.spawn(told);
    }
}

impl Asks {
    /// Reads them (`None`: kept in memory only).
    pub fn load(data_dir: Option<&Path>) -> Self {
        #[derive(Default, Deserialize)]
        struct Shape {
            #[serde(default)]
            open: Vec<Value>,
        }
        let path = data_dir.map(|d| d.join(FILE));
        let read = path.as_deref().and_then(crate::persist::read_json::<Shape>);
        let sound = |o: &Open| {
            !o.id.is_empty()
                && crate::claude::ids::is_session_id(&o.asker)
                && crate::claude::ids::is_session_id(&o.session)
        };
        let open = read
            .unwrap_or_default()
            .open
            .into_iter()
            .filter_map(|v| serde_json::from_value::<Open>(v).ok())
            .filter(sound)
            .collect();
        Self {
            path,
            open: Mutex::new(open),
            calls: Mutex::default(),
        }
    }

    fn calls(&self) -> MutexGuard<'_, Vec<Open>> {
        self.calls.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// The answers session `id` waits for, in the background or in a call: the
    /// longest first.
    pub fn awaited(&self, id: &str) -> Vec<Awaited> {
        let its = |o: &&Open| o.asker == id && o.answer.is_none();
        let mut all: Vec<Awaited> = self.lock().iter().filter(its).map(Awaited::of).collect();
        all.extend(self.calls().iter().filter(its).map(Awaited::of));
        all.sort_by_key(|a| a.since);
        all
    }

    fn lock(&self) -> MutexGuard<'_, Vec<Open>> {
        self.open.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn change<R>(&self, f: impl FnOnce(&mut Vec<Open>) -> R) -> R {
        let mut open = self.lock();
        let out = f(&mut open);
        if let Some(path) = &self.path {
            if let Err(e) = crate::persist::write_json_private(path, &json!({ "open": *open })) {
                tracing::warn!(error = %e, "the questions asked in the background were not saved");
            }
        }
        out
    }

    /// Every one, oldest first.
    pub fn all(&self) -> Vec<Open> {
        self.lock().clone()
    }

    /// Keeps one until it is answered.
    pub fn add(&self, o: Open) {
        self.change(|open| open.push(o));
    }

    /// Lets go of one: its answer was handed over, or nobody took it.
    pub fn remove(&self, id: &str) {
        self.change(|open| open.retain(|o| o.id != id));
    }

    /// `o` as it is now.
    fn keep(&self, o: &Open) {
        self.change(|open| {
            if let Some(kept) = open.iter_mut().find(|k| k.id == o.id) {
                *kept = o.clone();
            }
        });
    }

    fn of(&self, asker: &str) -> usize {
        self.lock().iter().filter(|o| o.asker == asker).count()
    }

    /// Whether session `id` waits for an answer it asked for within the last
    /// hour: a role that ended its turn with one open has not stopped without a
    /// result.
    pub fn waits(&self, id: &str, now: i64) -> bool {
        let waits = |o: &Open| o.asker == id && o.answer.is_none() && now - o.asked_at < WAITS_MS;
        self.lock().iter().any(waits)
    }
}

/// Why `me` may not ask in the background, if it may not: said before the
/// question goes out.
pub(super) async fn may(state: &AppState, me: &Me) -> Result<(), ToolError> {
    let no = |why: &str| {
        let why = format!("{why}: ask without wait: false.");
        Err(ToolError::new("not_supported", why))
    };
    if me.api {
        return no("A conversation of the HTTP API takes no message by itself");
    }
    // Such a task is done, with what it says then, once its turn ends.
    if state.machines.work.tasks.of_session(&me.session).is_some() {
        return no("This session does one task, which is over when its turn ends");
    }
    let found = state.find_session(&me.session).await;
    if let Some(s) = found.filter(|s| s.live && !talk::runs_here(state, &s.id)) {
        if !crate::server::hooks::is_interactive(state, &s.id).await {
            return no("This session ends with its turn, and hears nothing after that");
        }
        let reach = target::from_summary(state, &s).await.reach;
        if matches!(reach, Reach::None | Reach::Terminal) {
            return no(
                "Another app runs this session without Mother Claude's plugin, so nothing can \
                 be written to it",
            );
        }
    }
    if state.mcp.asks().of(&me.session) >= MAX_OPEN {
        return Err(ToolError::new(
            "too_many",
            format!(
                "You have {MAX_OPEN} questions open already: wait until an answer comes, or ask \
                 without wait: false."
            ),
        ));
    }
    Ok(())
}

/// What a call that does not wait answers besides who has the question.
pub(super) const NOTE: &str = "The answer comes to you by itself, as a message: go on meanwhile, \
                               or end your turn. There is nothing to look after.";

/// The question `asked` was delivered to `t` for `me` (`d`): its answer goes back
/// once it is there.
pub(super) fn follow(
    state: &AppState,
    me: &Me,
    t: &Target,
    d: Delivered,
    mark: Mark,
    asked: Asked,
    question: &str,
) {
    let open = open_of(state, me, t, &d, mark.tail.as_deref(), &asked, question);
    state.mcp.asks().add(open.clone());
    tell_team(state, &open.asker);
    let (st, t) = (state.clone(), t.clone());
    tokio::spawn(async move {
        let until = deadline(&open);
        let answer = wait::wait(&st, &t, &d, mark, &asked, until, Pace::Background).await;
        go_on(&st, open, answer).await;
    });
}

/// The question `asked` was delivered to `t` for `me` (`d`), whose call waits for
/// the answer: that shows until what this gives back is dropped.
pub(super) fn waiting(
    state: &AppState,
    me: &Me,
    t: &Target,
    d: &Delivered,
    asked: &Asked,
    question: &str,
) -> Waiting {
    let open = open_of(state, me, t, d, None, asked, question);
    let (id, asker) = (open.id.clone(), open.asker.clone());
    state.mcp.asks().calls().push(open);
    tell_team(state, &asker);
    Waiting {
        state: state.clone(),
        id,
    }
}

/// Claude goes on with the question `id`, in `session`: ChatGPT's plan was used up
/// on it. Known after a restart, too.
pub(super) fn passed_on(state: &AppState, id: &str, session: &str) {
    let asks = state.mcp.asks();
    let mut asker = None;
    let mut note = |open: &mut Vec<Open>| {
        for o in open.iter_mut().filter(|o| o.id == id) {
            o.claudes = Some(session.to_string());
            asker = Some(o.asker.clone());
        }
    };
    note(&mut asks.calls());
    if asks.lock().iter().any(|o| o.id == id) {
        asks.change(note);
    }
    if let Some(asker) = asker {
        tell_team(state, &asker);
    }
}

/// A question that is open (`from`: where the transcript of `t` ended before it).
fn open_of(
    state: &AppState,
    me: &Me,
    t: &Target,
    d: &Delivered,
    from: Option<&str>,
    asked: &Asked,
    question: &str,
) -> Open {
    let plays = state.teams.role_here(&me.session);
    let hosted = state.machines.work.roles.of_session(&me.session);
    let claudes = wait::went_to_claude(t, d).then(|| d.session.clone());
    Open {
        id: asked.id.clone(),
        asker: me.session.clone(),
        team: plays.as_ref().map(|(team, _)| team.id.clone()),
        role: plays.map(|(_, role)| role),
        binding: hosted.map(|h| h.record().binding),
        by: me.assistant,
        asked_at: asked.at,
        name: t.name.clone(),
        computer: t.computer.clone(),
        machine: t.place.machine().map(str::to_string),
        assistant: t.assistant,
        session: match claudes.is_some() {
            true => t.id.clone(),
            false => d.session.clone(),
        },
        claudes,
        from: from.filter(|_| d.session == t.id).map(str::to_string),
        relayed: asked.relayed,
        shows: asked.shows,
        ours: asked.ours,
        into: asked.into,
        question: format::beginning(question),
        answer: None,
        answered_at: None,
        given: false,
    }
}

fn deadline(o: &Open) -> Instant {
    let left = (o.asked_at + KEEP_MS - now_ms()).max(0);
    Instant::now() + Duration::from_millis(left as u64)
}

/// What came of it is there: kept, then handed over.
async fn go_on(state: &AppState, mut open: Open, answer: Answer) {
    let kept = state.mcp.asks().all().into_iter().find(|o| o.id == open.id);
    open.claudes = kept.and_then(|o| o.claudes);
    open.answer = Some(said(&open, answer));
    open.answered_at = Some(now_ms());
    state.mcp.asks().keep(&open);
    tell_team(state, &open.asker);
    hand_over(state, open).await;
}

/// The message the session that asked gets.
fn said(open: &Open, a: Answer) -> String {
    let mut body: Vec<String> = Vec::new();
    body.extend(a.text.filter(|t| !t.trim().is_empty()));
    if !a.pictures.is_empty() {
        body.push(format!("Pictures it made: {}", a.pictures.join(", ")));
    }
    body.extend(a.note.map(|n| format!("(Mother Claude: {n})")));
    let ago = now_ms() - open.asked_at;
    let head = format::answered(
        &open.name,
        open.assistant,
        &open.computer,
        ago,
        &open.question,
        &open.id,
    );
    format!("{head}\n\n{}", body.join("\n\n"))
}

/// An answer (`text`, [`said`]) for a session that takes short messages only, as
/// one another app runs: its end, and where all of it is.
pub(super) fn shortened(open: &Open, text: &str) -> String {
    let (head, body) = text.split_once("\n\n").unwrap_or(("", text));
    let why = format!(
        "(This is its end: a message to this session cannot be longer. session_read with {} \
         shows all of it.)",
        open.answers()
    );
    let room = RELAY_TEXT_MAX.saturating_sub(head.len() + why.len() + 8);
    let mut from = body.len().saturating_sub(room);
    while !body.is_char_boundary(from) {
        from += 1;
    }
    format!("{head}\n\n{why}\n\n…{}", &body[from..])
}

/// The session the answer goes to now: the one that asked, or whoever plays its
/// role since; for a conversation of ChatGPT's that Claude has meanwhile, Claude's.
fn heir(state: &AppState, open: &Open) -> String {
    let here = || {
        let team = state.teams.get(open.team.as_deref()?)?;
        team.slot(open.role.as_deref()?).session_id
    };
    let hosted = || {
        let role = state.machines.work.roles.get(open.binding.as_deref()?)?;
        role.record().session
    };
    let its = here().or_else(hosted).unwrap_or_else(|| open.asker.clone());
    fallback::claudes(state, &its).unwrap_or(its)
}

/// Whether session `id` may hear what `open` brings: one of the assistant that
/// asked, or that goes on for it, which no pause holds (a message would end it).
pub(super) async fn may_hear(state: &AppState, open: &Open, id: &str) -> bool {
    let chatgpt = state.chatgpt.threads.has(id);
    let goes_on = || fallback::claudes(state, &open.asker).as_deref() == Some(id);
    let its = chatgpt == open.by.is_some() || goes_on();
    if !its || runner::paused(state, id).is_some() {
        return false;
    }
    let listed = state.find_session(id).await;
    listed.is_none_or(|s| s.paused.is_none())
}

/// Whether session `id` runs without permission prompts, or goes on so as the
/// role it plays.
async fn unprompted(state: &AppState, id: &str) -> bool {
    let unasked = |mode: Option<&str>| owned::is_dangerous_mode(mode);
    let listed = state.find_session(id).await;
    let listed = listed.and_then(|s| s.permission_mode);
    let plays = || {
        let (team, role) = state.teams.role_here(id)?;
        Some(unasked(Some(team.role(&role)?.mode())))
    };
    runner::unprompted(state, id).await || unasked(listed.as_deref()) || plays() == Some(true)
}

/// What became of a message that waited behind a session's turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fate {
    Taken,
    /// Somebody took it back, or it may not go in any more.
    TakenBack,
    /// Gone with the session's process, or nothing picked it up.
    Lost,
}

/// What becomes of message `message`, which waits behind a turn of session `id`.
async fn fate_of(state: &AppState, id: &str, message: &str) -> Fate {
    loop {
        tokio::time::sleep(RETRY).await;
        let own = owned::queued(state, id);
        let own = own.into_iter().chain(state.chatgpt.threads.queued(id));
        if own.into_iter().any(|m| m.id == message) {
            continue;
        }
        match hooks::relay_status(state, id, message) {
            Some(QueueStatus::Queued) => continue,
            Some(QueueStatus::Failed) => return Fate::Lost,
            Some(QueueStatus::Cancelled) => return Fate::TakenBack,
            Some(QueueStatus::Delivered) => return Fate::Taken,
            None => {}
        }
        // One of its own let go of it: into a turn, back, or with its process.
        return match state.mcp.turns().why_gone(id, message) {
            Some(super::Gone::TakenBack) => Fate::TakenBack,
            // (The pause gives it to the session.)
            Some(super::Gone::Held) => Fate::Taken,
            None if runner::is_up(state, id) => Fate::Taken,
            None => Fate::Lost,
        };
    }
}

/// Gives what came of it to the session that asked, as soon as it can take it.
async fn hand_over(state: &AppState, mut open: Open) {
    let mut text = open.answer.clone().unwrap_or_default();
    let mut pause = RETRY;
    let mut next = Instant::now();
    loop {
        let to = heir(state, &open);
        // (One that is down would have to be started for it.)
        if runner::is_up(state, &to) || Instant::now() >= next {
            let mut most = RETRY_MAX;
            if may_hear(state, &open, &to).await {
                if open.given && wait::has_heard(state, &to, &open.id).await {
                    return done(state, &open, &to, &text);
                }
                // What allowed the question allowed its answer, as for a call that
                // waits: also in a session without permission prompts.
                let mut ctx = ClientContext::unknown();
                let free = unprompted(state, &to).await;
                ctx.principal = match free {
                    true => Principal::Desktop,
                    false => Principal::Mcp,
                };
                match deliver_message(state, &ctx, &to, &text).await {
                    Ok(r) => {
                        let has_it = r.session.as_deref().unwrap_or(&to);
                        if r.delivery != Delivery::Queued {
                            return done(state, &open, has_it, &text);
                        }
                        open.given = true;
                        state.mcp.asks().keep(&open);
                        match fate_of(state, has_it, &r.message_id).await {
                            Fate::Taken => return done(state, &open, has_it, &text),
                            // By its user, unless it was sent for a session that asks
                            // for approvals, which this one stopped doing.
                            Fate::TakenBack if free || !unprompted(state, has_it).await => {
                                return done(state, &open, has_it, &text);
                            }
                            Fate::TakenBack | Fate::Lost => {}
                        }
                    }
                    Err(e) if e.code == "message_too_long" && text.len() > RELAY_TEXT_MAX => {
                        text = shortened(&open, &text);
                        continue;
                    }
                    Err(e) => {
                        tracing::debug!(session = %to, code = %e.code, "an answer waits");
                        let code = e.code.as_str();
                        if !PASSING.contains(&code) && !wake::LATER.contains(&code) {
                            most = REFUSED_MAX;
                        }
                    }
                }
            }
            pause = (pause * 2).min(most);
            next = Instant::now() + pause;
        }
        if open.over(now_ms()) {
            state.mcp.asks().remove(&open.id);
            return crate::server::ws::publish_notice(
                state,
                NoticeLevel::Info,
                format!(
                    "This session asked “{}” something and could not be told for a day what came \
                     of it: look there.",
                    super::approve::clip(&open.name, 60)
                ),
                Some(&to),
            );
        }
        tokio::time::sleep(pause.min(RETRY_MAX)).await;
    }
}

/// Session `to` has what came of it.
fn done(state: &AppState, open: &Open, to: &str, text: &str) {
    state.mcp.asks().remove(&open.id);
    audit(state, open, to, text);
}

fn audit(state: &AppState, open: &Open, to: &str, text: &str) {
    // (Who says it is the session that answered.)
    let from = Me {
        session: open.answers().to_string(),
        assistant: open.whose(),
        ..Default::default()
    };
    let waited = json!({ "waitedMs": now_ms() - open.asked_at });
    let machine = open.machine.as_deref();
    super::approve::audit(
        state,
        "session.answer",
        &from,
        Some(to),
        machine,
        Some(text),
        waited,
    );
}

/// At the app's start: the questions that were open go on, once it knows its
/// sessions.
pub fn start(state: &AppState) {
    // (Only those: one that is asked meanwhile is followed already.)
    let (st, open) = (state.clone(), state.mcp.asks().all());
    tokio::spawn(async move {
        st.sessions_read().await;
        resume(&st, open);
    });
}

/// Each `open` question goes on from where it stood: its answer is looked for in
/// what was said since, or handed over.
pub fn resume(state: &AppState, open: Vec<Open>) {
    for open in open {
        let st = state.clone();
        tokio::spawn(async move {
            if open.answer.is_some() {
                return hand_over(&st, open).await;
            }
            let t = Target {
                place: open.place(),
                id: open.session.clone(),
                assistant: open.assistant,
                ..Default::default()
            };
            let (on, from, asked) = (open.claudes.as_deref(), open.from.clone(), open.asked());
            let answer = wait::wait_again(&st, &t, on, from, &asked, deadline(&open)).await;
            go_on(&st, open, answer).await;
        });
    }
}
