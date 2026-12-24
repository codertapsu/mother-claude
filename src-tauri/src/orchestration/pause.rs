//! Pausing a team (docs/TEAMS.md "Pausing a team").
//!
//! A paused team still runs, but nothing of it starts, is handed out,
//! stops as idle or is written to until it goes on: the launcher's loop
//! skips it (`launcher::tick_team`), what Mother Claude has for its roles
//! waits (the thread's messages in the thread, board notices with the
//! role's runtime: `delegation`), and no gate of its starts
//! (`gate::pump`). Its sessions are held as one session paused by hand is
//! (`claude::usage_guard::pause_session`): each at its safe moment — never
//! inside a step unless the person chose *now* — with what runs shown and
//! confirmed first (`409 confirm_pause`). A session started elsewhere, or
//! one on another computer, can't be paused from here: one in a turn is
//! told to stop between steps. So is a role ChatGPT runs, which *now*
//! interrupts: Codex takes a word between two steps.
//!
//! Going on resumes each session the team's pause still holds
//! (`usage_guard::resume_session`: told what stopped, handed what it
//! held), tells the others they go on, and hands over what waited. A
//! session that ended meanwhile is never continued by the pause: the
//! launcher starts its role again with what waited, as any start. Stopping
//! the team ends its pause with it.

use serde::Deserialize;
use serde_json::{json, Value};

use super::teams::{self, PausedRole, Team, TeamPause};
use crate::chatgpt::threads;
use crate::claude::usage_guard::{self, PauseRequest};
use crate::server::error::{ApiError, ApiResult};
use crate::state::AppState;

fn now_ms() -> i64 {
    crate::claude::registry::now_ms()
}

/// `POST /api/teams/{id}/pause`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct PauseBody {
    /// Stop now: the steps that run are cut off.
    pub now: bool,
    /// The person saw what runs (`409 confirm_pause`) and pauses it.
    pub confirmed: bool,
}

/// What a role session Mother Claude can't pause (started elsewhere, or on
/// another computer) is told when its team pauses while it works.
pub const PAUSED_NOTICE: &str = "[Mother Claude · team] The user paused the team in Mother \
                                 Claude. Finish the step you are on, then stop: take no new \
                                 task and start nothing new until Mother Claude tells you the \
                                 team goes on.";

/// What it is told when the team goes on.
pub const GOES_ON_NOTICE: &str =
    "[Mother Claude · team] The team goes on: continue where you stopped.";

/// Mother Claude runs this role's session here (it can pause it).
fn ours_here(state: &AppState, slot: &teams::RoleSlot) -> bool {
    slot.remote.is_none()
        && !slot.foreign
        && slot
            .session_id
            .as_deref()
            .is_some_and(|s| state.control.controls(s))
}

/// Pause `team` (`by`: who, by name), as [`PauseBody`] asks. A team paused
/// already takes `now` for the sessions that still wait for their safe
/// moment.
pub async fn pause(state: &AppState, team: &Team, by: &str, body: &PauseBody) -> ApiResult<()> {
    if team.stopped {
        return Err(ApiError::conflict(
            "team_stopped",
            "The team is stopped: nothing of it runs to pause.",
        ));
    }
    if team.paused.is_some() {
        if body.now {
            hurry(state, &team.id, by).await;
        }
        return Ok(());
    }
    let asks = asks_of(state, team).await;
    if !asks.is_empty() && !body.confirmed {
        return Err(ApiError::conflict(
            "confirm_pause",
            "Work runs in the team's sessions: confirm to pause it.",
        )
        .with("roles", Value::Array(asks)));
    }
    begin(state, team, by, body.now, false).await;
    Ok(())
}

/// Pause every team of an application that runs and is not paused yet
/// (`teams`), so that they go on together: which ones those were. What runs
/// in any of them is shown first, each row with its team.
pub async fn pause_all(
    state: &AppState,
    teams: &[Team],
    by: &str,
    body: &PauseBody,
) -> ApiResult<Vec<Team>> {
    let running: Vec<&Team> = teams.iter().filter(|t| !t.stopped).collect();
    if running.is_empty() {
        return Err(ApiError::conflict(
            "team_stopped",
            "Every team of it is stopped: nothing runs to pause.",
        ));
    }
    let mut asks: Vec<Value> = Vec::new();
    for team in running.iter().filter(|t| t.paused.is_none()) {
        for mut row in asks_of(state, team).await {
            row["team"] = json!(team.id);
            row["label"] = json!(team.label);
            asks.push(row);
        }
    }
    if !asks.is_empty() && !body.confirmed {
        return Err(ApiError::conflict(
            "confirm_pause",
            "Work runs in its teams' sessions: confirm to pause them.",
        )
        .with("roles", Value::Array(asks)));
    }
    let mut made = Vec::new();
    for team in running {
        match &team.paused {
            None => {
                if begin(state, team, by, body.now, true).await {
                    made.push(team.clone());
                }
            }
            // Paused with the others already: `now` hurries it.
            Some(p) if p.whole && body.now => hurry(state, &team.id, by).await,
            Some(_) => {}
        }
    }
    Ok(made)
}

