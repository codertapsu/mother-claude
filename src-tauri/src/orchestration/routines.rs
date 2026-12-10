//! Routines (docs/TEAMS.md "Routines"): a task a team's board gets on a
//! schedule — once, every day, on chosen days of the week, or by a
//! five-field cron expression (`claude::schedule::Repeat`, this computer's
//! local time) — filed by Mother Claude's own timer: no model, no tokens.
//!
//! * **Kept with its team** (`Team.routines`, `teams.json`), at most
//!   [`ROUTINES_MAX`] a team.
//! * **Filing** ([`tick`], at each pass of the launcher's loop): a due
//!   routine's next time is kept *before* its task is filed, so a crash
//!   never files it twice. The task is Mother Claude's (`Actor::System`),
//!   tagged with the routine (`extra.routine`), and goes on the board as a
//!   task the user adds would; the lead hears of it, and is started for it
//!   only when the task names no role or kind (it is then the lead's to
//!   give). With `skipIfOpen` nothing is filed while the last task it filed
//!   is open.
//! * **A stopped or paused team files nothing.** A time missed while
//!   nothing ran — Mother Claude was not running, the team was stopped or
//!   paused — is still filed within a day for a one-time routine and 15
//!   minutes for a repeating one (the scheduled prompts' rule); later it is
//!   recorded as missed, and a repeating one waits for its next time.
//! * **Routes** (`GET/POST /api/teams/{id}/routines`, `POST
//!   …/routines/preview`, `PATCH/DELETE …/routines/{rid}`, `POST
//!   …/routines/{rid}/run`): any authenticated caller, as the board's
//!   tasks; making, changing or running one needs the dangerous right when
//!   the team has a role without permission prompts (its tasks run with
//!   nobody asked). Each change and each run is an audit line; the team's
//!   view carries them (`TeamView.routines`).

use std::collections::BTreeMap;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::board::TaskDraft;
use super::router::ModelChoice;
use super::routes::{audit, board_error, team_of, who};
use super::teams::Team;
use crate::claude::schedule::{self, Repeat, LATE_ONCE_MS, LATE_REPEAT_MS};
use crate::server::auth::{note_device_action, require_dangerous, Authed};
use crate::server::context::ClientContext;
use crate::server::devices::audit::AuditEntry;
use crate::server::error::{ApiError, ApiResult};
use crate::server::routes::Body;
use crate::state::AppState;

/// Routines a team keeps at most.
pub const ROUTINES_MAX: usize = 20;
/// A one-time routine that filed its task is kept this long, then dropped.
pub const KEEP_DONE_MS: i64 = 7 * 24 * 3600 * 1000;

fn now_ms() -> i64 {
    crate::claude::registry::now_ms()
}

fn yes() -> bool {
    true
}

/// The task a routine files: a task the user adds, without a goal, what it
/// depends on or where it comes from (a board changes them meanwhile).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RoutineTask {
    pub title: String,
    /// What to do: the task's packet.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub goal: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub acceptance: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub class: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub priority: Option<u8>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub constraints: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<ModelChoice>,
    /// Fields a request may not give (refused), or a newer build wrote
    /// (kept).
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl RoutineTask {
    fn draft(&self) -> TaskDraft {
        TaskDraft {
            title: self.title.clone(),
            goal: self.goal.clone(),
            acceptance: self.acceptance.clone(),
            role: self.role.clone(),
            kind: self.kind.clone(),
            class: self.class.clone(),
            priority: self.priority,
            files: self.files.clone(),
            constraints: self.constraints.clone(),
            model: self.model.clone(),
            ..Default::default()
        }
    }
}

/// How a routine's run went.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RunOutcome {
    /// Its task is on the board (`task`).
    Filed,
    /// The last task it filed was still open (`skipIfOpen`).
    Skipped,
    /// Its time passed while nothing ran.
    Missed,
    /// Its task could not be filed (`detail` says why).
    Failed,
}

