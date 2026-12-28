//! A team's activity and the cost of its goals (docs/TEAMS.md "Activity and
//! cost").
//!
//! `GET /api/teams/{id}/activity` merges what happened on its board (every
//! task's and goal's history — rulings and verdicts among them — and its
//! holders' progress notes), its thread, and the audit's `team.*` lines that
//! name it, newest first, a page at a time. The audit's lines that say again
//! what the board's history or the thread holds (`team.task.*`,
//! `team.goal.*`, `team.message`) and a role elsewhere's every board call
//! (`team.remote.board`) are left out. `GET /api/teams/{id}/costs` adds its
//! board's task ends up by goal ([`reports::goals`]): estimates, shown and
//! never a stop. Both are read, never kept: nothing new is stored. (`GET
//! /api/teams/events` is something else: Claude Code's own agent teams, seen
//! through hooks.)

use std::collections::{BTreeMap, HashMap};

use axum::extract::{Path, Query, State};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::board::{self, Board, GoalStatus};
use super::reports::{self, GoalCost};
use super::routes::team_of;
use super::teams::Team;
use super::thread::{Message, USER};
use crate::server::auth::Authed;
use crate::server::devices::audit::AuditEntry;
use crate::server::error::{ApiError, ApiResult};
use crate::state::AppState;

/// The events of a page unless fewer are asked for, and the most.
pub const PAGE: usize = 50;
pub const PAGE_MAX: usize = 200;
/// The characters of a note or a message an event quotes.
const QUOTE_CHARS: usize = 280;
/// The characters of an audit line's fact, and the items of a list.
const FACT_CHARS: usize = 200;
const FACT_ITEMS: usize = 20;

/// The audit's lines the activity leaves out: the board's history and the
/// thread say the same, or (a role elsewhere's board calls) too often to
/// read; the templates' and the new projects' lines belong to no team.
const LEFT_OUT: &[&str] = &[
    "team.task.",
    "team.goal.",
    "team.start.",
    "team.message",
    "team.remote.board",
    "team.template.",
    "team.project.",
];

/// The facts of an audit line the activity shows: none of them a path, a
/// hash or a person's text.
const FACTS: &[&str] = &[
    "now",
    "fields",
    "outcome",
    "lateMs",
    "enabled",
    "state",
    "exit",
    "ms",
    "run",
    "tool",
    "source",
    "resumed",
    "inPlace",
    "delivered",
    "why",
    "there",
    "later",
    "branch",
    "commits",
    "files",
    "call",
    "request",
    "error",
    "owned",
    "session",
    "computer",
    "minutes",
    "quick",
    "spread",
    "unasked",
];

/// What an event is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EventKind {
    /// A task's history, or a progress note of its holder.
    Task,
    /// A goal's history.
    Goal,
    /// A message of the team's thread.
    Message,
    /// The team itself: its start, pause, roles, settings, routines, gate
    /// and guard, and its roles on other computers (the audit's lines).
    Team,
}

impl EventKind {
    fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "task" => Self::Task,
            "goal" => Self::Goal,
            "message" => Self::Message,
            "team" => Self::Team,
            _ => return None,
        })
    }
}

/// One thing that happened.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    pub at: i64,
    pub kind: EventKind,
    /// Who did it, as the board's history names them: `user (desktop)`, a
    /// role (`dev`, `dev (lead)`), `Mother Claude`.
    pub by: String,
    /// What happened: a history's action (`created`, `status`, `verdict`,
    /// …), `note`, `message`, or the audit's action without `team.`
    /// (`start`, `role.add`, `routine.run`, `guard.deny`, …).
    pub action: String,
    /// The history's detail, or the note's or the message's text (its first
    /// [`QUOTE_CHARS`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub task: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub goal: Option<u64>,
    /// The task's, the goal's or the routine's title.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The role an audit line is about.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    /// Whom a message is for: a role, or `all`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
    /// An audit line's facts ([`FACTS`]; `file`: the name of the file a
    /// guard refused, `computer`: the other computer's name, `routine`:
    /// the routine's id).
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub facts: BTreeMap<String, Value>,
}

