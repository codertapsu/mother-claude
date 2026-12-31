//! Waiting for what another session answers: for a call that stays
//! (`session_ask`, `session_start {wait}`), or for nobody, as the answer goes
//! back by itself ([`super::later`]).
//!
//! * **A session Mother Claude runs here** says how its turns end
//!   ([`super::Turns`]): the one that took the question answers it.
//! * **Any other** is looked at again and again: how it stands, and what it
//!   wrote. The question itself is looked for in that, and what follows it, up
//!   to the next message that began a turn, is its answer
//!   ([`format::reply_to`]) — also when much was said since, as after a restart.
//! * **Nothing is concluded** while the computer it runs on cannot be reached.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::format::{self, Ending, Reply};
use super::talk::{after, page, runs_here, status_of, Delivered, Mark, Status};
use super::target::{Place, Reach, Target};
use super::{approve, later, Gone, PassedOn};
use crate::chatgpt::elsewhere;
use crate::claude::model::{QueueStatus, UiEvent, UiKind};
use crate::claude::registry::now_ms;
use crate::claude::{uievents, usage_guard};
use crate::machines::protocol;
use crate::mcp::ToolError;
use crate::orchestration::runner;
use crate::server::hooks;
use crate::state::AppState;

/// How long a session may be down before one that was asked in the background
/// counts as stopped: one that goes on with the question comes up first. And how
/// long after a pause its resume may still come.
const DOWN_FOR: Duration = Duration::from_secs(120);
/// How long a turn may be broken off before that counts as its end, when nobody
/// waits: a pause may have done it, which says so once it stopped every session
/// it is for.
const BROKEN_FOR: Duration = Duration::from_secs(60);
/// How long a session rests after a step of its work before its turn counts as
/// over: how it stands is told a little late.
const RESTS_FOR: Duration = Duration::from_secs(20);
/// All of these for a call that waits.
const CALL_FOR: Duration = Duration::from_secs(3);
/// How soon a session that has said its last words is looked at once more, for
/// what it was about to write.
const AGAIN: Duration = Duration::from_secs(1);
/// How long after it was asked a question that went through hooks may still
/// show in the session: they keep one half an hour.
const RELAY_SHOWS_MS: i64 = hooks::RELAY_TTL_MS + 5 * 60_000;
/// Pages of what was said that are looked through for a question, back from
/// the end: just asked, and later.
const LOOK_BACK: (usize, usize) = (1, 20);
/// Events kept while the question is not among them.
const HEARD_MAX: usize = 4_000;

/// Who waits for an answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Pace {
    /// A call.
    Call,
    /// Nobody: it goes back by itself ([`super::later`]), however long it takes.
    Background,
}

impl Pace {
    /// How often a session here is looked at for it.
    fn here(self) -> Duration {
        match self {
            Pace::Call => Duration::from_millis(500),
            Pace::Background => Duration::from_secs(2),
        }
    }

    /// And one on a paired computer.
    fn there(self) -> Duration {
        match self {
            Pace::Call => Duration::from_secs(3),
            Pace::Background => Duration::from_secs(12),
        }
    }

    /// How long something stands before it counts, `long` when nobody waits.
    fn patience(self, long: Duration) -> Duration {
        match self {
            Pace::Call => CALL_FOR,
            Pace::Background => long,
        }
    }
}

/// A question, as it is known again among what was said in a session.
#[derive(Clone, Debug, Default)]
pub(super) struct Asked {
    /// `ask_` and 12 hex characters, in its first line ([`format::marked`]).
    pub id: String,
    /// When (ms).
    pub at: i64,
    /// It goes through the hooks of a session another app runs, which takes it
    /// at its next step, when one comes.
    pub relayed: bool,
    /// Its id among the messages that wait for that session, here.
    pub message: Option<String>,
    /// It shows in the session once that took it. Not for sure: typed into a
    /// terminal, or on another computer whose older Mother Claude leaves out what
    /// was taken in the middle of a turn.
    pub shows: bool,
    /// It was given to a process Mother Claude runs here: with that it is gone,
    /// unless the session had read it.
    pub ours: bool,
    /// It came while the session was at work on something else.
    pub into: bool,
    /// That process is gone.
    pub ended: bool,
}

impl Asked {
    /// A question that is about to be asked.
    pub(super) fn new() -> Self {
        let hex = uuid::Uuid::new_v4().simple().to_string();
        Self {
            id: format!("ask_{}", &hex[..12]),
            at: now_ms(),
            ..Default::default()
        }
    }

    /// It went to `t` as `d`.
    pub(super) fn went(self, state: &AppState, t: &Target, d: &Delivered) -> Self {
        // (One that waits for a session Mother Claude does not run waits for its
        // hooks, whatever else reaches it.)
        let waits = d.delivery == "queued" && t.reach != Reach::Owned;
        let relayed = t.reach == Reach::Hooks || waits;
        let typed = matches!(t.reach, Reach::Tmux | Reach::Terminal);
        let told = |machine: &str| {
            state.machines.store_read(|f| {
                let lists = |c: &String| c == protocol::TURN_MESSAGES;
                f.peer(machine)
                    .is_some_and(|p| p.capabilities.iter().any(lists))
            })
        };
        Self {
            relayed,
            message: d.message.clone(),
            shows: relayed || (!typed && t.place.machine().is_none_or(told)),
            ours: t.place.is_here() && runs_here(state, &d.session),
            into: t.busy() || d.delivery == "queued",
            ..self
        }
    }

    pub(super) fn is(&self, e: &UiEvent) -> bool {
        matches!(e.kind, UiKind::Prompt | UiKind::Relayed)
            && e.agent_id.is_none()
            && e.text.as_deref().is_some_and(|t| t.contains(&self.id))
    }

    /// Why it will not show in the session any more, as seen from here now
    /// (`ended`: its process went, and no pause gives it the question later).
    fn lost(&self, state: &AppState, place: &Place, id: &str, ended: bool) -> Option<&'static str> {
        if ended {
            return Some(STOPPED);
        }
        if !self.relayed {
            return None;
        }
        let message = self.message.as_deref().filter(|_| place.is_here());
        match message.and_then(|m| hooks::relay_status(state, id, m)) {
            Some(QueueStatus::Cancelled) => return Some(unread(Gone::TakenBack)),
            Some(QueueStatus::Failed) => return Some(NEVER_CAME),
            _ => {}
        }
        (now_ms() - self.at >= RELAY_SHOWS_MS).then_some(NEVER_CAME)
    }
}

