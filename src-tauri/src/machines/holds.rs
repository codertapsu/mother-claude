//! Things on a computer that one session uses alone for a while (docs/MACHINES.md
//! "Taking turns"): a test server, a port, a phone. Two sessions that start the
//! same one at the same time break each other's work, and neither sees why. So
//! each takes it first, by a name both know, and gives it back; whoever comes
//! meanwhile hears who has it and until when, and may wait for its turn.
//!
//! * **The computer the thing is on keeps it** ([`Holds`]), for its own sessions
//!   and for those of a paired computer it gave its `run` permission
//!   (`/peer/holds`). It is an agreement among sessions that ask: nothing is
//!   locked or looked at.
//! * **It ends by itself**: at its time, a minute after its session has ended —
//!   a session's on another computer, as that one says so ([`sweep`]) — and for a
//!   run that uses it, with that run ([`Turn`]). While one still does, it is
//!   nobody else's, whatever its session says.
//! * **In turn** ([`Kept::settle`]): what is free goes to who has waited longest,
//!   at once. Who asks again soon has its place in the line again
//!   ([`Kept::place_of`]).
//! * No card of its own: a hold changes nothing on any computer.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use axum::extract::State;
use axum::routing::post;
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::time::Instant;

use super::grants::Grant;
use super::moves;
use super::store::PeerRecord;
use super::work::{source, target, RunRecord};
use super::{self as m};
use crate::mcp::{Caller, ToolError};
use crate::orchestration::board::clock;
use crate::orchestration::capacity::span_label;
use crate::server::auth::{note_device_action, ManageData};
use crate::server::context::ClientContext;
use crate::server::error::{ApiError, ApiResult};
use crate::server::routes::Body;
use crate::state::AppState;

/// The capability of a computer that keeps things for the sessions of others.
pub const CAPABILITY: &str = "holds";

/// The most characters of a name, and of what it is taken for.
pub const NAME_MAX: usize = 80;
pub const NOTE_MAX: usize = 200;
/// How long it is taken for: at least, at most, and when nobody says.
pub const FOR_MIN_MS: i64 = 5 * 60_000;
pub const FOR_MAX_MS: i64 = 12 * 60 * 60_000;
pub const FOR_MS: i64 = 30 * 60_000;
/// The longest a session waits for its turn in one call.
pub const WAIT_MAX_SECS: u64 = 600;
/// Who waited in vain has its place in the line again when it asks within this.
const KEEPS_PLACE_MS: i64 = 3 * 60_000;
/// How many a session has at a time, and how many a computer keeps.
const OF_ONE_MAX: usize = 10;
const KEPT_MAX: usize = 200;
/// How long a session is gone before what it had is free: one that starts
/// again in place (another account, other settings) is back within it.
const GONE_MS: i64 = 60_000;
/// How often another computer that did not answer is told again.
const TELL_AGAIN_MS: i64 = 60_000;
/// How often who waits looks again: what ends by its time wakes nobody.
const LOOK: Duration = Duration::from_secs(5);
/// Longer than any run lasts.
const FOREVER: Duration = Duration::from_secs(7 * 24 * 60 * 60);
/// How long one question to another computer waits there.
const POLL: Duration = Duration::from_secs(25);
/// … and how long it may take besides.
const ANSWER_IN: Duration = Duration::from_secs(10);

/// A thing somebody uses alone: a session, runs of its, or both.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Hold {
    /// As who has it named it ([`key`]).
    pub name: String,
    pub session: String,
    /// What that session is called.
    pub by: String,
    /// The paired computer the session is on (its id); absent: this one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub machine: Option<String>,
    /// What for, in its words.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    pub since: i64,
    /// Until when the session has it itself; absent: only runs of its use it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub own: Option<i64>,
    /// The runs of that session that use it, each with the time it is to have
    /// ended by: only its end frees it. (None goes on over a restart.)
    #[serde(skip)]
    pub runs: Vec<(String, i64)>,
    /// The place in the line it was given to, which has not heard of it yet
    /// ([`Place`]); 0: it was taken.
    #[serde(skip)]
    given: u64,
}

impl Hold {
    /// The same session's.
    fn of_session(&self, ask: &Ask) -> bool {
        self.session == ask.session && self.machine == ask.machine
    }

    /// When it is to be free at the latest, as it stands. (Past that, a run still
    /// uses it.)
    pub fn until(&self) -> i64 {
        let runs = self.runs.iter().map(|r| r.1);
        runs.chain(self.own).max().unwrap_or(0)
    }

    fn is_used(&self) -> bool {
        self.own.is_some() || !self.runs.is_empty()
    }

    fn has_run(&self, run: &str) -> bool {
        self.runs.iter().any(|r| r.0 == run)
    }
}

/// Who takes a thing, and how long for.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Ask {
    pub name: String,
    pub session: String,
    pub by: String,
    #[serde(skip)]
    pub machine: Option<String>,
    #[serde(skip)]
    pub run: Option<String>,
    pub note: Option<String>,
    pub for_ms: i64,
}

impl Ask {
    /// The same session asks for the same thing.
    fn is_again(&self, before: &Ask) -> bool {
        let its = self.session == before.session && self.machine == before.machine;
        its && key(&self.name) == key(&before.name)
    }
}

/// A name as it is compared: without case and without spaces.
fn key(name: &str) -> String {
    let words: String = name.split_whitespace().collect();
    words.to_lowercase()
}

