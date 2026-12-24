//! Admission control (docs/PLAN-BROWSER-AND-TEAMS.md §9, docs/ROUTING.md):
//! whether a role session may start now, and why it waits otherwise.
//!
//! **Contract** (the teams side calls [`admit`] before it launches a role
//! session, with the role sessions it runs now). The types are as fixed
//! before the work began; the decision is:
//!
//! `admit = min(hardware cap, plan-window cap, repository cap, user cap)`,
//! with every reason that holds collected in the user's words:
//!
//! * **Rate limits**: a request Claude rejected on a limit that has not
//!   reset (5 minutes when no reset time was given) stops everything for
//!   that account; a warning about the 5-hour limit in the last 5 minutes
//!   lets only the lead start.
//! * **The 5-hour window** of the account the session runs under: at 85 %
//!   or more only the lead starts, at 95 % or more nothing (both settings).
//!   The weekly per-family windows feed the router instead.
//! * **Your cap** on role sessions running at once (default 3; the lead is
//!   not counted) and **the project's cap** (default 4).
//! * **Memory**: `floor((free − reserve) / per-session estimate)` more fit,
//!   the estimate measured from live sessions (600 MB until then); a lone
//!   session always starts, never more than 16 at once.
//! * **Budgets**: a project whose daily budget is spent starts no more
//!   workers (the lead still starts: a soft alert for it).
//! * **Between teams** ([`before`]): the lead always ahead of workers, then
//!   a worker of the team that runs the fewest here, of those the one that
//!   has waited longest (since its number of workers last changed, so teams
//!   take turns); priorities count inside a team. A worker leaves a free
//!   slot to the ones that go first.
//!
//! A place another team waits for is given back ([`gives_back`]): by a role
//! with nothing to do, and between two tasks by a team that runs more than
//! one that has waited [`SHARE_AFTER_MS`]. A lead with nothing to do gives
//! back the memory it takes.
//!
//! The last decision per (project, role) is kept with its reasons
//! ([`Queue`]) for the Capacity page, which so shows who waits and why
//! without knowing the teams code, and so do the role sessions teams said
//! were running.

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};

use super::host::{self, HostSample};
use super::limits::Limits;
use super::scheduler::{lock, now_ms, RateLimitNote};
use crate::claude::model::Assistant;
use crate::claude::paths;
use crate::state::AppState;

/// The role sessions running at once when nothing else says otherwise: the
/// user's cap's default (§9).
pub const DEFAULT_USER_CAP: usize = 3;

/// A role session the teams side wants to start.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartRequest {
    /// The project folder.
    pub project: String,
    /// The role id.
    pub role: String,
    /// The model it would run on (after [`super::router::choose`]).
    pub model: String,
    /// 0 (highest) … 3.
    #[serde(default)]
    pub priority: u8,
    /// The account it runs under (`None`: the project's default).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    /// The lead (CEO) of a team: admitted ahead of workers.
    #[serde(default)]
    pub lead: bool,
    /// The team it is of (its id): the teams of this computer share its
    /// places. `None`: its project stands for it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub team: Option<String>,
    /// Whose session it is, when it is not Claude's: it takes a place as any
    /// other, and nothing of Claude's plan, of a budget in dollars or of
    /// memory (one Codex runs every conversation) makes it wait.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assistant: Option<Assistant>,
}

/// A role session that runs now (the teams side knows them).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunningWorker {
    pub session_id: String,
    pub project: String,
    pub role: String,
    pub model: String,
    #[serde(default)]
    pub lead: bool,
    /// A role this computer runs for a team on another computer: that
    /// computer's name. It counts here, where it runs (never at the
    /// lead's).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub for_machine: Option<String>,
    /// The team it is of, as [`StartRequest::team`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub team: Option<String>,
}

/// May it start?
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Admission {
    Admit,
    /// Not now: each reason in the user's words ("3 role sessions run
    /// already (your limit)", "Opus weekly usage at 91%").
    Wait {
        reasons: Vec<String>,
    },
}

impl Admission {
    pub fn is_admit(&self) -> bool {
        matches!(self, Self::Admit)
    }
}