/// How the waiting ended.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum End {
    /// Its turn did.
    Turn,
    /// Its turn did, with an error: a pause may have cut it off.
    Failed,
    /// It stopped first.
    Stopped,
    /// Without either: nobody takes the question, or the time is up.
    #[default]
    Without,
}

/// What came of waiting.
#[derive(Debug, Default)]
pub(super) struct Answer {
    end: End,
    pub text: Option<String>,
    /// Pictures it made: their files on this computer.
    pub pictures: Vec<String>,
    status: Option<Status>,
    pub note: Option<String>,
    /// Claude goes on with the question for ChatGPT: the answer comes there.
    went_on: Option<PassedOn>,
}

impl Answer {
    pub(super) fn json(self, waited: Duration) -> Value {
        let (status, waiting_for) = match &self.status {
            Some(s) => (Some(s.status.clone()), s.waiting_for.clone()),
            None => (None, None),
        };
        approve::strip_nulls(json!({
            "finished": matches!(self.end, End::Turn | End::Failed),
            "answer": self.text,
            "pictures": Some(self.pictures).filter(|p| !p.is_empty()),
            "status": status,
            "waitingFor": waiting_for,
            "waitedSeconds": waited.as_secs(),
            "note": self.note,
        }))
    }

    /// None, and why.
    fn none(end: End, status: Option<Status>, why: &str) -> Self {
        Self {
            end,
            status,
            note: Some(why.into()),
            ..Default::default()
        }
    }
}

// What a session that asked hears besides an answer, or instead of one.
const STOPPED: &str = "It stopped before it answered.";
const CUT: &str = "It stopped before it finished its answer.";
const BROKEN: &str = "Its turn was interrupted or failed before it answered.";
const SILENT: &str = "It finished its turn without writing an answer.";
const NO_WORDS: &str =
    "It ended its turn with a step of its work, not with words: this may not be \
                        all of its answer.";
const OTHERS: &str = "It had other things to do or to answer in the same turn, so part of this \
                      may be about those.";
const NEVER_CAME: &str = "Your question did not reach it: it ran no tool and ended no turn in the \
                          half hour a message waits for a session of another app. session_read \
                          shows what it said meanwhile.";
const OUT_OF_SIGHT: &str = "So much was said there since that Mother Claude does not find its \
                            answer: look for it with session_read.";

/// Instead of an answer, when no turn takes the question.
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
    pace: Pace,
) -> Answer {
    let status = || status_of(state, &Place::Here, id);
    loop {
        if let Some(why) = message.and_then(|m| state.mcp.turns().why_gone(id, m)) {
            return Answer::none(End::Without, status().await, unread(why));
        }
        if let Some(end) = state.mcp.turns().after(id, base, message) {
            if end.went_on.is_some() {
                return Answer {
                    end: End::Without,
                    went_on: end.went_on,
                    ..Default::default()
                };
            }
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
                _ => (None, silent.then(|| SILENT.to_string())),
            };
            return Answer {
                end: if end.is_error { End::Failed } else { End::Turn },
                text,
                pictures: end.pictures,
                status: status().await,
                note,
                went_on: None,
            };
        }
        if !runs_here(state, id) {
            return Answer::none(End::Stopped, status().await, STOPPED);
        }
        if Instant::now() >= deadline {
            return timed_out(state, &Place::Here, id, None, pace).await;
        }
        tokio::time::sleep(pace.here()).await;
    }
}

/// Whether a pause cut off the turn that just failed in session `id`, which was
/// asked at `asked_at`: one near a limit says so only once it stopped every
/// session, and one may be over again by now.
async fn pause_cut_it(state: &AppState, id: &str, asked_at: i64) -> bool {
    let from = asked_at - BROKEN_FOR.as_millis() as i64;
    let until = Instant::now() + BROKEN_FOR;
    loop {
        if runner::paused(state, id).is_some() || usage_guard::paused_since(state, id, from) {
            return true;
        }
        if Instant::now() >= until {
            return false;
        }
        tokio::time::sleep(AGAIN).await;
    }
}

async fn timed_out(
    state: &AppState,
    place: &Place,
    id: &str,
    partial: Option<String>,
    pace: Pace,
) -> Answer {
    let status = status_of(state, place, id).await;
    let doing = match &status {
        Some(s) if s.status == "waiting" => format!(
            "It is waiting for its user{}.",
            s.waiting_for
                .as_deref()
                .map(|w| format!(" ({w})"))
                .unwrap_or_default()
        ),
        Some(s) if s.paused => "It is paused.".to_string(),
        Some(s) if s.busy => "It is still working.".to_string(),
        _ => "It has not answered yet.".to_string(),
    };
    let then = match pace {
        Pace::Call => {
            "session_read shows its answer later; session_ask can wait longer, or with wait: \
             false have the answer come to you by itself."
        }
        Pace::Background => {
            "Mother Claude waits no longer for its answer: session_read shows it once it is there."
        }
    };
    Answer {
        text: partial,
        status,
        note: Some(format!("{doing} {then}")),
        ..Default::default()
    }
}

/// What was said in a session since it was asked, read on as it grows.
struct Heard {
    /// Where to read on (`None`: nothing is read yet).
    cursor: Option<String>,
    events: Vec<UiEvent>,
    /// They begin where the session stood as it was asked, else somewhere
    /// before its end.
    whole: bool,
    /// More was said since than is looked through, and the question is not in
    /// what is.
    out_of_sight: bool,
}

impl Heard {
    fn from(cursor: Option<String>) -> Self {
        Self {
            whole: cursor.is_some(),
            cursor,
            events: Vec::new(),
            out_of_sight: false,
        }
    }

    /// Whether it could be read.
    async fn read_on(&mut self, state: &AppState, place: &Place, id: &str, asked: &Asked) -> bool {
        if let Some(from) = self.cursor.clone() {
            match after(state, place, id, &from).await {
                Ok(p) if !p.reset => {
                    self.cursor = Some(p.tail);
                    self.events.extend(p.events);
                    self.let_go(asked);
                    return true;
                }
                Ok(_) => {}
                Err(_) => return false,
            }
        }
        // Nothing read yet, or more than one read holds.
        let pages = match now_ms() - asked.at < 60_000 {
            true => LOOK_BACK.0,
            false => LOOK_BACK.1,
        };
        let looked = back_to(state, place, id, pages, |e| asked.is(e)).await;
        let Ok((events, tail, all)) = looked else {
            return false;
        };
        let found = events.iter().any(|e| asked.is(e));
        self.out_of_sight = self.cursor.is_some() && !found && !all;
        self.cursor = Some(tail);
        self.events = events;
        self.whole = false;
        self.let_go(asked);
        true
    }