impl Event {
    fn new(at: i64, kind: EventKind, by: String, action: &str) -> Self {
        Self {
            at,
            kind,
            by,
            action: action.to_string(),
            detail: None,
            task: None,
            goal: None,
            title: None,
            role: None,
            to: None,
            facts: BTreeMap::new(),
        }
    }
}

/// Which kinds a request asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Kinds {
    task: bool,
    goal: bool,
    message: bool,
    team: bool,
}

impl Kinds {
    const ALL: Self = Self {
        task: true,
        goal: true,
        message: true,
        team: true,
    };

    /// `task,goal`, …: every kind when none is named; `None` when one is
    /// unknown.
    fn parse(s: Option<&str>) -> Option<Self> {
        let names: Vec<&str> = s
            .unwrap_or("")
            .split(',')
            .map(str::trim)
            .filter(|n| !n.is_empty())
            .collect();
        if names.is_empty() {
            return Some(Self::ALL);
        }
        let mut k = Self {
            task: false,
            goal: false,
            message: false,
            team: false,
        };
        for n in names {
            match EventKind::parse(n)? {
                EventKind::Task => k.task = true,
                EventKind::Goal => k.goal = true,
                EventKind::Message => k.message = true,
                EventKind::Team => k.team = true,
            }
        }
        Some(k)
    }
}

/// A text as an event quotes it: on one line, its first [`QUOTE_CHARS`].
fn quote(text: &str, max: usize) -> String {
    let one: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match one.char_indices().nth(max) {
        Some((cut, _)) => format!("{}…", one[..cut].trim_end()),
        None => one,
    }
}

/// Newest first, `limit` of them — and the rest of the last one's
/// millisecond, so the next page (before that time) misses none; whether
/// older ones are left. Within one millisecond, the later gathered first.
fn page<T>(mut items: Vec<T>, limit: usize, at: impl Fn(&T) -> i64) -> (Vec<T>, bool) {
    items.reverse();
    items.sort_by_key(|i| std::cmp::Reverse(at(i)));
    let mut end = limit.min(items.len());
    while end > 0 && end < items.len() && at(&items[end]) == at(&items[end - 1]) {
        end += 1;
    }
    let more = end < items.len();
    items.truncate(end);
    (items, more)
}

/// Where a board's event is: a task's history line or progress note, a
/// goal's history line (indexes into the board).
#[derive(Debug, Clone, Copy)]
enum On {
    History(usize, usize),
    Note(usize, usize),
    Goal(usize, usize),
}

/// The newest page of the board's events before `before`, and whether
/// older ones are left. Only the page's events are made: a board holds
/// thousands of tasks.
fn board_page(b: &Board, kinds: Kinds, before: Option<i64>, limit: usize) -> (Vec<Event>, bool) {
    let mut refs: Vec<(i64, On)> = Vec::new();
    if kinds.task {
        for (ti, t) in b.tasks.iter().enumerate() {
            refs.extend(
                t.history
                    .iter()
                    .enumerate()
                    .map(|(i, h)| (h.at, On::History(ti, i))),
            );
            refs.extend(
                t.progress
                    .iter()
                    .enumerate()
                    .map(|(i, n)| (n.at, On::Note(ti, i))),
            );
        }
    }
    if kinds.goal {
        for (gi, g) in b.goals.iter().enumerate() {
            refs.extend(
                g.history
                    .iter()
                    .enumerate()
                    .map(|(i, h)| (h.at, On::Goal(gi, i))),
            );
        }
    }
    refs.retain(|(at, _)| before.is_none_or(|b| *at < b));
    let (refs, more) = page(refs, limit, |r| r.0);
    let events = refs
        .into_iter()
        .map(|(_, on)| match on {
            On::History(ti, i) => {
                let (t, h) = (&b.tasks[ti], &b.tasks[ti].history[i]);
                Event {
                    detail: h.detail.clone(),
                    task: Some(t.id),
                    goal: t.goal_id,
                    title: Some(t.title.clone()),
                    ..Event::new(h.at, EventKind::Task, h.by.clone(), &h.action)
                }
            }
            On::Note(ti, i) => {
                let (t, n) = (&b.tasks[ti], &b.tasks[ti].progress[i]);
                Event {
                    detail: Some(quote(&n.text, QUOTE_CHARS)),
                    task: Some(t.id),
                    goal: t.goal_id,
                    title: Some(t.title.clone()),
                    ..Event::new(n.at, EventKind::Task, n.by.clone(), "note")
                }
            }
            On::Goal(gi, i) => {
                let (g, h) = (&b.goals[gi], &b.goals[gi].history[i]);
                Event {
                    detail: h.detail.clone(),
                    goal: Some(g.id),
                    title: Some(g.title.clone()),
                    ..Event::new(h.at, EventKind::Goal, h.by.clone(), &h.action)
                }
            }
        })
        .collect();
    (events, more)
}

