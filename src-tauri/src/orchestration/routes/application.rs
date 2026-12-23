//! A whole application at once: paused, let go on, stopped
//! (docs/TEAMS.md "One application in view").

use super::super::application::{self, Application};
use super::super::{launcher, links, pause};
use super::*;

/// One audit line for each team, so that each one's activity has it, and
/// one notice for a device's action.
fn record(state: &AppState, ctx: &ClientContext, action: &str, lead: &Team, teams: &[Team]) {
    for t in teams {
        let detail = json!({ "team": t.id, "application": lead.id });
        audit(state, ctx, action, detail);
    }
    let did = match action {
        "team.pause" => "paused",
        "team.unpause" => "let go on",
        _ => "stopped",
    };
    let n = teams.len();
    let what = format!(
        "{did} the application {} leads ({n} {})",
        lead.label,
        if n == 1 { "team" } else { "teams" }
    );
    note_device_action(state, ctx, &what);
}

/// `POST /api/teams/{id}/application/pause {now?, confirmed?}`: every team
/// of the application that runs pauses, as one does (`pause_team`), so that
/// they go on together; one paused by itself already stays its own. `409
/// confirm_pause` (with `roles`, each with its `team` and `label`) until the
/// person confirms; `409 team_stopped` when none runs. Asked again: `now`
/// hurries the sessions that still wait for their moment.
pub async fn pause_application(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Body(body): Body<pause::PauseBody>,
) -> ApiResult<Json<Application>> {
    let teams = application::teams_of(&state, &team_of(&state, &id)?);
    let by = who(&state, &ctx);
    // Every team, even when the caller goes away meanwhile.
    let (st, all) = (state.clone(), teams.clone());
    let made = launcher::to_the_end(async move { pause::pause_all(&st, &all, &by, &body).await })
        .await
        .unwrap_or(Ok(Vec::new()))?;
    if !made.is_empty() {
        record(&state, &ctx, "team.pause", &teams[0], &made);
    }
    answer(&state, &teams, &id).await
}

/// `POST /api/teams/{id}/application/unpause`: the teams that were paused
/// together go on (`409 not_paused`: none was); one paused by itself stays
/// paused.
pub async fn unpause_application(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<Application>> {
    let teams = application::teams_of(&state, &team_of(&state, &id)?);
    let (st, all) = (state.clone(), teams.clone());
    let went = launcher::to_the_end(async move { pause::go_on_all(&st, &all).await })
        .await
        .unwrap_or(Ok(Vec::new()))?;
    if !went.is_empty() {
        record(&state, &ctx, "team.unpause", &teams[0], &went);
    }
    answer(&state, &teams, &id).await
}

/// `POST /api/teams/{id}/application/stop`: every team of the application
/// that runs stops, as one does (`stop_team`); each is resumed by itself.
/// No other team waits for one of them, so there is nothing to confirm
/// here. `409 team_stopped` when none runs.
pub async fn stop_application(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<Application>> {
    let teams = application::teams_of(&state, &team_of(&state, &id)?);
    let running: Vec<Team> = teams.iter().filter(|t| !t.stopped).cloned().collect();
    if running.is_empty() {
        return Err(ApiError::conflict(
            "team_stopped",
            "Every team of it is stopped already.",
        ));
    }
    // All of them stopped first: no lead hears that another one was.
    for t in &running {
        state.teams.update(&t.id, |t| t.stopped = true);
    }
    record(&state, &ctx, "team.stop", &teams[0], &running);
    let (st, all) = (state.clone(), running.clone());
    launcher::to_the_end(async move {
        for t in &all {
            stop_sessions(&st, t).await;
        }
    })
    .await;
    for t in &running {
        links::tell_leader(&state, t, true).await;
    }
    answer(&state, &teams, &id).await
}

/// Every client hears how each of `teams` is now; the caller, the whole.
async fn answer(state: &AppState, teams: &[Team], id: &str) -> ApiResult<Json<Application>> {
    for t in teams {
        super::super::delegation::publish_team(state, &t.id).await;
    }
    let team = team_of(state, id)?;
    Ok(Json(application::view(state, &team).await))
}