/// A routine's last run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RoutineRun {
    pub at: i64,
    /// When it was due.
    pub due: i64,
    pub outcome: RunOutcome,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// A task filed on a schedule.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Routine {
    /// `rt_` and 12 hex characters.
    pub id: String,
    pub repeat: Repeat,
    pub task: RoutineTask,
    /// Nothing is filed while the last task it filed is open.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub skip_if_open: bool,
    /// Paused (`false`): it keeps its place but files nothing.
    #[serde(default = "yes")]
    pub enabled: bool,
    /// When it files next (`None`: a one-time routine that ran, or no
    /// more).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub next_at: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last: Option<RoutineRun>,
    /// The last task it filed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_task: Option<u64>,
    /// How many tasks it filed.
    #[serde(default)]
    pub runs: u32,
    #[serde(default)]
    pub created_at: i64,
    /// Who made it (a name).
    #[serde(default)]
    pub created_by: String,
    #[serde(flatten, default)]
    pub extra: BTreeMap<String, Value>,
}

/// A routine as the team's view carries it: what it files, for whom, when
/// (`GET …/routines` has the whole task).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RoutineView {
    pub id: String,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    pub repeat: Repeat,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub skip_if_open: bool,
    pub enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last: Option<RoutineRun>,
    pub runs: u32,
}

impl Routine {
    pub fn view(&self) -> RoutineView {
        RoutineView {
            id: self.id.clone(),
            title: self.task.title.clone(),
            role: self.task.role.clone(),
            kind: self.task.kind.clone(),
            repeat: self.repeat.clone(),
            skip_if_open: self.skip_if_open,
            enabled: self.enabled,
            next_at: self.next_at,
            last: self.last.clone(),
            runs: self.runs,
        }
    }

    /// Its first time from `now` (a one-time routine's own time).
    fn first_after(repeat: &Repeat, now: i64) -> Option<i64> {
        match repeat {
            Repeat::Once { at } => Some(*at),
            r => r.next_after(now),
        }
    }
}