/// A role as the board's history names it: its lead with `(lead)`.
fn role_label(team: &Team, role: &str) -> String {
    match team.lead() {
        Some(l) if l.id == role => format!("{role} (lead)"),
        _ => role.to_string(),
    }
}

/// The thread's messages as events, oldest first.
fn thread_events(team: &Team, messages: &[Message], before: Option<i64>) -> Vec<Event> {
    messages
        .iter()
        .filter(|m| before.is_none_or(|b| m.at < b))
        .map(|m| {
            let by = if m.from == USER {
                format!("user ({})", m.by.as_deref().unwrap_or("desktop"))
            } else if m.from_team.is_some() {
                m.from.clone()
            } else {
                role_label(team, &m.from)
            };
            Event {
                detail: Some(quote(&m.text, QUOTE_CHARS)),
                task: m.task,
                to: Some(m.to.clone()),
                ..Event::new(m.at, EventKind::Message, by, "message")
            }
        })
        .collect()
}

/// One fact as the activity shows it: a word, a number, a yes or no, or a
/// list of words; anything else is left out.
fn fact(v: &Value) -> Option<Value> {
    match v {
        Value::Bool(_) | Value::Number(_) => Some(v.clone()),
        Value::String(s) => Some(json!(quote(s, FACT_CHARS))),
        Value::Array(items) => Some(Value::Array(
            items
                .iter()
                .filter_map(Value::as_str)
                .take(FACT_ITEMS)
                .map(|s| json!(quote(s, FACT_CHARS)))
                .collect(),
        )),
        _ => None,
    }
}

/// Who did what an audit line records, as the board's history names them.
fn audit_by(team: &Team, e: &AuditEntry, device: &dyn Fn(&str) -> Option<String>) -> String {
    let said = |k: &str| {
        e.detail
            .as_ref()
            .and_then(|d| d.get(k))
            .and_then(Value::as_str)
            .map(str::to_string)
    };
    match e.principal.as_deref() {
        Some("desktop") => "user (desktop)".into(),
        Some("device") => format!(
            "user ({})",
            e.device_id
                .as_deref()
                .and_then(device)
                .unwrap_or_else(|| "a paired device".into())
        ),
        // A routine, a gate's run, a role on another computer: Mother
        // Claude did it.
        Some("routine" | "system") | None => "Mother Claude".into(),
        // The lead asked (`by`), or a role's session did it (`role`).
        Some("session") => match said("by").or_else(|| said("role")) {
            Some(r) => role_label(team, &r),
            None => "a session".into(),
        },
        Some(p) => format!("user ({p})"),
    }
}

