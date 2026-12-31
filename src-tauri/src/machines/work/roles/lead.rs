//! The lead's computer (docs/PLAN-MACHINES.md Phase 4 decision 9): its
//! launcher starts a role whose template names another computer *there*
//! ([`start`]: the computer resolved, a binding minted, the lead's code
//! snapshotted and sent — part 2's transfer — and the computer asked to
//! admit and start it), forwards stops, idle stops and resumes ([`stop`],
//! [`start`] again), hands it messages ([`message`]; what somebody wrote in
//! the team's thread with its sender's right, [`team_message`]), follows it
//! ([`refresh_all`]: its session's state into the team's view), takes back
//! what it did when it finishes a task ([`land`]: the branch
//! `mother-claude/<computer>/<team>/<role>-<task>`, forward only) and
//! answers its board calls ([`board_call`]: only with the binding). A role
//! removed with its team is taken away there ([`remove`]) — at once, or as
//! soon as that computer can be asked ([`retry_removals`]).
//!
//! A role whose own folder is on another computer works there **in place**
//! ([`super::InPlace`]): the same steps without the code — the computer is
//! the folder's (it must list [`super::IN_PLACE`] and have given this one
//! `run` and `control`), nothing is snapshotted or sent, nothing comes
//! back, and its `task_done` only tells the board where its work stands
//! there ([`super::WorkThere`]).

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;
use serde_json::{json, Value};

use super::{
    check_binding, is_binding_id, new_binding, secret_sha256, BindingClaim, BindingKey, InPlace,
    RoleSpec, WorkThere, IN_DIR, OUT_DIR,
};
use crate::chatgpt::fallback::{Leaves, Part};
use crate::claude::owned;
use crate::machines::chunks::{self, PutError};
use crate::machines::code::{self, TaskBranchError, TaskTip};
use crate::machines::grants::Grant;
use crate::machines::work::target::FileSpec;
use crate::machines::work::tasks::target::AccountAsk;
use crate::machines::{self as m, moves};
use crate::mcp::sessions::later::Awaited;
use crate::orchestration::board::{Begin, Change, RemoteWork, Start, Task};
use crate::orchestration::launcher::{self, StartError};
use crate::orchestration::outside;
use crate::orchestration::router;
use crate::orchestration::sources::{self, Source};
use crate::orchestration::stand_in;
use crate::orchestration::teams::{RemoteSlot, RoleSlot, Team};
use crate::orchestration::templates::RoleDef;
use crate::orchestration::work::DiffError;
use crate::server::context::{ClientContext, Principal};
use crate::server::devices::audit::AuditEntry;
use crate::server::error::{ApiError, ApiResult};
use crate::state::AppState;

mod place;
mod transfer;

use place::{begin_in_place, resolve_in_place, work_in_place};
pub use place::{bring_deliverable, deliverable, deliverables, diff, hands_over, head_there};
use transfer::{code_for, land_for_done, send_code, take_results, without_result, To};
pub use transfer::{land, renew};

/// A plain request's time.
const CALL: Duration = Duration::from_secs(30);
/// How long the other computer may take to set the code up and start the
/// session.
const START: Duration = Duration::from_secs(10 * 60);
/// A running role is looked at this often; one that is not, less.
const REFRESH_MS: i64 = 2_500;
const REFRESH_IDLE_MS: i64 = 30_000;
fn now() -> i64 {
    m::now()
}

/// The header the lead sends for a team: the right of whoever started it
/// (a role without permission prompts needs it there too).
fn acting(state: &AppState, team: &Team) -> String {
    m::acting::machine_header(&m::this_name(state), team.starter.may_dangerous)
}

/// A JSON call to `machine` about a role: its answer, or the refusal in its
/// own words.
async fn call(
    state: &AppState,
    machine: &str,
    method: &str,
    path: &str,
    body: Option<&Value>,
    acting: &str,
    timeout: Duration,
) -> Result<Value, ApiError> {
    let name = m::peer_name(state, machine);
    match moves::call(state, machine, method, path, body, acting, timeout).await {
        Ok((s, v)) if (200..300).contains(&s) => Ok(v),
        Ok((404, v)) if v.pointer("/error/code").is_none() => Err(ApiError::conflict(
            "update_needed",
            format!("Update Mother Claude on {name}: it does not run team roles yet."),
        )),
        Ok((s, v)) => Err(moves::refusal(s, &v, &name)),
        Err(e) => Err(ApiError::new(
            axum::http::StatusCode::BAD_GATEWAY,
            "machine_unreachable",
            format!("{name} can't be reached right now: {e}"),
        )),
    }
}

fn audit(state: &AppState, action: &str, team: &Team, role: &str, slot: &RemoteSlot, extra: Value) {
    let mut detail = json!({
        "team": team.id,
        "role": role,
        "binding": slot.binding,
        "machine": slot.machine,
    });
    if let (Some(d), Some(e)) = (detail.as_object_mut(), extra.as_object()) {
        for (k, v) in e {
            d.insert(k.clone(), v.clone());
        }
    }
    state.devices.audit.record(AuditEntry {
        action: action.to_string(),
        device_id: Some(slot.machine.clone()),
        device_name: Some(m::peer_name(state, &slot.machine)),
        detail: Some(detail),
        ..AuditEntry::now()
    });
}

/// Whether this computer may start a role on `peer` now, or why not.
fn why_not(state: &AppState, peer: &crate::machines::store::PeerRecord) -> Option<String> {
    let name = peer.display_name();
    if !peer.capabilities.is_empty() && !peer.capabilities.iter().any(|c| c == super::CAPABILITY) {
        return Some(format!(
            "Update Mother Claude on {name}: it does not run team roles yet."
        ));
    }
    crate::machines::work::source::why_not(state, peer)
}

/// The paired computer the role's `machine` names, or the one it was given
/// (`placed`, or where it is already), ready for it, or why not in the
/// user's words.
fn resolve(
    state: &AppState,
    role: &RoleDef,
    slot: &RoleSlot,
    placed: Option<&str>,
) -> Result<crate::machines::store::PeerRecord, String> {
    let there = slot.remote.as_ref().map(|r| r.machine.as_str());
    let given = placed.or(there);
    let spec = role.names_computer().or(given).unwrap_or_default();
    let Some(parsed) = super::parse_spec(spec) else {
        return Err(format!("The {} role names no computer.", role.title));
    };
    if super::names_this(state, spec) {
        return Err(format!(
            "The {} role names this computer: leave `machine` out to run it here.",
            role.title
        ));
    }
    let candidates = super::candidates(state);
    let prefer = slot.remote.as_ref().map(|r| r.machine.as_str());
    let chosen =
        super::pick(&parsed, &candidates, prefer).map_err(|u| super::unresolved_text(spec, &u))?;
    let peer = state
        .machines
        .store_read(|f| f.peer(&chosen.id).cloned())
        .ok_or_else(|| super::unresolved_text(spec, &super::Unresolved::Unknown))?;
    match refuses(state, &peer, role) {
        Some(why) => Err(why),
        None => Ok(peer),
    }
}

/// Why `role` cannot run on `peer` now; `None`: it can.
pub(crate) fn refuses(
    state: &AppState,
    peer: &crate::machines::store::PeerRecord,
    role: &RoleDef,
) -> Option<String> {
    if let Some(why) = why_not(state, peer) {
        return Some(why);
    }
    let free = crate::claude::owned::is_dangerous_mode(Some(role.mode()));
    if !free || lets_unprompted(state, peer) {
        return None;
    }
    Some(format!(
        "The {} role runs in {} on {name}, which needs {name}'s Dangerous permission for this \
         computer: on {name}, open Computers, press Change on {this}'s card and tick Dangerous.",
        role.title,
        role.mode(),
        name = peer.display_name(),
        this = m::this_name(state)
    ))
}

/// Whether `peer`, as far as it said, lets this computer's sessions run there
/// without permission prompts.
pub fn lets_unprompted(state: &AppState, peer: &crate::machines::store::PeerRecord) -> bool {
    let lan = state.machines.link(&peer.id).path == Some(m::transport::PathKind::Lan);
    let given = peer.their_grants;
    given.is_none_or(|g| g.allows(Grant::Dangerous, lan))
}