/// `text` on one line, whole up to `max` characters; `None`: nothing, or more.
fn line(text: &str, max: usize) -> Option<String> {
    let words: Vec<&str> = text.split_whitespace().collect();
    let out: String = words.join(" ");
    let fits = !out.is_empty() && out.chars().count() <= max;
    (fits && !out.chars().any(char::is_control)).then_some(out)
}

/// `text` on one line, as much of it as `max` characters hold.
fn in_short(text: &str, max: usize) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    let words = words.join(" ");
    let shown = words.chars().filter(|c| !c.is_control());
    shown.take(max).collect()
}

/// How long `text` says ("30m", "2h", "1h30m").
pub fn span(text: &str) -> Result<i64, String> {
    use crate::orchestration::board::Later;
    let within = FOR_MIN_MS..=FOR_MAX_MS;
    match Later::read(text) {
        Ok(Later::In(ms)) if within.contains(&ms) => Ok(ms),
        _ => Err("for takes a time from \"5m\" to \"12h\": \"30m\", \"2h\", \"1h30m\".".into()),
    }
}

/// `name` as it is kept; `None`: it names nothing, or is too long.
pub fn name_of(name: &str) -> Option<String> {
    line(name, NAME_MAX)
}

impl Ask {
    /// As it is kept, or why it cannot be.
    pub fn checked(mut self) -> Result<Self, String> {
        self.name = name_of(&self.name).ok_or_else(|| {
            format!(
                "Name the thing as the others name it, in at most {NAME_MAX} characters: {{\"name\": \
                 \"test server\"}}."
            )
        })?;
        let note = self.note.take().filter(|n| !n.trim().is_empty());
        self.note = match note {
            None => None,
            Some(n) => Some(line(&n, NOTE_MAX).ok_or_else(|| {
                format!("Say what for (note) in one line of at most {NOTE_MAX} characters.")
            })?),
        };
        self.by = match in_short(&self.by, NAME_MAX) {
            by if by.is_empty() => "a session".into(),
            by => by,
        };
        self.for_ms = match self.for_ms {
            0 => FOR_MS,
            ms => ms.clamp(FOR_MIN_MS, FOR_MAX_MS),
        };
        Ok(self)
    }

    fn holds(&self, now: i64) -> Hold {
        let until = now + self.for_ms;
        let (own, runs) = match &self.run {
            None => (Some(until), Vec::new()),
            Some(run) => (None, vec![(run.clone(), until)]),
        };
        Hold {
            name: self.name.clone(),
            session: self.session.clone(),
            by: self.by.clone(),
            machine: self.machine.clone(),
            note: self.note.clone(),
            since: now,
            own,
            runs,
            given: 0,
        }
    }
}

/// Why it was not taken.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// Somebody has it.
    Taken(Box<Hold>),
    TooMany(String),
}

/// What became of a thing its session gave back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Back {
    Free,
    /// A run of that session uses it still: free once that ends.
    WithRun,
    /// It was not that session's.
    Not,
}

/// A thing one of this computer's sessions has on another one, or may have: that
/// one's answer was lost. To be given back there once the session has ended.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Away {
    machine: String,
    name: String,
    session: String,
    until: i64,
    /// The session gave it back, and that computer has not heard it yet.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    back: bool,
    /// When that computer was last told.
    #[serde(skip)]
    told_at: i64,
}

impl Away {
    fn is(&self, machine: &str, name: &str, session: &str) -> bool {
        self.machine == machine && self.session == session && key(&self.name) == key(name)
    }
}

/// What is kept over a restart.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    here: Vec<Value>,
    away: Vec<Value>,
}

/// Somebody who waits for a thing, and since when.
#[derive(Debug)]
struct Waiter {
    id: u64,
    since: i64,
    ask: Ask,
}

#[derive(Debug, Default)]
struct Kept {
    here: Vec<Hold>,
    away: Vec<Away>,
    waiting: Vec<Waiter>,
    /// Who left the line without its turn, and when.
    left: Vec<(Waiter, i64)>,
    last_id: u64,
    /// Sessions that have something and do not run, and since when.
    gone: Vec<(String, i64)>,
    /// Goes up with every change that is written.
    version: u64,
}

impl Kept {
    fn at(&self, name: &str) -> Option<usize> {
        let k = key(name);
        self.here.iter().position(|h| key(&h.name) == k)
    }

    /// Why `ask`'s session gets nothing more; `None`: it does.
    fn enough(&self, ask: &Ask) -> Option<Refusal> {
        let its = self.here.iter().filter(|h| h.of_session(ask)).count();
        let why = match (its >= OF_ONE_MAX, self.here.len() >= KEPT_MAX) {
            (true, _) => format!(
                "This session has {OF_ONE_MAX} things for itself already: give one back first \
                 (machine_hold with release: true)."
            ),
            (_, true) => format!("{KEPT_MAX} things are taken on that computer already."),
            _ => return None,
        };
        Some(Refusal::TooMany(why))
    }

