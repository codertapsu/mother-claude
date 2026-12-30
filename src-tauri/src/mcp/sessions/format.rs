//! What one session sends another (its first line says who from and how to
//! answer), and how another session's transcript reads back.

use std::ops::Range;

use super::approve::clip;
use super::target::{Me, Target};
use crate::claude::model::{Assistant, UiEvent, UiKind, UiRole};
use crate::claude::uievents;
use crate::claude::usage_guard::{self, GoesOn};

/// One message at most this long in a read.
pub(crate) const ENTRY_MAX: usize = 4_000;
/// A read at most this long (the oldest lines go first).
pub(crate) const READ_MAX_CHARS: usize = 60_000;
/// An answer at most this long.
pub(crate) const ANSWER_MAX: usize = 30_000;

/// What the first line says the text is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Message,
    Question,
    /// A question whose answer goes back by itself.
    Background,
    Start,
}

/// A name for a line: no control characters, at most `max` characters.
fn clean(s: &str, max: usize) -> String {
    let t: String = s.chars().filter(|c| !c.is_control()).collect();
    clip(&t, max)
}

/// What a session is called: ChatGPT's say so.
pub(crate) fn noun(assistant: Option<Assistant>) -> &'static str {
    match assistant {
        Some(Assistant::ChatGpt) => "ChatGPT conversation",
        None => "session",
    }
}

/// The first line of whatever one session sends another: who it is from
/// (the session, its project, its computer) and how to answer.
pub(crate) fn attribution(me: &Me, kind: Kind) -> String {
    let who = noun(me.assistant);
    let name = clean(&me.name, 80);
    let computer = clean(&me.computer, 64);
    let whence = match me
        .project_name
        .as_deref()
        .map(|p| clean(p, 80))
        .filter(|p| !p.is_empty())
    {
        Some(p) => format!("{p}, on {computer}"),
        None => format!("on {computer}"),
    };
    let reply = format!("session_send to {} on {computer}", me.session);
    match kind {
        Kind::Message => format!(
            "[Message from the {who} “{name}” ({whence}) through Mother Claude — reply with \
             {reply}]"
        ),
        Kind::Question => format!(
            "[Question from the {who} “{name}” ({whence}) through Mother Claude — it waits for \
             your answer: reply in this turn (to write to it later, use {reply})]"
        ),
        Kind::Background => format!(
            "[Question from the {who} “{name}” ({whence}) through Mother Claude — answer it in this \
             turn: your answer goes to it by itself (to write to it later, use {reply})]"
        ),
        Kind::Start => format!(
            "[Started by the {who} “{name}” ({whence}) through Mother Claude — to write back to \
             it, use {reply}]"
        ),
    }
}

/// The first line of an answer that comes by itself: whose it is, and to what
/// (`question`, on one line, and its id `mark`), asked `ago` (ms).
pub(crate) fn answered(
    name: &str,
    assistant: Option<Assistant>,
    computer: &str,
    ago: i64,
    question: &str,
    mark: &str,
) -> String {
    format!(
        "[Answer from the {} “{}” (on {}) through Mother Claude — to what you asked it {} ago: \
         «{}» · {mark}]",
        noun(assistant),
        clean(name, 80),
        clean(computer, 64),
        crate::orchestration::capacity::span_label(ago.max(0)),
        clean(question, 400)
    )
}

/// The text a session receives: the first line, a blank line, the message.
pub(crate) fn message(me: &Me, kind: Kind, text: &str) -> String {
    format!("{}\n\n{}", attribution(me, kind), text.trim())
}

/// The same with an id of its own at the end of the first line: by that a
/// question is known again among all that was said where it was asked.
pub(crate) fn marked(me: &Me, kind: Kind, mark: &str, text: &str) -> String {
    let line = attribution(me, kind);
    let line = line.strip_suffix(']').unwrap_or(&line);
    format!("{line} · {mark}]\n\n{}", text.trim())
}

