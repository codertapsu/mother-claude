//! A team's roles: started, stopped, and taken by a session.

use super::running::not_paused;
use super::*;

fn role_of(team: &Team, role: &str) -> ApiResult<()> {
    team.role(role).map(|_| ()).ok_or_else(|| {
        ApiError::not_found("role_not_found", format!("No role {role:?} in this team."))
    })
}

/// `POST /api/teams/{id}/roles/{role}/start` → `{state, sessionId?,
/// reasons?}`: start (or resume) the role's session now, capacity allowing.
pub async fn start_role(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Path((id, role)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    let team = team_of(&state, &id)?;
    role_of(&team, &role)?;
    if team.stopped {
        return Err(ApiError::conflict("team_stopped", "Resume the team first."));
    }
    not_paused(&team)?;
    if let Some(why) = team.role(&role).and_then(|r| team.no_folder(r)) {
        return Err(ApiError::conflict("role_no_folder", why));
    }
    state.teams.update(&id, |t| {
        t.roles.entry(role.clone()).or_default().wanted = true;
    });
    audit(
        &state,
        &ctx,
        "team.role.start",
        json!({ "team": id, "role": role }),
    );
    let running = super::super::launcher::running_workers(&state).await;
    let me = team.role(&role).map(|r| r.role_ref());
    // What its session holds first, as the loop has it: but one it set aside
    // waits for its time, and nothing else is handed to it meanwhile.
    let session = team.slot(&role).session_id;
    let next = state.teams.boards.read(&team.project, |b| {
        let held = session.as_deref().and_then(|s| b.held_by(s));
        let held = held.filter(|t| t.aside().is_none());
        held.or_else(|| b.next_for(me.as_ref()?)).map(|t| t.id)
    });
    let out = match super::super::launcher::start_role(&state, &id, &role, next, &running).await {
        Ok(sid) => json!({ "state": "started", "sessionId": sid }),
        Err(super::super::launcher::StartError::Waiting(reasons)) => {
            json!({ "state": "waiting", "reasons": reasons })
        }
        Err(super::super::launcher::StartError::Refused(m)) => {
            return Err(ApiError::conflict("role_not_started", m))
        }
        // (The loop's own starts alone are.)
        Err(e @ super::super::launcher::StartError::UnderWay) => {
            return Err(ApiError::conflict("role_not_started", e.to_string()))
        }
        Err(super::super::launcher::StartError::Failed(m)) => {
            return Err(ApiError::unprocessable("role_not_started", m))
        }
    };
    Ok(Json(out))
}

/// `POST /api/teams/{id}/roles/{role}/stop`: stop the role's owned session
/// (a foreign one gives the role back instead).
pub async fn stop_role(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Path((id, role)): Path<(String, String)>,
) -> ApiResult<Json<teams::TeamView>> {
    let team = team_of(&state, &id)?;
    role_of(&team, &role)?;
    super::super::launcher::stop_role(&state, &id, &role, "stopped from the Teams page").await;
    audit(
        &state,
        &ctx,
        "team.role.stop",
        json!({ "team": id, "role": role }),
    );
    let team = team_of(&state, &id)?;
    Ok(Json(teams::view(&state, &team).await))
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TakeBody {
    pub session_id: String,
}

/// `POST /api/teams/{id}/roles/{role}/take {sessionId}`: a live session
/// takes the role. One started elsewhere is never started or stopped by
/// Mother Claude; its packet and the board's notices reach it through the
/// hooks relay, and the guard holds it to the role's paths. One Mother
/// Claude runs is restarted between turns as the role's session
/// ([`super::super::take`]), and is the launcher's from then on. Either way the
/// tasks the role's earlier session still held go back to the board.
pub async fn take_role(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Path((id, role)): Path<(String, String)>,
    Body(body): Body<TakeBody>,
) -> ApiResult<Json<teams::TeamView>> {
    let team = team_of(&state, &id)?;
    role_of(&team, &role)?;
    not_paused(&team)?;
    if let Some(why) = team.role(&role).and_then(|r| team.no_folder(r)) {
        return Err(ApiError::conflict("role_no_folder", why));
    }
    // A role whose folder is on another computer works there: no session of
    // this computer is in its folder.
    if let Some(on) = team.role(&role).and_then(|r| team.in_place_on(r)) {
        return Err(ApiError::conflict(
            "role_elsewhere",
            format!(
                "That role's folder is on {}: a session on this computer cannot take it.",
                crate::machines::peer_name(&state, &on)
            ),
        ));
    }
    let sid = body.session_id.trim().to_string();
    if !owned::is_uuid(&sid) {
        return Err(ApiError::unprocessable(
            "invalid_session_id",
            "Name a session.",
        ));
    }
    // Who runs a role is its team's setting, and ChatGPT's conversations take
    // none by hand.
    crate::chatgpt::claude_only(&state, &sid, "it cannot take a role that runs already.")?;
    if team.role(&role).is_some_and(|r| r.is_chatgpt()) {
        return Err(ApiError::conflict(
            "role_chatgpts",
            "ChatGPT runs that role: give it to Claude in the team's settings first.",
        ));
    }
    let s = state.find_session(&sid).await;
    // One Mother Claude runs (the list may not show it yet): restarted as
    // the role's session.
    let ours = state.control.controls(&sid) || state.is_owned(&sid).await;
    if ours || s.as_ref().is_some_and(|s| s.owned) {
        return take_owned(&state, &ctx, &team, &role, &sid).await;
    }
    let s = s.ok_or_else(|| ApiError::no_such_session(&sid))?;
    if !s.live {
        return Err(ApiError::conflict(
            "session_not_live",
            "Only a running session can take a role.",
        ));
    }
    // The role's folder: the team's project unless the role names another.
    if !crate::claude::paths::is_within_recorded(&s.cwd, &team.project_of(&role)) {
        return Err(ApiError::conflict(
            "other_project",
            "That session works in another folder than the team's project.",
        ));
    }
    if !crate::server::hooks::is_active(&state, &sid) {
        return Err(ApiError::conflict(
            "hooks_inactive",
            "Sessions started elsewhere is not on in that session (turn it on on the desktop, \
             on the Sessions started elsewhere page, then run /reload-plugins there): Mother \
             Claude could neither guard its edits nor hand it tasks.",
        ));
    }
    if crate::server::hooks::effective_bypass(&state, &s).await {
        require_dangerous(
            &ctx,
            "Giving a role to a session without permission prompts",
        )?;
    }
    if let Some(b) = state.teams.binding(&sid) {
        return Err(ApiError::conflict(
            "session_has_role",
            format!("That session holds the {} role already.", b.role),
        ));
    }
    let slot = team.slot(&role);
    if teams::liveness(&state, &slot).await.0 {
        return Err(ApiError::conflict(
            "role_taken",
            "The role's session runs: stop it first.",
        ));
    }
    // Claimed as a start claims it, and bound in the same breath: never
    // while the role starts or is being given to another session, and
    // never over a session that got it since the look above.
    let bound = {
        let claimed = match state.teams.claim_start(&team, &role, None) {
            teams::StartClaim::Claimed => true,
            teams::StartClaim::Starting => false,
            teams::StartClaim::Changed => return Err(super::super::roster::team_changed()),
        };
        let as_seen = claimed
            && state
                .teams
                .get(&id)
                .is_some_and(|t| t.slot(&role).session_id == slot.session_id);
        if as_seen {
            state.teams.bind(&id, &role, &sid, true, now_ms());
        }
        if claimed {
            state.teams.with_runtime(&id, &role, |r| r.starting = false);
        }
        as_seen
    };
    if !bound {
        return Err(ApiError::conflict(
            "role_taken",
            "The role is starting, or was just given to another session.",
        ));
    }
    // The role is the session's now: what follows runs to its end even
    // when the caller goes away (an audit line missing, a session never
    // told its charter).
    let st = state.clone();
    super::super::launcher::to_the_end(async move {
        audit(
            &st,
            &ctx,
            "team.role.take",
            json!({ "team": team.id, "role": role, "session": sid }),
        );
        note_device_action(
            &st,
            &ctx,
            &format!("gave the {role} role of {} to a session", team.label),
        );
        super::super::take::release_earlier(&st, &team, &role, &sid).await;
        // It is told today's charter below, and the lead of every open
        // goal: its conversation heard of none.
        st.teams.update(&team.id, |t| {
            if let Some(s) = t.roles.get_mut(&role) {
                s.charter_rev = Some(super::super::charter::CHARTER_REV);
                s.charter_changed = false;
                let says = team.lead().is_some_and(|l| l.id == role)
                    && super::super::charter::says_ahead(&team);
                s.ahead_since = says.then(now_ms);
                s.goals_told.clear();
            }
        });
        // Its charter (it has none of its own), in messages the relay takes
        // whole, then its next task.
        if let Some(now) = st.teams.get(&team.id) {
            if let Some(r) = now.role(&role) {
                for part in super::super::charter::charter_for_relay(&now, r) {
                    if !super::super::delegation::deliver(&st, &now, &role, &part).await {
                        break;
                    }
                }
                if r.lead {
                    use super::super::launcher::Told;
                    super::super::delegation::tell_goals(&st, &team.id, Told::NewConversation)
                        .await;
                }
            }
        }
        st.teams.nudge();
        super::super::delegation::publish_team(&st, &team.id).await;
    })
    .await;
    let team = team_of(&state, &id)?;
    Ok(Json(teams::view(&state, &team).await))
}

/// [`take_role`] for a session Mother Claude runs: the dangerous right when
/// the role or the session runs without permission prompts, then the
/// restart ([`super::super::take::owned`], which refuses before anything stops).
async fn take_owned(
    state: &AppState,
    ctx: &ClientContext,
    team: &Team,
    role: &str,
    sid: &str,
) -> ApiResult<Json<teams::TeamView>> {
    if let Some(what) = team
        .role(role)
        .and_then(|r| super::super::take::dangerous_part(state, r, sid))
    {
        require_dangerous(ctx, what)?;
    }
    // Audited, and the device's action noted, where it runs to its end.
    super::super::take::owned(state, ctx, &team.id, role, sid).await?;
    let team = team_of(state, &team.id)?;
    Ok(Json(teams::view(state, &team).await))
}

/// `DELETE /api/teams/{id}/roles/{role}/take`: a foreign session gives the
/// role back (its tasks return to the board).
pub async fn release_role(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Path((id, role)): Path<(String, String)>,
) -> ApiResult<Json<teams::TeamView>> {
    let team = team_of(&state, &id)?;
    role_of(&team, &role)?;
    if !team.slot(&role).foreign {
        return Err(ApiError::conflict(
            "not_foreign",
            "The role's session is one Mother Claude runs: stop it instead.",
        ));
    }
    super::super::launcher::release_role(&state, &id, &role).await;
    audit(
        &state,
        &ctx,
        "team.role.release",
        json!({ "team": id, "role": role }),
    );
    let team = team_of(&state, &id)?;
    Ok(Json(teams::view(&state, &team).await))
}
