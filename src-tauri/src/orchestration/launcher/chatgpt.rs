//! A role ChatGPT runs (docs/TEAMS.md "Who runs a role"), started: a
//! conversation of Mother Claude's own in the role's folder, which changes
//! nothing by itself (`Access::Read`) — what it would write is asked, and
//! the team's guard answers (`chatgpt::approvals`).
//!
//! It is told what its role is as it begins, and its task as its first
//! message, both as a Claude session is; its last conversation goes on when
//! ChatGPT still has it. One the ChatGPT app has open goes on in a copy: one
//! process writes a conversation.

use super::*;
use crate::chatgpt::threads::{self, Start};
use crate::claude::model::Access;
use crate::server::error::ApiError;

/// ChatGPT does not have that conversation any more, or not to go on with.
fn is_gone(e: &ApiError) -> bool {
    matches!(
        e.code.as_str(),
        "chatgpt_conversation_gone" | "chatgpt_conversation_archived" | "no_such_session"
    )
}

/// The conversation a role goes on in: its last one, or a copy of it. It
/// runs as the role does now, whatever it ran with before, from the moment
/// Codex has it open again.
async fn go_on(
    state: &AppState,
    id: &str,
    name: &str,
    told: String,
    choice: &ModelChoice,
) -> Result<Option<String>, ApiError> {
    let model = Some(choice.model.as_str()).filter(|m| *m != CHATGPTS_OWN);
    threads::set_up(state, id, model, choice.effort.as_deref(), Access::Read).await?;
    match threads::open_again(state, id).await {
        Ok(()) => Ok(Some(id.to_string())),
        Err(e) if e.code == "chatgpt_open_elsewhere" => {
            let copy = threads::copy_for_role(state, id, told).await?;
            let _ = threads::rename(state, &copy, name).await;
            Ok(Some(copy))
        }
        Err(e) if is_gone(&e) => Ok(None),
        Err(e) => Err(e),
    }
}

/// Launch a role ChatGPT runs, for `task` when given: opened first, since
/// the task is claimed for the conversation before its packet goes in.
pub(super) async fn launch(
    state: &AppState,
    team: &Team,
    role: &RoleDef,
    slot: &RoleSlot,
    task: Option<&Task>,
    decision: &router::Decision,
) -> Result<String, StartError> {
    let fail = |e: ApiError| StartError::Failed(e.message);
    let folder = match team.folder_of(role) {
        Some(f) if f.machine.is_none() => f.path,
        _ => {
            return Err(StartError::Refused(format!(
                "The {} role has no folder on this computer.",
                role.title
            )))
        }
    };
    // Trusted there as for a Claude session of the team.
    let home = state
        .accounts
        .home(&team.account)
        .unwrap_or_else(|| state.home.clone());
    let cwd = owned::launch_cwd(&home, &folder, caller_of(team)).map_err(fail)?;
    let name = team.session_name(&role.id);
    let choice = &decision.choice;
    // Its last conversation, when that was ChatGPT's — but for a task sent
    // back past its rounds, which a new one takes.
    let fresh = task.is_some_and(Task::wants_fresh);
    let before = slot
        .session_id
        .as_deref()
        .filter(|id| !slot.foreign && !fresh && state.chatgpt.threads.has(id));
    let told = super::charter(team, role);
    let went_on = match before {
        Some(id) => go_on(state, id, &name, told.clone(), choice)
            .await
            .map_err(fail)?,
        None => None,
    };
    let resumed = went_on.is_some();
    let id = match went_on {
        Some(id) => id,
        None => {
            let start = Start {
                cwd,
                model: Some(choice.model.clone()).filter(|m| m != CHATGPTS_OWN),
                effort: choice.effort.clone(),
                access: Access::Read,
                name: Some(name),
                ..Default::default()
            };
            threads::open_for_role(state, start, told)
                .await
                .map_err(fail)?
        }
    };
    let begin = match task {
        Some(t) if t.status == TaskStatus::Todo => {
            crate::orchestration::work::begin_of(state, team, role, t).await
        }
        _ => None,
    };
    // The task and the role are its before the message goes in: ChatGPT may
    // ask for them at once.
    let assigned = claim_for(state, team, role, task, &id, decision, begin);
    state.teams.bind(&team.id, &role.id, &id, false, now_ms());
    let Opening {
        text,
        carried,
        goals_told,
    } = opening(state, team, role, &id, task, resumed, None);
    // (One started with nothing to do yet is told nothing: it waits.)
    let said = match text.trim().is_empty() {
        true => Ok(()),
        false => threads::send(state, true, &id, &text, &[])
            .await
            .map(|_| ()),
    };
    if let Err(e) = said {
        if assigned.is_some() {
            give_back(state, team, &id, "its session did not start");
        }
        // As it was: the conversation it had is its last one again.
        state.teams.update(&team.id, |t| {
            t.roles.insert(role.id.clone(), slot.clone());
        });
        match resumed {
            true => crate::orchestration::runner::stop(state, &id, "its role did not start").await,
            // Nothing was said in it: nobody misses it.
            false => threads::forget(state, &id).await,
        }
        return Err(fail(e));
    }
    let started = Started {
        session: id.clone(),
        carried,
        goals_told,
        assigned,
        account: team.account.clone(),
        worktree: None,
        fresh,
    };
    begin_work(state, team, role, task, decision, started).await;
    Ok(id)
}
