//! A session Mother Claude runs takes a team's role (docs/TEAMS.md "A
//! session takes a role").
//!
//! Everything a role session has is fixed when its process starts: its
//! name, the charter in its system prompt, the team tools it calls without
//! a card, its settings, the guard's callback. So a session Mother Claude
//! runs is not hooked up live, as one started elsewhere is: between turns
//! it is closed to new messages, its process stopped and reaped, and the
//! launcher resumes the same conversation (`--resume <id>`) as it starts
//! any role session. From then on it is the role's: started, stopped and
//! resumed as the team's work needs. Its first message says that it holds
//! the role now, with the whole charter (`charter::taken`): a resumed
//! conversation may keep the system prompt it began with.
//!
//! Nothing stops before everything that can refuse was asked — the role,
//! the session, capacity, the folder — and a launch that fails, or whose
//! Claude Code ends before it takes its first message, puts the session
//! back as it ran, the role as it was. From its close to its resume the
//! session is held like one switching accounts (`switch::Restarting`):
//! nothing else continues, switches or pauses it meanwhile.

use serde_json::json;

use super::board::BoardError;
use super::capacity::{self, Admission};
use super::launcher::{self, StartError};
use super::teams::{liveness, Team};
use super::templates::RoleDef;
use crate::claude::accounts::DEFAULT_ID;
use crate::claude::control::{Closing, Driver};
use crate::claude::owned::{self, Caller};
use crate::claude::switch::{self, Restart};
use crate::server::context::ClientContext;
use crate::server::error::{ApiError, ApiResult};
use crate::state::AppState;

/// What the restart is for, in the words of its refusals.
const TAKE: Restart = Restart {
    needs: "Taking a role needs",
    again: "give it the role",
    withdrawn: "taking a team's role",
};

/// What about giving `role` to session `id` needs the dangerous right, if
/// anything: the role runs without permission prompts (the session's whole
/// conversation goes on without them), or the session does now (as for a
/// session started elsewhere, and it is put back as it ran when the role's
/// launch fails).
pub fn dangerous_part(state: &AppState, role: &RoleDef, id: &str) -> Option<&'static str> {
    if owned::is_dangerous_mode(Some(role.mode())) {
        return Some("Giving a session a role that runs without permission prompts");
    }
    owned::live_state(state, id)
        .is_some_and(|l| owned::is_dangerous_mode(l.permission_mode.as_deref()))
        .then_some(UNPROMPTED_SESSION)
}

/// What needs the dangerous right when the session runs without permission
/// prompts.
const UNPROMPTED_SESSION: &str = "Giving a role to a session without permission prompts";

/// Give role `role_id` of team `team_id` to session `id`, which Mother
/// Claude runs, for `ctx` (the route checked the dangerous right):
/// restarted between turns as the role's session, under the same id. It
/// runs to its end when the caller goes away ([`launcher::to_the_end`]): a
/// session closed and never opened again, or stopped and never resumed,
/// would be left behind — and what it did is audited there too.
pub async fn owned(
    state: &AppState,
    ctx: &ClientContext,
    team_id: &str,
    role_id: &str,
    id: &str,
) -> ApiResult<()> {
    let (st, ctx) = (state.clone(), ctx.clone());
    let (team_id, role_id, id) = (team_id.to_string(), role_id.to_string(), id.to_string());
    launcher::to_the_end(async move { take(&st, &ctx, &team_id, &role_id, &id).await })
        .await
        .unwrap_or_else(|| Err(ApiError::internal("Mother Claude is shutting down.")))
}