/// A waiting entry counts against a free slot only this long after its
/// last ask (a cancelled task must not hold a slot).
pub const YIELD_TTL_MS: i64 = 90_000;
/// A waiting entry not asked again for this long leaves the queue.
pub const WAIT_TTL_MS: i64 = 10 * 60_000;
/// An admitted entry shows as "started" this long.
pub const STARTED_TTL_MS: i64 = 2 * 60_000;
/// A rejection without a reset time holds this long.
pub const REJECTED_HOLD_MS: i64 = 5 * 60_000;
/// A warning about the 5-hour limit holds workers this long.
pub const WARNING_HOLD_MS: i64 = 5 * 60_000;
/// A role with nothing to do keeps its place this long while another team
/// waits for one: its next task often comes right after its last.
pub const GIVE_BACK_AFTER_MS: i64 = 15_000;
/// A team that has waited this long for a place gets one from a team that
/// runs more, between two of its tasks.
pub const SHARE_AFTER_MS: i64 = 10 * 60_000;
/// The next place is given back this long after the last at the earliest
/// (memory that was freed shows only at its next sample).
const GIVE_BACK_EVERY_MS: i64 = 10_000;

/// What the memory rule knows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MemoryFacts {
    pub available: u64,
    pub reserve: u64,
    /// Per role session.
    pub estimate: u64,
    pub measured: bool,
}

/// The signals one decision reads, gathered by [`admit`] (synthetic in
/// tests and the simulation).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Signals {
    pub now: i64,
    /// `None` until the host was sampled (the memory rule then waits).
    pub memory: Option<MemoryFacts>,
    /// The account's 5-hour window: percent used and when it resets.
    pub five_hour: Option<(f64, Option<i64>)>,
    /// The account's newest rate-limit report.
    pub rate: Option<RateLimitNote>,
    /// The project's daily budget: spent and limit (estimated USD).
    pub budget: Option<(f64, f64)>,
    /// The usage guard paused the account (or the model it would run on)
    /// near a plan limit: why, in the user's words (`claude::usage_guard`).
    /// Nothing starts meanwhile.
    pub paused: Option<String>,
}

/// One decision as kept and shown.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueEntry {
    pub project: String,
    pub role: String,
    pub model: String,
    pub priority: u8,
    pub lead: bool,
    /// The team it is of ([`StartRequest::team`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub team: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    /// Whose session it is, when it is not Claude's
    /// ([`StartRequest::assistant`]); it has no account of these then.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub assistant: Option<Assistant>,
    pub admitted: bool,
    /// Why it waits (empty once admitted).
    pub reasons: Vec<String>,
    /// Since when it waits (epoch ms; absent once admitted).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub waiting_since: Option<i64>,
    /// The last decision (epoch ms).
    pub at: i64,
    /// How often teams asked.
    pub asks: u32,
    /// When its team's number of workers here last changed, as far as
    /// somebody saw it ([`Queue::entries`] fills it in).
    #[serde(skip)]
    pub share_at: Option<i64>,
    /// It waits only for a slot to free up (your cap, memory): a worker
    /// with a lower priority leaves a free slot to it.
    #[serde(skip)]
    pub slot_bound: bool,
    /// …and for memory alone: a lead that stops makes room for it too.
    #[serde(skip)]
    pub memory_bound: bool,
}

/// A role session teams said is running.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RoleSession {
    pub session_id: String,
    pub project: String,
    pub role: String,
    pub model: String,
    pub lead: bool,
    pub first_seen: i64,
    pub last_seen: i64,
    /// It runs here for a team on another computer (that computer's name).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub for_machine: Option<String>,
    /// Its cost when first seen (what it spent since is this role's).
    #[serde(skip)]
    pub baseline_usd: Option<f64>,
}

/// The last decision per (project, role) and the role sessions running.
#[derive(Debug, Default)]
pub struct Queue {
    entries: HashMap<(String, String), QueueEntry>,
    pub(crate) roles: HashMap<String, RoleSession>,
    /// The workers each team ran here when last seen, and since when that
    /// many.
    shares: HashMap<String, (usize, i64)>,
    /// When a place was last given back ([`gives_back`]).
    gave_back_at: i64,
}

fn key(project: &str, role: &str) -> (String, String) {
    (paths::path_key(project), role.to_string())
}

/// What tells a team from the others here: its id, else its project.
fn team_key(team: Option<&str>, project: &str) -> String {
    match team {
        Some(t) => t.to_string(),
        None => paths::path_key(project),
    }
}

/// The workers each team runs here.
fn workers_of(running: &[RunningWorker]) -> HashMap<String, usize> {
    let mut out = HashMap::new();
    for w in running.iter().filter(|w| !w.lead) {
        *out.entry(team_key(w.team.as_deref(), &w.project))
            .or_default() += 1;
    }
    out
}