pub fn is_routine_id(s: &str) -> bool {
    s.strip_prefix("rt_")
        .is_some_and(|h| h.len() == 12 && h.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
}

fn new_id() -> String {
    let hex: String = crate::server::auth::random_bytes(6)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    format!("rt_{hex}")
}

// ─── filing ──────────────────────────────────────────────────────────────────

/// One look at every running team's routines (the launcher's loop; tests
/// call it with their own clock).
pub async fn tick(state: &AppState, now: i64) {
    for team in state.teams.all() {
        if team.routines.is_empty() {
            continue;
        }
        let mut changed = prune(state, &team, now);
        if !team.stopped && team.paused.is_none() {
            let due: Vec<Routine> = team
                .routines
                .iter()
                .filter(|r| r.enabled && r.next_at.is_some_and(|t| t <= now))
                .cloned()
                .collect();
            for r in &due {
                changed |= fire(state, &team, r, now).await;
            }
        }
        if changed {
            super::delegation::publish_team(state, &team.id).await;
        }
    }
}

/// Drops the one-time routines that filed their task a week ago or more.
fn prune(state: &AppState, team: &Team, now: i64) -> bool {
    let old = |r: &Routine| {
        r.repeat.once()
            && r.next_at.is_none()
            && r.last.as_ref().is_some_and(|l| now - l.at > KEEP_DONE_MS)
    };
    if !team.routines.iter().any(old) {
        return false;
    }
    state
        .teams
        .update(&team.id, |t| t.routines.retain(|r| !old(r)));
    true
}

/// `r`, due at `now`: filed, skipped or missed, and recorded (`false`: it
/// was changed meanwhile, and keeps its new times).
async fn fire(state: &AppState, team: &Team, r: &Routine, now: i64) -> bool {
    let due = r.next_at.unwrap_or(now);
    // A repeating one goes on from now; a one-time one is done. Kept first,
    // as a claim: a crash never files it twice.
    let next = r.repeat.next_after(now.max(due));
    let claimed = state
        .teams
        .update(&team.id, |t| {
            match t.routines.iter_mut().find(|x| x.id == r.id) {
                Some(x) if x.enabled && x.next_at == r.next_at && x.repeat == r.repeat => {
                    x.next_at = next;
                    true
                }
                _ => false,
            }
        })
        .unwrap_or(false);
    if !claimed {
        return false;
    }
    let late = if r.repeat.once() {
        LATE_ONCE_MS
    } else {
        LATE_REPEAT_MS
    };
    let run = |outcome, task, detail| RoutineRun {
        at: now,
        due,
        outcome,
        task,
        detail,
    };
    if now - due > late {
        record(
            state,
            team,
            &r.id,
            None,
            run(
                RunOutcome::Missed,
                None,
                Some("Its time passed while the team or Mother Claude was not running.".into()),
            ),
        );
        return true;
    }
    if r.skip_if_open {
        let open = r.last_task.filter(|id| {
            state.teams.boards.read(&team.project, |b| {
                b.get(*id).is_some_and(|t| !t.status.ended())
            })
        });
        if let Some(open) = open {
            record(
                state,
                team,
                &r.id,
                None,
                run(
                    RunOutcome::Skipped,
                    Some(open),
                    Some(format!("Task {open} it filed last is still open.")),
                ),
            );
            return true;
        }
    }
    let last = match file(state, team, r, now).await {
        Ok(task) => run(RunOutcome::Filed, Some(task), None),
        Err(why) => run(RunOutcome::Failed, None, Some(why)),
    };
    record(state, team, &r.id, None, last);
    true
}

/// Files `r`'s task on `team`'s board now: its id, or why not.
async fn file(state: &AppState, team: &Team, r: &Routine, now: i64) -> Result<u64, String> {
    let mut draft = r.task.draft();
    super::board::classify_draft(state, &mut draft).await;
    let roles = team.roster();
    let change = state
        .teams
        .boards
        .mutate(&team.project, |b| {
            b.create_for_routine(draft, &r.id, &roles, now)
        })
        .map_err(|e| e.to_string())?;
    let task = change.task.clone();
    super::delegation::on_change(state, &team.id, change).await;
    // The lead hears of it, and is started for one nobody else is named
    // for: that one is the lead's to give.
    if let Some(lead) = team.lead() {
        let whom = task
            .for_whom()
            .map(|w| format!(" for {w}"))
            .unwrap_or_default();
        let text = format!(
            "[Mother Claude · board] A routine of the user's filed task {}{whom}: {} (P{}).",
            task.id, task.title, task.priority
        );
        if task.for_whom().is_some() {
            super::delegation::tell_live(state, team, &lead.id, &text).await;
        } else {
            super::delegation::deliver(state, team, &lead.id, &text).await;
        }
    }
    Ok(task.id)
}

/// How `rid`'s run went (`next`: its next time, when this run decides it),
/// an audit line, and — when it could not be filed — a notice.
fn record(state: &AppState, team: &Team, rid: &str, next: Option<Option<i64>>, last: RoutineRun) {
    let title = team
        .routines
        .iter()
        .find(|r| r.id == rid)
        .map(|r| r.task.title.clone())
        .unwrap_or_default();
    state.devices.audit.record(AuditEntry {
        action: "team.routine.run".into(),
        principal: Some("routine".into()),
        detail: Some(json!({
            "team": team.id,
            "routine": rid,
            "outcome": last.outcome,
            "task": last.task,
            "lateMs": (last.at - last.due).max(0),
        })),
        ..AuditEntry::now()
    });
    if last.outcome == RunOutcome::Failed {
        crate::server::ws::publish_notice(
            state,
            crate::claude::model::NoticeLevel::Warning,
            format!(
                "The routine “{title}” of the team on {} could not file its task: {}",
                team.label,
                last.detail.as_deref().unwrap_or("the board refused it.")
            ),
            None,
        );
    }
    state.teams.update(&team.id, |t| {
        if let Some(x) = t.routines.iter_mut().find(|x| x.id == rid) {
            if let Some(n) = next {
                x.next_at = n;
            }
            if last.outcome == RunOutcome::Filed {
                x.runs = x.runs.saturating_add(1);
                x.last_task = last.task;
            }
            x.last = Some(last);
        }
    });
}

// ─── routes ──────────────────────────────────────────────────────────────────

fn unknown() -> ApiError {
    ApiError::not_found("routine_not_found", "No such routine.")
}

fn invalid(msg: impl Into<String>) -> ApiError {
    ApiError::unprocessable("invalid_routine", msg)
}

/// A routine's tasks run with nobody asked when the team has a role without
/// permission prompts: making, changing or running one then needs the
/// dangerous right.
fn check_right(ctx: &ClientContext, team: &Team) -> ApiResult<()> {
    if team.template.needs_dangerous() {
        require_dangerous(
            ctx,
            "A routine for a team with a role that runs without permission prompts",
        )?;
    }
    Ok(())
}

/// Whether `task` can be filed on `team`'s board as the team is now: a
/// scratch board checks it as the real one would.
fn check_task(team: &Team, task: &RoutineTask) -> ApiResult<()> {
    if !task.extra.is_empty() {
        let names: Vec<&str> = task.extra.keys().map(String::as_str).collect();
        return Err(invalid(format!(
            "A routine's task takes a title, what to do, acceptance, a role or a kind, a class, \
             a priority, files, constraints and a model — not {}: a goal, what a task depends on \
             and where it comes from change on the board meanwhile.",
            names.join(", ")
        )));
    }
    if let Some(m) = &task.model {
        crate::claude::owned::validate_model(&m.model)?;
    }
    let mut scratch = super::board::Board::default();
    scratch
        .create(
            task.draft(),
            &super::board::Actor::System,
            &team.roster(),
            now_ms(),
        )
        .map(|_| ())
        .map_err(board_error)
}

/// `GET /api/teams/{id}/routines`: `{routines, zone}`, each whole.
pub async fn list(
    Authed(_): Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let team = team_of(&state, &id)?;
    Ok(Json(json!({
        "routines": team.routines,
        "zone": crate::server::routes::schedules::zone(),
    })))
}

/// `POST /api/teams/{id}/routines`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RoutineBody {
    pub repeat: Repeat,
    pub task: RoutineTask,
    #[serde(default)]
    pub skip_if_open: bool,
    #[serde(default = "yes")]
    pub enabled: bool,
}