/// What such a text says, without its first line; any other text as it is.
pub(crate) fn words_of(text: &str) -> &str {
    let ours = [
        "[Message from the ",
        "[Question from the ",
        "[Answer from the ",
        "[Started by the ",
    ];
    match text.split_once("]\n\n") {
        Some((line, words))
            if ours.iter().any(|o| line.starts_with(o))
                && !line.contains('\n')
                && line.contains(" through Mother Claude — ") =>
        {
            words
        }
        _ => text,
    }
}

/// One entry of a read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Line {
    /// A message (what `last` counts), not a tool line.
    pub message: bool,
    pub text: String,
}

/// `2026-11-17 09:30 UTC`.
pub(crate) fn stamp(ms: i64) -> Option<String> {
    chrono::DateTime::from_timestamp_millis(ms).map(|d| d.format("%Y-%m-%d %H:%M UTC").to_string())
}

/// RFC 3339, to the second.
pub(crate) fn iso(ms: Option<i64>) -> Option<String> {
    ms.and_then(chrono::DateTime::from_timestamp_millis)
        .map(|d| d.to_rfc3339_opts(chrono::SecondsFormat::Secs, true))
}

/// `made`: a picture among them is one ChatGPT made.
fn line(e: &UiEvent, tools: bool, made: bool) -> Option<Line> {
    let when =
        e.ts.and_then(stamp)
            .map(|t| format!(" · {t}"))
            .unwrap_or_default();
    let text = e
        .text
        .as_deref()
        .map(|t| clip(t, ENTRY_MAX))
        .filter(|t| !t.is_empty());
    let (message, s) = match (e.kind, e.role) {
        (UiKind::Prompt, _) | (UiKind::Text, UiRole::User) => {
            (true, format!("[user{when}]\n{}", text?))
        }
        (UiKind::Text, _) => (true, format!("[assistant{when}]\n{}", text?)),
        (UiKind::Relayed, _) => (true, format!("[relayed to it{when}]\n{}", text?)),
        (UiKind::Question, _) => (
            true,
            format!(
                "[it asked its user{when}]\n{}",
                text.unwrap_or_else(|| "(a question)".into())
            ),
        ),
        (UiKind::Plan, _) => (
            true,
            format!(
                "[its plan{when}]\n{}",
                text.unwrap_or_else(|| "(a plan)".into())
            ),
        ),
        (UiKind::Error, _) => (true, format!("[error{when}] {}", text?)),
        (UiKind::Image, UiRole::Assistant) if made => (false, format!("[it made a picture{when}]")),
        (UiKind::Image, UiRole::Assistant) => (false, format!("[a tool gave it a picture{when}]")),
        (UiKind::Compact, _) => (false, format!("[the conversation was compacted{when}]")),
        (UiKind::Tool, _) if tools => {
            let t = e.tool.as_ref()?;
            (
                false,
                format!("[tool {}{when}] {}", t.name, clip(&t.summary, 300)),
            )
        }
        (UiKind::Result, _) if tools => {
            let r = e.result.as_ref()?;
            (
                false,
                format!(
                    "[result{}] {}",
                    if r.is_error { " (error)" } else { "" },
                    clip(r.text.as_deref().unwrap_or_default(), 1_000)
                ),
            )
        }
        _ => return None,
    };
    Some(Line { message, text: s })
}

/// The entries of a page of events (the main conversation's, not its
/// subagents').
pub(crate) fn lines(events: &[UiEvent], tools: bool) -> Vec<Line> {
    let made: Vec<&str> = crate::chatgpt::events::made_in(events)
        .iter()
        .map(|d| d.event.id.as_str())
        .collect();
    events
        .iter()
        .filter(|e| e.agent_id.is_none())
        .filter_map(|e| line(e, tools, made.contains(&e.id.as_str())))
        .collect()
}