    /// What has ended by `now` is free, and what is free goes to who has waited
    /// longest for it. Whether anything changed.
    fn settle(&mut self, now: i64) -> bool {
        let mut changed = false;
        for h in &mut self.here {
            let own = h.own;
            h.own = own.filter(|until| *until > now);
            changed |= own != h.own;
        }
        // (What a run uses is free as that ends, whatever the clock says.)
        self.here.retain(Hold::is_used);
        self.away.retain(|a| a.until > now);
        let mut line: Vec<usize> = (0..self.waiting.len()).collect();
        line.sort_by_key(|i| (self.waiting[*i].since, self.waiting[*i].id));
        for i in line {
            let w = &self.waiting[i];
            if self.at(&w.ask.name).is_none() && self.enough(&w.ask).is_none() {
                let hold = Hold {
                    given: w.id,
                    ..w.ask.holds(now)
                };
                self.here.push(hold);
                changed = true;
            }
        }
        changed
    }

    /// Since when `ask`'s session waits for that thing, if it left the line just
    /// now.
    fn place_of(&mut self, ask: &Ask, now: i64) -> Option<i64> {
        self.left.retain(|(_, at)| now - at < KEEPS_PLACE_MS);
        let at = self.left.iter().position(|(w, _)| ask.is_again(&w.ask))?;
        Some(self.left.remove(at).0.since)
    }

    /// `ask` gets what it names, from `now` on: free, or its session's already.
    fn enter(&mut self, ask: &Ask, now: i64) -> Result<Hold, Refusal> {
        let got = self.entered(ask, now)?;
        // (That was its turn: it stands behind the others the next time.)
        self.left.retain(|(w, _)| !ask.is_again(&w.ask));
        Ok(got)
    }

    fn entered(&mut self, ask: &Ask, now: i64) -> Result<Hold, Refusal> {
        let Some(i) = self.at(&ask.name) else {
            if let Some(enough) = self.enough(ask) {
                return Err(enough);
            }
            let h = ask.holds(now);
            self.here.push(h.clone());
            return Ok(h);
        };
        let h = &mut self.here[i];
        let (ours, until) = (h.of_session(ask), now + ask.for_ms);
        match &ask.run {
            // Taken again it runs anew.
            None if ours && h.own.is_some() => {
                h.own = Some(until);
                h.note = ask.note.clone().or(h.note.take());
            }
            // A run goes along with its session, and keeps it as long as it lasts.
            Some(run) if ours && (h.own.is_some() || h.has_run(run)) => {
                h.runs.retain(|r| r.0 != *run);
                h.runs.push((run.clone(), until));
            }
            _ => return Err(Refusal::Taken(Box::new(h.clone()))),
        }
        h.given = 0;
        Ok(h.clone())
    }
}

/// What is taken on this computer (`<app data>/machines/holds.json`, 0600), and
/// what its sessions have on others.
#[derive(Debug, Default)]
pub struct Holds {
    path: Option<PathBuf>,
    kept: Mutex<Kept>,
    /// The version that was written last: beside the lock, so that nobody waits
    /// for the disk.
    written: Mutex<u64>,
    /// Something is free, or somebody's.
    changed: tokio::sync::Notify,
}

