//! Which computer runs a role nobody named one for (docs/TEAMS.md "Where a
//! role runs"), chosen as it first starts: the one with the most room for a
//! role any of them may run, the one that has ChatGPT for a role of
//! ChatGPT's. Once it has a conversation it stays where that is.
//!
//! One that is turned down there after all — its limits say *not now*, its
//! code could not get there, a sign-in is missing — goes to the next one in
//! the same start ([`turned_down`]), and that computer is asked again a
//! minute later. A role whose computer is not paired any more has lost its
//! conversation with it, and is placed anew.

use super::*;
use crate::chatgpt::elsewhere;
pub(super) use crate::machines::choice::HERE;
use crate::machines::choice::{self, Choice, Wanted, What};
use crate::machines::code;
use crate::machines::resources::Resources;
use crate::machines::work::roles::lead;
use crate::mcp::sessions::target::Place;

/// How long a computer that turned a role down is not asked again.
const ASK_AGAIN_MS: i64 = 60_000;

/// Whether nobody named a computer for `role`: Mother Claude chooses one.
pub(super) fn is_open(team: &Team, role: &RoleDef) -> bool {
    let named = role.names_computer().is_some() || team.in_place_on(role).is_some();
    let free = (role.is_chatgpt() && !role.stays) || team.open_to(role).is_some();
    !named && !role.lead && free
}

/// The role has a conversation, on the computer it was given or on this
/// one, and stays with it.
fn has_conversation(state: &AppState, role: &RoleDef, slot: &RoleSlot) -> bool {
    let Some(id) = slot.session_id.as_deref() else {
        return false;
    };
    match &slot.remote {
        Some(there) => state
            .machines
            .store_read(|f| f.peer(&there.machine).is_some()),
        // (One Claude had is none ChatGPT goes on with.)
        None => !role.is_chatgpt() || state.chatgpt.threads.has(id),
    }
}

/// Why `role` cannot leave this computer, as a sentence; `None`: it can.
pub(super) async fn stays(state: &AppState, team: &Team, role: &RoleDef) -> Option<String> {
    let folder = PathBuf::from(team.project_of(&role.id));
    stays_with(state, folder, !team.added_folders(role).is_empty()).await
}

/// Where a role that prefers ChatGPT would work.
pub(crate) struct Whereabouts {
    /// The folder on this computer its work belongs to.
    pub folder: PathBuf,
    /// The paired computer its own folder is on (its id).
    pub there: Option<String>,
}

/// Whether ChatGPT can run `role`, which works `at` there: by what its start
/// asks ([`choose`]), so that a role given to it does not wait for one that
/// never comes.
pub(crate) async fn chatgpt_can(state: &AppState, role: &RoleDef, at: Whereabouts) -> bool {
    if let Some(machine) = &at.there {
        return elsewhere::other_for_role(state, Some(machine)).await;
    }
    if let Some(named) = role.names_computer() {
        let Some(spec) = crate::machines::work::roles::parse_spec(named) else {
            return false;
        };
        let paired = crate::machines::work::roles::candidates(state);
        let picked = crate::machines::work::roles::pick(&spec, &paired, None);
        return match picked {
            Ok(c) => elsewhere::other_for_role(state, Some(&c.id)).await,
            Err(_) => false,
        };
    }
    if elsewhere::own_for_role(state).await {
        return true;
    }
    !role.stays
        && elsewhere::other_for_role(state, None).await
        && stays_with(state, at.folder, !role.add_folders.is_empty())
            .await
            .is_none()
}

/// Why work in `folder` cannot leave this computer; `adds`: it uses other
/// folders of its team too.
async fn stays_with(state: &AppState, folder: PathBuf, adds: bool) -> Option<String> {
    if adds {
        return Some(
            "It uses other folders of its team, which are on this computer, so it stays here."
                .into(),
        );
    }
    let git = state.machines.moves.git();
    let why = tokio::task::spawn_blocking(move || {
        let Ok(top) = code::top_of(&git, &folder) else {
            return Some("Its folder is in no git repository");
        };
        if !crate::claude::paths::same_dir(&top, &folder) {
            return Some("Its folder is a part of a git repository, and only a whole one travels");
        }
        let part = code::shallow(&git, &folder).unwrap_or(false);
        part.then_some("Its project is a shallow clone, which holds only a part of its history")
    });
    let why = why.await.unwrap_or(None)?;
    Some(format!("{why}, so it stays on this computer."))
}