/// The paired computer a role runs on, or would start on now: the one its
/// own folder is on, else the one its `machine` names (for an `os:`, the
/// one it ran on before), else the one it was given. `None` when it runs
/// here, was given none yet, or names no computer this one knows.
pub fn computer_of(
    state: &AppState,
    team: &Team,
    role: &RoleDef,
    slot: &RoleSlot,
) -> Option<crate::machines::store::PeerRecord> {
    let id = match team.in_place_on(role) {
        Some(id) => id,
        None => {
            let there = slot.remote.as_ref().map(|r| r.machine.as_str());
            match role.names_computer() {
                Some(spec) => {
                    let parsed = super::parse_spec(spec)?;
                    let candidates = super::candidates(state);
                    super::pick(&parsed, &candidates, there).ok()?.id.clone()
                }
                None => there?.to_string(),
            }
        }
    };
    state.machines.store_read(|f| f.peer(&id).cloned())
}

/// Why no review goes to `role` now, in the user's words: the computer it
/// runs on does not review a team's work yet (`None`: it does, or the role
/// runs here). Another role of its kind takes the review, else the role
/// waits for that computer's update.
pub fn review_waits(
    state: &AppState,
    team: &Team,
    role: &RoleDef,
    slot: &RoleSlot,
) -> Option<String> {
    let peer = computer_of(state, team, role, slot)?;
    (!peer.capabilities.iter().any(|c| c == super::REVIEW))
        .then(|| super::review_update(peer.display_name()))
}

/// The account a role runs under (its own, else the team's), as the other
/// computer matches it (by name).
fn account_ask(state: &AppState, team: &Team, role: &str) -> AccountAsk {
    let account = team.account_of(role);
    AccountAsk {
        name: state
            .accounts
            .get(account)
            .map(|a| a.name)
            .unwrap_or_default(),
        is_default: account == crate::claude::accounts::DEFAULT_ID,
    }
}

/// What the other computer answered to *may it start, and where*.
#[derive(Debug, Default)]
struct There {
    admitted: bool,
    reasons: Vec<String>,
    alive: bool,
    known: bool,
    resumable: bool,
    wants_code: bool,
    session: Option<String>,
    folder: String,
    os: String,
    haves: Vec<String>,
    /// The results it made for this lead, work of a task its role lost
    /// among them.
    results: u32,
    /// It took the role as one that works in place.
    in_place: bool,
    /// In place: the folder of this computer code sync keeps the same as
    /// the role's folder there.
    synced: Option<String>,
}

fn there_of(v: &Value) -> There {
    let s = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_string);
    let b = |k: &str| v.get(k).and_then(Value::as_bool).unwrap_or(false);
    There {
        admitted: b("admitted"),
        reasons: v
            .get("reasons")
            .and_then(Value::as_array)
            .map(|l| {
                l.iter()
                    .filter_map(Value::as_str)
                    .map(|r| r.chars().filter(|c| !c.is_control()).take(300).collect())
                    .take(10)
                    .collect()
            })
            .unwrap_or_default(),
        alive: b("alive"),
        known: b("known"),
        resumable: b("resumable"),
        wants_code: b("wantsCode"),
        session: s("session").filter(|s| owned::is_uuid(s)),
        folder: s("folder")
            .map(|f| f.chars().filter(|c| !c.is_control()).take(4096).collect())
            .unwrap_or_default(),
        os: s("os").unwrap_or_default(),
        in_place: b("inPlace"),
        synced: s("synced")
            .map(|f| -> String { f.chars().filter(|c| !c.is_control()).take(4096).collect() })
            .filter(|f| !f.is_empty()),
        haves: haves_of(v),
        results: v.get("results").and_then(Value::as_u64).unwrap_or(0) as u32,
    }
}

/// The commits a computer says a snapshot may leave out.
fn haves_of(v: &Value) -> Vec<String> {
    let list = v.get("haves").and_then(Value::as_array);
    list.into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter(|h| code::is_oid(h))
        .take(code::MAX_HAVES)
        .map(str::to_string)
        .collect()
}

/// Where a role on another computer runs, for its charter.
pub struct Place {
    pub machine_name: String,
    pub folder: String,
    pub lead_machine: String,
    /// That computer carries team messages ([`super::MESSAGES`]): the role
    /// has `team_send` there. Without it the role reports on the board.
    pub messages: bool,
    /// That computer's team tools take the board's newer arguments
    /// ([`super::BOARD2`]): a need, concerns, evidence.
    pub board2: bool,
    /// That computer's team tools review ([`super::REVIEW`]): the role has
    /// `task_diff`, `task_review` and `team_playbook` there.
    pub review: bool,
    /// That computer's team tools take answers to a task's acceptance
    /// criteria ([`super::BOARD3`]).
    pub board3: bool,
    /// That computer's team tools set a task aside until a time
    /// ([`super::LATER`]).
    pub later: bool,
    /// That computer sets the role's worktree to each task's code
    /// ([`super::FRESH_CODE`]), also while its session runs.
    pub fresh_code: bool,
    /// It works in place: the folder of that computer the team names,
    /// whether it has a worktree of its own in it, and the team's other
    /// folders there its session may use. `folder` is then where its
    /// session runs (that worktree, else the folder itself).
    pub in_place: Option<InPlace>,
    /// The sessions its team may ask, as that computer reaches them.
    pub sources: Vec<Source>,
}