impl Holds {
    pub fn load(data_dir: Option<&Path>) -> Self {
        let path = data_dir.map(|d| d.join("machines").join("holds.json"));
        let saved: Saved = path
            .as_deref()
            .and_then(crate::persist::read_json)
            .unwrap_or_default();
        let read = |v: Value| serde_json::from_value::<Hold>(v).ok();
        let here = saved.here.into_iter().filter_map(read);
        let here = here.filter(|h| h.own.is_some() && name_of(&h.name).is_some());
        let away = saved.away.into_iter();
        let away = away.filter_map(|v| serde_json::from_value::<Away>(v).ok());
        Self {
            path,
            kept: Mutex::new(Kept {
                here: here.take(KEPT_MAX).collect(),
                away: away.take(KEPT_MAX).collect(),
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    fn lock(&self) -> MutexGuard<'_, Kept> {
        self.kept.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Kept as it is now, and who waits hears of it.
    fn save(&self, mut kept: MutexGuard<'_, Kept>) {
        kept.version += 1;
        let version = kept.version;
        let v = json!({ "here": kept.here, "away": kept.away });
        drop(kept);
        self.changed.notify_waiters();
        let Some(path) = &self.path else { return };
        let mut written = self.written.lock().unwrap_or_else(|p| p.into_inner());
        if version <= *written {
            return; // Somebody wrote a later one meanwhile.
        }
        *written = version;
        if let Err(e) = crate::persist::write_json_private(path, &v) {
            tracing::warn!(error = %e, "what sessions use alone could not be saved");
        }
    }

    /// What is taken here, as of `now`.
    pub fn all(&self, now: i64) -> Vec<Hold> {
        let mut k = self.lock();
        let settled = k.settle(now);
        let all = k.here.clone();
        if settled {
            self.save(k);
        }
        all
    }

    /// `ask`'s, from `now` on ([`Kept::enter`]).
    pub fn take(&self, ask: &Ask, now: i64) -> Result<Hold, Refusal> {
        let mut k = self.lock();
        let settled = k.settle(now);
        let out = k.enter(ask, now);
        if settled || out.is_ok() {
            self.save(k);
        }
        out
    }

    /// [`Self::take`], waiting up to `wait` for its turn while somebody has it,
    /// behind who has waited longer. `tell` hears who has it meanwhile, each time
    /// that is another.
    pub async fn take_in_turn(
        &self,
        ask: &Ask,
        wait: Duration,
        tell: &(dyn Fn(&Hold) + Send + Sync),
    ) -> Result<Hold, Refusal> {
        let mut had: Option<Hold> = None;
        let until = Instant::now() + wait;
        let mut place: Option<Place<'_>> = None;
        loop {
            // (Before the look: what changes after it is heard.)
            let changed = self.changed.notified();
            let theirs = match self.take(ask, m::now()) {
                Err(Refusal::Taken(h)) => *h,
                other => return other,
            };
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(Refusal::Taken(Box::new(theirs)));
            }
            if had.as_ref() != Some(&theirs) {
                tell(&theirs);
                had = Some(theirs);
            }
            if place.is_none() {
                place = Some(self.line_up(ask)?);
                continue; // (It may have been given back just then.)
            }
            tokio::select! {
                _ = changed => {}
                _ = tokio::time::sleep(left.min(LOOK)) => {}
            }
        }
    }

    fn line_up(&self, ask: &Ask) -> Result<Place<'_>, Refusal> {
        let now = m::now();
        let mut k = self.lock();
        if let Some(enough) = k.enough(ask) {
            return Err(enough);
        }
        k.last_id += 1;
        let id = k.last_id;
        let since = k.place_of(ask, now).unwrap_or(now);
        k.waiting.push(Waiter {
            id,
            since,
            ask: ask.clone(),
        });
        Ok(Place { holds: self, id })
    }

    /// Whoever has `name` gives it back: what became of it.
    pub fn give_back(&self, name: &str, session: &str, machine: Option<&str>, now: i64) -> Back {
        let mut k = self.lock();
        let settled = k.settle(now);
        let its = |h: &Hold| h.session == session && h.machine.as_deref() == machine;
        let at = k.at(name).filter(|i| its(&k.here[*i]));
        let back = match at.map(|i| &mut k.here[i]) {
            None => Back::Not,
            Some(h) => match (h.own.take(), h.runs.is_empty()) {
                (None, _) => Back::Not,
                (Some(_), true) => Back::Free,
                (Some(_), false) => Back::WithRun,
            },
        };
        if back != Back::Not || settled {
            k.settle(now);
            self.save(k);
        }
        back
    }

    /// Whoever has `name` has it no more, and neither has a run (a person says
    /// so) — unless it is not as they saw it (`until`): then how it is.
    pub fn free(&self, name: &str, until: Option<i64>, now: i64) -> Result<(), Option<Box<Hold>>> {
        let mut k = self.lock();
        k.settle(now);
        let Some(i) = k.at(name) else {
            return Err(None);
        };
        if until.is_some_and(|u| u != k.here[i].until()) {
            return Err(Some(Box::new(k.here[i].clone())));
        }
        k.here.remove(i);
        k.settle(now);
        self.save(k);
        Ok(())
    }

    /// Run `run` is over: what it alone still used is free.
    fn run_ended(&self, run: &str) {
        let mut k = self.lock();
        for h in &mut k.here {
            h.runs.retain(|r| r.0 != run);
        }
        k.settle(m::now());
        self.save(k);
    }

    /// One of this computer's sessions has something on `machine` until then, or
    /// may have; `None`: no more.
    fn note_away(&self, machine: &str, ask: &Ask, until: Option<i64>) {
        let mut k = self.lock();
        let its = |a: &Away| a.is(machine, &ask.name, &ask.session);
        k.away.retain(|a| !its(a));
        if let Some(until) = until {
            k.away.push(Away {
                machine: machine.to_string(),
                name: ask.name.clone(),
                session: ask.session.clone(),
                until,
                ..Default::default()
            });
        }
        self.save(k);
    }

    /// … gave it back, which `machine` could not be told yet: it is, once it can
    /// be reached ([`sweep`]).
    fn note_back(&self, machine: &str, ask: &Ask, now: i64) {
        let mut k = self.lock();
        for a in &mut k.away {
            if a.is(machine, &ask.name, &ask.session) {
                (a.back, a.told_at) = (true, now);
            }
        }
        self.save(k);
    }

    /// Until when it is noted that a session has `ask`'s name on `machine`.
    fn away_until(&self, machine: &str, ask: &Ask) -> Option<i64> {
        let k = self.lock();
        let mut all = k.away.iter();
        let its = all.find(|a| a.is(machine, &ask.name, &ask.session));
        its.map(|a| a.until)
    }

    /// What sessions that have ended still had here is free but for what runs of
    /// theirs use; what they had elsewhere, or gave back unheard, is returned, to
    /// be said there now. `runs`: whether a session of this computer runs; `may`:
    /// whether a paired computer's sessions may have something here.
    fn without_the_gone(
        &self,
        runs: &dyn Fn(&str) -> bool,
        may: &dyn Fn(&str) -> bool,
        now: i64,
    ) -> Vec<Away> {
        let mut k = self.lock();
        if k.here.is_empty() && k.away.is_empty() {
            k.gone.clear();
            return Vec::new();
        }
        let ours = k.here.iter().filter(|h| h.machine.is_none());
        let mut sessions: Vec<String> = ours.map(|h| h.session.clone()).collect();
        sessions.extend(k.away.iter().map(|a| a.session.clone()));
        sessions.retain(|s| !runs(s));
        sessions.sort();
        sessions.dedup();
        k.gone.retain(|(s, _)| sessions.contains(s));
        for s in sessions {
            if !k.gone.iter().any(|(g, _)| *g == s) {
                k.gone.push((s, now));
            }
        }
        let long = k.gone.iter().filter(|(_, at)| now - at >= GONE_MS);
        let long: Vec<String> = long.map(|(s, _)| s.clone()).collect();
        let mut changed = false;
        for h in &mut k.here {
            let over = match &h.machine {
                Some(machine) => !may(machine),
                None => long.contains(&h.session),
            };
            changed |= over && h.own.take().is_some();
        }
        let mut tell = Vec::new();
        for a in &mut k.away {
            let over = a.back || long.contains(&a.session);
            if over && now - a.told_at >= TELL_AGAIN_MS {
                a.told_at = now;
                tell.push(a.clone());
            }
        }
        if k.settle(now) || changed {
            self.save(k);
        }
        tell
    }

    /// `a`'s computer heard it: there is nothing to say any more.
    fn heard(&self, a: &Away) {
        let mut k = self.lock();
        k.away.retain(|x| !x.is(&a.machine, &a.name, &a.session));
        self.save(k);
    }
}

/// A place in the line for a thing. Who leaves the line before it heard that it is
/// its turn gives that up again. (A session may be back soon: [`Kept::place_of`].)
struct Place<'a> {
    holds: &'a Holds,
    id: u64,
}

impl Drop for Place<'_> {
    fn drop(&mut self) {
        let now = m::now();
        let mut k = self.holds.lock();
        let Some(i) = k.waiting.iter().position(|w| w.id == self.id) else {
            return;
        };
        let w = k.waiting.remove(i);
        let before = k.here.len();
        k.here.retain(|h| h.given != self.id);
        let gave_up = k.here.len() != before;
        let has = |h: &Hold| key(&h.name) == key(&w.ask.name) && h.of_session(&w.ask);
        if w.ask.run.is_none() && !k.here.iter().any(has) {
            k.left.push((w, now));
        }
        if gave_up {
            k.settle(now);
            self.holds.save(k);
        }
    }
}