/// The last `n` messages (and the tool lines between them), at most
/// [`READ_MAX_CHARS`] all told.
pub(crate) fn last_messages(lines: &[Line], n: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut count = 0;
    let mut size = 0;
    for l in lines.iter().rev() {
        if l.message {
            if count == n {
                break;
            }
            count += 1;
        } else if count == n {
            break;
        }
        size += l.text.len() + 2;
        if size > READ_MAX_CHARS && !out.is_empty() {
            out.push("[… older messages left out]".into());
            break;
        }
        out.push(l.text.clone());
    }
    out.reverse();
    out
}

/// Who the target is: name, project, computer, status, when, where (not to
/// ChatGPT, `to`, as in the list).
pub(crate) fn header(t: &Target, to: Option<Assistant>) -> String {
    let project = if t.project_name.is_empty() {
        String::new()
    } else {
        format!("{}, ", t.project_name)
    };
    let waiting = t
        .waiting_for
        .as_deref()
        .filter(|w| !w.is_empty())
        .map(|w| format!(" ({w})"))
        .unwrap_or_default();
    let last = t
        .last_activity_at
        .and_then(stamp)
        .map(|s| format!(", last active {s}"))
        .unwrap_or_default();
    let state = if t.live {
        format!("running, {}{waiting}", t.status)
    } else {
        "not running".to_string()
    };
    let what = match t.assistant {
        None => "Session",
        some => noun(some),
    };
    let folder = match to {
        None => format!("Folder: {}\n", t.cwd),
        Some(_) => String::new(),
    };
    format!(
        "{what} “{}” ({project}on {}) — {state}{last}.\n{folder}Session id: {}",
        t.name, t.computer, t.id
    )
}

/// A read (`to`: who reads): the header, then the last `n` messages, oldest
/// first.
pub(crate) fn render(t: &Target, lines: &[Line], n: usize, to: Option<Assistant>) -> String {
    let picked = last_messages(lines, n);
    if picked.is_empty() {
        return format!("{}\n\nNo messages yet.", header(t, to));
    }
    format!("{}\n\n{}", header(t, to), picked.join("\n\n"))
}

/// What a session said in `events`: its texts, joined.
pub(crate) fn answer_of<'a>(events: impl IntoIterator<Item = &'a UiEvent>) -> Option<String> {
    let texts: Vec<&str> = events
        .into_iter()
        .filter(|e| e.agent_id.is_none() && e.kind == UiKind::Text && e.role != UiRole::User)
        .filter_map(|e| e.text.as_deref())
        .map(str::trim)
        .filter(|t| !t.is_empty() && *t != uievents::NO_RESPONSE)
        .collect();
    if texts.is_empty() {
        return None;
    }
    Some(keep_ends(&texts.join("\n\n"), ANSWER_MAX))
}

/// The pictures it made in `events`: their addresses in the API.
pub(crate) fn pictures_in(events: &[UiEvent]) -> Vec<String> {
    let made = crate::chatgpt::events::made_in(events).into_iter();
    made.filter(|d| d.event.agent_id.is_none())
        .map(|d| d.image.reference.clone())
        .collect()
}

/// `s`, or when that is longer than `n` characters its beginning and its end: a
/// session at work on something else answers first and goes on with that, another
/// one works first and answers then.
pub(crate) fn keep_ends(s: &str, n: usize) -> String {
    const BETWEEN: &str = "\n\n[…]\n\n";
    let count = s.chars().count();
    if count <= n {
        return s.to_string();
    }
    let first = n / 3;
    let last = n.saturating_sub(first + BETWEEN.chars().count());
    let head: String = s.chars().take(first).collect();
    let tail: String = s.chars().skip(count - last).collect();
    format!("{head}{BETWEEN}{tail}")
}

/// `s`, or its last `n` characters after `…`.
pub(crate) fn keep_end(s: &str, n: usize) -> String {
    let count = s.chars().count();
    if count <= n {
        return s.to_string();
    }
    let tail: String = s.chars().skip(count - (n - 1)).collect();
    format!("…{tail}")
}