/// Start (or resume) a role's session on another computer — the one its
/// `machine` names, where it works on the lead's code, or the one its own
/// folder is on, where it works in place: resolved (Machines on, online,
/// its `run` grant for this computer; in place also its `control` grant and
/// a Mother Claude that knows the mode), a binding minted the first time,
/// the lead's code snapshotted and sent when that computer will take it (in
/// place none: only the binding is made known), then that computer admits
/// (its own `capacity::admit`) and starts it. The task is claimed for the
/// session before it starts, as for a local role.
///
/// A role ChatGPT runs is opened there first: ChatGPT names the
/// conversation, the task is claimed for that one, and then its first
/// message goes in. `placed`: the computer it was given, when neither its
/// template nor its folder names one.
pub async fn start(
    state: &AppState,
    team: &Team,
    role: &RoleDef,
    slot: &RoleSlot,
    task: Option<&Task>,
    decision: &router::Decision,
    placed: Option<&str>,
) -> Result<String, StartError> {
    if let Err(e) = m::using(state) {
        return Err(StartError::Refused(e.message));
    }
    // In place: its own folder is on another computer, and it runs there.
    let there_folder = team.folder_of(role).filter(|f| f.machine.is_some());
    let in_place = there_folder.as_ref().map(|f| InPlace {
        folder: f.path.clone(),
        worktree: role.worktree,
        add_folders: team.added_folders(role),
    });
    let peer = match there_folder.as_ref().and_then(|f| f.machine.as_deref()) {
        Some(machine) => resolve_in_place(
            state,
            role,
            machine,
            there_folder.as_ref().map_or("", |f| f.path.as_str()),
        ),
        None => resolve(state, role, slot, placed),
    }
    .map_err(StartError::Refused)?;
    let name = peer.display_name().to_string();
    let chatgpts = role.is_chatgpt();
    // An older one would start Claude Code for it.
    if chatgpts && !peer.capabilities.iter().any(|c| c == super::CHATGPT) {
        return Err(StartError::Waiting(vec![super::chatgpt_update(&name)]));
    }
    // A review needs the tools that read a task's change and give the
    // verdict: on a computer whose team tools have none yet, it waits for
    // that computer's update.
    if task.is_some_and(Task::is_review) && !peer.capabilities.iter().any(|c| c == super::REVIEW) {
        return Err(StartError::Waiting(vec![super::review_update(&name)]));
    }
    // Nor does it start where nothing would hold it to its team's files.
    let both = !role.paths.is_empty() && !team.owned_by(role).is_empty();
    if both && !peer.capabilities.iter().any(|c| c == super::OWNS) {
        return Err(StartError::Waiting(vec![super::owns_update(&name)]));
    }
    let git = state.machines.moves.git();
    // The code it works at: its folder on this computer (in place none
    // travels). It is also the project this computer counts the role in.
    let source = team.project_of(&role.id);
    let top = match &in_place {
        Some(_) => None,
        None => {
            let (g, project, source) = (git.clone(), PathBuf::from(&source), source.clone());
            let top = tokio::task::spawn_blocking(move || code::top_of(&g, &project))
                .await
                .map_err(|e| StartError::Failed(e.to_string()))?
                .map_err(|_| {
                    StartError::Refused(format!(
                        "A role on another computer works at the project's code: {source} must \
                         be in a git repository."
                    ))
                })?;
            Some(top)
        }
    };
    // The binding it had there, in the same mode (a role that worked on the
    // lead's code and now has a folder there starts over).
    let same = slot.remote.as_ref().filter(|r| {
        r.machine == peer.id && is_binding_id(&r.binding) && r.in_place == in_place.is_some()
    });
    let (mut binding, mut secret) = match same {
        Some(r) => (r.binding.clone(), None),
        None => {
            let (b, s) = new_binding();
            (b, Some(s))
        }
    };
    // It goes on with a task it holds: its worktree there stays as it left
    // it. Started without one (somebody writes to it), it may hold one all
    // the same.
    let holds =
        |t: &Task| t.status.held() && t.claimed_by.is_some() && t.claimed_by == slot.session_id;
    let held = match task {
        Some(t) => holds(t),
        None => state
            .teams
            .boards
            .read(&team.project, |b| b.tasks.iter().any(holds)),
    };
    // The commit its worktree there is to be at (in place none travels).
    let mut at = match &in_place {
        Some(_) => None,
        None => code_for(state, team, role, task).await,
    };
    // Sent back past its role's rounds: a new session of the role takes it
    // there, never its conversation resumed.
    let fresh = task.is_some_and(Task::wants_fresh);
    let acting = acting(state, team);
    let mut there = There::default();
    for _ in 0..2 {
        let resume = slot
            .resumes()
            .filter(|_| secret.is_none() && !fresh)
            .filter(|id| owned::is_uuid(id));
        let mut ask = json!({
            "binding": binding,
            "team": team.id,
            "role": role.id,
            // (A copy of a project is this computer's alone: there it is
            // that project's checkout.)
            "project": crate::orchestration::copies::counts_as(&source),
            "projectName": crate::machines::setup::folders::name_of(&source),
            "account": account_ask(state, team, &role.id),
            "model": decision.choice.model,
            "priority": task.map(|t| t.priority).unwrap_or(2),
            "held": held,
            "resume": resume,
            "at": at,
            "assistant": role.assistant,
        });
        if let Some(p) = &in_place {
            ask["inPlace"] = json!(p);
        }
        let v = call(
            state,
            &peer.id,
            "POST",
            "/peer/teams/roles/prepare",
            Some(&ask),
            &acting,
            CALL,
        )
        .await
        .map_err(|e| StartError::Refused(e.message))?;
        there = there_of(&v);
        if in_place.is_some() && !there.in_place {
            // A Mother Claude that does not know the mode read the request
            // as a role on the lead's code: never start that instead.
            return Err(StartError::Refused(super::in_place_update(&name)));
        }
        if there.known || secret.is_some() {
            break;
        }
        // It no longer knows the binding (removed there): a new one.
        let (b, s) = new_binding();
        binding = b;
        secret = Some(s);
    }
    // What the slot keeps of the binding it had: everything while it is
    // the same one (what was taken back, the branch), nothing for a new one.
    let mut kept = same
        .filter(|r| r.binding == binding)
        .cloned()
        .unwrap_or_default();
    // Work it did there for a task it lost comes here before its worktree
    // leaves it.
    if there.admitted && !there.alive && there.results > kept.landed {
        take_results(state, team, &role.id, there.results).await?;
        if let Some(r) = state
            .teams
            .get(&team.id)
            .and_then(|t| t.slot(&role.id).remote)
        {
            if r.binding == binding {
                kept = r;
            }
        }
        // It may be this very task's, which starts from it then.
        if in_place.is_none() {
            let read = |b: &crate::orchestration::board::Board| b.get(task?.id).cloned();
            let task = state.teams.boards.read(&team.project, read);
            at = code_for(state, team, role, task.as_ref()).await;
        }
    }
    let slot_remote = |folder: &str| RemoteSlot {
        machine: peer.id.clone(),
        machine_name: name.clone(),
        os: if there.os.is_empty() {
            peer.os.clone()
        } else {
            there.os.clone()
        },
        binding: binding.clone(),
        secret_sha256: match &secret {
            Some(s) => secret_sha256(s),
            None => kept.secret_sha256.clone(),
        },
        folder: folder.to_string(),
        in_place: in_place.is_some(),
        ..kept.clone()
    };
    if there.alive {
        // Its session runs there already (this computer restarted, or a
        // start crossed another): the role is up.
        let session = there
            .session
            .clone()
            .ok_or_else(|| StartError::Failed(format!("{name} answered oddly.")))?;
        // It was sent nothing: its conversation's charter revision stays,
        // and what waits for it in the thread goes to it as it runs.
        bind(
            state,
            team,
            role,
            &session,
            slot_remote(&there.folder),
            decision,
            None,
        );
        note_status(state, &binding, true, false, &session);
        return Ok(session);
    }
    if !there.admitted {
        return Err(StartError::Waiting(
            there
                .reasons
                .iter()
                .map(|r| format!("on {name}: {r}"))
                .collect(),
        ));
    }
    // The id it runs under: its last session's when that resumes there.
    let resume = slot
        .resumes()
        .filter(|_| there.resumable && secret.is_none() && !fresh)
        .map(str::to_string);
    let session = resume
        .clone()
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    // Where its work starts: on the lead's code, once its result is here
    // (`Board::set_remote`); in place, where that computer reads its
    // checkout as the session starts (below). A computer that sets its
    // worktree to a task's code has done so by its first message.
    let begin = at
        .clone()
        .filter(|_| super::sets_fresh_code(state, &peer.id))
        .map(|tip| Begin {
            start: Some(Start {
                tip,
                set: true,
                ..Default::default()
            }),
            ..Default::default()
        });
    let claim = |session: &str, begin: Option<Begin>| {
        launcher::claim_for(state, team, role, task, session, decision, begin)
    };
    let mut assigned = match chatgpts {
        true => None,
        false => claim(&session, begin.clone()),
    };
    // It did not start: what was claimed for it goes back.
    let back = |assigned: &Option<Change>, why: &str| {
        let new = resume.is_none();
        launcher::give_back(state, team, &session, assigned.as_ref(), new, why);
    };
    // A new binding is kept before that computer hears of it. A start that
    // fails or waits from here on, or whose answer never arrives, goes on
    // with the same one — the next `prepare` says whether it is known there,
    // and whether its session runs after all — so that computer never keeps
    // a role under a binding nobody remembers (in place, its folder would
    // stay in this team for good), and the team's removal takes it away.
    if secret.is_some() {
        let remote = slot_remote(&there.folder);
        state.teams.update(&team.id, |t| {
            t.roles.entry(role.id.clone()).or_default().remote = Some(remote);
        });
    }
    let mut code_sent = false;
    let sent = match (&in_place, &top) {
        // In place no code travels: a new binding is only made known there.
        (Some(p), _) => match &secret {
            Some(s) => begin_in_place(state, team, role, &peer.id, &binding, s, p, &acting).await,
            None => Ok(()),
        },
        (None, Some(top)) if there.wants_code || secret.is_some() => {
            code_sent = true;
            let to = To {
                machine: &peer.id,
                binding: &binding,
                secret: secret.as_deref(),
                next: false,
            };
            let haves = there.haves.clone();
            send_code(state, team, role, to, top, at.clone(), haves, &acting).await
        }
        (None, _) => Ok(()),
    };
    if let Err(e) = sent {
        back(&assigned, launcher::DID_NOT_START);
        return Err(e);
    }
    // Its code may have been on the way for minutes: nothing starts for a
    // team that was stopped meanwhile.
    if state.teams.get(&team.id).is_none_or(|t| t.stopped) {
        back(&assigned, "its team was stopped");
        return Err(StartError::Refused("The team was stopped.".into()));
    }
    let place = Place {
        machine_name: name.clone(),
        folder: there.folder.clone(),
        lead_machine: m::this_name(state),
        messages: peer.capabilities.iter().any(|c| c == super::MESSAGES),
        board2: peer.capabilities.iter().any(|c| c == super::BOARD2),
        review: peer.capabilities.iter().any(|c| c == super::REVIEW),
        board3: peer.capabilities.iter().any(|c| c == super::BOARD3),
        later: peer.capabilities.iter().any(|c| c == super::LATER),
        fresh_code: super::sets_fresh_code(state, &peer.id),
        in_place: in_place.clone(),
        sources: sources::for_computer(state, team, &peer.id),
    };
    // A computer that does not know what a team owns holds the role to one
    // list: its own, or else its team's (one with both was refused above).
    let (paths, owns) = match (team.owned_by(role), role.paths.is_empty()) {
        (owns, true) => (owns.to_vec(), Vec::new()),
        (owns, false) => (role.paths.clone(), owns.to_vec()),
    };
    let spec = RoleSpec {
        session_name: team.session_name(&role.id),
        charter: launcher::charter_for(team, role, Some(&place)),
        agents: Some(launcher::agents_elsewhere(team)),
        paths,
        read_only: role.read_only,
        owns,
        add_dirs: role.add_dirs.clone(),
        permission_mode: role.mode().to_string(),
        model: decision.choice.model.clone(),
        effort: decision.choice.effort.clone(),
        fallback_model: launcher::fallback_models(state, &decision.choice),
        budget_usd: launcher::session_budget(state, team, role),
        priority: task.map(|t| t.priority).unwrap_or(2),
        assistant: role.assistant,
        sources: place.sources.clone(),
        uses: outside::used_by(&team.template, role),
        tools: outside::allowed_for(team, role),
        unasked: team.unasked,
        stands_in: slot.stand_in.is_some(),
    };
    // Its first message, with what waited for it in the team's thread
    // (taken only now: a code transfer before this can take a while).
    let first = |session: &str, resumed: bool| {
        launcher::opening(state, team, role, session, task, resumed, Some(&place))
    };
    let mut opening = (!chatgpts).then(|| first(&session, resume.is_some()));
    let mut ask = json!({
        "sessionId": session,
        "resume": resume,
        "held": held,
        "code": code_sent,
        // Each on a branch of its own task here: the copy there may move to
        // newer code whether or not they were merged.
        "taken": kept.landed,
        "task": task.map(|t| t.id),
        "review": task.is_some_and(Task::is_review),
        "spec": spec,
        "prompt": opening.as_ref().map_or("", |o| o.text.as_str()),
        "account": account_ask(state, team, &role.id),
        "takesHeld": true,
    });
    if let Some(p) = &in_place {
        ask["inPlace"] = json!(p);
    }
    let started = call(
        state,
        &peer.id,
        "POST",
        &format!("/peer/teams/roles/{binding}/start"),
        Some(&ask),
        &acting,
        START,
    )
    .await;
    let v = match started {
        Ok(v) => v,
        Err(e) => {
            back(&assigned, launcher::DID_NOT_START);
            return Err(StartError::Failed(e.message));
        }
    };
    if v.get("state").and_then(Value::as_str) == Some("waiting") {
        back(&assigned, "its computer had no room for it yet");
        let reasons = there_of(&v).reasons;
        return Err(StartError::Waiting(
            reasons.iter().map(|r| format!("on {name}: {r}")).collect(),
        ));
    }
    let named = v
        .get("session")
        .and_then(Value::as_str)
        .filter(|s| owned::is_uuid(s))
        .map(str::to_string);
    if chatgpts && named.is_none() {
        return Err(StartError::Failed(format!("{name} answered oddly.")));
    }
    let session = named.unwrap_or(session);
    let resumed = match chatgpts {
        true => v.get("resumed").and_then(Value::as_bool) == Some(true),
        false => resume.is_some(),
    };
    let folder = v
        .get("folder")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or(there.folder.clone());
    let mut remote = slot_remote(&folder);
    if let Some(b) = v
        .get("base")
        .and_then(Value::as_str)
        .filter(|b| code::is_oid(b))
    {
        remote.base = Some(b.to_string());
    }
    // What its conversation knows of how the team works now. A computer
    // whose tools lack what a revision tells of (team_send; a need,
    // concerns, evidence) gave it a charter without it: it hears of it once
    // that computer has it (its next resume).
    let told = crate::orchestration::charter::rev_for(Some(&place));
    bind(
        state,
        team,
        role,
        &session,
        remote.clone(),
        decision,
        Some(told),
    );
    // (What it may ask and use may have changed while it started.)
    if let Some(now) = state.teams.get(&team.id) {
        let def = now.role(&role.id);
        let tools = def
            .map(|r| outside::allowed_for(&now, r))
            .unwrap_or_default();
        let same = tools == spec.tools
            && now.unasked == spec.unasked
            && sources::for_computer(state, &now, &peer.id) == spec.sources;
        if !same {
            state.teams.update(&team.id, |t| {
                if let Some(s) = t.roles.get_mut(&role.id) {
                    s.sources_due = true;
                }
            });
        }
    }
    note_status(state, &binding, true, false, &session);
    if chatgpts {
        // The task and the role are its: it may ask for them at once.
        assigned = claim(&session, begin);
        let words = first(&session, resumed);
        // (One started with nothing to do yet is told nothing: it waits.)
        let said = match words.text.trim().is_empty() {
            true => Ok(Value::Null),
            false => {
                let written = Some(words.written.as_slice());
                say(state, team, &peer.id, &binding, &words.text, written).await
            }
        };
        if let Err(e) = said {
            let new = !resumed;
            let why = launcher::DID_NOT_START;
            launcher::give_back(state, team, &session, assigned.as_ref(), new, why);
            let bound = state.teams.get(&team.id);
            let team = bound.as_ref().unwrap_or(team);
            stop(state, team, &role.id, "its first message did not go in").await;
            // What it was to be told it has not heard: the next start says it.
            state.teams.update(&team.id, |t| {
                if let Some(s) = t.roles.get_mut(&role.id) {
                    s.charter_changed = slot.charter_changed;
                    s.charter_rev = slot.charter_rev;
                    s.away_since = slot.away_since;
                    s.owed.clone_from(&slot.owed);
                }
            });
            return Err(StartError::Failed(e.message));
        }
        opening = Some(words);
    }
    for m in opening.into_iter().flat_map(|o| o.carried.reached()) {
        crate::orchestration::delegation::publish_message(state, &team.id, &m);
    }
    // What a pause held there for the session that had the role before this one.
    let held = v
        .get("held")
        .and_then(Value::as_array)
        .into_iter()
        .flatten();
    let held: Vec<String> = held
        .filter_map(Value::as_str)
        .take(LEFT_MAX)
        .map(str::to_string)
        .collect();
    if !held.is_empty() {
        let parts: Vec<Part> = held.iter().cloned().map(Part::from).collect();
        let text = stand_in::owed_words(&parts).unwrap_or_default();
        let written = Some(parts.as_slice());
        let said = say(state, team, &peer.id, &binding, &text, written).await;
        if said.is_err() {
            stand_in::owes(state, &team.id, &role.id, held);
        }
    }
    // In place: the task it was handed starts where that computer read its
    // checkout before the session started.
    let head = v
        .get("head")
        .and_then(Value::as_str)
        .filter(|h| in_place.is_some() && code::is_oid(h))
        .map(str::to_string);
    let assigned = match (assigned, head) {
        (Some(mut c), Some(head)) => {
            let holder = c.task.claimed_by.clone().unwrap_or_default();
            let started = state.teams.boards.mutate(&team.project, |b| {
                Ok::<_, crate::orchestration::board::BoardError>(b.start_work(
                    c.task.id,
                    &holder,
                    Some(head),
                    !role.worktree,
                ))
            });
            if let Ok(Some(t)) = started {
                c.task = t;
            }
            Some(c)
        }
        (c, _) => c,
    };
    if let Some(c) = assigned {
        let tid = c.task.id;
        crate::orchestration::metrics::task_started(
            state,
            &crate::orchestration::delegation::outcome_id(&team.project, tid),
            &source,
            Some(&role.id),
            &session,
        );
        crate::orchestration::delegation::on_change(state, &team.id, c).await;
    }
    if let Some(t) = task.filter(|_| fresh) {
        launcher::fresh_started(state, team, t, &session).await;
    }
    audit(
        state,
        "team.remote.start",
        team,
        &role.id,
        &remote,
        json!({
            "session": session,
            "resumed": resumed,
            "inPlace": in_place.is_some(),
            "assistant": role.assistant,
        }),
    );
    crate::server::ws::publish_notice(
        state,
        crate::claude::model::NoticeLevel::Info,
        format!(
            "Started the {} role of {} on {name} ({}{})",
            role.title,
            team.label,
            decision.choice.model,
            decision
                .choice
                .effort
                .as_deref()
                .map(|e| format!(" @ {e}"))
                .unwrap_or_default()
        ),
        None,
    );
    // Its folder there is one code sync keeps the same as a folder here:
    // what it changes comes back like anyone's edits there. Said once, with
    // the binding's first start.
    if let (Some(p), Some(here), true) = (&in_place, &there.synced, secret.is_some()) {
        crate::server::ws::publish_notice(
            state,
            crate::claude::model::NoticeLevel::Warning,
            format!(
                "The {} role of {} works in {} on {name} itself, and code sync keeps that folder \
                 the same as {here} on this computer: what it changes there arrives here as any \
                 edit made there does.",
                role.title, team.label, p.folder
            ),
            None,
        );
    }
    Ok(session)
}