/// `POST /api/teams/{id}/routines` → `201` with the routine.
pub async fn create(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Body(body): Body<RoutineBody>,
) -> ApiResult<Response> {
    let team = team_of(&state, &id)?;
    check_right(&ctx, &team)?;
    let now = now_ms();
    let repeat = body.repeat.checked(now).map_err(invalid)?;
    check_task(&team, &body.task)?;
    let routine = Routine {
        id: new_id(),
        next_at: Routine::first_after(&repeat, now),
        repeat,
        task: body.task,
        skip_if_open: body.skip_if_open,
        enabled: body.enabled,
        last: None,
        last_task: None,
        runs: 0,
        created_at: now,
        created_by: who(&state, &ctx),
        extra: BTreeMap::new(),
    };
    let kept = state
        .teams
        .update(&id, |t| {
            if t.routines.len() >= ROUTINES_MAX {
                return false;
            }
            t.routines.push(routine.clone());
            true
        })
        .unwrap_or(false);
    if !kept {
        return Err(invalid(format!(
            "A team keeps {ROUTINES_MAX} routines at most: remove one first."
        )));
    }
    audit_change(&state, &ctx, "team.routine.create", &team, &routine);
    note_device_action(
        &state,
        &ctx,
        &format!("added a routine to the team on {}", team.label),
    );
    super::delegation::publish_team(&state, &id).await;
    Ok((StatusCode::CREATED, Json(routine)).into_response())
}