    /// Keeps what may belong to the answer.
    fn let_go(&mut self, asked: &Asked) {
        if let Some(at) = self.events.iter().position(|e| asked.is(e)) {
            self.events.drain(..at);
        } else if asked.relayed {
            self.events.clear();
        } else if self.events.len() > HEARD_MAX {
            let extra = self.events.len() - HEARD_MAX;
            self.events.drain(..extra);
        }
    }
}

/// What was said in session `id`, back from its end to what `is_it` knows or as
/// far as `pages` go; where it ended, and whether that is all of it.
async fn back_to(
    state: &AppState,
    place: &Place,
    id: &str,
    pages: usize,
    is_it: impl Fn(&UiEvent) -> bool,
) -> Result<(Vec<UiEvent>, String, bool), ToolError> {
    let last = page(state, place, id, None, uievents::PAGE_MAX).await?;
    let (mut events, mut before) = (last.events, last.before);
    for _ in 1..pages {
        let Some(b) = before.clone() else { break };
        if events.iter().any(&is_it) {
            break;
        }
        let older = page(state, place, id, Some(&b), uievents::PAGE_MAX).await?;
        before = older.before;
        events.splice(0..0, older.events);
    }
    Ok((events, last.tail, before.is_none()))
}

/// Whether session `id` here heard the answer to question `asked` already: its
/// first line ([`format::answered`]) stands among what it was told.
pub(super) async fn has_heard(state: &AppState, id: &str, asked: &str) -> bool {
    let answer = |e: &UiEvent| {
        let says = |t: &str| t.contains("[Answer from the ") && t.contains(asked);
        matches!(e.kind, UiKind::Prompt | UiKind::Relayed) && e.text.as_deref().is_some_and(says)
    };
    let looked = back_to(state, &Place::Here, id, LOOK_BACK.1, answer).await;
    looked.is_ok_and(|(events, _, _)| events.iter().any(answer))
}

/// Since when something stands as it does.
#[derive(Debug)]
struct Since<T>(Option<(T, Instant)>);

impl<T: PartialEq> Since<T> {
    /// How long it has stood as it does, `is` at `now` (`None`: it does not).
    fn of(&mut self, now: Instant, is: Option<T>) -> Duration {
        if self.0.as_ref().map(|(was, _)| was) != is.as_ref() {
            self.0 = is.map(|is| (is, now));
        }
        let at = self.0.as_ref().map(|(_, at)| *at);
        at.map(|at| now.duration_since(at)).unwrap_or_default()
    }
}

/// How a session stands at a look.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stands {
    /// Nobody can say.
    Unknown,
    Busy,
    Paused,
    /// For its user.
    Waiting,
    /// Its process is gone.
    Down,
    Rests,
}

impl Stands {
    fn of(status: Option<&Status>) -> Self {
        match status {
            None => Self::Unknown,
            Some(s) if s.busy => Self::Busy,
            Some(s) if s.paused => Self::Paused,
            Some(s) if s.status == "waiting" => Self::Waiting,
            Some(s) if !s.live => Self::Down,
            Some(_) => Self::Rests,
        }
    }
}

/// How the answer to a question stands, as one look after the other at the
/// session tells it.
///
/// * **Its last words** end it: at once when they are known to be the last ones,
///   else once the session rests after them or goes on with something else.
/// * **Broken off**, it may only be paused: nothing is over while a pause lasts,
///   nor right after it, and what the resume goes on with belongs to it.
/// * **With a step of its work** as the last thing it is over once the session
///   rests for a while; what it said may not be all.
/// * **Nothing said** since a message came to it is no end: how the session
///   stands is told a little late.
/// * **What nobody can say** (the computer is off) is not over either.
#[derive(Debug)]
struct Watch {
    pace: Pace,
    /// With how many messages the session was seen at work on it.
    worked: Option<usize>,
    /// When a pause held the session last, or nobody could say so.
    held: Option<Instant>,
    down: Since<()>,
    broken: Since<usize>,
    quiet: Since<(Stands, Ending, usize)>,
    lost: Since<()>,
}

/// What a look says of the answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Seen {
    /// Nothing yet (`nearly`: what was said may be all of it).
    Wait { nearly: bool },
    /// It is over (`cut`: before its end).
    Over { cut: bool },
    /// The question went with the session's process.
    Lost,
    /// The session stopped, and never had the question.
    Down,
}

impl Watch {
    fn new(pace: Pace) -> Self {
        Self {
            pace,
            worked: None,
            held: None,
            down: Since(None),
            broken: Since(None),
            quiet: Since(None),
            lost: Since(None),
        }
    }

    /// A look at `now`: how the session stands (`None`: nobody can say), what it
    /// said to the question (`None`: that does not show) and whether that could be
    /// `read` now; `gone`: the process that had the question is.
    fn look(
        &mut self,
        now: Instant,
        status: Option<&Status>,
        reply: Option<&Reply>,
        read: bool,
        gone: bool,
    ) -> Seen {
        let nothing = Reply::default();
        let there = reply.is_some();
        let reply = reply.unwrap_or(&nothing);
        let stands = Stands::of(status);
        let known = stands != Stands::Unknown;
        let down = stands == Stands::Down;
        let rests = down || stands == Stands::Rests;
        let whole = reply.ending == Ending::Whole;

        let paused = status.is_some_and(|s| s.paused);
        if paused || !known {
            self.held = Some(now);
        }
        let pace = self.pace;
        let long = |stood: Duration, for_: Duration| stood >= pace.patience(for_);
        let may_resume = self.held.is_some_and(|at| !long(now - at, DOWN_FOR));
        if there && stands == Stands::Busy {
            self.worked = Some(reply.messages);
        }
        // (With its process went the turn that had not begun to answer.)
        let silent = reply.ending == Ending::Nothing;
        let told = !silent || gone || self.worked == Some(reply.messages);
        let down_for = self.down.of(now, (down && !there).then_some(()));
        let broke = known && reply.ending == Ending::Broken;
        let broken_for = self.broken.of(now, broke.then_some(reply.messages));
        // (Since it stands so and said nothing more: one that comes up again, or
        // whose user answered it, is about to go on.)
        let quiet = there.then(|| (stands, reply.ending, reply.len()));
        let quiet_for = self.quiet.of(now, quiet);
        let lost = known && gone && !there && !paused;
        let lost_for = self.lost.of(now, lost.then_some(()));

        let over = match reply.ending {
            Ending::Whole if reply.over || reply.ended => true,
            Ending::Whole if rests => pace == Pace::Call || quiet_for >= AGAIN,
            Ending::Whole => stands == Stands::Paused && long(quiet_for, RESTS_FOR),
            Ending::Broken => (reply.over || rests) && !may_resume && long(broken_for, BROKEN_FOR),
            _ if down => !may_resume && long(quiet_for, DOWN_FOR),
            _ => told && rests && !may_resume && long(quiet_for, RESTS_FOR),
        };
        if there && over && (read || down || reply.over || reply.ended) {
            let broke_off = (down && !whole) || (gone && silent);
            return Seen::Over {
                cut: reply.ending == Ending::Broken || broke_off,
            };
        }
        if lost_for >= DOWN_FOR {
            return Seen::Lost;
        }
        if down_for >= DOWN_FOR && pace == Pace::Background {
            return Seen::Down;
        }
        Seen::Wait {
            nearly: there && whole && rests,
        }
    }
}