/// The teams of `teams` that were paused together ([`pause_all`]) go on:
/// which ones. One that was paused by itself stays so.
pub async fn go_on_all(state: &AppState, teams: &[Team]) -> ApiResult<Vec<Team>> {
    let whole = |t: &&Team| t.paused.as_ref().is_some_and(|p| p.whole);
    let held: Vec<&Team> = teams.iter().filter(whole).collect();
    if held.is_empty() {
        return Err(ApiError::conflict(
            "not_paused",
            "Its teams aren't paused together: one you paused by itself goes on from its own \
             page.",
        ));
    }
    let mut out = Vec::new();
    for team in held {
        match go_on(state, team).await {
            Ok(()) => out.push(team.clone()),
            // It went on from its own page meanwhile.
            Err(e) => tracing::debug!(team = %team.id, error = %e.message, "not resumed"),
        }
    }
    Ok(out)
}

/// What runs in the team's sessions here, as a pause shows it first, as for
/// one session.
async fn asks_of(state: &AppState, team: &Team) -> Vec<Value> {
    let mut asks: Vec<Value> = Vec::new();
    for role in &team.template.roles {
        let slot = team.slot(&role.id);
        if !ours_here(state, &slot) {
            continue;
        }
        let sid = slot.session_id.as_deref().unwrap_or_default();
        if let Ok(p) = usage_guard::preview(state, sid).await {
            if p.can && p.confirm {
                asks.push(json!({ "role": role.id, "title": role.title, "preview": p }));
            }
        }
    }
    asks
}

/// Pause `team`, whatever runs in it (`whole`: with its application).
/// Whether it was not paused or stopped by somebody meanwhile.
async fn begin(state: &AppState, team: &Team, by: &str, now: bool, whole: bool) -> bool {
    // Paused first: the loop starts, hands out and stops nothing of it
    // from here.
    let at = now_ms();
    let fresh = state
        .teams
        .update(&team.id, |t| {
            if t.stopped || t.paused.is_some() {
                return false;
            }
            t.paused = Some(TeamPause {
                at,
                by: by.to_string(),
                now,
                whole,
                ..Default::default()
            });
            true
        })
        .unwrap_or(false);
    if fresh {
        tracing::info!(team = %team.id, now, whole, "paused a team");
        for role in &team.template.roles {
            hold(state, &team.id, &role.id).await;
        }
    }
    fresh
}

/// Hold role `role_id`'s session as its team's pause does, once per
/// session: Mother Claude's own here paused by hand at its safe moment (at
/// once with the pause's `now`), one started elsewhere or on another
/// computer told to stop between steps while it is in a turn. Recorded on
/// the pause (`true`: it was now). The pause itself, and the loop for a
/// session that came up meanwhile (a start under way when the team
/// paused) or one another pause held until now.
pub(crate) async fn hold(state: &AppState, team_id: &str, role_id: &str) -> bool {
    let Some(team) = state.teams.get(team_id) else {
        return false;
    };
    let Some(p) = team.paused.as_ref().filter(|p| !p.ending) else {
        return false;
    };
    let slot = team.slot(role_id);
    let Some(sid) = slot.session_id.clone() else {
        return false;
    };
    if p.roles.get(role_id).is_some_and(|r| r.session == sid) {
        return false;
    }
    let (alive, busy) = teams::liveness(state, &slot).await;
    if !alive {
        return false;
    }
    let mut entry = PausedRole {
        session: sid.clone(),
        ..Default::default()
    };
    if ours_here(state, &slot) {
        // Another pause holds it (by hand, near a limit): left to that one,
        // which the team's going on never ends. Once it has, the loop's
        // next pass holds the session for the team.
        if usage_guard::paused_summary(state, &sid).is_some() {
            return false;
        }
        let req = PauseRequest {
            now: p.now,
            confirmed: true,
            ..Default::default()
        };
        match usage_guard::pause_session(state, &p.by, &sid, &req).await {
            Ok(held) => entry.pause = Some(held.pause),
            Err(e) => {
                // Restarting, changing accounts: the next pass tries again.
                tracing::debug!(
                    team = %team_id, role = %role_id, error = %e.message,
                    "a team's pause could not pause a session"
                );
                return false;
            }
        }
    } else if busy {
        entry.told = (p.now && cut_off(state, &sid).await)
            || super::delegation::tell_now(state, &team, role_id, PAUSED_NOTICE).await;
        threads::hold_back(state, &sid);
    }
    let made = entry.pause.clone();
    let kept = state
        .teams
        .update(team_id, |t| match t.paused.as_mut() {
            Some(p) if !p.ending => {
                p.roles.insert(role_id.to_string(), entry);
                true
            }
            _ => false,
        })
        .unwrap_or(false);
    // The team went on meanwhile: what this pause holds goes on with it.
    if !kept {
        if let Some(pid) = made {
            let ours = state
                .usage_guard
                .manual_of(&sid)
                .is_some_and(|x| x.id == pid);
            if ours {
                let _ = usage_guard::resume_session(state, &sid).await;
            }
        }
    }
    kept
}

