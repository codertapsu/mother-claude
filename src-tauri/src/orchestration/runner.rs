//! Whatever runs a role's session on this computer (docs/TEAMS.md "Who runs
//! a role"): Claude Code, as an owned session with a process of its own, or
//! ChatGPT, as a conversation open in Codex (`chatgpt::threads`). A
//! session's id says which.
//!
//! The rest of the teams asks about a role's session by its id, and never
//! what runs it: whether it is up and in a turn, whether it sits quiet or
//! has gone silent, what it runs with, whether it asks before it acts. It
//! tells it something, and stops it, the same way. What only one of them
//! has — how it is launched, what a pause of the user's does to it — stays
//! where that is done. A role on another computer is asked about there, with
//! these on that computer.

use crate::chatgpt::threads;
use crate::claude::model::PausedSummary;
use crate::claude::{control, live, owned, usage_guard};
use crate::orchestration::teams::Team;
use crate::server::error::{ApiError, ApiResult};
use crate::state::AppState;

/// Session `id` is a ChatGPT conversation.
fn chatgpts(state: &AppState, id: &str) -> bool {
    state.chatgpt.threads.has(id)
}

/// Whether session `id` is a role's, of a running team here or of one on a
/// paired computer that this one runs it for.
pub(crate) fn is_role(state: &AppState, id: &str) -> bool {
    state.teams.owned_role(id).is_some() || state.machines.work.roles.of_session(id).is_some()
}

/// Whether session `id` is up: it can be told something.
pub(crate) fn is_up(state: &AppState, id: &str) -> bool {
    state.control.controls(id) || state.chatgpt.threads.busy(id).is_some()
}

/// Whether session `id` runs on in a process an earlier run of Mother Claude
/// started (an update replaced it in the middle of a turn, a crash): nothing
/// reaches it, and it ends by itself once what it does is done.
pub(crate) fn left_over(state: &AppState, id: &str) -> bool {
    if is_up(state, id) {
        return false;
    }
    let ours = state.live.launch_flags(id).is_some_and(|f| f.mother_claude);
    // (One that just ended is still on the list for a moment.)
    let pid = state.live.get(id).and_then(|r| r.pid);
    ours && pid.is_some_and(live::pid_exists)
}

/// Why a role waits for the process an earlier run left with its session
/// ([`left_over`]): a second one would do the same work in the same files.
pub(crate) const LEFT_OVER: &str = "Its session still works in a process from before Mother \
                                    Claude restarted. It goes on here once that ends, or now \
                                    with “Continue here” on its page";

/// Whether session `id` is in a turn; `None` while it is not up.
pub(crate) fn busy(state: &AppState, id: &str) -> Option<bool> {
    match chatgpts(state, id) {
        true => state.chatgpt.threads.busy(id),
        false => state.control.is_idle(id).map(|idle| !idle),
    }
}

/// How a pause of the user's (or a plan limit's) holds session `id`.
pub(crate) fn paused(state: &AppState, id: &str) -> Option<PausedSummary> {
    usage_guard::paused_summary(state, id)
}

/// Whether a limit of its account's plan pauses session `id`.
pub(crate) fn is_limited(state: &AppState, id: &str) -> bool {
    paused(state, id).is_some_and(|p| p.kind != "manual")
}

/// Something in session `id` waits for an answer.
fn asks(state: &AppState, id: &str) -> bool {
    state.pending.list(id).iter().any(|p| p.answerable)
}

/// Whether session `id` sits quiet: between turns with nothing in the
/// background that will resume it, held by no pause and with nothing that
/// waits for an answer. Its own stream says whether a turn runs or a message
/// waits, and what runs in the background before its files show it; the
/// pending store what waits for an answer; the session list only what its
/// files show (background work, a wakeup or a cron job that resumes it:
/// `background`), as its status may still say working a moment after a card
/// was answered. Codex tells all there is of a ChatGPT conversation.
pub async fn quiet(state: &AppState, id: &str) -> bool {
    if busy(state, id) != Some(false) {
        return false;
    }
    if chatgpts(state, id) {
        return state.chatgpt.threads.is_quiet(id) && !asks(state, id);
    }
    let stream = owned::live_state(state, id).is_some_and(|l| control::stream_work(&l).any());
    if stream || asks(state, id) || paused(state, id).is_some() {
        return false;
    }
    use crate::claude::model::SessionStatus as S;
    state
        .find_session(id)
        .await
        .is_some_and(|s| s.live && s.status != S::Background)
}