/// The role's slot, bound to its session there. `told`: its session just
/// got its first message (a new conversation with today's charter, or a
/// resumed one told what changed since), and the charter revision it knows
/// now.
fn bind(
    state: &AppState,
    team: &Team,
    role: &RoleDef,
    session: &str,
    remote: RemoteSlot,
    decision: &router::Decision,
    told: Option<u32>,
) {
    let now = now();
    state.teams.bind(&team.id, &role.id, session, false, now);
    let choice = decision.choice.clone();
    let reason = decision.reason.clone();
    state.teams.update(&team.id, |t| {
        if let Some(s) = t.roles.get_mut(&role.id) {
            s.model = Some(choice);
            s.model_reason = Some(reason);
            s.wanted = false;
            s.worktree_path = Some(remote.folder.clone()).filter(|f| !f.is_empty());
            s.remote = Some(remote);
            if told.is_some() {
                s.charter_rev = told;
                s.charter_changed = false;
                s.sources_due = false;
                s.has_told();
            }
        }
    });
}

/// What the lead knows of a role's session there now.
fn note_status(state: &AppState, binding: &str, alive: bool, busy: bool, session: &str) {
    let at = now();
    state.teams.set_remote_status(binding, |s| {
        s.alive = alive;
        s.busy = busy;
        s.session = Some(session.to_string());
        s.unreachable = false;
        s.gone = false;
        // Heard of just now: its silence, if any, is the next look's.
        s.silent_since = None;
        s.waits = None;
        s.at = at;
    });
}