/// What run `r` uses alone here, as it asks for its turn; `None`: nothing.
pub fn of_run(r: &RunRecord) -> Option<Ask> {
    let ask = Ask {
        name: r.hold.clone()?,
        // (A team's check has no session: each of its runs is its own.)
        session: r.session.clone().unwrap_or_else(|| r.id.clone()),
        by: r.session_title.clone().unwrap_or_else(|| "a run".into()),
        machine: Some(r.machine.clone()),
        run: Some(r.id.clone()),
        note: Some(in_short(&r.program, NAME_MAX)),
        for_ms: i64::try_from(r.timeout_secs).unwrap_or(i64::MAX / 1000) * 1000,
    };
    ask.checked().ok()
}

/// What a run uses alone for as long as it lasts: as this is dropped, no more.
pub struct Turn {
    state: AppState,
    run: String,
}

impl Drop for Turn {
    fn drop(&mut self) {
        self.state.machines.holds.run_ended(&self.run);
    }
}

/// The run `ask` names waits for its turn on what it asks for, however long that
/// takes (its caller ends it sooner), and uses it until it ends. `waits` is told
/// who has it meanwhile, and nobody once it is the run's.
pub async fn for_run(
    state: &AppState,
    ask: Ask,
    waits: &(dyn Fn(Option<String>) + Send + Sync),
) -> Result<Turn, String> {
    let turn = Turn {
        state: state.clone(),
        run: ask.run.clone().unwrap_or_default(),
    };
    let who = |h: &Hold| shown(state, h, ask.machine.as_deref()).used_by();
    let tell = |h: &Hold| waits(Some(who(h)));
    let holds = &state.machines.holds;
    match holds.take_in_turn(&ask, FOREVER, &tell).await {
        Ok(_) => {
            waits(None);
            Ok(turn)
        }
        Err(Refusal::TooMany(why)) => Err(why),
        Err(Refusal::Taken(h)) => Err(format!("{}.", who(&h))),
    }
}

/// What whoever asks hears of a thing somebody has.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Shown {
    pub name: String,
    pub by: String,
    /// The computer that session is on, when it is another one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub on: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    pub since: i64,
    pub until: i64,
    /// It is past that time, and a run still uses it: as the computer says that
    /// keeps it, whose clock may be another.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub past: bool,
}

impl Shown {
    /// As another computer sent it, kept to a sensible size and to what can be
    /// shown.
    pub fn tidy(self) -> Self {
        Self {
            name: in_short(&self.name, NAME_MAX),
            by: in_short(&self.by, NAME_MAX),
            on: self.on.map(|on| in_short(&on, NAME_MAX)),
            note: self.note.map(|note| in_short(&note, NOTE_MAX)),
            ..self
        }
    }

    /// "«test server» is used by shop/tester (on MacBook) until Dec 31, 14:30".
    fn used_by(&self) -> String {
        let on = self.on.as_ref().map(|on| format!(" (on {on})"));
        let until = match self.past {
            true => "a run of its has ended".into(),
            false => clock(self.until),
        };
        format!(
            "«{}» is used by {}{} until {until}",
            self.name,
            self.by,
            on.unwrap_or_default()
        )
    }
}

