//! What still needs the user, reminded of once (docs/TEAMS.md "What needs
//! you"): a need that has waited the time they chose (`scheduler.json`
//! `needsReminderMinutes`, 60 by default, 0 for never) gets one more push,
//! to the same setting its first one went to.

use super::*;
use crate::orchestration::needs::{Need, NeedKind};
use crate::server::push::PushKind;

/// The push a reminder of `n` is: its kind, what it shows (a role, a goal)
/// and what only devices with details on show. `None`: a need with a
/// notice of its own (a spent budget), or that the user made (a team they
/// stopped).
fn push_of(n: &Need) -> Option<(PushKind, String, String)> {
    let role = || n.role.clone().unwrap_or_default();
    let goal = || n.goal.map(|g| format!("Goal {g}")).unwrap_or_default();
    Some(match n.kind {
        NeedKind::Plan => (PushKind::GoalPlan, goal(), n.title.clone()),
        NeedKind::FinalReview => (PushKind::GoalReview, goal(), n.title.clone()),
        NeedKind::Review => (PushKind::TaskReview, role(), n.title.clone()),
        // A goal's: the lead asks about it.
        NeedKind::Question if n.task.is_none() => (PushKind::GoalQuestion, goal(), n.title.clone()),
        NeedKind::Question => (PushKind::TaskQuestion, role(), n.title.clone()),
        NeedKind::Outside => (PushKind::TaskOutside, role(), n.detail.clone()),
        NeedKind::RoleRequest => (PushKind::RoleRequest, role(), n.title.clone()),
        NeedKind::TeamRequest => (PushKind::TeamRequest, String::new(), n.title.clone()),
        NeedKind::RoleWaits => (PushKind::RoleWaiting, role(), n.detail.clone()),
        NeedKind::RoleFailed => (PushKind::RoleFailed, role(), n.detail.clone()),
        NeedKind::Gate => (PushKind::GateError, role(), n.title.clone()),
        NeedKind::Stalled => (PushKind::RoleStalled, role(), n.detail.clone()),
        NeedKind::CheckWaits => {
            let on = n.machine_name.clone().unwrap_or_default();
            (PushKind::CheckWaiting, on, n.detail.clone())
        }
        NeedKind::Budget | NeedKind::TeamStopped => return None,
    })
}

/// Once a minute: each running team's needs that have waited long enough
/// get their one reminder. What was reminded of, by team (for tests; the
/// pushes went out).
pub async fn remind_needs(state: &AppState, now: i64) -> Vec<(String, Need)> {
    let minutes = state.scheduler.limits().needs_reminder_minutes;
    // The first look counts from the start whether reminders are on or not:
    // turned on later, what came due since then is reminded of, once.
    if !state.teams.reminders(|r| r.look(now)) || minutes == 0 {
        return Vec::new();
    }
    let teams = state.teams.all();
    state
        .teams
        .reminders(|r| r.keep_teams(teams.iter().map(|t| t.id.as_str())));
    let mut out = Vec::new();
    // A paused team waits for its user anyway: nothing of it is news.
    for team in teams.iter().filter(|t| t.paused.is_none()) {
        let needs = super::super::teams::view(state, team).await.needs;
        let due: Vec<Need> = state.teams.reminders(|r| {
            r.due(&team.id, &needs, minutes, now)
                .into_iter()
                .cloned()
                .collect()
        });
        for n in due {
            if let Some((kind, label, detail)) = push_of(&n) {
                crate::server::push::on_team_reminder(state, &team.id, kind, &label, &detail);
            }
            out.push((team.id.clone(), n));
        }
    }
    out
}
