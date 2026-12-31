//! A team as it runs: read, stopped, paused, resumed, removed.

use super::super::links;
use super::*;

/// `GET /api/teams` → `{teams: [TeamView]}`.
pub async fn list_teams(Authed(_ctx): Authed, State(state): State<AppState>) -> Json<Value> {
    let mut views = Vec::new();
    for t in state.teams.all() {
        views.push(teams::view(&state, &t).await);
    }
    views.sort_by_key(|v| std::cmp::Reverse(v.created_at));
    Json(json!({ "teams": views }))
}

/// `GET /api/teams/events` → `{events: [...]}`: what interactive sessions'
/// agent teams reported through the hooks (observe only).
pub async fn observed(Authed(_ctx): Authed, State(state): State<AppState>) -> Json<Value> {
    let mut events = state.teams.observed();
    events.reverse();
    Json(json!({ "events": events }))
}

/// What a resume may carry.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ResumeBody {
    /// As [`StartBody::accept_command`].
    pub accept_command: Option<String>,
    /// As [`StartBody::check_machines`]: another choice than the team's.
    pub check_machines: BTreeMap<String, String>,
}

/// `GET /api/teams/{id}` → the team.
pub async fn get_team(
    Authed(_ctx): Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<teams::TeamView>> {
    let team = team_of(&state, &id)?;
    Ok(Json(teams::view(&state, &team).await))
}

/// What a stop's body and a removal's query may say.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct EndBody {
    /// The person saw what of other teams waits (`409 confirm_links`).
    pub confirm_links: bool,
}

/// `POST /api/teams/{id}/stop {confirmLinks?}`: every owned role session
/// stops (between turns or not), foreign ones give their roles back; nothing
/// starts until it is resumed. `409 confirm_links` (with `links`) while
/// another team waits for this one, or works for it, until confirmed.
pub async fn stop_team(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Body(body): Body<EndBody>,
) -> ApiResult<Json<teams::TeamView>> {
    let team = team_of(&state, &id)?;
    links::check_end(&state, &team, links::End::Stop, body.confirm_links)?;
    // Stopped first: the loop starts nothing for it from here.
    state.teams.stop(&id);
    audit(&state, &ctx, "team.stop", json!({ "team": id }));
    note_device_action(&state, &ctx, &format!("stopped the team on {}", team.label));
    // Every role, even when the caller goes away meanwhile.
    let (st, stopped) = (state.clone(), team.clone());
    super::super::launcher::to_the_end(async move { stop_sessions(&st, &stopped).await }).await;
    links::tell_leader(&state, &team, true).await;
    let team = team_of(&state, &id)?;
    Ok(Json(teams::view(&state, &team).await))
}

/// `team`, which is stopped from now on, stops: every role's session, what
/// waited for them, and a pause with it (what it held went with the
/// sessions).
pub(super) async fn stop_sessions(state: &AppState, team: &Team) {
    let roles = &team.template.roles;
    for role in roles {
        let why = "the team was stopped";
        super::super::launcher::stop_role(state, &team.id, &role.id, why).await;
    }
    for role in roles {
        state.teams.with_runtime(&team.id, &role.id, |r| {
            r.waiting = None;
            r.pending_notices.clear();
        });
    }
    state.teams.closed(&team.id);
    super::super::pause::end_with_stop(state, &team.id).await;
    super::super::delegation::publish_team(state, &team.id).await;
}

/// `POST /api/teams/{id}/pause {now?, confirmed?}`: the team's sessions
/// here pause at their safe moment (`now`: at once), the others are told
/// to stop between steps, and nothing of it starts, is handed out, stops as
/// idle or is written to until it goes on (docs/TEAMS.md "Pausing a
/// team"). `409 confirm_pause` (with `roles`: what runs in each) until the
/// person confirms; `409 team_stopped`. Asked again: `now` hurries the
/// sessions that still wait for their moment.
pub async fn pause_team(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Body(body): Body<super::super::pause::PauseBody>,
) -> ApiResult<Json<teams::TeamView>> {
    let team = team_of(&state, &id)?;
    let by = who(&state, &ctx);
    let was = team.paused.is_some();
    // Every role, even when the caller goes away meanwhile.
    let (st, t, b) = (state.clone(), team.clone(), body.clone());
    super::super::launcher::to_the_end(async move {
        super::super::pause::pause(&st, &t, &by, &b).await
    })
    .await
    .unwrap_or(Ok(()))?;
    if !was {
        audit(
            &state,
            &ctx,
            "team.pause",
            json!({ "team": id, "now": body.now }),
        );
        note_device_action(&state, &ctx, &format!("paused the team on {}", team.label));
    }
    super::super::delegation::publish_team(&state, &id).await;
    let team = team_of(&state, &id)?;
    Ok(Json(teams::view(&state, &team).await))
}