impl QueueEntry {
    fn team_key(&self) -> String {
        team_key(self.team.as_deref(), &self.project)
    }

    /// It waits for nothing but a free slot, and asked for one lately.
    fn waits_for_a_slot(&self, now: i64) -> bool {
        !self.admitted && self.slot_bound && now - self.at <= YIELD_TTL_MS
    }

    fn since(&self) -> i64 {
        self.waiting_since.unwrap_or(self.at)
    }

    /// Since when its team waits with the workers it has: a place it got or
    /// lost meanwhile starts its wait afresh, so teams that run as many
    /// take turns.
    fn turn(&self) -> i64 {
        self.since().max(self.share_at.unwrap_or(i64::MIN))
    }
}

/// The entries of `waiting` that start before `req` as slots free up, in
/// their order: the leads, then a worker of the team that runs the fewest
/// here — of those the one that has waited longest — and so on, each start
/// counted. In its own team the ones more urgent than `req` go first.
fn before<'a>(
    req: &StartRequest,
    running: &[RunningWorker],
    waiting: &'a [QueueEntry],
    now: i64,
) -> Vec<&'a QueueEntry> {
    let me = key(&req.project, &req.role);
    let mine = team_key(req.team.as_deref(), &req.project);
    let mut out: Vec<&QueueEntry> = Vec::new();
    // Each team's, and since when it waits.
    let mut teams: BTreeMap<String, (i64, Vec<&QueueEntry>)> = BTreeMap::new();
    teams.insert(mine.clone(), (now, Vec::new()));
    for w in waiting {
        if key(&w.project, &w.role) == me {
            if !w.admitted {
                let of = teams.entry(mine.clone()).or_insert((now, Vec::new()));
                of.0 = of.0.min(w.turn());
            }
        } else if w.waits_for_a_slot(now) {
            if w.lead {
                out.push(w);
                continue;
            }
            let of = teams.entry(w.team_key()).or_insert((now, Vec::new()));
            of.0 = of.0.min(w.turn());
            of.1.push(w);
        }
    }
    out.sort_by_key(|w| w.since());
    for (team, (_, of)) in teams.iter_mut() {
        if *team == mine {
            of.retain(|w| w.priority < req.priority);
        }
        // The next one last, to be popped.
        of.sort_by(|a, b| (b.priority, b.since(), &b.role).cmp(&(a.priority, a.since(), &a.role)));
    }
    let mut runs = workers_of(running);
    loop {
        let next = teams
            .iter()
            .filter(|(team, (_, of))| **team == mine || !of.is_empty())
            .min_by_key(|(team, (since, _))| {
                (
                    runs.get(*team).copied().unwrap_or(0),
                    *since,
                    (*team).clone(),
                )
            })
            .map(|(team, _)| team.clone());
        let Some(team) = next else {
            return out;
        };
        match teams.get_mut(&team).and_then(|(_, of)| of.pop()) {
            Some(w) => out.push(w),
            // Its own turn.
            None => return out,
        }
        *runs.entry(team).or_default() += 1;
    }
}

/// A role session that may give its place back ([`gives_back`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// A worker with nothing to do.
    Idle,
    /// A worker between two tasks.
    Between,
    /// A lead with nothing to do: your cap does not count it, so only what
    /// waits for memory gains by it.
    Lead,
}

/// Who gets the place `place` of team `team` if it is given back now
/// ([`gives_back`]): another team's role that waits for one, or a lead —
/// between two tasks only once it has waited [`SHARE_AFTER_MS`], and a
/// worker only when its team runs at least two fewer here, or none. A lead
/// goes first, then the team that runs the fewest, then the one that has
/// waited longest.
fn place_for<'a>(
    team: &str,
    place: Place,
    running: &[RunningWorker],
    waiting: &'a [QueueEntry],
    now: i64,
) -> Option<&'a QueueEntry> {
    let runs = workers_of(running);
    let of = |t: &str| runs.get(t).copied().unwrap_or(0);
    waiting
        .iter()
        .filter(|w| w.waits_for_a_slot(now))
        .filter(|w| match place {
            Place::Lead => w.memory_bound,
            _ => w.lead || w.team_key() != team,
        })
        .filter(|w| {
            let theirs = of(&w.team_key());
            place != Place::Between
                || (now - w.turn() >= SHARE_AFTER_MS
                    && (w.lead || theirs == 0 || of(team) > theirs + 1))
        })
        .min_by_key(|w| (!w.lead, of(&w.team_key()), w.turn()))
}