/// The role's session there stopped (by hand, its idle stop, the team's
/// stop). Whether that computer said so.
pub async fn stop(state: &AppState, team: &Team, role: &str, why: &str) -> bool {
    let slot = team.slot(role);
    let Some(r) = slot.remote.clone() else {
        return false;
    };
    let path = format!("/peer/teams/roles/{}/stop", r.binding);
    let ok = call(
        state,
        &r.machine,
        "POST",
        &path,
        Some(&json!({ "why": why })),
        &acting(state, team),
        CALL,
    )
    .await
    .is_ok();
    let at = now();
    state.teams.set_remote_status(&r.binding, |s| {
        s.alive = false;
        s.busy = false;
        s.at = at;
    });
    audit(
        state,
        "team.remote.stop",
        team,
        role,
        &r,
        json!({ "delivered": ok }),
    );
    ok
}

/// A message to the role's session there (a task's packet, a board
/// notice). Whether it was delivered.
pub async fn message(state: &AppState, team: &Team, role: &str, text: &str) -> bool {
    let slot = team.slot(role);
    let Some(r) = slot.remote.clone() else {
        return false;
    };
    let said = say(state, team, &r.machine, &r.binding, text, None).await;
    said.is_ok()
}

/// The sessions `team` may ask, the tools of other apps its roles use, or
/// whether they are never asked (`orchestration::unasked`) changed: the
/// computer role `role` runs on holds it to them from now on, and
/// its session reads `text` (nothing when it is empty). False when that
/// computer could not be asked: it is told with the next look at the role
/// ([`refresh`]). (An older one knows no such list: each question, and each
/// call, there is a card.)
pub async fn tell_sources(state: &AppState, team: &Team, role: &str, text: &str) -> bool {
    let Some(r) = team.slot(role).remote else {
        return false;
    };
    let path = format!("/peer/teams/roles/{}/message", r.binding);
    let sources = sources::for_computer(state, team, &r.machine);
    let def = team.role(role);
    let uses = def.map(|r| outside::used_by(&team.template, r));
    let tools = def.map(|r| outside::allowed_for(team, r));
    let body = json!({ "text": text, "sources": sources, "uses": uses.unwrap_or_default(),
                       "tools": tools.unwrap_or_default(), "unasked": team.unasked });
    let acting = acting(state, team);
    match call(state, &r.machine, "POST", &path, Some(&body), &acting, CALL).await {
        Ok(_) => true,
        // Said again once it can be: not reached, or it lets this computer do
        // nothing there over the way it was asked just now.
        Err(e) if e.status.is_server_error() => false,
        Err(e) => !matches!(e.code.as_str(), "grant_missing" | "machines_off"),
    }
}

/// [`tell_sources`] of what the team lets the role `role` do by now: it stays
/// due until the computer it runs on took that, and nothing changed meanwhile.
pub async fn tell_due(state: &AppState, team_id: &str, role: &str) {
    let Some(team) = state.teams.get(team_id) else {
        return;
    };
    if !tell_sources(state, &team, role, "").await {
        return;
    }
    let lets = |t: &Team| {
        let tools = |r: &RoleDef| (outside::used_by(&t.template, r), outside::allowed_for(t, r));
        (t.sources.clone(), t.role(role).map(tools), t.unasked)
    };
    let said = lets(&team);
    state.teams.update(team_id, |t| {
        let same = lets(t) == said;
        if let Some(s) = t.roles.get_mut(role) {
            s.sources_due = !same;
        }
    });
}

/// The session of role `role`, which runs on another computer, takes `ask`
/// for its next task (`launcher::tune`): what it runs with then, as
/// that computer says. `None`: it could not be asked, or its Mother Claude
/// is older and changes nothing in a session that runs.
pub(crate) async fn tune(
    state: &AppState,
    team: &Team,
    role: &str,
    ask: &crate::orchestration::launcher::tune::Ask,
) -> Option<crate::orchestration::launcher::tune::Took> {
    let r = team.slot(role).remote?;
    let path = format!("/peer/teams/roles/{}/message", r.binding);
    let body = json!({ "text": "", "tune": ask });
    let acting = acting(state, team);
    let said = call(state, &r.machine, "POST", &path, Some(&body), &acting, CALL).await;
    crate::orchestration::launcher::tune::Took::read(said.ok()?.get("took")?)
}

/// A task's packet for the role's session there: of a ChatGPT that never answers it
/// nothing is passed on (`runner::hand`). Whether it was delivered.
pub async fn hand(state: &AppState, team: &Team, role: &str, text: &str) -> bool {
    let Some(r) = team.slot(role).remote else {
        return false;
    };
    let nothing = Some(&[][..]);
    let said = say(state, team, &r.machine, &r.binding, text, nothing).await;
    said.is_ok()
}

/// What ChatGPT's conversation of a role there, at `r`, leaves to whoever has that
/// next, its plan being used up; `since`: when it was handed its task. (Nothing of
/// a computer that does not answer, or whose Mother Claude does not know to say.)
pub async fn left(state: &AppState, team: &Team, r: &RemoteSlot, since: Option<i64>) -> Leaves {
    let path = format!("/peer/teams/roles/{}/left", r.binding);
    let ago = since.map(|at| (now() - at).max(0));
    let ask = json!({ "ms": ago });
    let acting = acting(state, team);
    let said = call(state, &r.machine, "POST", &path, Some(&ask), &acting, CALL).await;
    let left = said.ok().and_then(|v| serde_json::from_value(v).ok());
    let mut left: Leaves = left.unwrap_or_default();
    left.told.truncate(LEFT_MAX);
    left
}

/// What ChatGPT's conversation of a role there left ([`left`]) is kept here now: that
/// one tells it nobody any more.
pub async fn has_left(state: &AppState, team: &Team, r: &RemoteSlot) {
    let path = format!("/peer/teams/roles/{}/left", r.binding);
    let (ask, acting) = (json!({ "taken": true }), acting(state, team));
    let _ = call(state, &r.machine, "POST", &path, Some(&ask), &acting, CALL).await;
}