/// `POST /api/teams/{id}/routines/preview`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PreviewBody {
    pub repeat: Repeat,
}

/// `POST /api/teams/{id}/routines/preview`: its next three times, as this
/// computer counts them.
pub async fn preview(
    Authed(_): Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Body(body): Body<PreviewBody>,
) -> ApiResult<Json<Value>> {
    team_of(&state, &id)?;
    let now = now_ms();
    let repeat = body.repeat.checked(now).map_err(invalid)?;
    Ok(Json(json!({
        "next": schedule::next_times(&repeat, now, 3),
        "zone": crate::server::routes::schedules::zone(),
    })))
}

/// `PATCH /api/teams/{id}/routines/{rid}`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RoutinePatch {
    #[serde(default)]
    pub repeat: Option<Repeat>,
    #[serde(default)]
    pub task: Option<RoutineTask>,
    #[serde(default)]
    pub skip_if_open: Option<bool>,
    #[serde(default)]
    pub enabled: Option<bool>,
}

/// `PATCH /api/teams/{id}/routines/{rid}`: its task, its times, on or
/// paused. A new time, or turning it back on, counts its next time from
/// now.
pub async fn update(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Path((id, rid)): Path<(String, String)>,
    Body(body): Body<RoutinePatch>,
) -> ApiResult<Json<Routine>> {
    let team = team_of(&state, &id)?;
    if !is_routine_id(&rid) || !team.routines.iter().any(|r| r.id == rid) {
        return Err(unknown());
    }
    check_right(&ctx, &team)?;
    let now = now_ms();
    let repeat = body
        .repeat
        .clone()
        .map(|r| r.checked(now))
        .transpose()
        .map_err(invalid)?;
    if let Some(task) = &body.task {
        check_task(&team, task)?;
    }
    let changed = state
        .teams
        .update(&id, |t| {
            let r = t.routines.iter_mut().find(|r| r.id == rid)?;
            let mut recount = false;
            if let Some(rep) = repeat {
                r.repeat = rep;
                recount = true;
            }
            if let Some(task) = body.task {
                r.task = task;
            }
            if let Some(skip) = body.skip_if_open {
                r.skip_if_open = skip;
            }
            if let Some(on) = body.enabled {
                recount |= on && !r.enabled;
                r.enabled = on;
            }
            if recount {
                r.next_at = match &r.repeat {
                    Repeat::Once { at } => (*at >= now - 60_000).then_some(*at),
                    rep => rep.next_after(now),
                };
            }
            Some(r.clone())
        })
        .flatten()
        .ok_or_else(unknown)?;
    audit_change(&state, &ctx, "team.routine.update", &team, &changed);
    note_device_action(
        &state,
        &ctx,
        &format!("changed a routine of the team on {}", team.label),
    );
    super::delegation::publish_team(&state, &id).await;
    Ok(Json(changed))
}