impl Hold {
    /// As computer `to` (its id; `None`: this one) may hear of it. What a third
    /// computer's session is called, and what it does, is that one's to say.
    /// `here`: this computer's name; `name`: a paired one's.
    fn shown(
        &self,
        to: Option<&str>,
        here: &str,
        name: &dyn Fn(&str) -> String,
        now: i64,
    ) -> Shown {
        let all = Shown {
            name: self.name.clone(),
            by: self.by.clone(),
            on: None,
            note: self.note.clone(),
            since: self.since,
            until: self.until(),
            past: self.until() <= now,
        };
        let on = match (self.machine.as_deref(), to) {
            (None, None) => None,
            (None, Some(_)) => Some(here.to_string()),
            (Some(id), None) => Some(name(id)),
            (Some(id), Some(to)) if id == to => None,
            _ => {
                return Shown {
                    by: "a session of another computer".into(),
                    note: None,
                    ..all
                }
            }
        };
        Shown { on, ..all }
    }
}

fn shown(state: &AppState, h: &Hold, to: Option<&str>) -> Shown {
    let name = |id: &str| m::peer_name(state, id);
    h.shown(to, &m::this_name(state), &name, m::now())
}

/// What is taken here, as computer `to` may hear of it.
pub fn taken_here(state: &AppState, to: Option<&str>) -> Vec<Shown> {
    let all = state.machines.holds.all(m::now());
    all.iter().map(|h| shown(state, h, to)).collect()
}

/// The monitor saw which of this computer's sessions run: what the ended ones
/// had is free, on other computers too. (None counts as gone before every
/// session was read once since the start.)
pub fn sweep(state: &AppState, runs: &dyn Fn(&str) -> bool) {
    sweep_at(state, runs, m::now());
}

/// [`sweep`], as of `now`.
#[doc(hidden)]
pub fn sweep_at(state: &AppState, runs: &dyn Fn(&str) -> bool, now: i64) {
    let ready = *state.first_look.borrow();
    let runs = |s: &str| !ready || runs(s);
    let on = state.machines.enabled();
    let may = |id: &str| {
        let lets = |lan| state.machines.allows(id, Grant::Run, lan);
        on && (lets(true) || lets(false))
    };
    let tell = state.machines.holds.without_the_gone(&runs, &may, now);
    // (While Computers is off here no other one is asked anything: later.)
    for a in tell.into_iter().filter(|_| on) {
        let state = state.clone();
        tokio::spawn(async move {
            let body = json!({ "name": a.name, "session": a.session });
            let path = "/peer/holds/release";
            let out = moves::call(&state, &a.machine, "POST", path, Some(&body), "", ANSWER_IN);
            // (Any answer will do: what it refuses, it frees itself. Without one it
            // is told again, until its time there is over.)
            if out.await.is_ok() {
                state.machines.holds.heard(&a);
            }
        });
    }
}

// ─── the tool ──────────────────────────────────────────────────────────────────

/// What `machine_hold` asks.
#[derive(Clone, Debug, Default)]
pub struct Wanted {
    /// The computer the thing is on; none: this one.
    pub machine: Option<String>,
    pub name: String,
    pub for_ms: i64,
    pub note: Option<String>,
    pub wait_secs: u64,
    pub release: bool,
}

/// The paired computer `named` is, unless it is this one.
fn elsewhere(state: &AppState, named: Option<&str>) -> Result<Option<PeerRecord>, ToolError> {
    let Some(named) = named.map(str::trim).filter(|n| !n.is_empty()) else {
        return Ok(None);
    };
    let own = m::self_id(state).unwrap_or_default();
    if ["here", "this"].contains(&named) || named == own {
        return Ok(None);
    }
    match source::find_machine(state, named) {
        // (A paired one that has the same name is meant, as it is for a run.)
        Err(_) if named.eq_ignore_ascii_case(&m::this_name(state)) => Ok(None),
        found => found.map(Some),
    }
}

/// Nobody who waits has to hear who has it meanwhile.
fn untold(_: &Hold) {}

/// `machine_hold`: the calling session takes a thing for itself, or gives it
/// back.
pub async fn hold(state: &AppState, caller: &Caller, w: Wanted) -> Result<Value, ToolError> {
    let me = crate::mcp::sessions::target::me(state, caller).await?;
    let ask = Ask {
        name: w.name,
        session: me.session.clone(),
        by: me.name.clone(),
        note: w.note,
        for_ms: w.for_ms,
        ..Default::default()
    };
    let ask = ask.checked().map_err(ToolError::invalid)?;
    let wait = Duration::from_secs(w.wait_secs.min(WAIT_MAX_SECS));
    if let Some(peer) = elsewhere(state, w.machine.as_deref())? {
        return hold_there(state, &peer, ask, wait, w.release).await;
    }
    let (holds, name) = (&state.machines.holds, m::this_name(state));
    if w.release {
        let back = holds.give_back(&ask.name, &ask.session, None, m::now());
        return Ok(given_back(&ask.name, &name, back));
    }
    let asked = m::now();
    match holds.take_in_turn(&ask, wait, &untold).await {
        Ok(h) => Ok(taken(&shown(state, &h, None), &name, h.since < asked)),
        Err(Refusal::Taken(h)) => Ok(not_taken(&shown(state, &h, None), &name)),
        Err(Refusal::TooMany(why)) => Err(ToolError::new("too_many", why)),
    }
}