async fn take(
    state: &AppState,
    ctx: &ClientContext,
    team_id: &str,
    role_id: &str,
    id: &str,
) -> ApiResult<()> {
    let team = team_of(state, team_id)?;
    let role = team.role(role_id).cloned().ok_or_else(|| {
        ApiError::not_found(
            "role_not_found",
            format!("No role {role_id:?} in this team."),
        )
    })?;
    // The role is claimed first: nobody else starts it from here on (the
    // launcher's loop, a Start), and whoever started it just before is seen
    // by the checks that follow. Never as it was before an edit of the
    // team.
    match state.teams.claim_start(&team, role_id, None) {
        super::teams::StartClaim::Claimed => {}
        super::teams::StartClaim::Starting => {
            return Err(ApiError::conflict(
                "role_taken",
                format!("The {} role is starting.", role.title),
            ))
        }
        super::teams::StartClaim::Changed => return Err(super::roster::team_changed()),
    }
    let out = take_claimed(state, ctx, team_id, &role, id).await;
    state.teams.with_runtime(team_id, role_id, |r| {
        r.starting = false;
        if out.is_ok() {
            r.waiting = None;
            r.idle_since = None;
            r.last_error = None;
            r.retry_after = None;
            // Its first message carried them (a lead's).
            r.pending_notices.clear();
        }
    });
    if out.is_ok() {
        super::stand_in::given(state, team_id, role_id).await;
        launcher::catch_up(state, &team, role_id);
        super::routes::audit(
            state,
            ctx,
            "team.role.take",
            json!({ "team": team_id, "role": role_id, "session": id, "owned": true }),
        );
        crate::server::auth::note_device_action(
            state,
            ctx,
            &format!("gave the {role_id} role of {} to a session", team.label),
        );
        state.teams.nudge();
    }
    super::delegation::publish_team(state, team_id).await;
    out
}

fn team_of(state: &AppState, team_id: &str) -> ApiResult<Team> {
    state
        .teams
        .get(team_id)
        .ok_or_else(|| ApiError::not_found("team_not_found", "No such team."))
}

/// [`take`], the role claimed.
async fn take_claimed(
    state: &AppState,
    ctx: &ClientContext,
    team_id: &str,
    role: &RoleDef,
    id: &str,
) -> ApiResult<()> {
    // The team as it is now that nobody else starts the role.
    let team = team_of(state, team_id)?;
    let folder = check(state, &team, role, id).await?;
    // What the role's own launch asks, before anything stops: its mode, its
    // account's environment, its folder for whoever started the team.
    let starter = launcher::caller_of(&team);
    owned::launch_mode(Some(role.mode()), starter)?;
    let account = team.account_of(&role.id);
    state.accounts.env(account).map_err(owned::account_error)?;
    let home = state
        .accounts
        .home(account)
        .unwrap_or_else(|| state.home.clone());
    owned::launch_cwd(&home, &folder, starter)?;
    let decision = launcher::choose(state, &team, role, None);
    let running = launcher::running_workers(state).await;
    let request = launcher::request(&team, role, &decision, None);
    if let Admission::Wait { reasons } = capacity::admit(state, &request, &running) {
        return Err(ApiError::conflict(
            "role_waits",
            format!(
                "The {} role cannot start now ({}), so the session was left as it is.",
                role.title,
                reasons.join("; ")
            ),
        )
        .with("reasons", json!(reasons)));
    }
    restart(state, ctx, &team, role, id, &decision).await?;
    release_earlier(state, &team, &role.id, id).await;
    Ok(())
}