/// `POST /api/teams/{id}/unpause`: a paused team goes on — its sessions
/// resumed and told what stopped, what waited for its roles handed over,
/// its work handed out again. `409 not_paused`.
pub async fn unpause_team(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<teams::TeamView>> {
    let team = team_of(&state, &id)?;
    let (st, t) = (state.clone(), team.clone());
    super::super::launcher::to_the_end(async move { super::super::pause::go_on(&st, &t).await })
        .await
        .unwrap_or(Ok(()))?;
    audit(&state, &ctx, "team.unpause", json!({ "team": id }));
    note_device_action(
        &state,
        &ctx,
        &format!("let the team on {} go on", team.label),
    );
    super::super::delegation::publish_team(&state, &id).await;
    let team = team_of(&state, &id)?;
    Ok(Json(teams::view(&state, &team).await))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SpreadBody {
    pub spread: bool,
}

/// `PUT /api/teams/{id}/spread {spread}` (turning it on: the dangerous
/// right, as any other computer for a role): whether the team's workers spread
/// over the user's computers ([`Team::spread`]): for the ones that have not
/// started yet, as a role stays where its conversation is. Answers the team.
pub async fn spread_team(
    ManageData(ctx): ManageData,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Body(body): Body<SpreadBody>,
) -> ApiResult<Json<teams::TeamView>> {
    let team = team_of(&state, &id)?;
    if body.spread && !team.spread {
        // As an edit that gives one of its roles another computer.
        require_dangerous(&ctx, "Running a team's roles on other computers")?;
    }
    if team.spread != body.spread {
        state.teams.update(&team.id, |t| {
            t.spread = body.spread;
            // The lead's instructions say where its workers run.
            let lead = t.lead().map(|l| l.id.clone());
            if let Some(slot) = lead.and_then(|id| t.roles.get_mut(&id)) {
                slot.charter_is_news();
            }
        });
        audit(
            &state,
            &ctx,
            "team.spread",
            json!({ "team": id, "spread": body.spread }),
        );
        let does = match body.spread {
            true => format!(
                "spread the workers of the team on {} over your computers",
                team.label
            ),
            false => format!(
                "keep the workers of the team on {} on this computer",
                team.label
            ),
        };
        note_device_action(&state, &ctx, &does);
        super::super::delegation::publish_team(&state, &team.id).await;
    }
    let team = team_of(&state, &id)?;
    Ok(Json(teams::view(&state, &team).await))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct QuickBody {
    pub quick: bool,
}

/// `PUT /api/teams/{id}/quick {quick}`: whether the team aims for a first
/// version soon ([`Team::quick`]). Its roles that run hear it at once, the
/// others with their next start; what is in review goes on there. Answers
/// the team.
pub async fn quick_team(
    ManageData(ctx): ManageData,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Body(body): Body<QuickBody>,
) -> ApiResult<Json<teams::TeamView>> {
    let team = team_of(&state, &id)?;
    if team.quick != body.quick {
        state.teams.update(&team.id, |t| t.quick = body.quick);
        audit(
            &state,
            &ctx,
            "team.quick",
            json!({ "team": id, "quick": body.quick }),
        );
        let does = match body.quick {
            true => format!("asked the team on {} for a first version soon", team.label),
            false => format!("asked the team on {} for its usual care", team.label),
        };
        note_device_action(&state, &ctx, &does);
        // Every role, even when the caller goes away meanwhile.
        let (st, t) = (state.clone(), team_of(&state, &id)?);
        super::super::launcher::to_the_end(async move { tell_pace(&st, &t).await }).await;
        state.teams.nudge();
        super::super::delegation::publish_team(&state, &team.id).await;
    }
    let team = team_of(&state, &id)?;
    Ok(Json(teams::view(&state, &team).await))
}

/// The roles of `team` that run hear how careful it is to be now, and work
/// at the effort that takes; the others hear it with their next start.
async fn tell_pace(state: &AppState, team: &Team) {
    use super::super::charter;
    for role in &team.template.roles {
        let text = charter::pace_told(team, role);
        let told = !team.stopped
            && super::super::delegation::tell_live(state, team, &role.id, &text).await;
        let since = (role.lead && charter::says_ahead(team)).then(now_ms);
        state.teams.update(&team.id, |t| {
            let Some(slot) = t.roles.get_mut(&role.id) else {
                return;
            };
            // (ChatGPT's conversation that waits was told by nobody.)
            let had = slot.charter_changed;
            slot.charter_is_news();
            if told {
                (slot.charter_changed, slot.ahead_since) = (had, since);
            }
        });
    }
    if !team.stopped {
        // What it works at changes now, not with each role's next task.
        super::super::launcher::tune_running(state, team);
    }
}

/// A paused team starts no role, and gives none to a session.
pub(super) fn not_paused(team: &Team) -> ApiResult<()> {
    match team.paused {
        Some(_) => Err(ApiError::conflict(
            "team_paused",
            "The team is paused: continue it first.",
        )),
        None => Ok(()),
    }
}

/// `POST /api/teams/{id}/resume {acceptCommand?, checkMachines?}`: a stopped team runs
/// again (its lead and the roles with work start as capacity allows). One
/// whose gate Mother Claude runs asks for its command to be confirmed
/// again (`409 confirm_command`).
pub async fn resume_team(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Body(body): Body<ResumeBody>,
) -> ApiResult<Json<teams::TeamView>> {
    let team = team_of(&state, &id)?;
    // (As it was set up: how Claude goes on in ChatGPT's place is the desktop's
    // choice, and its starter's right.)
    if team.as_set_up().template.needs_dangerous() {
        require_dangerous(
            &ctx,
            "Resuming a team with a role that runs without permission prompts",
        )?;
    }
    // Where its checks run is settled again: a computer may be gone.
    let check_machines = match team.template.runs_unasked() {
        true => {
            computers::settle(
                &state,
                &team.template,
                &body.check_machines,
                &team.check_machines,
            )
            .await?
        }
        false => computers::CheckComputers::new(),
    };
    let gate_sha256 = confirm_gate(
        &ctx,
        &team.template,
        &check_machines,
        &team.project,
        body.accept_command.as_deref(),
        "Resuming a team whose gate Mother Claude runs",
    )?;
    state.teams.update(&id, |t| {
        if t.stopped {
            // Its lead goes on with what waits for it, as one that rests
            // does: what it was told before the stop went with it.
            let mut roles = t.template.roles.iter();
            let lead = roles.find(|r| r.lead).map(|r| r.id.clone());
            if let Some(slot) = lead.and_then(|id| t.roles.get_mut(&id)) {
                slot.rests = slot.session_id.is_some() && !slot.foreign;
            }
        }
        t.stopped = false;
        t.gate_sha256 = gate_sha256.clone();
        t.check_machines = check_machines.clone();
    });
    audit(
        &state,
        &ctx,
        "team.resume",
        json!({ "team": id, "gateCommandSha256": gate_sha256 }),
    );
    note_device_action(&state, &ctx, &format!("resumed the team on {}", team.label));
    super::super::runner::held_again(&state, &team).await;
    state.teams.nudge();
    super::super::delegation::publish_team(&state, &id).await;
    links::tell_leader(&state, &team, false).await;
    let team = team_of(&state, &id)?;
    Ok(Json(teams::view(&state, &team).await))
}

/// `DELETE /api/teams/{id}?confirmLinks=` → `204`: forget a stopped team
/// (its board stays with the project). `409 confirm_links` (with `links`)
/// while another team waits for this one, or works for it, until confirmed:
/// the tasks that wait fail, and a team that worked for it is one of its
/// own from here on (`links::settle_gone`).
pub async fn delete_team(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<EndBody>,
) -> ApiResult<StatusCode> {
    let team = team_of(&state, &id)?;
    if !team.stopped {
        return Err(ApiError::conflict(
            "team_running",
            "Stop the team before removing it.",
        ));
    }
    links::check_end(&state, &team, links::End::Remove, q.confirm_links)?;
    // A role whose start (or take) is under way would be bound into a team
    // that is gone: its session would run as a role nobody manages.
    if team
        .template
        .roles
        .iter()
        .any(|r| state.teams.runtime(&id, &r.id).starting)
    {
        return Err(ApiError::conflict(
            "role_starting",
            "A role of this team is starting. Try again in a moment.",
        ));
    }
    // Its roles on other computers: their worktrees and records go there
    // (when that computer can be reached), the bindings with them.
    let remote: Vec<String> = team
        .roles
        .iter()
        .filter(|(_, s)| s.remote.is_some())
        .map(|(r, _)| r.clone())
        .collect();
    if !remote.is_empty() {
        let (st, gone) = (state.clone(), team.clone());
        tokio::spawn(async move {
            for role in remote {
                crate::machines::work::roles::lead::remove(&st, &gone, &role).await;
            }
        });
    }
    links::leave(&state, &team);
    state.teams.remove(&id);
    // Its thread and its gate's logs go with it (the board stays with the
    // project).
    state.teams.threads.remove(&id);
    super::super::gate::forget_team(&state, &team).await;
    super::super::work::forget_team(&state, &team).await;
    audit(&state, &ctx, "team.remove", json!({ "team": id }));
    note_device_action(&state, &ctx, &format!("removed the team on {}", team.label));
    super::super::delegation::publish_removed(&state, &id);
    links::settle_gone(&state).await;
    Ok(StatusCode::NO_CONTENT)
}