/// … on a paired computer, which keeps it.
async fn hold_there(
    state: &AppState,
    peer: &PeerRecord,
    ask: Ask,
    wait: Duration,
    release: bool,
) -> Result<Value, ToolError> {
    if release {
        return give_back_there(state, peer, &ask).await;
    }
    let name = peer.display_name().to_string();
    if let Some(why) = source::why_not(state, peer) {
        return Err(ToolError::new("not_allowed", why));
    }
    keeps(peer)?;
    let holds = &state.machines.holds;
    // Another computer waits a while for each question: asked again until the
    // time here is over. (It keeps the place in the line meanwhile.)
    let until = Instant::now() + wait;
    let had = holds.away_until(&peer.id, &ask);
    loop {
        let asked = Instant::now();
        let left = until.saturating_duration_since(asked);
        let part = left.min(POLL);
        let mut body = serde_json::to_value(&ask).unwrap_or_default();
        body["waitMs"] = json!(part.as_millis() as u64);
        // (Before it is asked: should its answer be lost, it is given back there
        // all the same once this session has ended.)
        let at_most = m::now() + part.as_millis() as i64 + ask.for_ms;
        holds.note_away(&peer.id, &ask, Some(at_most));
        let v = match put(state, peer, "/peer/holds", &body, part + ANSWER_IN).await {
            Ok(v) => v,
            Err(Unheard::Offline(e)) => return Err(e),
            Err(Unheard::Refused(e)) => {
                holds.note_away(&peer.id, &ask, had);
                return Err(e);
            }
        };
        let h: Shown = serde_json::from_value(v["hold"].clone()).unwrap_or_default();
        let h = h.tidy();
        if v["held"] == true {
            return Ok(taken(&h, &name, v["again"] == true));
        }
        holds.note_away(&peer.id, &ask, None);
        if left <= part {
            return Ok(not_taken(&h, &name));
        }
        // (One that answers at once instead is not asked without a pause.)
        if asked.elapsed() < part / 2 {
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
    }
}

/// … and gives it back there. What that computer cannot hear now, for whatever
/// reason, it hears later: it is not the session's any more.
async fn give_back_there(
    state: &AppState,
    peer: &PeerRecord,
    ask: &Ask,
) -> Result<Value, ToolError> {
    let (holds, name) = (&state.machines.holds, peer.display_name());
    let body = json!({ "name": ask.name, "session": ask.session });
    let heard = match source::why_not(state, peer) {
        Some(why) => Err(Unheard::Offline(ToolError::new("unreachable", why))),
        None => put(state, peer, "/peer/holds/release", &body, ANSWER_IN).await,
    };
    match heard {
        Ok(v) => {
            holds.note_away(&peer.id, ask, None);
            let back = match (v["released"] == true, v["withRun"] == true) {
                (true, true) => Back::WithRun,
                (true, false) => Back::Free,
                _ => Back::Not,
            };
            Ok(given_back(&ask.name, name, back))
        }
        Err(Unheard::Refused(e)) => {
            holds.note_away(&peer.id, ask, None);
            Err(e)
        }
        // (Nothing of it is noted here: there is nothing to give back.)
        Err(Unheard::Offline(_)) if holds.away_until(&peer.id, ask).is_none() => {
            Ok(given_back(&ask.name, name, Back::Not))
        }
        Err(Unheard::Offline(e)) => {
            holds.note_back(&peer.id, ask, m::now());
            Err(ToolError::new(
                "unreachable",
                format!(
                    "{} Mother Claude gives it back for you as soon as it can: do not use it any \
                     more.",
                    e.message
                ),
            ))
        }
    }
}

/// Whether `peer` keeps things for the sessions of this computer.
fn keeps(peer: &PeerRecord) -> Result<(), ToolError> {
    if peer.capabilities.iter().any(|c| c == CAPABILITY) {
        return Ok(());
    }
    Err(ToolError::new(
        "update_needed",
        format!(
            "Update Mother Claude on {}: it keeps nothing for one session alone yet.",
            peer.display_name()
        ),
    ))
}

/// What a run on `peer` is to use alone there, by its name as that computer
/// keeps it.
pub fn there(peer: &PeerRecord, name: &str) -> Result<String, ToolError> {
    keeps(peer)?;
    let ask = Ask {
        name: name.to_string(),
        ..Default::default()
    };
    Ok(ask.checked().map_err(ToolError::invalid)?.name)
}

/// Why another computer did not do as it was asked.
enum Unheard {
    /// It did not answer: nobody knows whether it did.
    Offline(ToolError),
    Refused(ToolError),
}

/// A question to `peer` about what is taken there.
async fn put(
    state: &AppState,
    peer: &PeerRecord,
    path: &str,
    body: &Value,
    within: Duration,
) -> Result<Value, Unheard> {
    let name = peer.display_name();
    let out = moves::call(state, &peer.id, "POST", path, Some(body), "", within).await;
    match out {
        Ok((200, v)) => Ok(v),
        Ok((_, v)) => {
            let e = &v["error"];
            let why = e["message"].as_str().unwrap_or("it did not say why");
            let why = in_short(why, 500);
            let code = e["code"].as_str().unwrap_or("machine_refused");
            let e = ToolError::new(in_short(code, 60), format!("{name}: {why}"));
            Err(Unheard::Refused(e))
        }
        Err(e) => Err(Unheard::Offline(ToolError::new(
            "unreachable",
            format!("{name} can't be reached right now: {e}."),
        ))),
    }
}

/// `again`: the session had it before it asked.
fn taken(h: &Shown, computer: &str, again: bool) -> Value {
    let mut out = json!({
        "held": true,
        "name": h.name,
        "computer": computer,
        "until": clock(h.until),
        "next": "It is yours alone among the sessions that ask. Give it back as soon as you are done \
                 (machine_hold with the same name and release: true); take it again to have it \
                 longer. It ends by itself at its time, and when this session ends.",
    });
    if again {
        out["since"] = json!(clock(h.since));
        out["next"] = json!(format!(
            "This session has had it since {}, and has it until {} now. Was it another agent of \
             yours that took it? Then agree with that one before you use it.",
            clock(h.since),
            clock(h.until)
        ));
    }
    out
}

fn not_taken(h: &Shown, computer: &str) -> Value {
    let mut out = json!({
        "held": false,
        "name": h.name,
        "computer": computer,
        "by": h.by,
        "since": clock(h.since),
        "until": clock(h.until),
        "next": format!(
            "Leave it alone meanwhile. {} Do something else first, or ask again with wait \
             (seconds) for your turn.",
            match h.past {
                true => "Its time is over: a run still uses it, and it is free as that ends.".into(),
                false => format!(
                    "Its time is over in {}, unless who has it takes it longer, gives it back \
                     sooner, or others wait before you.",
                    span_label((h.until - m::now()).max(60_000))
                ),
            }
        ),
    });
    if let Some(on) = &h.on {
        out["on"] = json!(on);
    }
    if let Some(note) = &h.note {
        out["note"] = json!(note);
    }
    out
}

fn given_back(name: &str, computer: &str, back: Back) -> Value {
    let mut out = json!({
        "held": false,
        "name": name,
        "computer": computer,
        "released": back != Back::Not,
    });
    let next = match back {
        Back::Free => return out,
        Back::WithRun => {
            "A run of this session still uses it: it is free for the others once that ends."
        }
        Back::Not => {
            "It was not yours any more: its time was over, or you never had it by this name."
        }
    };
    out["next"] = json!(next);
    out
}

// ─── the routes ────────────────────────────────────────────────────────────────

/// This computer's dashboard: `POST /api/machines/holds/free {name, until?}`, the
/// person frees a thing. (What is taken is in what each computer has:
/// `resources`.)
pub fn api_router() -> Router<AppState> {
    Router::new().route("/machines/holds/free", post(free))
}

/// The sessions of paired computers, each under this one's `run` permission for
/// the computer that asks (`target::running_peer`).
pub fn peer_router() -> Router<AppState> {
    Router::new()
        .route("/peer/holds", post(peer_take))
        .route("/peer/holds/release", post(peer_release))
}

#[derive(Deserialize)]
struct Freed {
    name: String,
    /// The time it had on the screen: somebody else may have it by now.
    #[serde(default)]
    until: Option<i64>,
}

async fn free(
    ManageData(ctx): ManageData,
    State(state): State<AppState>,
    Body(b): Body<Freed>,
) -> ApiResult<Json<Value>> {
    let holds = &state.machines.holds;
    holds
        .free(&b.name, b.until, m::now())
        .map_err(|now| match now {
            None => ApiError::not_found("not_held", "Nobody has that now."),
            Some(h) => ApiError::conflict(
                "hold_changed",
                format!(
                    "That changed meanwhile: {}. Look again.",
                    shown(&state, &h, None).used_by()
                ),
            ),
        })?;
    let name = in_short(&b.name, NAME_MAX);
    note_device_action(&state, &ctx, &format!("freed «{name}» for other sessions"));
    Ok(Json(json!({ "freed": true })))
}

/// `POST /peer/holds`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct TakeBody {
    #[serde(flatten)]
    ask: Ask,
    wait_ms: u64,
}