/// The audit's lines about `team` as events, oldest first.
fn audit_events(
    team: &Team,
    entries: &[AuditEntry],
    before: Option<i64>,
    device: &dyn Fn(&str) -> Option<String>,
) -> Vec<Event> {
    let routines: HashMap<&str, &str> = team
        .routines
        .iter()
        .map(|r| (r.id.as_str(), r.task.title.as_str()))
        .collect();
    entries
        .iter()
        .filter(|e| before.is_none_or(|b| e.at < b))
        .filter(|e| e.action.starts_with("team."))
        .filter(|e| !LEFT_OUT.iter().any(|p| e.action.starts_with(p)))
        .filter_map(|e| {
            let d = e.detail.as_ref()?;
            if d.get("team").and_then(Value::as_str) != Some(team.id.as_str()) {
                return None;
            }
            let action = e.action.trim_start_matches("team.");
            let mut ev = Event::new(e.at, EventKind::Team, audit_by(team, e, device), action);
            ev.role = d.get("role").and_then(Value::as_str).map(str::to_string);
            ev.task = d.get("task").and_then(Value::as_u64);
            ev.goal = d.get("goal").and_then(Value::as_u64);
            for k in FACTS {
                if let Some(v) = d.get(*k).and_then(fact) {
                    ev.facts.insert((*k).to_string(), v);
                }
            }
            // A guard's refusal names the file, never the folders above it.
            if let Some(target) = d.get("target").and_then(Value::as_str) {
                let name = target
                    .rsplit(['/', '\\'])
                    .find(|p| !p.is_empty())
                    .unwrap_or(target);
                ev.facts
                    .insert("file".into(), json!(quote(name, FACT_CHARS)));
            }
            if let Some(r) = d.get("routine").and_then(Value::as_str) {
                ev.facts.insert("routine".into(), json!(r));
                ev.title = routines.get(r).map(|t| t.to_string());
            }
            // A role on another computer: that computer's name.
            if action.starts_with("remote.") {
                if let Some(name) = &e.device_name {
                    ev.facts
                        .insert("computer".into(), json!(quote(name, FACT_CHARS)));
                }
            }
            Some(ev)
        })
        .collect()
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivityQuery {
    /// Events before this time (epoch ms), for the next page.
    pub before: Option<i64>,
    pub limit: Option<usize>,
    /// `task`, `goal`, `message`, `team`, comma-separated: every kind when
    /// none is named.
    pub kind: Option<String>,
}

/// `GET /api/teams/{id}/activity?before=&limit=&kind=` → `{events, more}`,
/// newest first.
pub async fn activity(
    _: Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<ActivityQuery>,
) -> ApiResult<Json<Value>> {
    let team = team_of(&state, &id)?;
    let kinds = Kinds::parse(q.kind.as_deref()).ok_or_else(|| {
        ApiError::unprocessable(
            "invalid_kind",
            "The kinds are task, goal, message and team.",
        )
    })?;
    let limit = q.limit.unwrap_or(PAGE).clamp(1, PAGE_MAX);
    let before = q.before;
    // Every source oldest first, then one page of them all.
    let (mut events, board_more) = if kinds.task || kinds.goal {
        state
            .teams
            .boards
            .read(&team.project, |b| board_page(b, kinds, before, limit))
    } else {
        (Vec::new(), false)
    };
    events.reverse();
    if kinds.message {
        let messages = state.teams.threads.messages(&team.id);
        events.extend(thread_events(&team, &messages, before));
    }
    if kinds.team {
        let st = state.clone();
        let needle = team.id.clone();
        let entries = tokio::task::spawn_blocking(move || st.devices.audit.matching(&needle))
            .await
            .unwrap_or_default();
        let device = |id: &str| state.devices.get(id).map(|d| d.name);
        events.extend(audit_events(&team, &entries, before, &device));
    }
    let (events, more) = page(events, limit, |e| e.at);
    Ok(Json(
        json!({ "events": events, "more": more || board_more }),
    ))
}

/// One goal's cost as the team page shows it.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct GoalCostView {
    #[serde(flatten)]
    cost: GoalCost,
    /// The goal's title and where it is, while the board has it.
    #[serde(skip_serializing_if = "Option::is_none")]
    title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    status: Option<GoalStatus>,
    /// How often it needed the user, while the board has it
    /// ([`super::retro::needed_you`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    needed_you: Option<u64>,
}