/// Of the starts one pass of the loop asks for, the place in `asks` of the
/// one that asks first: a lead's, then one of the team that runs the fewest
/// workers here — of those the one that has waited longest, as `waiting`
/// knows — its most urgent.
fn first_ask(
    asks: &[StartRequest],
    running: &[RunningWorker],
    waiting: &[QueueEntry],
    now: i64,
) -> Option<usize> {
    let runs = workers_of(running);
    let team = |a: &StartRequest| team_key(a.team.as_deref(), &a.project);
    let mut since: HashMap<String, i64> = HashMap::new();
    for w in waiting.iter().filter(|w| !w.admitted) {
        let of = since.entry(w.team_key()).or_insert(now);
        *of = (*of).min(w.turn());
    }
    asks.iter()
        .enumerate()
        .min_by_key(|(_, a)| {
            let team = team(a);
            (
                !a.lead,
                runs.get(&team).copied().unwrap_or(0),
                since.get(&team).copied().unwrap_or(now),
                team,
                a.priority,
            )
        })
        .map(|(i, _)| i)
}

impl Queue {
    /// How many workers each team runs here now ([`QueueEntry::share_at`]).
    fn note_shares(&mut self, running: &[RunningWorker], now: i64) {
        let runs = workers_of(running);
        for (team, share) in self.shares.iter_mut() {
            let n = runs.get(team).copied().unwrap_or(0);
            if share.0 != n {
                *share = (n, now);
            }
        }
        for (team, n) in runs {
            self.shares.entry(team).or_insert((n, now));
        }
        let entries = &self.entries;
        self.shares
            .retain(|team, (n, _)| *n > 0 || entries.values().any(|e| e.team_key() == *team));
    }

    /// [`gives_back`] at `now`: who gets the place, kept as given.
    fn give_back(
        &mut self,
        team: &str,
        place: Place,
        running: &[RunningWorker],
        now: i64,
    ) -> Option<String> {
        self.note_shares(running, now);
        if now - self.gave_back_at < GIVE_BACK_EVERY_MS {
            return None;
        }
        let waiting = self.entries();
        let next = place_for(team, place, running, &waiting, now)?;
        // (Told to wait since the last place was given back.)
        if next.at <= self.gave_back_at {
            return None;
        }
        self.gave_back_at = now;
        let project = project_name(&next.project);
        Some(match next.lead {
            true => format!("the lead of {project}"),
            false => format!("{} in {project}", next.role),
        })
    }

    /// Of the roles of the teams `teams`, only the ones in `asks` still wait:
    /// nobody leaves a place to one that asks for none any more.
    fn only_wait(&mut self, teams: &[String], asks: &[StartRequest]) {
        self.entries.retain(|k, e| {
            e.admitted
                || !e.team.as_ref().is_some_and(|t| teams.contains(t))
                || asks.iter().any(|a| key(&a.project, &a.role) == *k)
        });
    }

    /// Every entry, waiting first (longest first), then started.
    pub fn entries(&self) -> Vec<QueueEntry> {
        let mut out: Vec<QueueEntry> = self
            .entries
            .values()
            .map(|e| QueueEntry {
                share_at: self.shares.get(&e.team_key()).map(|(_, at)| *at),
                ..e.clone()
            })
            .collect();
        out.sort_by(|a, b| {
            a.admitted
                .cmp(&b.admitted)
                .then(a.waiting_since.cmp(&b.waiting_since))
                .then(b.at.cmp(&a.at))
        });
        out
    }

    /// The role sessions running, by project then role.
    pub fn roles(&self) -> Vec<RoleSession> {
        let mut out: Vec<RoleSession> = self.roles.values().cloned().collect();
        out.sort_by(|a, b| (&a.project, &a.role).cmp(&(&b.project, &b.role)));
        out
    }