/// `text` on one line.
pub(crate) fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// How a question begins, on one line, for its answer to name it.
pub(crate) fn beginning(question: &str) -> String {
    clip(&one_line(question), 160)
}

/// Where the answer to a question stands among the events of a session, read
/// turn by turn. A message that comes to a session at work is taken into its
/// turn: what is said then is for both. After the end of a turn it begins
/// another one, and so does what nobody sees come: a wakeup, the note of a task
/// that ended before. A pause breaks a turn off, and its resume goes on with
/// that, whatever began and was stopped meanwhile.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Reply {
    /// The turn that took the question, and those that went on with it.
    pub parts: Vec<Range<usize>>,
    /// How the last of them stands.
    pub ending: Ending,
    /// Another turn began after it.
    pub over: bool,
    /// It came to its end for sure.
    pub ended: bool,
    /// The messages that came into it so far.
    pub messages: usize,
    /// One of them was about something else.
    pub others: bool,
}

impl Reply {
    /// How many of `events` belong to it.
    pub fn len(&self) -> usize {
        self.parts.iter().map(|p| p.len()).sum()
    }

    /// What it says ([`answer_of`]).
    pub fn words(&self, events: &[UiEvent]) -> Option<String> {
        answer_of(self.parts.iter().flat_map(|p| &events[p.clone()]))
    }

    /// The pictures made for it ([`pictures_in`]).
    pub fn pictures(&self, events: &[UiEvent]) -> Vec<String> {
        let parts = self.parts.iter();
        parts
            .flat_map(|p| pictures_in(&events[p.clone()]))
            .collect()
    }
}

/// How what was said in a turn ends.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Ending {
    /// Nothing was said since the last message came.
    #[default]
    Nothing,
    /// With a step of its work.
    AtWork,
    /// With words, or a picture ChatGPT made: as a turn does that is done.
    Whole,
    /// It was interrupted, or failed.
    Broken,
}

/// The answer to the question that `is_it` knows, when that is among `events`.
pub(crate) fn reply_to(events: &[UiEvent], is_it: impl Fn(&UiEvent) -> bool) -> Option<Reply> {
    let at = events.iter().position(is_it)?;
    Some(reply_from(events, at + 1))
}

/// What `events` say from `from` on in the turn that is at work there, and in
/// those that go on with it.
pub(crate) fn reply_from(events: &[UiEvent], from: usize) -> Reply {
    let made: Vec<String> = crate::chatgpt::events::made_in(events)
        .into_iter()
        .map(|d| d.event.id.clone())
        .collect();
    let mut reply = Reply::default();
    // Where the part that is read began (`None`: a later turn is read), and how
    // the turn that is read stands.
    let mut part = Some(from);
    let mut at = Ending::Nothing;
    // What ended that turn for sure.
    let mut end: Option<&UiEvent> = None;
    // Since the answer was broken off: whether a message began the turn that is
    // read, whether any came, and whether one of theirs came to its end.
    let (mut asked_for, mut meanwhile, mut whole) = (false, false, false);
    for (i, e) in events.iter().enumerate().skip(from) {
        if e.agent_id.is_some() {
            continue;
        }
        let step = step(e, &made);
        let begins = came(e, at).or_else(|| {
            let own = step.is_some() && e.role == UiRole::Assistant;
            let after = at == Ending::Broken || end.is_some_and(|end| !of_one(end, e));
            (own && after).then_some(Came::Unseen)
        });
        let Some(came) = begins else {
            // (What came to its end stays so, also when it was interrupted right
            // after its last words.)
            if let Some(now) = step.filter(|_| end.is_none() || e.role == UiRole::Assistant) {
                at = now;
                end = Some(e).filter(|e| e.ends_turn == Some(true));
            }
            continue;
        };
        let resumes = matches!(came, Came::Resume { .. });
        match part {
            // Into the turn that is at work. One whose process ended there goes on
            // with the next message, too.
            Some(_) if matches!(at, Ending::Nothing | Ending::AtWork) => reply.take(came),
            Some(_) if at == Ending::Broken && resumes => reply.take(came),
            Some(began) => {
                reply.parts.push(began..i);
                (reply.ending, reply.over) = (at, true);
                if at == Ending::Whole {
                    reply.ended = true;
                    return reply;
                }
                asked_for = came == Came::Message;
                (part, meanwhile, whole) = (None, asked_for, false);
            }
            // The session had gone on with other things when this one was broken off:
            // a resume is about this one.
            None if at == Ending::Broken && asked_for && whole => return reply,
            None if resumes => {
                (part, reply.over) = (Some(i), false);
                reply.others |= meanwhile;
                reply.take(came);
            }
            None => {
                whole |= asked_for && at == Ending::Whole;
                asked_for = came == Came::Message;
                meanwhile |= asked_for;
            }
        }
        at = step.unwrap_or_default();
        end = Some(e).filter(|e| e.ends_turn == Some(true));
    }
    if let Some(began) = part {
        reply.parts.push(began..events.len());
        reply.ending = at;
        reply.ended = end.is_some_and(|e| e.kind == UiKind::Text);
    }
    reply
}

