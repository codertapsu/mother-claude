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
use crate::chatgpt::elsewhere;
use crate::chatgpt::threads::{self, Start};
use crate::claude::model::Access;
use crate::mcp::sessions::target::Place;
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
        Err(e) if is_gone(&e) => {
            if e.code == "chatgpt_conversation_gone" {
                // Nothing can be read in it here either.
                threads::forget(state, id).await;
            }
            Ok(None)
        }
        Err(e) => Err(e),
    }
}

/// The paired computer whose ChatGPT runs a role nobody named a computer
/// for: this computer's own comes first, and a role stays where its
/// conversation is. `None`: it runs here, or where its template says. Else
/// why ChatGPT is ready nowhere now.
pub(super) async fn place(
    state: &AppState,
    team: &Team,
    role: &RoleDef,
    slot: &RoleSlot,
) -> Result<Option<String>, String> {
    let has_one = |id: &str| state.chatgpt.threads.has(id);
    let stays = team.runs_elsewhere(role) || slot.session_id.as_deref().is_some_and(has_one);
    if !role.is_chatgpt() || stays {
        return Ok(None);
    }
    match elsewhere::find(state, None, elsewhere::Use::Role).await {
        Ok(Place::Here) => Ok(None),
        Ok(Place::Peer { id, .. }) => Ok(Some(id)),
        Err(e) => Err(e.message),
    }
}

/// A role's conversation, open in Codex and told what the role is, with
/// nothing said in it yet.
pub(crate) struct Opened {
    pub id: String,
    /// It goes on in the role's last one, or in a copy of that.
    pub resumed: bool,
}

/// Open a role's conversation in folder `cwd` under `name`: `before`, its
/// last one, when ChatGPT still has it, else a new one. It changes nothing
/// by itself (`Access::Read`).
pub(crate) async fn open(
    state: &AppState,
    before: Option<&str>,
    name: &str,
    cwd: String,
    told: String,
    choice: &ModelChoice,
) -> Result<Opened, ApiError> {
    if let Some(id) = before {
        if let Some(id) = go_on(state, id, name, told.clone(), choice).await? {
            return Ok(Opened { id, resumed: true });
        }
    }
    let start = Start {
        cwd,
        model: Some(choice.model.clone()).filter(|m| m != CHATGPTS_OWN),
        effort: choice.effort.clone(),
        access: Access::Read,
        name: Some(name.to_string()),
        ..Default::default()
    };
    let id = threads::open_for_role(state, start, told).await?;
    Ok(Opened { id, resumed: false })
}

/// Its first message did not go in: closed again, as it was.
pub(crate) async fn close(state: &AppState, open: &Opened) {
    match open.resumed {
        true => crate::orchestration::runner::stop(state, &open.id, "its role did not start").await,
        // Nothing was said in it: nobody misses it.
        false => threads::forget(state, &open.id).await,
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
    let choice = &decision.choice;
    // Its last conversation, when that was ChatGPT's — but for a task sent
    // back past its rounds, which a new one takes.
    let fresh = task.is_some_and(Task::wants_fresh);
    let before = slot
        .session_id
        .as_deref()
        .filter(|id| !slot.foreign && !fresh && state.chatgpt.threads.has(id));
    let name = team.session_name(&role.id);
    let told = super::charter(team, role);
    let opened = open(state, before, &name, cwd, told, choice)
        .await
        .map_err(fail)?;
    let id = opened.id.clone();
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
    } = opening(state, team, role, &id, task, opened.resumed, None);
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
        close(state, &opened).await;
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