    fn remember(&mut self, req: &StartRequest, account: &str, verdict: &Verdict, now: i64) {
        let entry = self
            .entries
            .entry(key(&req.project, &req.role))
            .or_insert_with(|| QueueEntry {
                project: req.project.clone(),
                role: req.role.clone(),
                model: req.model.clone(),
                priority: req.priority,
                lead: req.lead,
                team: None,
                account: None,
                assistant: None,
                admitted: false,
                reasons: Vec::new(),
                waiting_since: None,
                at: now,
                asks: 0,
                share_at: None,
                slot_bound: false,
                memory_bound: false,
            });
        entry.model = req.model.clone();
        entry.priority = req.priority;
        entry.lead = req.lead;
        entry.team.clone_from(&req.team);
        entry.account = req.assistant.is_none().then(|| account.to_string());
        entry.assistant = req.assistant;
        entry.at = now;
        entry.asks = entry.asks.saturating_add(1);
        match &verdict.admission {
            Admission::Admit => {
                entry.admitted = true;
                entry.reasons.clear();
                entry.waiting_since = None;
                entry.slot_bound = false;
                entry.memory_bound = false;
            }
            Admission::Wait { reasons } => {
                if entry.admitted || entry.waiting_since.is_none() {
                    entry.waiting_since = Some(now);
                }
                entry.admitted = false;
                entry.reasons = reasons.clone();
                entry.slot_bound = verdict.slot_bound;
                entry.memory_bound = verdict.memory_bound;
            }
        }
    }

    fn note_running(
        &mut self,
        running: &[RunningWorker],
        now: i64,
        cost_of: impl Fn(&str) -> Option<f64>,
    ) {
        for w in running {
            if !crate::claude::ids::is_session_id(&w.session_id) {
                continue;
            }
            let r = self
                .roles
                .entry(w.session_id.clone())
                .or_insert_with(|| RoleSession {
                    session_id: w.session_id.clone(),
                    project: w.project.clone(),
                    role: w.role.clone(),
                    model: w.model.clone(),
                    lead: w.lead,
                    first_seen: now,
                    last_seen: now,
                    for_machine: w.for_machine.clone(),
                    baseline_usd: cost_of(&w.session_id),
                });
            r.project = w.project.clone();
            r.role = w.role.clone();
            r.model = w.model.clone();
            r.lead = w.lead;
            r.for_machine = w.for_machine.clone();
            r.last_seen = now;
        }
    }

    /// Waiting entries older than [`WAIT_TTL_MS`], started ones older than
    /// [`STARTED_TTL_MS`], and role sessions that ended (or were not heard
    /// of for a day) go.
    pub fn forget_stale(&mut self, now: i64, live: impl Fn(&str) -> Option<bool>) {
        self.entries.retain(|_, e| {
            let ttl = if e.admitted {
                STARTED_TTL_MS
            } else {
                WAIT_TTL_MS
            };
            now - e.at <= ttl
        });
        self.roles.retain(|id, r| {
            let ended = live(id) == Some(false) && now - r.last_seen > 60_000;
            !ended && now - r.last_seen <= 24 * 60 * 60_000
        });
    }
}

/// A decision and whether it waits only for a free slot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verdict {
    pub admission: Admission,
    pub slot_bound: bool,
    /// It waits for memory and nothing else.
    pub memory_bound: bool,
}

/// "1.1 GB", "600 MB".
pub fn bytes_label(b: u64) -> String {
    if b >= host::GIB {
        format!("{:.1} GB", b as f64 / host::GIB as f64)
    } else {
        format!("{} MB", b / host::MIB)
    }
}

/// "just now", "4 min", "1 h 5 min".
pub fn span_label(ms: i64) -> String {
    let mins = (ms.max(0) + 30_000) / 60_000;
    match mins {
        0 => "less than a minute".into(),
        m if m < 60 => format!("{m} min"),
        m if m % 60 == 0 => format!("{} h", m / 60),
        m => format!("{} h {} min", m / 60, m % 60),
    }
}

/// A limit's name in words.
pub fn limit_label(limit: Option<&str>) -> &'static str {
    match limit {
        Some("five_hour") => "the 5-hour limit",
        Some("seven_day") => "the weekly limit",
        Some("seven_day_opus") => "the Opus weekly limit",
        Some("seven_day_sonnet") => "the Sonnet weekly limit",
        _ => "a usage limit",
    }
}

fn pct_label(p: f64) -> String {
    if p.fract() == 0.0 {
        format!("{p:.0}")
    } else {
        format!("{p:.1}")
    }
}

/// The last folder of a project path ("mother-claude").
pub fn project_name(project: &str) -> String {
    paths::last_component(project)
        .filter(|n| !n.is_empty())
        .unwrap_or(project)
        .to_string()
}

/// Whether a rejection still holds at `now`.
pub fn rejection_holds(note: &RateLimitNote, now: i64) -> bool {
    note.is_rejected()
        && match note.resets_at {
            Some(r) if r > note.at => now < r,
            _ => now - note.at < REJECTED_HOLD_MS,
        }
}