/// Any other session: how it stands and what it said (from where it stood as it
/// was asked, when that is known), until its turn on the question ended
/// ([`Watch`]), or `deadline`.
async fn wait_transcript(
    state: &AppState,
    place: &Place,
    id: &str,
    from: Option<String>,
    asked: &Asked,
    deadline: Instant,
    pace: Pace,
) -> Answer {
    let poll = match place.is_here() {
        true => pace.here() * 2,
        false => pace.there(),
    };
    let mut heard = Heard::from(from);
    let mut watch = Watch::new(pace);
    let mut gone = asked.ended;
    loop {
        // (How it stands comes first: what it said until then is there to read.)
        gone |= asked.ours && !runs_here(state, id) && !runner::left_over(state, id);
        let status = status_of(state, place, id).await;
        let read = heard.read_on(state, place, id, asked).await;
        let found = format::reply_to(&heard.events, |e| asked.is(e));
        // Where the question may not show, the turn it was asked in answers it.
        let unseen = || (!asked.shows && heard.whole).then(|| format::reply_from(&heard.events, 0));
        let found = found.or_else(unseen);
        let seen = watch.look(Instant::now(), status.as_ref(), found.as_ref(), read, gone);
        let there = found.is_some();
        let reply = found.unwrap_or_default();
        if let Seen::Over { cut } = seen {
            return said_by(state, place, id, asked, &heard.events, &reply, cut, status).await;
        }
        // (Only what was seen now says that it will not come any more.)
        if read && status.is_some() && !there {
            let why = asked.lost(state, place, id, seen == Seen::Lost);
            if let Some(why) = why {
                return Answer::none(End::Without, status, why);
            }
        }
        if heard.out_of_sight && !there {
            return Answer::none(End::Without, status, OUT_OF_SIGHT);
        }
        if seen == Seen::Down {
            return Answer::none(End::Stopped, status, STOPPED);
        }
        if Instant::now() >= deadline {
            return timed_out(state, place, id, reply.words(&heard.events), pace).await;
        }
        let nearly = seen == Seen::Wait { nearly: true };
        tokio::time::sleep(if nearly { AGAIN.min(poll) } else { poll }).await;
    }
}

/// The answer that `reply` found among `events` (`cut`: before its end), with what
/// is to be said of it.
#[allow(clippy::too_many_arguments)]
async fn said_by(
    state: &AppState,
    place: &Place,
    id: &str,
    asked: &Asked,
    events: &[UiEvent],
    reply: &Reply,
    cut: bool,
    status: Option<Status>,
) -> Answer {
    let text = reply.words(events);
    let made = reply.pictures(events);
    let pictures = match place.machine() {
        Some(m) if !made.is_empty() => elsewhere::bring(state, m, id, &made).await,
        _ => Vec::new(),
    };
    let how = match (&text, reply.ending) {
        (Some(_), _) if cut => CUT,
        (None, Ending::Broken) => BROKEN,
        (None, _) if cut => STOPPED,
        (Some(_), Ending::AtWork | Ending::Nothing) => NO_WORDS,
        (None, _) if made.is_empty() => SILENT,
        _ => "",
    };
    let others = (reply.others || asked.into) && text.is_some();
    let there = match made.len() - pictures.len() {
        0 => String::new(),
        n => {
            let what = match n {
                1 => "picture that is",
                _ => "pictures that are",
            };
            let on = place.name(state);
            format!("It made {n} {what} only in its conversation on {on}.")
        }
    };
    let notes = [how, if others { OTHERS } else { "" }, &there];
    let note = notes.into_iter().filter(|n| !n.is_empty());
    let note = note.collect::<Vec<_>>().join(" ");
    Answer {
        end: if cut { End::Stopped } else { End::Turn },
        text,
        pictures,
        status,
        note: Some(note).filter(|n| !n.is_empty()),
        went_on: None,
    }
}

/// The last words of a turn answer the question that began it. In one that was at
/// work on something else as the question came, or took other messages after it,
/// they may be about that: everything session `id` here said since the question
/// goes back then, as its conversation has it.
async fn said_since(
    state: &AppState,
    id: &str,
    from: Option<String>,
    asked: &Asked,
    answer: &mut Answer,
) {
    let mut heard = Heard::from(from);
    let last = answer.text.clone().unwrap_or_default();
    let mut said = String::new();
    // (Its last words are written down a moment after the turn is over.)
    for look in 0..4 {
        if look > 0 {
            tokio::time::sleep(AGAIN / 2).await;
        }
        let read = heard.read_on(state, &Place::Here, id, asked).await;
        let reply = format::reply_to(&heard.events, |e| asked.is(e)).filter(|_| read);
        let others = asked.into || reply.as_ref().is_some_and(|r| r.others);
        if !others {
            return;
        }
        let words = reply.and_then(|r| r.words(&heard.events));
        said = words.unwrap_or_default();
        if !said.is_empty() && said.contains(last.trim()) {
            break;
        }
    }
    if !said.contains(last.trim()) {
        said = format!("{said}\n\n{last}");
    }
    if !said.trim().is_empty() {
        answer.text = Some(format::keep_ends(said.trim(), format::ANSWER_MAX));
        answer.note = Some(OTHERS.into());
    }
}

/// `answer`, with whose it is: Claude's, in `session`, for a conversation of
/// ChatGPT's.
fn as_claudes(mut answer: Answer, session: &str) -> Answer {
    let who = format!("ChatGPT's plan is used up: Claude went on with it, in session {session}.");
    answer.note = Some(match answer.note.take() {
        Some(note) => format!("{who} {note}"),
        None => who,
    });
    answer
}