/// `GET /api/teams/{id}/costs` → `{goals, total, pending, estimateNote}`:
/// what the work of each goal on the team's board cost, estimated.
pub async fn costs(
    _: Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let team = team_of(&state, &id)?;
    type Known = HashMap<u64, (String, GoalStatus, u64)>;
    let (goal_of, goals): (HashMap<u64, u64>, Known) =
        state.teams.boards.read(&team.project, |b| {
            (
                b.tasks
                    .iter()
                    .filter_map(|t| Some((t.id, t.goal_id?)))
                    .collect(),
                b.goals
                    .iter()
                    .map(|g| {
                        let asked = super::retro::needed_you(b, g.id).total;
                        (g.id, (g.title.clone(), g.status, asked))
                    })
                    .collect(),
            )
        });
    let records = state.scheduler.outcomes.all();
    let key = board::board_key(&team.project);
    let (costs, total, pending) =
        reports::goals(&records, &key, |task| goal_of.get(&task).copied());
    let views: Vec<GoalCostView> = costs
        .into_iter()
        .map(|cost| {
            let known = cost.goal.and_then(|g| goals.get(&g));
            GoalCostView {
                title: known.map(|(t, _, _)| t.clone()),
                status: known.map(|(_, s, _)| *s),
                needed_you: known.map(|(_, _, n)| *n),
                cost,
            }
        })
        .collect();
    Ok(Json(json!({
        "goals": views,
        "total": total,
        "pending": pending,
        "estimateNote": reports::ESTIMATE_NOTE,
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_keeps_its_last_millisecond_whole() {
        let items = vec![1, 5, 5, 5, 3, 9, 7];
        let (p, more) = page(items.clone(), 2, |i| *i);
        assert_eq!((p, more), (vec![9, 7], true));
        let (p, more) = page(items.clone(), 3, |i| *i);
        assert_eq!((p, more), (vec![9, 7, 5, 5, 5], true), "all of 5");
        let (p, more) = page(items.clone(), 10, |i| *i);
        assert_eq!((p.len(), more), (7, false));
        let (p, more) = page(Vec::<i64>::new(), 10, |i| *i);
        assert_eq!((p.len(), more), (0, false));
        // Within one millisecond, the later gathered first.
        let (p, _) = page(vec![(4, "a"), (4, "b")], 5, |i| i.0);
        assert_eq!(p, [(4, "b"), (4, "a")]);
    }

    #[test]
    fn kinds_and_quotes() {
        assert_eq!(Kinds::parse(None), Some(Kinds::ALL));
        assert_eq!(Kinds::parse(Some(" ,")), Some(Kinds::ALL));
        let k = Kinds::parse(Some("task, goal")).unwrap();
        assert!(k.task && k.goal && !k.message && !k.team);
        assert_eq!(Kinds::parse(Some("task,tasks")), None);
        assert_eq!(quote("  one\n two  ", 280), "one two");
        assert_eq!(quote("abcdef", 3), "abc…");
        assert_eq!(quote("ab cdef", 3), "ab…");
        assert_eq!(quote("ééé", 3), "ééé");
    }

    #[test]
    fn facts_are_words_numbers_and_lists_of_words() {
        assert_eq!(fact(&json!(true)), Some(json!(true)));
        assert_eq!(fact(&json!(3)), Some(json!(3)));
        assert_eq!(
            fact(&json!(["model", 1, "effort"])),
            Some(json!(["model", "effort"]))
        );
        assert_eq!(fact(&json!({ "a": 1 })), None);
        assert_eq!(fact(&Value::Null), None);
    }
}