/// Whether a 5-hour warning still holds workers at `now`.
pub fn warning_holds(note: &RateLimitNote, now: i64) -> bool {
    note.is_warning()
        && now - note.at < WARNING_HOLD_MS
        && matches!(note.limit.as_deref(), None | Some("five_hour"))
}

/// The project has as many workers as its user lets it have.
fn project_cap_reason(
    limits: &Limits,
    req: &StartRequest,
    running: &[RunningWorker],
) -> Option<String> {
    let cap = limits.project_cap_for(&req.project);
    let its = |w: &&RunningWorker| !w.lead && paths::same_path(&w.project, &req.project);
    let here = running.iter().filter(its).count();
    (!req.lead && here >= cap).then(|| {
        format!(
            "{here} role session{} run in {} already (its limit is {cap})",
            if here == 1 { "" } else { "s" },
            project_name(&req.project)
        )
    })
}

/// The project has spent what its user lets it spend a day (`budget`: spent,
/// and the limit).
fn project_budget_reason(budget: Option<(f64, f64)>, req: &StartRequest) -> Option<String> {
    let (spent, limit) = budget.filter(|(_, l)| *l > 0.0)?;
    (!req.lead && spent >= limit).then(|| {
        format!(
            "{}'s daily budget is spent (${spent:.2} of ${limit:.2}, estimated)",
            project_name(&req.project)
        )
    })
}

/// What its user set for the project of `req`, when that holds it back: its
/// limit on workers, its daily budget. They hold wherever Mother Claude
/// would have it run, and another computer knows nothing of them.
pub(crate) fn project_holds(
    state: &AppState,
    req: &StartRequest,
    running: &[RunningWorker],
) -> Vec<String> {
    let account = account_for(state, req.account.as_deref(), &req.project);
    let budget = signals_for(state, req, &account, now_ms()).budget;
    let cap = project_cap_reason(&state.scheduler.limits(), req, running);
    cap.into_iter()
        .chain(project_budget_reason(budget, req))
        .collect()
}

/// The decision itself: pure, every signal given.
pub fn decide(
    limits: &Limits,
    s: &Signals,
    req: &StartRequest,
    running: &[RunningWorker],
    waiting: &[QueueEntry],
) -> Verdict {
    let mut reasons: Vec<String> = Vec::new();
    let mut slot_reasons = 0usize;
    let now = s.now;

    // Paused near a plan limit: nothing starts, the lead neither.
    if let Some(why) = &s.paused {
        reasons.push(why.clone());
    }

    // Rate limits: a rejection stops everyone; a warning, the workers.
    if let Some(note) = &s.rate {
        if rejection_holds(note, now) {
            let reset = match note.resets_at.filter(|r| *r > now) {
                Some(r) => format!(" (it resets in {})", span_label(r - now)),
                None => String::new(),
            };
            reasons.push(format!(
                "Claude refused a request {} ago on {}{reset}",
                span_label(now - note.at),
                limit_label(note.limit.as_deref())
            ));
        } else if !req.lead && warning_holds(note, now) {
            reasons.push(format!(
                "Claude warned {} ago that {} is near; only the lead starts for 5 minutes",
                span_label(now - note.at),
                limit_label(note.limit.as_deref())
            ));
        }
    }

    // The 5-hour window.
    if let Some((pct, resets_at)) = s.five_hour {
        let reset = match resets_at.filter(|r| *r > now) {
            Some(r) => format!(", it resets in {}", span_label(r - now)),
            None => String::new(),
        };
        if pct >= limits.stop_pct {
            reasons.push(format!(
                "the 5-hour usage window is at {} % (nothing starts at {} % or more{reset})",
                pct_label(pct),
                pct_label(limits.stop_pct)
            ));
        } else if !req.lead && pct >= limits.lead_only_pct {
            reasons.push(format!(
                "the 5-hour usage window is at {} % (at {} % or more only the lead starts{reset})",
                pct_label(pct),
                pct_label(limits.lead_only_pct)
            ));
        }
    }

    let workers = running.iter().filter(|w| !w.lead).count();
    let all_roles = running.len();

    // Your cap (workers only: the lead is not counted).
    let free_user = limits.user_cap.saturating_sub(workers);
    if !req.lead && free_user == 0 {
        reasons.push(format!(
            "{workers} role session{} run already (your limit is {})",
            if workers == 1 { "" } else { "s" },
            limits.user_cap
        ));
        slot_reasons += 1;
    }

    // The project's cap (workers in the same project).
    reasons.extend(project_cap_reason(limits, req, running));

    // Memory headroom.
    let mut free_mem = usize::MAX;
    let mut memory_bound = false;
    if let Some(m) = s.memory {
        let headroom = host::headroom(m.available, m.reserve, m.estimate);
        let cap = host::hardware_cap(all_roles, headroom);
        free_mem = cap.saturating_sub(all_roles);
        if free_mem == 0 {
            reasons.push(format!(
                "only {} of memory free (a role session needs about {}{}, and {} stay free)",
                bytes_label(m.available),
                bytes_label(m.estimate),
                if m.measured { " as measured" } else { "" },
                bytes_label(m.reserve)
            ));
            slot_reasons += 1;
            memory_bound = true;
        }
    }

    // The project's daily budget: workers only.
    reasons.extend(project_budget_reason(s.budget, req));

    // Between teams: a worker leaves a free slot to the ones that go first.
    if reasons.is_empty() && !req.lead {
        let ahead = before(req, running, waiting, now);
        let slots = free_user.min(free_mem);
        if let Some(first) = ahead.first().filter(|_| ahead.len() >= slots) {
            let mine = team_key(req.team.as_deref(), &req.project);
            let other = |w: &QueueEntry| !w.lead && w.team_key() != mine;
            let project = project_name(&first.project);
            let who = match first {
                w if w.lead => format!("the lead of {project}"),
                w if other(w) => format!("{} in {project}", w.role),
                w => format!("{} in {project} (P{})", w.role, w.priority),
            };
            let why = match other(first) {
                false => "",
                true => {
                    let runs = workers_of(running);
                    let of = |t: &str| runs.get(t).copied().unwrap_or(0);
                    match of(&first.team_key()) < of(&mine) {
                        true => ": its team runs fewer role sessions",
                        false => ": its team has waited longer",
                    }
                }
            };
            reasons.push(match ahead.len() {
                1 => format!("{who} waits for the same slot and goes first{why}"),
                n => format!(
                    "{n} role sessions wait for the same slots and go before it ({who} first{why})"
                ),
            });
            slot_reasons += 1;
        }
    }

    let slot_bound = !reasons.is_empty() && slot_reasons == reasons.len();
    let memory_bound = memory_bound && reasons.len() == 1;
    Verdict {
        admission: if reasons.is_empty() {
            Admission::Admit
        } else {
            Admission::Wait { reasons }
        },
        slot_bound,
        memory_bound,
    }
}