/// The most messages one role leaves unanswered that another one is told.
const LEFT_MAX: usize = 50;

/// Mother Claude's own words into the session of `binding` on `machine`. `written`:
/// what of them was written to the role, when that is not all
/// (`fallback::Leaves`).
async fn say(
    state: &AppState,
    team: &Team,
    machine: &str,
    binding: &str,
    text: &str,
    written: Option<&[Part]>,
) -> ApiResult<Value> {
    let path = format!("/peer/teams/roles/{binding}/message");
    let mut body = json!({ "text": text });
    if let Some(written) = written {
        body["written"] = json!(written);
    }
    let acting = acting(state, team);
    call(state, machine, "POST", &path, Some(&body), &acting, CALL).await
}

/// Whether `machine` gave this computer its `dangerous` grant on the path
/// in use, as it last said: what a message into a session there that runs
/// without permission prompts needs besides its sender's right. A computer
/// that has not said yet is asked (its answer tells).
pub fn backs_dangerous(state: &AppState, machine: &str) -> bool {
    let lan = state.machines.link(machine).path == Some(m::transport::PathKind::Lan);
    state.machines.store_read(|f| {
        f.peer(machine).is_none_or(|p| {
            p.their_grants
                .is_none_or(|g| g.allows(Grant::Dangerous, lan))
        })
    })
}

/// A message somebody wrote in the team's thread, to the role's session
/// there: with its sender's right to write to a session that runs without
/// permission prompts (`may_dangerous`), which that computer weighs against
/// what the session runs in now and against its own `dangerous` grant for
/// this computer. `from`: how its log names the sender. Whether the session
/// took it: a refusal there (it runs without prompts now, a pause holds it,
/// it stopped) leaves the message waiting here, and the role's next status
/// says why.
pub async fn team_message(
    state: &AppState,
    team: &Team,
    role: &str,
    text: &str,
    from: &str,
    may_dangerous: bool,
) -> bool {
    let slot = team.slot(role);
    let Some(r) = slot.remote.clone() else {
        return false;
    };
    if !may_dangerous && !super::carries_messages(state, &r.machine) {
        // Only a computer that carries team messages checks what its
        // session runs in now: an older one would take a message into a
        // session that stopped asking for approvals since it started.
        return false;
    }
    let path = format!("/peer/teams/roles/{}/message", r.binding);
    call(
        state,
        &r.machine,
        "POST",
        &path,
        Some(&json!({ "text": text, "from": from })),
        &m::acting::machine_header(&m::this_name(state), may_dangerous),
        CALL,
    )
    .await
    .is_ok()
}

/// A direct message to a role session of this computer's teams that runs
/// on another computer, while that session is stopped there (its idle
/// stop, a stop by hand): the lead's launcher resumes it there with its
/// role's options — `launcher::start_role`, the path new work takes, so
/// that computer's admission, the charter, the settings, the team tools
/// and the guard as at every start — then the message goes to it.
/// `None`: not such a session, or it runs there (the message goes to it as
/// any message does). A role that runs without approvals needs the
/// sender's dangerous right.
pub async fn resume_with(
    state: &AppState,
    machine: &str,
    session: &str,
    text: &str,
    may_dangerous: bool,
) -> ApiResult<Option<crate::claude::model::MessageReceipt>> {
    if !owned::is_uuid(session) {
        return Ok(None);
    }
    let found = state.teams.all().into_iter().find_map(|t| {
        let role = t
            .roles
            .iter()
            .find(|(_, s)| {
                s.session_id.as_deref() == Some(session)
                    && s.remote.as_ref().is_some_and(|r| r.machine == machine)
            })?
            .0
            .clone();
        Some((t, role))
    });
    let Some((team, role)) = found else {
        return Ok(None);
    };
    let Some(def) = team.role(&role).cloned() else {
        return Ok(None);
    };
    // How it is there now: the last word may be minutes old.
    refresh(state, &team.id, &role).await;
    let binding = team
        .slot(&role)
        .remote
        .map(|r| r.binding)
        .unwrap_or_default();
    if state.teams.remote_status(&binding).is_some_and(|s| s.alive) {
        return Ok(None);
    }
    if owned::is_dangerous_mode(Some(def.mode())) && !may_dangerous {
        return Err(ApiError::dangerous_blocked(
            "This role's session runs without approvals: resuming it needs the dangerous right.",
        ));
    }
    if text.trim().is_empty() || text.len() > owned::MAX_TEXT_BYTES || text.contains('\0') {
        return Err(ApiError::unprocessable(
            "invalid_message",
            "The message is empty or too long.",
        ));
    }
    // For the task it held, as the launcher's own resume does ("you were
    // working on this"), then the message. (One it set aside waits for its
    // time.)
    let held = state.teams.boards.read(&team.project, |b| {
        let held = b.held_by(session).filter(|t| t.aside().is_none());
        held.map(|t| t.id)
    });
    let running = launcher::running_workers(state).await;
    match launcher::start_role(state, &team.id, &role, held, &running).await {
        Ok(_) => {}
        Err(StartError::Waiting(reasons)) => {
            return Err(ApiError::conflict(
                "role_waiting",
                format!("The {} role waits: {}", def.title, reasons.join("; ")),
            )
            .with("reasons", json!(reasons)))
        }
        Err(e) => {
            return Err(ApiError::conflict(
                "role_not_resumed",
                format!("The {} role could not be resumed: {e}", def.title),
            ))
        }
    }
    let team = state
        .teams
        .get(&team.id)
        .ok_or_else(|| ApiError::conflict("role_not_resumed", "The team was removed meanwhile."))?;
    if !message(state, &team, &role, text).await {
        return Err(ApiError::new(
            axum::http::StatusCode::BAD_GATEWAY,
            "role_not_reached",
            format!(
                "The {} role's session was resumed but did not take the message: send it again.",
                def.title
            ),
        ));
    }
    if let Some(r) = team.slot(&role).remote {
        audit(
            state,
            "team.remote.resume",
            &team,
            &role,
            &r,
            json!({ "why": "message" }),
        );
    }
    Ok(Some(crate::claude::model::MessageReceipt {
        delivery: crate::claude::model::Delivery::Sent,
        message_id: uuid::Uuid::new_v4().to_string(),
        after: None,
        session: None,
    }))
}

/// `POST /peer/teams/roles/wake`: the computer that runs a role of this
/// computer's teams got a message for its stopped session — the lead's to
/// resume. Accepted with the binding this computer minted (as a board
/// call); then as [`resume_with`]; a session that runs meanwhile just gets
/// the message.
#[derive(Debug, Deserialize)]
pub struct WakeCall {
    pub binding: String,
    #[serde(default)]
    pub secret: String,
    pub team: String,
    pub role: String,
    pub session: String,
    pub text: String,
}

pub async fn wake(state: &AppState, ctx: &ClientContext, b: WakeCall) -> ApiResult<Value> {
    let Principal::Peer { machine: from, .. } = &ctx.principal else {
        return Err(ApiError::forbidden(
            "peer_only",
            "Only a paired computer can call this.",
        ));
    };
    m::serving(state)?;
    if !crate::orchestration::teams::is_team_id(&b.team) {
        return Err(refused());
    }
    let team = state.teams.get(&b.team).ok_or_else(refused)?;
    let slot = team.slot(&b.role);
    let r = slot.remote.clone().ok_or_else(refused)?;
    let key = BindingKey {
        binding: &r.binding,
        machine: &r.machine,
        team: &team.id,
        role: &b.role,
        secret_sha256: &r.secret_sha256,
        session: slot.session_id.as_deref(),
    };
    let claim = BindingClaim {
        from,
        binding: &b.binding,
        secret: &b.secret,
        team: &b.team,
        role: &b.role,
        session: &b.session,
    };
    if let Err(why) = check_binding(&key, &claim) {
        tracing::warn!(?why, team = %team.id, role = %b.role, "a wake call's binding was refused");
        state.devices.audit.record(AuditEntry {
            action: "team.remote.refused".into(),
            device_id: Some(from.clone()),
            device_name: Some(m::peer_name(state, from)),
            detail: Some(json!({ "team": team.id, "role": b.role, "call": "wake" })),
            ..AuditEntry::now()
        });
        return Err(refused());
    }
    let receipt = match resume_with(state, from, &b.session, &b.text, ctx.may_dangerous()).await? {
        Some(r) => r,
        // It runs there after all: the message goes to it.
        None => {
            if !message(state, &team, &b.role, &b.text).await {
                return Err(ApiError::new(
                    axum::http::StatusCode::BAD_GATEWAY,
                    "role_not_reached",
                    "The role's session did not take the message: send it again.",
                ));
            }
            crate::claude::model::MessageReceipt {
                delivery: crate::claude::model::Delivery::Sent,
                message_id: uuid::Uuid::new_v4().to_string(),
                after: None,
                session: None,
            }
        }
    };
    Ok(json!({ "receipt": receipt }))
}