/// Everything about the role and the session that can refuse, asked before
/// the session is touched. Returns the role's folder.
async fn check(state: &AppState, team: &Team, role: &RoleDef, id: &str) -> ApiResult<String> {
    if team.stopped {
        return Err(ApiError::conflict("team_stopped", "Resume the team first."));
    }
    if team.runs_elsewhere(role) {
        return Err(ApiError::conflict(
            "role_elsewhere",
            format!(
                "The {} role runs on another computer: a session of this one cannot take it.",
                role.title
            ),
        ));
    }
    if !state.mcp.enabled() {
        return Err(ApiError::conflict("tools_off", launcher::TOOLS_OFF));
    }
    let Some(folder) = team.folder_of(role).map(|f| f.path) else {
        return Err(ApiError::conflict(
            "role_no_folder",
            team.no_folder(role).unwrap_or_default(),
        ));
    };
    if state.bridge.thread(id).await.is_some() {
        return Err(ApiError::conflict(
            "session_owned",
            "That is a conversation of the HTTP API: it belongs to its client, and cannot take \
             a role.",
        ));
    }
    if !state.control.controls(id) {
        return Err(ApiError::conflict(
            "session_owned",
            "Mother Claude holds no process for that session now, so it cannot restart it with \
             a role's settings.",
        ));
    }
    if let Some(b) = state.teams.binding(id) {
        return Err(ApiError::conflict(
            "session_has_role",
            format!("That session holds the {} role already.", b.role),
        ));
    }
    // Another computer's work here is that computer's to start and stop.
    let work = &state.machines.work;
    if work.roles.of_session(id).is_some() || work.tasks.of_session(id).is_some() {
        return Err(ApiError::conflict(
            "session_has_role",
            "That session does work another computer handed to this one.",
        ));
    }
    if liveness(state, &team.slot(&role.id)).await.0 {
        return Err(ApiError::conflict(
            "role_taken",
            "The role's session runs: stop it first.",
        ));
    }
    // Claude Code makes a role's worktree when the role's session starts in
    // it (`-w`), which a conversation under way in the folder cannot do.
    if role.worktree {
        return Err(ApiError::conflict(
            "role_has_worktree",
            format!(
                "The {} role works in a worktree of its own, which Claude Code makes when the \
                 role's session starts: a session that runs already cannot take it. Start the \
                 role instead.",
                role.title
            ),
        ));
    }
    // It is resumed in the role's folder, and Claude Code finds a
    // conversation by the folder it was recorded in.
    let cwd = state.control.cwd_of(id).unwrap_or_default();
    if !crate::claude::paths::same_dir(cwd.as_ref(), folder.as_ref()) {
        return Err(ApiError::conflict(
            "other_project",
            format!(
                "That session works in {cwd}. The {} role works in {folder}: only a session \
                 that runs in that folder itself can take it.",
                role.title
            ),
        )
        .with("folder", folder));
    }
    let account = state
        .control
        .account_of(id)
        .unwrap_or_else(|| DEFAULT_ID.to_string());
    let wanted = team.account_of(&role.id);
    if account != wanted {
        return Err(ApiError::conflict(
            "other_account",
            format!(
                "That session runs under {}, and the {} role under {}. Switch the session's \
                 account first.",
                switch::account_name(state, &account),
                role.title,
                switch::account_name(state, wanted)
            ),
        )
        .with("account", wanted.to_string()));
    }
    if crate::claude::usage_guard::paused_summary(state, id).is_some() {
        return Err(ApiError::conflict(
            "session_paused",
            "That session is paused. Resume it first.",
        ));
    }
    // Without a conversation there is nothing of it to bring into the role.
    if !state.transcript_path(id).await.is_some_and(|p| p.is_file()) {
        return Err(ApiError::conflict(
            "session_empty",
            "That session has no conversation yet. Start the role instead: its session begins \
             with the role's settings.",
        ));
    }
    // One that lives on another computer, or is moving there, starts nowhere
    // here.
    crate::machines::lease::require_here(state, id)?;
    Ok(folder)
}