/// What memory looks like for admission, from a sample and the settings.
pub fn memory_facts(sample: &HostSample, limits: &Limits) -> Option<MemoryFacts> {
    if !sample.sampled() {
        return None;
    }
    let (measured_estimate, measured) = host::session_estimate(&sample.sessions);
    let (estimate, measured) = match limits.session_mb {
        Some(mb) => (mb.saturating_mul(host::MIB), false),
        None => (measured_estimate, measured),
    };
    Some(MemoryFacts {
        available: sample.available_memory,
        reserve: limits.reserve_bytes(),
        estimate,
        measured,
    })
}

/// The account a request runs under: the one it names (when it is one),
/// else the project's default.
pub fn account_for(state: &AppState, req_account: Option<&str>, project: &str) -> String {
    req_account
        .map(str::trim)
        .filter(|a| state.accounts.get(a).is_some())
        .map(str::to_string)
        .unwrap_or_else(|| state.accounts.account_for_cwd(project))
}

/// The account's 5-hour window: percent used and its reset.
pub fn five_hour_of(state: &AppState, account: &str) -> Option<(f64, Option<i64>)> {
    let usage = crate::claude::usage::current_for(state, account);
    if !usage.available {
        return None;
    }
    usage
        .windows
        .iter()
        .find(|w| w.key == "five_hour")
        .map(|w| (w.pct, w.resets_at))
}

/// Gather what a decision about `req` reads now.
pub fn signals_for(state: &AppState, req: &StartRequest, account: &str, now: i64) -> Signals {
    if req.assistant.is_some() {
        // Its own plan was asked before (`launcher::start_role`).
        return Signals {
            now,
            ..Signals::default()
        };
    }
    let limits = state.scheduler.limits();
    Signals {
        now,
        memory: memory_facts(&state.scheduler.host.last(), &limits),
        five_hour: five_hour_of(state, account),
        rate: state.scheduler.newest_rate(account),
        budget: limits
            .project_budget(&req.project)
            .map(|limit| (state.scheduler.spend().project_today(&req.project), limit)),
        paused: crate::claude::usage_guard::admission_reason(state, account, &req.model, now),
    }
}