/// Whether `machine` took the role under `binding` away, or knows none.
async fn remove_there(state: &AppState, machine: &str, binding: &str, acting: &str) -> bool {
    let path = format!("/peer/teams/roles/{binding}");
    matches!(
        moves::call(state, machine, "DELETE", &path, None, acting, CALL).await,
        Ok((200..=299 | 404, _))
    )
}

/// The team is removed: the other computer takes the role's worktree and
/// record away, and this computer the binding's folder and refs. A role
/// that worked in place leaves its folder and its worktree there as they
/// are (that computer only forgets the binding), and has no refs here.
///
/// A computer that cannot be asked now (asleep, off, Computers off there)
/// is asked again until it can ([`retry_removals`]): the team is gone here,
/// so nobody else would, and the role it kept would hold its worktree — in
/// place, its folder *in a team* — for good.
pub async fn remove(state: &AppState, team: &Team, role: &str) {
    let Some(r) = team.slot(role).remote else {
        return;
    };
    let ok = remove_there(state, &r.machine, &r.binding, &acting(state, team)).await;
    if !ok {
        let at = now();
        state
            .machines
            .work
            .roles
            .removals
            .add(super::removals::Removal {
                machine: r.machine.clone(),
                binding: r.binding.clone(),
                team: team.id.clone(),
                role: role.to_string(),
                at,
                tried_at: at,
            });
        let title = team.role(role).map_or(role, |d| d.title.as_str());
        let name = m::peer_name(state, &r.machine);
        crate::server::ws::publish_notice(
            state,
            crate::claude::model::NoticeLevel::Info,
            format!(
                "{name} can't be reached right now, so it still knows the {title} role of {}: \
                 Mother Claude takes it away there as soon as it can.",
                team.label
            ),
            None,
        );
    }
    if !r.in_place {
        let git = state.machines.moves.git();
        let (project, binding) = (PathBuf::from(team.project_of(role)), r.binding.clone());
        let _ = tokio::task::spawn_blocking(move || {
            let top = code::top_of(&git, &project)?;
            code::drop_task_refs(&git, &top, &binding)
        })
        .await;
    }
    if let Some(dir) = state.machines.work.roles.dir_of(&r.binding) {
        let _ = std::fs::remove_dir_all(dir);
    }
    state.teams.forget_remote_status(&r.binding);
    audit(
        state,
        "team.remote.remove",
        team,
        role,
        &r,
        json!({ "there": ok, "inPlace": r.in_place }),
    );
}

/// Asks again for every role removed here that its computer has not taken
/// away ([`super::removals`]; the launcher's loop, a try a minute each):
/// only a computer that is paired and can be asked now. One that took the
/// role away, or knows none, is done.
pub fn retry_removals(state: &AppState, now: i64) {
    if m::using(state).is_err() {
        return;
    }
    for r in state.machines.work.roles.removals.due(now) {
        let ready = state
            .machines
            .store_read(|f| f.peer(&r.machine).cloned())
            .is_some_and(|p| why_not(state, &p).is_none());
        if !ready {
            continue;
        }
        let st = state.clone();
        tokio::spawn(async move {
            let acting = m::acting::machine_header(&m::this_name(&st), false);
            if !remove_there(&st, &r.machine, &r.binding, &acting).await {
                return;
            }
            st.machines.work.roles.removals.done(&r.binding);
            st.devices.audit.record(AuditEntry {
                action: "team.remote.remove".into(),
                device_id: Some(r.machine.clone()),
                device_name: Some(m::peer_name(&st, &r.machine)),
                detail: Some(json!({
                    "team": r.team,
                    "role": r.role,
                    "binding": r.binding,
                    "machine": r.machine,
                    "there": true,
                    "later": true,
                })),
                ..AuditEntry::now()
            });
        });
    }
}

// ─── following it ──────────────────────────────────────────────────────────────

/// Looks at every role of every team that runs on another computer (the
/// launcher's loop calls it every few seconds): its session's state into
/// the team's view, and a result there not here yet taken.
pub fn refresh_all(state: &AppState) {
    let at = now();
    retry_removals(state, at);
    for team in state.teams.all() {
        for (role, slot) in &team.roles {
            let Some(r) = &slot.remote else {
                continue;
            };
            let due = match state.teams.remote_status(&r.binding) {
                None => true,
                Some(s) => {
                    let every = if s.alive { REFRESH_MS } else { REFRESH_IDLE_MS };
                    !s.refreshing && at - s.at >= every
                }
            };
            if !due {
                continue;
            }
            state
                .teams
                .set_remote_status(&r.binding, |s| s.refreshing = true);
            let (st, team_id, role) = (state.clone(), team.id.clone(), role.clone());
            tokio::spawn(async move { refresh(&st, &team_id, &role).await });
        }
    }
}

/// One look at a role there.
pub async fn refresh(state: &AppState, team_id: &str, role: &str) {
    let Some(team) = state.teams.get(team_id) else {
        return;
    };
    let slot = team.slot(role);
    let Some(r) = slot.remote.clone() else {
        return;
    };
    let path = format!("/peer/teams/roles/{}?landed={}", r.binding, r.landed);
    let acting = acting(state, &team);
    // One that is not paired any more ran it for the last time: the role is
    // gone with it, as when it was removed there.
    let paired = state.machines.store_read(|f| f.peer(&r.machine).is_some());
    let answer = match paired {
        true => moves::call(state, &r.machine, "GET", &path, None, &acting, CALL).await,
        false => Ok((404, Value::Null)),
    };
    let at = now();
    let own = m::self_id(state).unwrap_or_default();
    let mut land_now = false;
    let before = state.teams.remote_status(&r.binding);
    match answer {
        Ok((200, v)) => {
            let results = v.get("results").and_then(Value::as_u64).unwrap_or(0) as u32;
            // In place nothing comes back: its work stays in its folder.
            land_now = !r.in_place && results > r.landed;
            state.teams.set_remote_status(&r.binding, |s| {
                s.alive = v.get("alive").and_then(Value::as_bool).unwrap_or(false);
                s.busy = v.get("busy").and_then(Value::as_bool).unwrap_or(false);
                s.unprompted = v
                    .get("unprompted")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                s.paused = v.get("paused").and_then(Value::as_bool).unwrap_or(false);
                s.quiet = v.get("quiet").and_then(Value::as_bool);
                s.silent_since = v
                    .get("silentMs")
                    .and_then(Value::as_i64)
                    .filter(|ms| *ms >= 0)
                    .map(|ms| at.saturating_sub(ms));
                let says = |what: &str| v.get(what).and_then(Value::as_bool).unwrap_or(false);
                s.place_wanted = says("placeWanted");
                s.place_due = says("placeDue");
                let waits = v.get("waits").and_then(Value::as_str);
                s.waits = waits.map(|w| w.chars().filter(|c| !c.is_control()).take(300).collect());
                s.unanswered = says("unanswered");
                s.limited = says("limited");
                let awaits = v.get("awaits").and_then(Value::as_array);
                let heard = |a: &Value| {
                    let mut a = Awaited::from_peer(a, &own, at)?;
                    // (By the name this computer knows it by.)
                    if let Some(id) = a.machine.as_deref() {
                        let known = state.machines.store_read(|f| f.peer(id).is_some());
                        a.computer = known.then(|| m::peer_name(state, id)).or(a.computer);
                    }
                    Some(a)
                };
                s.awaits = awaits
                    .into_iter()
                    .flatten()
                    .take(20)
                    .filter_map(heard)
                    .collect();
                s.session = v
                    .get("session")
                    .and_then(Value::as_str)
                    .filter(|x| owned::is_uuid(x))
                    .map(str::to_string);
                s.results = results;
                s.denials = v.get("denials").and_then(Value::as_u64).unwrap_or(0) as u32;
                s.error = v
                    .get("error")
                    .and_then(Value::as_str)
                    .map(|e| e.chars().take(500).collect());
                s.kept_note = v
                    .get("keptNote")
                    .and_then(Value::as_str)
                    .map(|e| e.chars().take(500).collect());
                s.unreachable = false;
                s.gone = false;
                s.refreshing = false;
                s.at = at;
            });
        }
        Ok((404, _)) => {
            // Removed there: the next start mints a new binding.
            state.teams.set_remote_status(&r.binding, |s| {
                s.alive = false;
                s.busy = false;
                s.gone = true;
                s.refreshing = false;
                s.at = at;
            });
        }
        _ => {
            state.teams.set_remote_status(&r.binding, |s| {
                s.unreachable = true;
                s.refreshing = false;
                s.at = at;
            });
        }
    }
    let after = state.teams.remote_status(&r.binding);
    // What the team's view and the loop act on (a pause that ended, a
    // session that asks for approvals again: what waited for it goes now).
    let seen = |s: &crate::orchestration::teams::RemoteStatus| {
        (
            s.alive,
            s.busy,
            s.unreachable,
            s.gone,
            s.paused,
            s.unprompted,
            (s.awaits.iter())
                .map(|a| (a.session.clone(), a.question.clone()))
                .collect::<Vec<_>>(),
        )
    };
    let changed = before.as_ref().map(seen) != after.as_ref().map(seen);
    if changed {
        state.teams.nudge();
        crate::orchestration::delegation::publish_team(state, team_id).await;
    }
    let reached = after.is_some_and(|s| !s.unreachable && !s.gone);
    if slot.sources_due && reached {
        tell_due(state, team_id, role).await;
    }
    if land_now {
        let (st, team_id, role) = (state.clone(), team_id.to_string(), role.to_string());
        tokio::spawn(async move {
            let _ = land(&st, &team_id, &role).await;
        });
    }
}