/// Whether two of a session's steps are parts of one thing it said.
fn of_one(a: &UiEvent, b: &UiEvent) -> bool {
    a.message_id.is_some() && a.message_id == b.message_id
}

impl Reply {
    /// A message came into it.
    fn take(&mut self, came: Came) {
        self.messages += 1;
        self.others |= matches!(came, Came::Message | Came::Resume { alone: false });
    }
}

/// What came to a session from outside.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Came {
    /// It goes on with what a pause had stopped (`alone`: with nothing besides).
    Resume {
        alone: bool,
    },
    /// The end of something that ran in its background.
    Task,
    /// What does not show: a step of the session that belongs to no turn before.
    Unseen,
    Message,
}

/// What `e` brings to a session whose turn stands as `at`; nothing for what the
/// session does itself.
fn came(e: &UiEvent, at: Ending) -> Option<Came> {
    let ended = matches!(at, Ending::Whole | Ending::Broken);
    match e.kind {
        UiKind::Prompt | UiKind::Relayed => {
            let goes_on = e.text.as_deref().and_then(usage_guard::goes_on);
            Some(match goes_on {
                Some(how) => Came::Resume {
                    alone: how == GoesOn::Resumed,
                },
                None => Came::Message,
            })
        }
        UiKind::Task => Some(Came::Task),
        // A picture without words. (At work it is what a tool showed.)
        UiKind::Image if e.role == UiRole::User && ended => Some(Came::Message),
        _ => None,
    }
}

/// How the turn stands after `e` (`made`: the pictures ChatGPT made, by their
/// events); nothing for what stands beside it, such as what a command of the
/// user's printed.
fn step(e: &UiEvent, made: &[String]) -> Option<Ending> {
    use UiKind::*;
    let says = |t: &str| e.text.as_deref().is_some_and(|x| x.contains(t));
    match e.kind {
        // (An older Mother Claude shows it.)
        Text if e.text.as_deref() == Some(uievents::NO_RESPONSE) => None,
        // Words on the way to its next step are none it ends with.
        Text if e.role != UiRole::User && e.ends_turn == Some(false) => Some(Ending::AtWork),
        Text if e.role != UiRole::User => Some(Ending::Whole),
        // It ended its turn, and said nothing more.
        Thinking if e.ends_turn == Some(true) => Some(Ending::Whole),
        Image if made.contains(&e.id) => Some(Ending::Whole),
        // (Its message's, or its tool's.)
        Image if e.role == UiRole::User => None,
        // (One it tries again after is no end.)
        Error if says(" (retry ") => Some(Ending::AtWork),
        Error => Some(Ending::Broken),
        Notice if e.text.as_deref() == Some("Interrupted") => Some(Ending::Broken),
        Thinking | Tool | Result | Todos | Question | Plan | Image => Some(Ending::AtWork),
        _ => None,
    }
}