/// The answer to what was asked in `t`, a conversation of ChatGPT's whose plan was
/// used up on it: Claude goes on with it in `on`.
async fn claudes(
    state: &AppState,
    t: &Target,
    on: PassedOn,
    asked: &Asked,
    deadline: Instant,
    pace: Pace,
) -> Answer {
    later::passed_on(state, &asked.id, &on.session);
    if on.message.is_empty() {
        // (Which of its turns took it is not known: the question says so.)
        return answer_there(state, t, &on.session, asked, deadline, pace).await;
    }
    let its = Target {
        id: on.session.clone(),
        assistant: None,
        named: Some(t.id.clone()),
        ..t.clone()
    };
    let d = Delivered {
        delivery: "started",
        session: on.session,
        forked: false,
        went_in: Some((on.after, on.message)),
        message: None,
    };
    let mark = Mark {
        turns: on.after,
        tail: None,
    };
    Box::pin(wait(state, &its, &d, mark, asked, deadline, pace)).await
}

/// … as it is written in `session`, the one that has it.
async fn answer_there(
    state: &AppState,
    t: &Target,
    session: &str,
    asked: &Asked,
    deadline: Instant,
    pace: Pace,
) -> Answer {
    let answer = wait_transcript(state, &t.place, session, None, asked, deadline, pace).await;
    as_claudes(answer, session)
}

/// Waits for the turn `d` started in `t` (or the conversation it continued
/// into) to end.
pub(super) async fn wait(
    state: &AppState,
    t: &Target,
    d: &Delivered,
    mark: Mark,
    asked: &Asked,
    deadline: Instant,
    pace: Pace,
) -> Answer {
    let answer = wait_for(state, t, d, mark, asked, deadline, pace).await;
    match t.named.is_some() || went_to_claude(t, d) {
        true => as_claudes(answer, &d.session),
        false => answer,
    }
}

/// What was said to `t`, a conversation of ChatGPT's, went to a session of Claude's.
pub(super) fn went_to_claude(t: &Target, d: &Delivered) -> bool {
    t.assistant.is_some() && d.session != t.id
}

async fn wait_for(
    state: &AppState,
    t: &Target,
    d: &Delivered,
    mark: Mark,
    asked: &Asked,
    deadline: Instant,
    pace: Pace,
) -> Answer {
    let (id, same) = (&d.session, d.session == t.id);
    let from = mark.tail.filter(|_| same);
    if t.place.is_here() && runs_here(state, id) {
        // The turns that were over as it went in, not as we began to send it.
        let (base, message) = match &d.went_in {
            Some((n, message)) => (*n, Some(message.as_str())),
            None if same => (mark.turns, None),
            None => (0, None),
        };
        let mut answer = wait_owned(state, id, base, message, deadline, pace).await;
        if let Some(on) = answer.went_on.take() {
            return claudes(state, t, on, asked, deadline, pace).await;
        }
        if answer.end == End::Turn {
            // (One that waited for the end of a turn began the next.)
            let began = |m| state.mcp.turns().waited(id, base, m);
            let asked = Asked {
                into: d.delivery == "queued" && !message.is_some_and(began),
                ..asked.clone()
            };
            said_since(state, id, from.clone(), &asked, &mut answer).await;
        }
        if pace == Pace::Call {
            return answer;
        }
        let gone = message.and_then(|m| state.mcp.turns().why_gone(id, m));
        let held = gone == Some(Gone::Held);
        let goes_on = match answer.end {
            End::Failed => pause_cut_it(state, id, asked.at).await,
            // Its process is gone: what it wrote until then, or goes on with.
            End::Stopped => true,
            End::Turn | End::Without => held,
        };
        if !goes_on {
            return answer;
        }
        // The question is looked for in what it says from now on: the turn a pause
        // goes on with answers it, and not whatever turn comes next.
        let asked = Asked {
            ended: answer.end == End::Stopped,
            ..asked.clone()
        };
        return read_answer(state, t, id, from, &asked, deadline, pace).await;
    }
    if asked.relayed && d.delivery == "queued" && !t.busy() && pace == Pace::Call {
        // It reaches one that runs nothing only when it next does.
        let why = "The message waits for it: it takes it when it next runs a tool or ends a turn. \
                   session_read shows its answer later.";
        return Answer::none(End::Without, None, why);
    }
    read_answer(state, t, id, from, asked, deadline, pace).await
}

/// The answer to what was asked in session `id` (`t`, or the copy of it that went on
/// with the question), as it is written there: Claude's, where that was one of
/// ChatGPT's whose plan was used up on it.
async fn read_answer(
    state: &AppState,
    t: &Target,
    id: &str,
    from: Option<String>,
    asked: &Asked,
    deadline: Instant,
    pace: Pace,
) -> Answer {
    let answer = wait_transcript(state, &t.place, id, from, asked, deadline, pace).await;
    if t.assistant.is_none() || answer.end != End::Stopped {
        return answer;
    }
    match passed_on(state, &t.place, id, asked, deadline).await {
        Some(on) => claudes(state, t, on, asked, deadline, pace).await,
        None => answer,
    }
}

/// The answer to a question asked in `t` before Mother Claude started (`on`: the
/// Claude session that went on with it): what was written since.
pub(super) async fn wait_again(
    state: &AppState,
    t: &Target,
    on: Option<&str>,
    from: Option<String>,
    asked: &Asked,
    deadline: Instant,
) -> Answer {
    let pace = Pace::Background;
    match on {
        Some(on) => answer_there(state, t, on, asked, deadline, pace).await,
        None => read_answer(state, t, &t.id, from, asked, deadline, pace).await,
    }
}

/// How long Claude takes to go on where ChatGPT was refused, at most.
const PASSES_ON_IN: Duration = Duration::from_secs(20);