// ─── the role's board calls ────────────────────────────────────────────────────

/// `POST /peer/teams/board`: a team tool the role session on another
/// computer called, with its binding.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BoardCall {
    pub binding: String,
    #[serde(default)]
    pub secret: String,
    pub team: String,
    pub role: String,
    #[serde(default)]
    pub session: Option<String>,
    pub tool: String,
    #[serde(default)]
    pub args: Value,
    /// `task_done`: the result its work became there (fetched first).
    #[serde(default)]
    pub result: Option<u32>,
    /// `task_done` without a result: nothing changed since the last one, or
    /// why that computer could not take what did (one from before v0.22.0
    /// says neither).
    #[serde(default)]
    pub nothing: bool,
    #[serde(default)]
    pub not_taken: Option<String>,
    /// `task_done` of a role that works in place: where its work stands in
    /// its folder there (nothing is fetched).
    #[serde(default)]
    pub work: Option<WorkThere>,
    /// `task_claim` of a role that works in place: the commit its checkout
    /// is at there — where the task's work starts, when the claim hands it
    /// the task.
    #[serde(default)]
    pub head: Option<String>,
}

fn refused() -> ApiError {
    ApiError::forbidden(
        "binding_refused",
        "This computer runs no such team role on yours.",
    )
}

/// A board call from a role on another computer: accepted only with the
/// binding this computer minted for that team, role and computer, and the
/// role's current session; then the board's normal rules, as for a role
/// session here. `task_done` first takes its work back as the task's
/// branch, which the task records. Answers `{result}` or `{error}` (the
/// tool's own refusal).
pub async fn board_call(state: &AppState, ctx: &ClientContext, b: BoardCall) -> ApiResult<Value> {
    let Principal::Peer {
        machine: from, lan, ..
    } = &ctx.principal
    else {
        return Err(ApiError::forbidden(
            "peer_only",
            "Only a paired computer can call this.",
        ));
    };
    m::serving(state)?;
    if !crate::orchestration::teams::is_team_id(&b.team) {
        return Err(refused());
    }
    let team = state.teams.get(&b.team).ok_or_else(refused)?;
    let slot = team.slot(&b.role);
    let r = slot.remote.clone().ok_or_else(refused)?;
    let key = BindingKey {
        binding: &r.binding,
        machine: &r.machine,
        team: &team.id,
        role: &b.role,
        secret_sha256: &r.secret_sha256,
        session: slot.session_id.as_deref(),
    };
    let claim = BindingClaim {
        from,
        binding: &b.binding,
        secret: &b.secret,
        team: &b.team,
        role: &b.role,
        session: b.session.as_deref().unwrap_or_default(),
    };
    if let Err(why) = check_binding(&key, &claim) {
        tracing::warn!(?why, team = %team.id, role = %b.role, "a board call's binding was refused");
        state.devices.audit.record(AuditEntry {
            action: "team.remote.refused".into(),
            device_id: Some(from.clone()),
            device_name: Some(m::peer_name(state, from)),
            detail: Some(json!({ "team": team.id, "role": b.role, "tool": b.tool })),
            ..AuditEntry::now()
        });
        return Err(refused());
    }
    if !crate::orchestration::mcp::is_team_tool(&b.tool) {
        return Err(ApiError::not_found("unknown_tool", "No such team tool."));
    }
    let session = slot.session_id.clone().unwrap_or_default();
    let work = match (b.tool.as_str(), b.result, &b.work) {
        // In place: where its work stands there, as that computer read it.
        ("task_done", _, Some(w)) if r.in_place => Some(work_in_place(state, &r, w)),
        ("task_done", result, _) if !r.in_place => {
            let done = crate::orchestration::mcp::task_id(&b.args).ok();
            Some(match result {
                Some(_) => land_for_done(state, &team.id, &b.role, &r, done).await,
                None => {
                    let why = b.not_taken.as_deref().filter(|_| !b.nothing);
                    without_result(state, &team, &r, done, why)
                }
            })
        }
        _ => None,
    };
    let call = crate::orchestration::mcp::RemoteCall {
        machine: from.clone(),
        machine_name: m::peer_name(state, from),
        work,
        start: b
            .head
            .clone()
            .filter(|h| r.in_place && b.tool == "task_claim" && code::is_oid(h)),
        // What its role writes into a session here that runs without
        // permission prompts needs this computer's `dangerous` grant for
        // that one, on the path the call came over (each hop its grant).
        may_dangerous: state.machines.allows(from, Grant::Dangerous, *lan),
    };
    let out = crate::orchestration::mcp::run_remote(
        state,
        &team,
        &b.role,
        &session,
        call,
        &b.tool,
        b.args.clone(),
    )
    .await;
    if !crate::orchestration::mcp::is_read_only(&b.tool) {
        audit(
            state,
            "team.remote.board",
            &team,
            &b.role,
            &r,
            json!({
                "tool": b.tool,
                "task": b.args.get("id"),
                "ok": out.is_ok(),
            }),
        );
    }
    // What this computer took of its results (so they are not sent again).
    let landed = state
        .teams
        .get(&team.id)
        .and_then(|t| t.slot(&b.role).remote.map(|r| r.landed))
        .unwrap_or(r.landed);
    Ok(match out {
        Ok(v) => json!({ "result": v, "landed": landed }),
        Err(e) => json!({ "error": { "code": e.code, "message": e.message }, "landed": landed }),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_from_another_computer_is_read_with_care() {
        let t = there_of(&json!({
            "admitted": false,
            "reasons": ["3 role sessions run already\u{1b}[31m", 7],
            "session": "../../etc",
            "haves": ["a".repeat(40), "--upload-pack=x"],
            "folder": "D:\\x\u{7}y",
        }));
        assert!(!t.admitted);
        assert_eq!(
            t.reasons,
            vec!["3 role sessions run already[31m".to_string()]
        );
        assert_eq!(t.session, None, "never an id that is not a session's");
        assert_eq!(t.haves, vec!["a".repeat(40)]);
        assert_eq!(t.folder, "D:\\xy");
        assert!(!t.in_place, "only a computer that says so took it in place");
        assert_eq!(t.synced, None);
        let t = there_of(&json!({ "inPlace": true, "synced": "/Users/me/api\u{1b}" }));
        assert!(t.in_place);
        assert_eq!(t.synced.as_deref(), Some("/Users/me/api"));
    }
}