/// `DELETE /api/teams/{id}/routines/{rid}` → the routines left.
pub async fn remove(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Path((id, rid)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    let team = team_of(&state, &id)?;
    if !is_routine_id(&rid) {
        return Err(unknown());
    }
    let removed = state
        .teams
        .update(&id, |t| {
            let at = t.routines.iter().position(|r| r.id == rid)?;
            Some(t.routines.remove(at))
        })
        .flatten()
        .ok_or_else(unknown)?;
    audit_change(&state, &ctx, "team.routine.remove", &team, &removed);
    note_device_action(
        &state,
        &ctx,
        &format!("removed a routine of the team on {}", team.label),
    );
    super::delegation::publish_team(&state, &id).await;
    let left = state.teams.get(&id).map(|t| t.routines).unwrap_or_default();
    Ok(Json(json!({ "routines": left })))
}

/// `POST /api/teams/{id}/routines/{rid}/run`: *File now*, whatever its time
/// and whatever is open (a one-time routine is then done; a repeating one
/// keeps its next time) → `{routine, task}`, or why it was not filed.
pub async fn run_now(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Path((id, rid)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    let team = team_of(&state, &id)?;
    let r = is_routine_id(&rid)
        .then(|| team.routines.iter().find(|r| r.id == rid).cloned())
        .flatten()
        .ok_or_else(unknown)?;
    check_right(&ctx, &team)?;
    let now = now_ms();
    let filed = file(&state, &team, &r, now).await;
    let next = r.repeat.once().then_some(None);
    let last = RoutineRun {
        at: now,
        due: now,
        outcome: if filed.is_ok() {
            RunOutcome::Filed
        } else {
            RunOutcome::Failed
        },
        task: filed.as_ref().ok().copied(),
        detail: filed.as_ref().err().cloned(),
    };
    record(&state, &team, &rid, next, last);
    audit(
        &state,
        &ctx,
        "team.routine.file",
        json!({ "team": id, "routine": rid, "task": filed.as_ref().ok() }),
    );
    super::delegation::publish_team(&state, &id).await;
    let task = filed.map_err(|why| ApiError::conflict("routine_not_filed", why))?;
    let routine = state
        .teams
        .get(&id)
        .and_then(|t| t.routines.into_iter().find(|x| x.id == rid));
    Ok(Json(json!({ "routine": routine, "task": task })))
}

/// The audit line of a change: the ids, its times, whether it is on.
fn audit_change(state: &AppState, ctx: &ClientContext, action: &str, team: &Team, r: &Routine) {
    audit(
        state,
        ctx,
        action,
        json!({
            "team": team.id,
            "routine": r.id,
            "repeat": r.repeat,
            "enabled": r.enabled,
            "role": r.task.role,
            "kind": r.task.kind,
        }),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_routines_task_keeps_what_a_newer_build_wrote_and_drops_nothing() {
        let raw = json!({
            "title": "Update the dependencies",
            "role": "dev",
            "priority": 1,
            "someday": { "x": 1 }
        });
        let t: RoutineTask = serde_json::from_value(raw.clone()).unwrap();
        assert_eq!(t.title, "Update the dependencies");
        assert_eq!(t.extra.get("someday"), Some(&json!({ "x": 1 })));
        assert_eq!(serde_json::to_value(&t).unwrap(), raw);
        let d = t.draft();
        assert_eq!((d.role.as_deref(), d.priority), (Some("dev"), Some(1)));
        assert!(d.goal_id.is_none() && d.depends_on.is_empty() && d.parent.is_none());
    }

    #[test]
    fn routine_ids_are_checked() {
        let id = new_id();
        assert!(is_routine_id(&id), "{id}");
        for bad in [
            "rt_",
            "rt_0123456789aG",
            "sch_0123456789ab",
            "rt_0123456789abc",
        ] {
            assert!(!is_routine_id(bad), "{bad}");
        }
    }

    #[test]
    fn a_routine_round_trips_with_only_what_it_has() {
        let r = Routine {
            id: "rt_0123456789ab".into(),
            repeat: Repeat::Daily {
                time: "09:00".into(),
            },
            task: RoutineTask {
                title: "Check the logs".into(),
                ..Default::default()
            },
            skip_if_open: false,
            enabled: true,
            next_at: Some(5),
            last: None,
            last_task: None,
            runs: 0,
            created_at: 1,
            created_by: "Desktop".into(),
            extra: BTreeMap::new(),
        };
        let v = serde_json::to_value(&r).unwrap();
        assert!(
            v.get("skipIfOpen").is_none() && v.get("last").is_none(),
            "{v}"
        );
        assert_eq!(serde_json::from_value::<Routine>(v).unwrap(), r);
    }
}