/// Why `role` does not go to `peer`, which said it `has` this.
fn refuses(
    state: &AppState,
    team: &Team,
    role: &RoleDef,
    peer: &crate::machines::store::PeerRecord,
    has: Option<&Resources>,
) -> Option<String> {
    if let Some(why) = lead::refuses(state, peer, role) {
        return Some(why);
    }
    match role.is_chatgpt() {
        true => None,
        false => choice::lacks_account(state, team.account_of(&role.id), peer, has),
    }
}

/// The other computers that turned `role` down in the last minute, and what
/// each said.
fn turned_down(state: &AppState, team: &str, role: &str) -> Vec<(String, String)> {
    let now = now_ms();
    state.teams.with_runtime(team, role, |r| {
        r.turned_down.retain(|t| t.until > now);
        let all = r.turned_down.iter();
        all.map(|t| (t.machine.clone(), t.why.clone())).collect()
    })
}

/// `machine` turned `role` down.
pub(super) fn note_turned_down(state: &AppState, team: &str, role: &str, machine: &str, why: &str) {
    let until = now_ms() + ASK_AGAIN_MS;
    state.teams.with_runtime(team, role, |r| {
        r.turned_down.retain(|t| t.machine != machine);
        r.turned_down.push(super::super::teams::TurnedDown {
            machine: machine.to_string(),
            why: why.to_string(),
            until,
        });
    });
}

/// The computer chosen for `role`, and why: `None` when it runs where its
/// conversation is, or where its template or its folder says. Else why none
/// can take it now. `full`: this one has no room for it, and why.
pub(super) async fn choose(
    state: &AppState,
    team: &Team,
    role: &RoleDef,
    slot: &RoleSlot,
    full: Option<&str>,
) -> Result<Option<Choice>, String> {
    if has_conversation(state, role, slot) {
        return Ok(None);
    }
    // Claude has it for ChatGPT, before that began: where that will work.
    if let Some(id) = slot.stand_in.as_ref().and_then(|w| w.machine.as_ref()) {
        if slot.remote.is_some() {
            return Ok(None);
        }
        let name = crate::machines::peer_name(state, id);
        // (No other one takes it: it waits with what that one said.)
        let said = turned_down(state, &team.id, &role.id);
        if let Some((_, why)) = said.into_iter().find(|(by, _)| by == id) {
            return Err(format!("{name} cannot take it: {why}"));
        }
        let why = format!("{name} has ChatGPT");
        let place = Place::Peer {
            id: id.clone(),
            name,
        };
        return Ok(Some(Choice { place, why }));
    }
    if !is_open(team, role) {
        // Given a computer it never worked on, while its team spread: it
        // runs here like any other now.
        let named = role.names_computer().is_some() || team.in_place_on(role).is_some();
        let given = slot.remote.is_some() && !named;
        return Ok(given.then(|| Choice {
            place: Place::Here,
            why: String::new(),
        }));
    }
    let mut turned_down = turned_down(state, &team.id, &role.id);
    turned_down.extend(full.map(|why| (HERE.to_string(), why.to_string())));
    if role.is_chatgpt() {
        let found = elsewhere::find_for_role(state, &turned_down, stays(state, team, role)).await;
        let place = found.map_err(|e| e.message)?;
        let why = format!("{} has ChatGPT", place.name(state));
        return Ok(Some(Choice { place, why }));
    }
    let needs = team.open_to(role).unwrap_or_default();
    let wanted = Wanted {
        needs: &needs,
        what: What::Role,
        stays: stays(state, team, role).await,
        refuses: &|peer, has| refuses(state, team, role, peer, has),
        turned_down: &turned_down,
    };
    choice::choose(state, wanted).await.map(Some)
}

/// `role` goes to `chosen`: a computer it was given before and never worked
/// on lets go of it, as does one that is gone with its conversation.
/// Its slot as it is then.
pub(super) async fn moved_to(
    state: &AppState,
    team: &Team,
    role: &RoleDef,
    slot: &RoleSlot,
    chosen: &Choice,
) -> RoleSlot {
    let to = chosen.place.machine();
    let away = |r: &crate::orchestration::teams::RemoteSlot| to != Some(r.machine.as_str());
    if !slot.remote.as_ref().is_some_and(away) {
        return slot.clone();
    }
    let (st, before, id) = (state.clone(), team.clone(), role.id.clone());
    tokio::spawn(async move { lead::remove(&st, &before, &id).await });
    // What the conversation that is gone held is anybody's again.
    if let Some(gone) = slot.session_id.as_deref() {
        let why = "the computer it was done on is not paired any more";
        give_back(state, team, gone, None, true, why);
    }
    let left = state.teams.update(&team.id, |t| {
        let slot = t.roles.entry(role.id.clone()).or_default();
        slot.retire();
        slot.clone()
    });
    left.unwrap_or_default()
}
