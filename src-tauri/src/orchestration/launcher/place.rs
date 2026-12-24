//! Which computer runs a role nobody named one for (docs/TEAMS.md "Where a
//! role runs"), chosen as it first starts: the one with the most room for a
//! role any of them may run, the one that has ChatGPT for a role of
//! ChatGPT's. It stays there: a role is where its conversation is.

use super::*;
use crate::chatgpt::elsewhere;
use crate::machines::choice::{self, Choice, What};
use crate::machines::code;
use crate::machines::work::roles::lead;

/// The computer chosen for `role`, and why. `None`: it runs where it did,
/// or where its template or its folder says. Else why none can take it now.
pub(super) async fn choose(
    state: &AppState,
    team: &Team,
    role: &RoleDef,
    slot: &RoleSlot,
) -> Result<Option<Choice>, String> {
    // (A conversation Claude had is none ChatGPT goes on with.)
    let goes_on = |id: &str| !role.is_chatgpt() || state.chatgpt.threads.has(id);
    if team.runs_elsewhere(role) || slot.session_id.as_deref().is_some_and(goes_on) {
        return Ok(None);
    }
    if role.is_chatgpt() {
        let found = elsewhere::find(state, None, elsewhere::Use::Role).await;
        let place = found.map_err(|e| e.message)?;
        let why = format!("{} has ChatGPT", place.name(state));
        return Ok((!place.is_here()).then_some(Choice { place, why }));
    }
    let Some(needs) = team.open_to(role) else {
        return Ok(None);
    };
    let git = state.machines.moves.git();
    let folder = PathBuf::from(team.project_of(&role.id));
    let travels = tokio::task::spawn_blocking(move || code::top_of(&git, &folder).is_ok()).await;
    let refuses = |peer: &_| lead::refuses(state, peer, role);
    choice::choose(
        state,
        &needs,
        What::Role,
        travels.unwrap_or(false),
        &refuses,
    )
    .await
    .map(Some)
}