/// Stop the turn of a ChatGPT conversation of this computer: whether it is
/// one, and stopped. What the turn has not read waits, as its team does.
async fn cut_off(state: &AppState, session: &str) -> bool {
    if !state.chatgpt.threads.is_working(session) {
        return false;
    }
    threads::hold_back(state, session);
    threads::interrupt(state, session).await.is_ok()
}

/// Paused already, asked again with *now*: the sessions that still wait
/// for their safe moment stop at once.
async fn hurry(state: &AppState, team_id: &str, by: &str) {
    let Some(p) = state.teams.get(team_id).and_then(|t| t.paused) else {
        return;
    };
    for r in p.roles.values() {
        let Some(pid) = r.pause.as_deref() else {
            cut_off(state, &r.session).await;
            continue;
        };
        let waits = state
            .usage_guard
            .manual_of(&r.session)
            .is_some_and(|x| x.id == pid && x.pausing.is_some());
        if waits {
            let req = PauseRequest {
                now: true,
                confirmed: true,
                ..Default::default()
            };
            if let Err(e) = usage_guard::pause_session(state, by, &r.session, &req).await {
                tracing::debug!(session = %r.session, error = %e.message, "not hurried");
            }
        }
    }
    state.teams.update(team_id, |t| {
        if let Some(p) = t.paused.as_mut() {
            p.now = true;
        }
    });
}

/// `team` goes on: each session its pause still holds is resumed (told
/// what stopped, handed what it held) — one that ended meanwhile is left to
/// the launcher, what the pause held of it waiting for its start —, the
/// sessions it told to stop are told they go on, and what waited for the
/// roles is handed over.
pub async fn go_on(state: &AppState, team: &Team) -> ApiResult<()> {
    // From here no session is held for it; what was is taken as it is now.
    let p = state
        .teams
        .update(&team.id, |t| {
            t.paused.as_mut().filter(|p| !p.ending).map(|p| {
                p.ending = true;
                p.clone()
            })
        })
        .flatten();
    let Some(p) = p else {
        return Err(ApiError::conflict("not_paused", "The team isn't paused."));
    };
    for (role, r) in &p.roles {
        if let Some(pid) = r.pause.as_deref() {
            let holds = state
                .usage_guard
                .manual_of(&r.session)
                .is_some_and(|x| x.id == pid);
            if !holds {
                // Resumed by hand meanwhile, or a message went on with it.
                continue;
            }
            if state.control.controls(&r.session) {
                match usage_guard::resume_session(state, &r.session).await {
                    Ok(x) if x.error.is_some() => tracing::warn!(
                        team = %team.id, role = %role, error = ?x.error,
                        "a role session the team's pause held was not reached"
                    ),
                    Ok(_) => {}
                    Err(e) => tracing::warn!(
                        team = %team.id, role = %role, error = %e.message,
                        "a role session the team's pause held was not resumed"
                    ),
                }
            } else {
                let held = usage_guard::end_quietly(state, pid).unwrap_or_default();
                if team.role(role).is_some() {
                    for m in held {
                        super::delegation::keep_notice(state, &team.id, role, &m);
                    }
                }
            }
        } else if r.told && team.slot(role).session_id.as_deref() == Some(r.session.as_str()) {
            // One that never read that its team paused is told nothing of
            // it, unless its turn was cut off.
            let read = threads::let_go_on(state, &r.session, PAUSED_NOTICE).await;
            if read || p.now {
                super::delegation::tell_now(state, team, role, GOES_ON_NOTICE).await;
            }
        }
    }
    state.teams.update(&team.id, |t| t.paused = None);
    tracing::info!(team = %team.id, "a paused team goes on");
    if let Some(now) = state.teams.get(&team.id) {
        super::delegation::hand_over_notices(state, &now).await;
    }
    state.teams.nudge();
    Ok(())
}

/// Team `team_id` was stopped: its pause ends with it. Its sessions
/// stopped, what the pause held of them goes as their queue did.
pub async fn end_with_stop(state: &AppState, team_id: &str) {
    let Some(p) = state.teams.update(team_id, |t| t.paused.take()).flatten() else {
        return;
    };
    for r in p.roles.values() {
        if let Some(pid) = r.pause.as_deref() {
            usage_guard::end_quietly(state, pid);
        }
    }
}