/// Close the session, stop it, and resume it as the role's; back as it ran
/// when that fails (audited: it was stopped and started again).
async fn restart(
    state: &AppState,
    ctx: &ClientContext,
    team: &Team,
    role: &RoleDef,
    id: &str,
    decision: &super::router::Decision,
) -> ApiResult<()> {
    let caller = Caller::of(ctx);
    // Held until it runs again, as the role's or as before.
    let (closing, _held) = switch::close_for_restart(state, id, &TAKE)?;
    // As it is at this moment (the close and this read are one step).
    if let Err(e) = closed_ok(caller, &closing) {
        state.control.reopen(id);
        return Err(e);
    }
    switch::stop_closed(state, id, &TAKE).await?;
    // The role's slot as the launcher resumes it: this session, whose
    // conversation has no charter yet.
    let mut slot = team.slot(&role.id);
    slot.session_id = Some(id.to_string());
    slot.foreign = false;
    // (It is this session's, not one Claude has for a while.)
    slot.stand_in = None;
    slot.charter_rev = Some(super::charter::NO_CHARTER_REV);
    // It runs under the role's account (asked before anything stopped).
    slot.account = Some(closing.account.clone());
    let mut taken = team.clone();
    taken.roles.insert(role.id.clone(), slot.clone());
    // Ok only once Claude Code took the role's first message.
    let failed =
        match launcher::launch(state, &taken, role, &slot, None, decision, true, None).await {
            Ok(_) => return Ok(()),
            Err(StartError::Refused(m)) => ApiError::conflict("role_not_started", m),
            Err(e) => ApiError::unprocessable("role_not_started", e.to_string()),
        };
    // The role's slot as it was and nothing left of a process that began as
    // the role (one that ended at startup may not be reaped yet), then the
    // session back as it ran: a role it could not take never leaves it
    // stopped.
    unbind(state, team, &role.id);
    let _ = switch::stop_closed(state, id, &TAKE).await;
    let e = put_back(state, caller, id, &closing, failed).await;
    super::routes::audit(
        state,
        ctx,
        "team.role.take",
        json!({ "team": team.id, "role": role.id, "session": id, "owned": true, "error": e.code }),
    );
    Err(e)
}

/// The role's slot as it was in `team`: a launch that failed may have bound
/// a session which never ran as the role.
fn unbind(state: &AppState, team: &Team, role_id: &str) {
    let before = team.roles.get(role_id).cloned();
    state.teams.update(&team.id, |t| match before {
        Some(slot) => {
            t.roles.insert(role_id.to_string(), slot);
        }
        None => {
            t.roles.remove(role_id);
        }
    });
}

/// What a session just closed must still be for the take to go on.
fn closed_ok(caller: Caller, closing: &Closing) -> ApiResult<()> {
    if closing.driver != Driver::Stream {
        return Err(ApiError::conflict(
            "session_owned",
            "That session runs through the Agent SDK sidecar, which cannot start it again with \
             a role's settings.",
        ));
    }
    // Put back, it runs as it ran: only for somebody who may launch that.
    if owned::is_dangerous_mode(closing.live.permission_mode.as_deref()) && !caller.may_dangerous {
        return Err(ApiError::dangerous_blocked(format!(
            "{UNPROMPTED_SESSION} {}",
            crate::server::auth::DANGEROUS_BLOCKED_TEXT.trim_start_matches("This action ")
        )));
    }
    Ok(())
}

/// Start the session again as it ran, and say in `e` how it stands now.
async fn put_back(
    state: &AppState,
    caller: Caller,
    id: &str,
    closing: &Closing,
    mut e: ApiError,
) -> ApiError {
    // Its conversation, which the take found before the stop: started
    // without it, it would be another session under the same id.
    if !switch::has_conversation(state, &closing.account, id) {
        tracing::warn!(session = %id, "a session that could not take a role has no conversation to resume");
        return switch::nothing_runs(e);
    }
    match switch::resume_as_it_ran(state, caller, id, closing).await {
        Ok(()) => {
            e.message = format!(
                "{} The session runs again as before, without the role.",
                e.message.trim_end()
            );
            e
        }
        Err(back) => {
            tracing::warn!(session = %id, error = %back.message, "a session that could not take a role did not start again");
            switch::nothing_runs(e)
        }
    }
}

/// The tasks the role's earlier session still held go back to the board
/// when session `now` takes the role (`team`: as it was before): nobody
/// would finish them, and the role's session gets each as a task of its
/// own, with the whole packet.
pub(super) async fn release_earlier(state: &AppState, team: &Team, role_id: &str, now: &str) {
    let Some(earlier) = team.slot(role_id).session_id.filter(|s| s != now) else {
        return;
    };
    let changes = state
        .teams
        .boards
        .mutate(&team.project, |b| {
            Ok::<_, BoardError>(b.release(
                &earlier,
                "another session took the role",
                crate::claude::registry::now_ms(),
            ))
        })
        .unwrap_or_default();
    for change in changes {
        super::delegation::on_change(state, &team.id, change).await;
    }
}