/// The Claude session that goes on with the question `asked` in conversation `id` of
/// ChatGPT's, whose turn was broken off: once the question stands there. (It may have
/// had that conversation before, and not get this.)
async fn passed_on(
    state: &AppState,
    place: &Place,
    id: &str,
    asked: &Asked,
    deadline: Instant,
) -> Option<PassedOn> {
    let until = deadline.min(Instant::now() + PASSES_ON_IN);
    loop {
        let status = status_of(state, place, id).await;
        let may_come = status.as_ref().is_none_or(|s| s.refused);
        let claudes = status.and_then(|s| s.claudes);
        if let Some(session) = &claudes {
            let its = |e: &UiEvent| asked.is(e);
            let looked = back_to(state, place, session, LOOK_BACK.0, its).await;
            if looked.is_ok_and(|(events, _, _)| events.iter().any(its)) {
                return Some(PassedOn {
                    session: session.clone(),
                    ..Default::default()
                });
            }
        }
        if !(may_come || claudes.is_some()) || Instant::now() >= until {
            return None;
        }
        tokio::time::sleep(AGAIN).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::claude::model::UiRole;

    /// The question, as the session shows it.
    const ASKED: &str = "Which colour?";

    fn ev(kind: UiKind, role: UiRole, text: &str) -> UiEvent {
        UiEvent {
            kind,
            role,
            text: Some(text.into()),
            ..Default::default()
        }
    }
    fn user(text: &str) -> UiEvent {
        ev(UiKind::Prompt, UiRole::User, text)
    }
    fn says(text: &str) -> UiEvent {
        ev(UiKind::Text, UiRole::Assistant, text)
    }
    fn on_the_way(text: &str) -> UiEvent {
        UiEvent {
            ends_turn: Some(false),
            ..says(text)
        }
    }
    fn last(text: &str) -> UiEvent {
        UiEvent {
            ends_turn: Some(true),
            ..says(text)
        }
    }
    fn works() -> UiEvent {
        ev(UiKind::Result, UiRole::User, "…")
    }
    fn stopped() -> UiEvent {
        ev(UiKind::Notice, UiRole::System, "Interrupted")
    }
    fn task() -> UiEvent {
        ev(UiKind::Task, UiRole::System, "Build done")
    }
    fn resume() -> UiEvent {
        user("The user paused this session in Mother Claude and resumes it now. Continue …")
    }
    fn begun() -> Vec<UiEvent> {
        vec![user(ASKED), says("Let me look."), works()]
    }

    /// `busy`, `idle`, `waiting` (for its user), `paused`, `down`, or `?`: nobody can
    /// say.
    fn status(is: &str) -> Option<Status> {
        (is != "?").then(|| Status {
            status: is.into(),
            busy: is == "busy",
            live: is != "down",
            paused: is == "paused",
            ..Default::default()
        })
    }

    /// What happens in a session: from which second on, how it stands then, and what
    /// is said there.
    type Story = Vec<(u64, &'static str, Vec<UiEvent>)>;

    fn in_short(story: &Story) -> String {
        let mut told = String::new();
        for (at, is, said) in story {
            let say = |e: &UiEvent| format!("{:?} {}", e.kind, e.text.as_deref().unwrap_or(""));
            let said: Vec<String> = said.iter().map(say).collect();
            told += &format!("\n{at:>6} s, {is}: {}", said.join(" | "));
        }
        told
    }

    /// The looks at it, one every `poll` seconds: when the answer was over, what it
    /// was, whether that was cut, and whether other messages came into it.
    fn watched(pace: Pace, poll: u64, story: Story) -> Option<(u64, Option<String>, bool, bool)> {
        let (begin, mut watch) = (Instant::now(), Watch::new(pace));
        let (mut story, mut events) = (story.into_iter().peekable(), Vec::new());
        let (mut at, mut is) = (0, "idle");
        while at <= 36_000 {
            while let Some((_, now, said)) = story.next_if(|s| s.0 <= at) {
                is = now;
                events.extend(said);
            }
            let reply = format::reply_to(&events, |e| e.text.as_deref() == Some(ASKED));
            let (now, stands) = (begin + Duration::from_secs(at), status(is));
            let read = stands.is_some();
            at += match watch.look(now, stands.as_ref(), reply.as_ref(), read, false) {
                Seen::Over { cut } => {
                    let reply = reply?;
                    return Some((at, reply.words(&events), cut, reply.others));
                }
                Seen::Wait { nearly: true } => 1,
                _ => poll,
            };
        }
        None
    }

    /// It ends within `seconds` with `says`.
    fn ends(story: Story, seconds: std::ops::Range<u64>, says: &str, cut: bool) {
        let told = in_short(&story);
        let got = watched(Pace::Background, 4, story);
        let (at, text, was_cut, _) = got.unwrap_or_else(|| panic!("never over: {told}"));
        assert_eq!((text.unwrap_or_default().as_str(), was_cut), (says, cut));
        assert!(seconds.contains(&at), "after {at} s: {told}");
    }

    #[test]
    fn an_answer_is_over_once_its_session_rests_after_its_last_words() {
        let story = || vec![(0, "busy", begun()), (30, "idle", vec![says("Blue.")])];
        ends(story(), 30..36, "Let me look.\n\nBlue.", false);
        let (at, ..) = watched(Pace::Call, 4, story()).unwrap();
        assert!(at < 34, "a call hears it at once: {at}");
        // It goes on with something else at once, or is held between two turns.
        for (is, next) in [("busy", vec![user("Now the icons")]), ("paused", vec![])] {
            let story = vec![(0, "busy", vec![user(ASKED), says("Blue.")]), (5, is, next)];
            ends(story, 5..31, "Blue.", false);
        }
        // Not while it waits for its user, nor before anything was said.
        for is in ["waiting", "idle"] {
            let said = if is == "idle" {
                vec![]
            } else {
                vec![says("Which one?")]
            };
            let story = vec![(0, is, vec![user(ASKED)]), (5, is, said)];
            assert_eq!(watched(Pace::Background, 4, story), None);
        }
    }

    #[test]
    fn an_answer_a_pause_broke_off_is_over_when_its_resume_is_done() {
        let whole = "Let me look.\n\nBlue.";
        let paused =
            |at: u64, is: &'static str| vec![(0, "busy", begun()), (at, is, vec![stopped()])];
        // The resume's first words take minutes, and the list still says idle.
        let mut story = paused(10, "paused");
        story.extend([(500, "idle", vec![resume()]), (800, "busy", vec![works()])]);
        story.push((820, "idle", vec![says("Blue.")]));
        ends(story, 820..826, whole, false);
        // Something that ran in its background ends meanwhile, a message is left.
        for meanwhile in [vec![task()], vec![task(), says("It passed."), stopped()]] {
            let mut story = paused(10, "paused");
            story.extend([(20, "paused", meanwhile), (900, "busy", vec![resume()])]);
            story.push((910, "idle", vec![says("Blue.")]));
            ends(story, 910..916, whole, false);
        }
        // One near a limit says so only once it stopped every session.
        let mut story = paused(10, "idle");
        story.extend([(65, "paused", vec![]), (2_000, "busy", vec![resume()])]);
        story.push((2_010, "idle", vec![says("Blue.")]));
        ends(story, 2_010..2_016, whole, false);
        // The computer goes off with it, and comes back when the pause is over.
        let mut story = paused(10, "paused");
        story.extend([(20, "?", vec![]), (2_000, "idle", vec![])]);
        story.extend([
            (2_100, "busy", vec![resume()]),
            (2_110, "idle", vec![says("Blue.")]),
        ]);
        ends(story, 2_110..2_116, whole, false);
        // Stopped through its hooks: nothing says so in the conversation.
        let mut story = vec![(0, "busy", begun()), (10, "paused", vec![])];
        story.extend([(500, "idle", vec![]), (600, "busy", vec![resume()])]);
        story.push((610, "idle", vec![says("Blue.")]));
        ends(story, 610..616, whole, false);
        // It is dismissed: that is so for sure two minutes later.
        let mut story = paused(10, "paused");
        story.push((500, "idle", vec![]));
        ends(story.clone(), 616..626, "Let me look.", true);
        story.push((510, "busy", vec![user("Now the icons")]));
        ends(story, 616..626, "Let me look.", true);
    }

    #[test]
    fn an_answer_whose_end_is_marked_is_over_at_once() {
        // Its session goes on at once with what was waiting: nothing shows that.
        let next = vec![last("Blue."), on_the_way("The build …"), works()];
        let story = vec![(0, "busy", begun()), (30, "busy", next)];
        ends(story, 30..36, "Let me look.\n\nBlue.", false);
        // Words before a step are none it ends with, however long that takes.
        let first = vec![user(ASKED), on_the_way("I'll run the tests.")];
        let mut story = vec![(0, "busy", first), (900, "busy", vec![works()])];
        story.push((910, "idle", vec![last("They pass.")]));
        ends(story, 910..916, "I'll run the tests.\n\nThey pass.", false);
        // Without the mark one look more shows the step after them.
        let mut story = vec![(0, "busy", vec![user(ASKED)])];
        story.extend([
            (12, "idle", vec![says("Let me look.")]),
            (13, "idle", vec![works()]),
        ]);
        story.extend([(14, "busy", vec![]), (30, "idle", vec![says("Blue.")])]);
        ends(story, 30..36, "Let me look.\n\nBlue.", false);
    }

    #[test]
    fn an_answer_that_does_not_end_with_words_is_over_after_a_while() {
        // Interrupted, or failed.
        let story = vec![(0, "busy", begun()), (10, "idle", vec![stopped()])];
        ends(story, 70..80, "Let me look.", true);
        // It ends with a step of its work, or says nothing at all.
        let story = vec![(0, "busy", begun()), (10, "idle", vec![])];
        ends(story, 30..38, "Let me look.", false);
        let story = vec![(0, "busy", vec![user(ASKED)]), (10, "idle", vec![])];
        ends(story, 30..38, "", false);
        // Its process ends: somebody may go on with it.
        let mut story = vec![(0, "busy", begun()), (10, "down", vec![])];
        ends(story.clone(), 130..140, "Let me look.", true);
        story.push((100, "idle", vec![]));
        story.push((110, "idle", vec![user("Go on")]));
        story.push((210, "busy", vec![works()]));
        story.push((220, "idle", vec![says("Blue.")]));
        ends(story, 220..226, "Let me look.\n\nBlue.", false);
        // It ends once more, and no look saw it up in between.
        let mut story = vec![(0, "busy", begun()), (10, "down", vec![])];
        story.push((100, "down", vec![user("Go on"), works()]));
        story.push((190, "idle", vec![user("Go on")]));
        story.push((200, "idle", vec![says("Blue.")]));
        ends(story, 200..206, "Let me look.\n\nBlue.", false);
        // It waited for its user, who answers: the list says so a little late.
        let mut story = vec![(0, "busy", begun()), (10, "waiting", vec![])];
        story.extend([(500, "idle", vec![]), (510, "busy", vec![works()])]);
        story.push((520, "idle", vec![says("Blue.")]));
        ends(story, 520..526, "Let me look.\n\nBlue.", false);
    }

    /// Chance, the same in every run.
    struct Dice(u64);

    impl Dice {
        fn roll(&mut self, sides: u64) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0 % sides
        }
    }

    /// A session that is asked, as it may go: what it says to the question is told
    /// apart from everything else it says.
    struct Told {
        dice: Dice,
        /// The last words of a turn are marked (an older Mother Claude does not say).
        marks: bool,
        story: Story,
        at: u64,
        /// Since when its answer is over.
        end: u64,
        /// What it said to the question, and whether that is all.
        answer: Vec<String>,
        done: bool,
        others: bool,
    }

    impl Told {
        fn new(seed: u64) -> Self {
            Self {
                dice: Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1),
                marks: !seed.is_multiple_of(3),
                story: Vec::new(),
                at: 0,
                end: 0,
                answer: Vec::new(),
                done: false,
                others: false,
            }
        }

        fn then(&mut self, after: u64, is: &'static str, said: Vec<UiEvent>) {
            self.at += after;
            self.story.push((self.at, is, said));
        }

        fn says(&self, text: &str, ends_turn: bool) -> UiEvent {
            UiEvent {
                ends_turn: self.marks.then_some(ends_turn),
                ..says(text)
            }
        }

        fn words(&mut self, ends_turn: bool) -> UiEvent {
            let words = format!("Answer {}.", self.answer.len() + 1);
            self.answer.push(words.clone());
            self.says(&words, ends_turn)
        }

        /// A new process goes on with it: Claude Code closes what was cut off itself.
        fn comes_up(&mut self, soon: u64) {
            self.then(soon, "idle", vec![says(uievents::NO_RESPONSE)]);
        }

        /// A message begins (or goes on with) the turn on the question; its first
        /// step takes a while, and the list may not know of it until then.
        fn begins(&mut self, with: UiEvent) {
            let is = ["busy", "idle"][self.dice.roll(2) as usize];
            self.then(1, is, vec![with]);
            let first = 1 + self.dice.roll(300);
            self.then(first, "busy", vec![works()]);
        }

        /// A turn on something else, from what began it (which may not show) to its
        /// end.
        fn other_turn(&mut self) {
            let unseen = self.marks && self.dice.roll(2) == 0;
            let begins = if unseen {
                vec![]
            } else {
                vec![user("Now the icons")]
            };
            let now = self.dice.roll(4);
            self.then(now, "busy", begins);
            let long = 1 + self.dice.roll(60);
            let said = vec![self.says("One moment.", false), works()];
            self.then(long, "busy", said);
            let said = vec![self.says("The icons are done.", true)];
            self.then(long, "idle", said);
        }

        /// What may happen while a pause holds it.
        fn held(&mut self) {
            let mut asked = false;
            for _ in 0..self.dice.roll(4) {
                let after = 5 + self.dice.roll(400);
                match self.dice.roll(7) {
                    0 => self.then(after, "paused", vec![task()]),
                    1 => {
                        let said = vec![task(), self.says("It passed.", true)];
                        self.then(after, "paused", said);
                    }
                    2 | 3 => {
                        // (A wakeup does not show.)
                        let begins = [vec![task()], vec![]][self.dice.roll(2) as usize].clone();
                        let more = vec![self.says("Let me see.", false), works(), stopped()];
                        self.then(after, "paused", [begins, more].concat());
                    }
                    4 if !asked => {
                        (asked, self.others) = (true, true);
                        self.then(after, "paused", vec![user("And the font?"), stopped()]);
                    }
                    5 if !asked => {
                        // Short enough to be over before it is stopped.
                        (asked, self.others) = (true, true);
                        let said = vec![user("And the font?"), self.says("Inter.", true)];
                        self.then(after, "paused", said);
                    }
                    _ => {
                        self.then(after, "?", vec![]);
                        let back = 5 + self.dice.roll(900);
                        self.then(back, "paused", vec![]);
                    }
                }
            }
        }

        /// The turn on the question, to its end or to where it is given up.
        fn answers(&mut self) {
            self.begins(user(ASKED));
            for _ in 0..self.dice.roll(12) {
                let after = 1 + self.dice.roll(120);
                match self.dice.roll(9) {
                    0 | 1 => self.then(after, "busy", vec![works()]),
                    2 | 3 => {
                        let said = vec![self.words(false), works()];
                        self.then(after, "busy", said);
                    }
                    4 => self.then(after, "busy", vec![task()]),
                    5 => {
                        self.others = true;
                        self.then(after, "busy", vec![user("In Inter, please"), works()]);
                    }
                    6 => self.then(after, "waiting", vec![]),
                    7 => {
                        // Its process ends, and somebody goes on with it.
                        self.then(after, "down", vec![]);
                        self.others = true;
                        let soon = 1 + self.dice.roll(100);
                        self.comes_up(soon);
                        self.begins(user("Go on"));
                    }
                    _ => {
                        // (A limit's pause says so a little later.)
                        self.then(after, "idle", vec![stopped()]);
                        let late = self.dice.roll(50);
                        self.then(late, "paused", vec![]);
                        self.held();
                        // (Long enough for a look to see it.)
                        let more = 13 + self.dice.roll(2_000);
                        match self.dice.roll(6) {
                            // Dismissed: nobody goes on with it.
                            0 => {
                                self.then(more, "idle", vec![]);
                                self.end = self.at;
                                return self.other_turn();
                            }
                            // Its computer goes off, and is back once it is over.
                            1 => {
                                self.then(more, "?", vec![]);
                                self.then(more, "idle", vec![]);
                            }
                            _ => self.then(more, "idle", vec![]),
                        }
                        let soon = self.dice.roll(60);
                        match self.dice.roll(2) {
                            0 => self.then(soon, "idle", vec![]),
                            _ => self.comes_up(soon),
                        }
                        self.begins(resume());
                    }
                }
            }
            let last = self.words(true);
            let after = 1 + self.dice.roll(60);
            let is = ["idle", "busy"][self.dice.roll(2) as usize];
            self.then(after, is, vec![last]);
            self.end = self.at;
            let late = self.dice.roll(8);
            self.then(late, "idle", vec![]);
            self.done = true;
        }
    }

    /// Whatever happens to a session that is asked, who asked it hears what it said to
    /// the question: all of it, soon after its end, and nothing else.
    /// (`MC_STORIES=<how many>` for more of them.)
    #[test]
    fn many_stories() {
        let many = std::env::var("MC_STORIES")
            .ok()
            .and_then(|n| n.parse().ok());
        let many = many.unwrap_or(1_000);
        let mut whole = 0;
        for seed in 1..=many {
            let mut told = Told::new(seed);
            told.answers();
            let end = told.end;
            for _ in 0..told.dice.roll(3) {
                told.other_turn();
            }
            let words = Some(told.answer.join("\n\n")).filter(|w| !w.is_empty());
            let story = format!("story {seed}:{}", in_short(&told.story));
            // (A session here, or on a paired computer.)
            let poll = [4, 12][(seed % 2) as usize];
            let heard = watched(Pace::Background, poll, told.story);
            let Some((at, text, cut, others)) = heard else {
                panic!("never over (it ended at {end} s), {story}");
            };
            assert_eq!((text, cut), (words, !told.done), "after {at} s, {story}");
            assert!(!told.done || others == told.others, "{others}, {story}");
            // (What nobody goes on with is so for sure two minutes after the pause,
            // and what has no mark once the list says that it rests.)
            let late = match (told.done, told.marks) {
                (true, true) => 0,
                (true, false) => 10,
                _ => 122,
            };
            assert!(at <= end + late + poll, "after {at} s, not {end}, {story}");
            whole += u64::from(told.done);
        }
        assert!(whole > many / 2, "{whole}");
    }

    #[test]
    fn a_question_that_never_shows_is_over_when_its_session_is_gone() {
        let look = |is: &str, gone: bool, pace: Pace| {
            let (begin, mut watch) = (Instant::now(), Watch::new(pace));
            let mut seen = Vec::new();
            for at in (0..=200).step_by(4) {
                let now = begin + Duration::from_secs(at);
                let how = watch.look(now, status(is).as_ref(), None, true, gone);
                if how != (Seen::Wait { nearly: false }) {
                    seen.push((at, how));
                }
            }
            seen.first().copied()
        };
        assert_eq!(look("idle", false, Pace::Background), None);
        assert_eq!(
            look("idle", true, Pace::Background),
            Some((120, Seen::Lost))
        );
        assert_eq!(
            look("down", false, Pace::Background),
            Some((120, Seen::Down))
        );
        assert_eq!(look("down", false, Pace::Call), None);
        // A pause brings it later.
        assert_eq!(look("paused", true, Pace::Background), None);
    }

    /// ChatGPT had not begun to answer as the process that ran it ended: its
    /// conversation is there, and nothing comes any more.
    #[test]
    fn a_turn_that_had_not_begun_to_answer_goes_with_its_process() {
        let (begin, events, idle) = (Instant::now(), [user(ASKED)], status("idle"));
        let reply = format::reply_to(&events, |e| e.text.as_deref() == Some(ASKED));
        let looks = |gone: bool| {
            let mut watch = Watch::new(Pace::Background);
            let mut look = |at: u64| {
                let now = begin + Duration::from_secs(at);
                watch.look(now, idle.as_ref(), reply.as_ref(), true, gone)
            };
            [look(0), look(19), look(20)]
        };
        let waits = Seen::Wait { nearly: false };
        assert_eq!(looks(true), [waits, waits, Seen::Over { cut: true }]);
        assert_eq!(looks(false), [waits; 3], "it may still begin");
    }
}