/// Decide whether `req` may start while `running` run.
pub fn admit(state: &AppState, req: &StartRequest, running: &[RunningWorker]) -> Admission {
    consider(state, req, running).admission
}

/// [`admit`], and whether what it waits for is this computer's room alone:
/// another one may have some. What its user set for a project, or a plan has
/// left, holds wherever it runs.
pub(crate) fn consider(state: &AppState, req: &StartRequest, running: &[RunningWorker]) -> Verdict {
    let now = now_ms();
    let account = account_for(state, req.account.as_deref(), &req.project);
    let signals = signals_for(state, req, &account, now);
    let limits = state.scheduler.limits();
    let spend = state.scheduler.spend();
    let mut queue = lock(&state.scheduler.queue);
    queue.note_running(running, now, |id| spend.session_cost(id));
    queue.note_shares(running, now);
    let waiting = queue.entries();
    let verdict = decide(&limits, &signals, req, running, &waiting);
    queue.remember(req, &account, &verdict, now);
    drop(queue);
    if let Admission::Wait { reasons } = &verdict.admission {
        tracing::debug!(project = %req.project, role = %req.role, ?reasons, "role session waits");
    }
    verdict
}

/// Whether a role session of team `team` that runs here (`place`) stops now
/// for one that waits for its place. In the user's words, who gets it
/// ("reviewer in shop"). One place at a time: the next once the one who
/// waits has asked again.
pub fn gives_back(
    state: &AppState,
    team: &str,
    place: Place,
    running: &[RunningWorker],
) -> Option<String> {
    lock(&state.scheduler.queue).give_back(team, place, running, now_ms())
}

/// Whether another team waits here for the place of a worker of team `team`
/// ([`gives_back`]): once it has nothing to do, and between two tasks too.
/// For a role this computer runs for a team elsewhere, whose own computer
/// stops it.
pub fn place_wanted(state: &AppState, team: &str, running: &[RunningWorker]) -> (bool, bool) {
    let now = now_ms();
    let mut queue = lock(&state.scheduler.queue);
    queue.note_shares(running, now);
    let waiting = queue.entries();
    let wanted = |place| place_for(team, place, running, &waiting, now).is_some();
    (wanted(Place::Idle), wanted(Place::Between))
}

/// The loop's pass over `teams` (their ids) asks for these starts and no
/// others: a role of theirs that waited and asks no more (its team paused
/// or stopped, its task taken by another) leaves the queue.
pub fn only_wait(state: &AppState, teams: &[String], asks: &[StartRequest]) {
    lock(&state.scheduler.queue).only_wait(teams, asks);
}

/// [`first_ask`] with the queue as it is: the starts of one pass of the
/// loop, in the order this computer's places are shared.
pub fn asks_first(
    state: &AppState,
    asks: &[StartRequest],
    running: &[RunningWorker],
) -> Option<usize> {
    let now = now_ms();
    let mut queue = lock(&state.scheduler.queue);
    queue.note_shares(running, now);
    first_ask(asks, running, &queue.entries(), now)
}

/// Whoever waits has waited `ms` longer, and the last place was given back
/// as much earlier (tests).
#[doc(hidden)]
pub fn age_for_test(state: &AppState, ms: i64) {
    let mut queue = lock(&state.scheduler.queue);
    for e in queue.entries.values_mut() {
        e.waiting_since = e.waiting_since.map(|t| t - ms);
    }
    for share in queue.shares.values_mut() {
        share.1 -= ms;
    }
    queue.gave_back_at -= ms;
}

/// Drop stale queue entries and ended role sessions, and give a role
/// session (or a task) reported before its session's cost was known its
/// baseline now (the loop).
pub fn forget_stale(state: &AppState, now: i64) {
    let spend = state.scheduler.spend();
    {
        let mut queue = lock(&state.scheduler.queue);
        queue.forget_stale(now, |id| spend.is_live(id));
        for r in queue
            .roles
            .values_mut()
            .filter(|r| r.baseline_usd.is_none())
        {
            r.baseline_usd = spend.session_cost(&r.session_id);
        }
    }
    for t in lock(&state.scheduler.tasks)
        .values_mut()
        .filter(|t| t.baseline_usd.is_none())
    {
        t.baseline_usd = spend.session_cost(&t.session_id);
    }
}

#[cfg(test)]
mod tests;