/// Since when session `id` has given no sign of life in its turn: its last
/// work, or the turn's start ([`control::ControlRegistry::turn_heard_at`]).
/// `None` between turns, and while something in it waits for an answer or a
/// pause holds it: those are told on their own.
pub async fn silent_since(state: &AppState, id: &str) -> Option<i64> {
    let heard = match chatgpts(state, id) {
        true => state.chatgpt.threads.heard_at(id)?,
        false => state.control.turn_heard_at(id)?,
    };
    let told = asks(state, id) || paused(state, id).is_some();
    (!told).then_some(heard)
}

/// The model session `id` runs with now, while it is up.
pub(crate) fn model(state: &AppState, id: &str) -> Option<String> {
    match busy(state, id).is_some() && chatgpts(state, id) {
        true => state.chatgpt.threads.model_of(id),
        false => state.control.state(id).and_then(|l| l.model),
    }
}

/// Whether session `id` runs without permission prompts now.
pub(crate) async fn unprompted(state: &AppState, id: &str) -> bool {
    match chatgpts(state, id) {
        true => state.chatgpt.threads.is_unprompted(id),
        false => owned::runs_unapproved(state, id).await,
    }
}

/// Tell session `id` something: it takes it now, or behind the turn that
/// runs. `sender`: the right of whoever wrote it to what nobody approves
/// (`None`: Mother Claude's own words). Whether it took it.
pub(crate) async fn tell(state: &AppState, id: &str, text: &str, sender: Option<bool>) -> bool {
    if chatgpts(state, id) {
        let may = sender.unwrap_or(true);
        return threads::send(state, may, id, text, &[]).await.is_ok();
    }
    match sender {
        None => owned::send(state, id, text, &[]).await.is_ok(),
        Some(may) => owned::send_as(state, may, id, text, &[]).await.is_ok(),
    }
}

/// Hand session `id`, a role's, its task's packet `text`. (Of a ChatGPT that never
/// answers it nothing of that is passed on: whoever has the role next is handed the
/// task anew.) Whether it took it.
pub(crate) async fn hand(state: &AppState, id: &str, text: &str) -> bool {
    match chatgpts(state, id) {
        true => {
            let sent = threads::send_for_role(state, id, text, Vec::new());
            sent.await.is_ok()
        }
        false => tell(state, id, text, None).await,
    }
}

/// Conversation `id` of ChatGPT's is a role's from now on, which changes nothing
/// by itself. One its user opened meanwhile was offered none of a role's tools,
/// which Codex asks for once: it is closed, and opens as the role's.
/// `session_busy` while it is in a turn of theirs.
pub(crate) async fn hold_to_role(state: &AppState, id: &str) -> ApiResult<()> {
    if state.chatgpt.tools.is_of_role(id) || !is_up(state, id) {
        return threads::only_read(state, id).await;
    }
    if busy(state, id) == Some(true) {
        return Err(ApiError::conflict(
            "session_busy",
            "Its conversation with ChatGPT is in a turn of its user's now.",
        ));
    }
    threads::only_read(state, id).await?;
    threads::stop(state, id).await
}

/// `team` runs again: a conversation of ChatGPT's that is still open here
/// was the user's meanwhile, and is a role's from now on, which changes
/// nothing by itself. One they opened again was offered none of a role's
/// tools, which Codex asks for once: it is closed, and starts as the role
/// when there is work for it. (Claude Code's sessions were stopped, and
/// start again as their roles are.)
pub(crate) async fn held_again(state: &AppState, team: &Team) {
    for role in team.template.roles.iter().filter(|r| r.is_chatgpt()) {
        let slot = team.slot(&role.id);
        let here = slot.session_id.filter(|_| slot.remote.is_none());
        let Some(id) = here.filter(|id| chatgpts(state, id)) else {
            continue;
        };
        let mut held = threads::only_read(state, &id).await;
        if held.is_ok() && is_up(state, &id) && !state.chatgpt.tools.is_of_role(&id) {
            held = threads::stop(state, &id).await;
        }
        if let Err(e) = held {
            tracing::warn!(session = %id, code = %e.code, "a role's conversation could not be held to its role");
        }
    }
}

/// Stop session `id`, in a turn or not; `why` for whoever is asked
/// something by it.
pub(crate) async fn stop(state: &AppState, id: &str, why: &str) {
    if chatgpts(state, id) {
        // (What it asked is withdrawn with it.)
        if let Err(e) = threads::stop(state, id).await {
            tracing::warn!(session = %id, code = %e.code, "a role's ChatGPT conversation did not stop");
        }
        return;
    }
    if state.control.controls(id) {
        let _ = owned::kill(state, id).await;
        crate::pending::withdraw_session(state, id, why).await;
    }
}