/// A session of a paired computer takes something here.
async fn peer_take(
    ctx: ClientContext,
    State(state): State<AppState>,
    Body(b): Body<TakeBody>,
) -> ApiResult<Json<Value>> {
    let from = target::running_peer(&state, &ctx)?;
    let refused = |why: String| ApiError::unprocessable("not_taken", why);
    let ask = Ask {
        machine: Some(from.clone()),
        ..b.ask
    };
    if !crate::claude::ids::is_session_id(&ask.session) {
        return Err(refused("Name the session.".into()));
    }
    let ask = ask.checked().map_err(refused)?;
    let wait = Duration::from_millis(b.wait_ms).min(POLL);
    let asked = m::now();
    let shown = |h: &Hold| shown(&state, h, Some(&from));
    match state.machines.holds.take_in_turn(&ask, wait, &untold).await {
        Ok(h) => {
            let again = h.since < asked;
            let hold = shown(&h);
            Ok(Json(json!({ "held": true, "hold": hold, "again": again })))
        }
        Err(Refusal::Taken(h)) => Ok(Json(json!({ "held": false, "hold": shown(&h) }))),
        Err(Refusal::TooMany(why)) => Err(refused(why)),
    }
}

/// `POST /peer/holds/release`.
#[derive(Deserialize)]
struct ReleaseBody {
    name: String,
    session: String,
}

async fn peer_release(
    ctx: ClientContext,
    State(state): State<AppState>,
    Body(b): Body<ReleaseBody>,
) -> ApiResult<Json<Value>> {
    let from = target::running_peer(&state, &ctx)?;
    let holds = &state.machines.holds;
    let back = holds.give_back(&b.name, &b.session, Some(&from), m::now());
    Ok(Json(json!({
        "released": back != Back::Not,
        "withRun": back == Back::WithRun,
    })))
}

#[cfg(test)]
mod tests;
