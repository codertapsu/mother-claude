//! The computer that runs a team role for another computer's lead
//! (`/peer/teams/roles/*`, docs/PLAN-MACHINES.md Phase 4 decision 9): where
//! the project is here and whether the role may start now (this computer's
//! own `capacity::admit`, with every role session it runs), the lead's code
//! coming in (the moves' chunks) and the role's worktree at it, its owned
//! session — started with the role's charter, settings, team tools and the
//! guard as a local role is — its status, the lead's messages to it, its
//! stop, its removal, and the results its `task_done` makes.
//!
//! Every route needs a paired computer holding this computer's `run` grant
//! for the path the request came over, and Machines on here (`403
//! machines_off`); a role that runs without permission prompts also needs
//! this computer's `dangerous` grant and the acting person's right there
//! (`X-MC-Acting`). A role is only ever reached by the computer whose lead
//! started it; everything it sends is checked before git, the file system
//! or a session sees it.
//!
//! **In place** ([`InPlace`]): the team names a folder of this computer and
//! the role's session runs in it, as one started here would — no code comes
//! in, nothing goes back. The lead's computer then also needs this
//! computer's `control` grant; the folder is checked at every step as a
//! session start by somebody who is not at this desktop is
//! (`owned::launch_cwd`: it exists and Claude Code was trusted in it), must
//! be a repository's top when the role uses a worktree of its own (Claude
//! Code's `-w <role>`), and is in one team at a time here too. Stopping and
//! removing such a role never touch its folder or its worktree, and git
//! runs in it only to read: where a task's work starts (the commit its
//! checkout is at as the task is handed to it — at its start, a status the
//! lead asks with `head`, a claim it relays) and ends (at its `task_done`,
//! where a worker in a worktree of its own commits first), and the diff
//! between the two ([`diff`]), all of which the lead's board keeps.
//!
//! The other way, [`relay`]: the role session's team tools here act on the
//! lead's board through the peer link, with the binding — `team_send` among
//! them: what the role writes goes into the team's thread on the lead's
//! computer, which hands it on.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde::Deserialize;
use serde_json::{json, Value};

use super::{
    audit, is_binding_id, liveness, publish, HostState, Hosted, HostedRecord, InPlace, RoleSpec,
    WorkThere, AGENTS_FILE, IN_DIR, MAX_AGENTS_BYTES, RESULTS_DIR,
};
use crate::chatgpt::elsewhere;
use crate::chatgpt::fallback::{Leaves, Part};
use crate::claude::model::Assistant;
use crate::claude::owned::{self, Caller};
use crate::machines::chunks::{self, AppendError, Refusal};
use crate::machines::code::{self, TaskResult, TaskResultRequest, TaskTip};
use crate::machines::grants::Grant;
use crate::machines::work::target::{check_control, check_dangerous, locate, FileSpec};
use crate::machines::work::tasks::target::{task_account, AccountAsk};
use crate::machines::{self as m, moves};
use crate::mcp::{ToolError, ToolOutput};
use crate::orchestration::capacity::{self, Admission, RunningWorker, StartRequest};
use crate::orchestration::launcher::{self, RoleLaunch};
use crate::orchestration::router::ModelChoice;
use crate::orchestration::{runner, templates};
use crate::server::context::{ClientContext, Principal};
use crate::server::error::{ApiError, ApiResult};
use crate::state::AppState;

mod chatgpt;
mod place;
mod transfer;

use place::{
    begin_in_place, check_place, head_in_place, path_shaped, prepare_in_place, same_place,
    work_there,
};
pub use place::{
    deliverable, deliverable_bytes, deliverables, diff, in_place_in, DeliverableBody,
    DeliverableBytesQuery, DeliverablesBody, DiffBody,
};
pub(crate) use transfer::collect;
pub use transfer::{
    begin, code, put_chunk, result_bytes, result_info, BeginBody, BytesQuery, CodeBody,
};
use transfer::{give_back, new_record, take_code, unchanged};

/// How long a stopped session gets to end.
const STOP_WAIT: Duration = Duration::from_secs(15);
/// How long a board call through the lead may take (the tool's own limit
/// is 120 s).
const RELAY: Duration = Duration::from_secs(110);

fn bad(m: &str) -> ApiError {
    ApiError::unprocessable("role_bad_request", m.to_string())
}

fn mismatch() -> ApiError {
    ApiError::conflict(
        "binding_mismatch",
        "That role binding belongs to another team, role or computer here.",
    )
}

/// The role `binding` that `from`'s lead started here (`404
/// binding_unknown` otherwise, as if there were none).
fn hosted_of(state: &AppState, binding: &str, from: &str) -> ApiResult<Arc<Hosted>> {
    let unknown = || ApiError::not_found("binding_unknown", "No such team role here.");
    if !is_binding_id(binding) {
        return Err(unknown());
    }
    state
        .machines
        .work
        .roles
        .get(binding)
        .filter(|h| h.peek(|r| r.lead == from))
        .ok_or_else(unknown)
}

/// Mother Claude's tools must be on here: the role reaches the board
/// through them.
fn tools_on(state: &AppState) -> ApiResult<()> {
    if state.mcp.enabled() {
        return Ok(());
    }
    Err(ApiError::conflict(
        "tools_off",
        format!(
            "Claude Code tools are off on {}: the role reaches the board through them. Turn \
             them on there (Settings › Claude Code tools).",
            m::this_name(state)
        ),
    ))
}

/// A label made safe to keep and show.
fn clean_label(s: &str, n: usize) -> String {
    s.chars()
        .filter(|c| !c.is_control())
        .take(n)
        .collect::<String>()
        .trim()
        .to_string()
}

/// The worktree's folder name: the project's, made safe (never a dot
/// first, so never one of the role's own folders).
fn tree_name(project_name: &str, project: &str) -> String {
    let name = if project_name.trim().is_empty() {
        crate::machines::setup::folders::name_of(project)
    } else {
        project_name.to_string()
    };
    super::super::folder_name(&name)
}

// ─── may it start, and where ───────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrepareBody {
    pub binding: String,
    pub team: String,
    pub role: String,
    pub project: String,
    #[serde(default)]
    pub project_name: String,
    #[serde(default)]
    pub account: AccountAsk,
    /// The model the lead's router chose (for admission).
    pub model: String,
    #[serde(default)]
    pub priority: u8,
    /// It goes on with a task it holds: its worktree stays as it is.
    #[serde(default)]
    pub held: bool,
    /// Its last session, resumed when its conversation is here.
    #[serde(default)]
    pub resume: Option<String>,
    /// It works in place: in this folder of this computer (`project` is then
    /// only the team's name for it), never a copy of the lead's code.
    #[serde(default)]
    pub in_place: Option<InPlace>,
    /// By a lead that sends a task's code whatever became of the last
    /// result ([`StartBody::taken`]): the commit its worktree is to be at.
    #[serde(default)]
    pub at: Option<String>,
    /// Who runs it, when it is not Claude ([`RoleSpec::assistant`]).
    #[serde(default)]
    pub assistant: Option<Assistant>,
}

fn check_ids(binding: &str, team: &str, role: &str) -> ApiResult<()> {
    if !is_binding_id(binding) {
        return Err(bad("The role binding."));
    }
    if !crate::orchestration::teams::is_team_id(team) {
        return Err(bad("The team."));
    }
    if !templates::is_id(role, templates::ROLE_ID_MAX) {
        return Err(bad("The role."));
    }
    Ok(())
}

/// Whether `id` was one of the role's sessions here and `assistant`, which runs
/// it now, can go on with its conversation (it is here, nothing else holds it).
async fn resumable(
    state: &AppState,
    r: &HostedRecord,
    id: &str,
    assistant: Option<Assistant>,
) -> bool {
    let ours = r.session.as_deref() == Some(id) || r.previous.iter().any(|p| p == id);
    if assistant.is_some() {
        return ours && state.chatgpt.threads.has(id);
    }
    ours && owned::is_uuid(id)
        && state.transcript_path(id).await.is_some_and(|p| p.is_file())
        && !owned::live_elsewhere(state, id).await
}

/// Why a role waits here now: its session still works in a process an earlier
/// run of Mother Claude left, ChatGPT cannot run it, or there is no room.
async fn room(
    state: &AppState,
    known: Option<&Arc<Hosted>>,
    req: &StartRequest,
    running: &[RunningWorker],
) -> Option<Vec<String>> {
    let session = known.and_then(|h| h.record().session);
    if session.is_some_and(|s| runner::left_over(state, &s)) {
        return Some(vec![runner::LEFT_OVER.to_string()]);
    }
    if let Some(why) = chatgpt::waits(state, req.assistant, &req.model).await {
        return Some(vec![why]);
    }
    match capacity::admit(state, req, running) {
        Admission::Wait { reasons } => Some(reasons),
        Admission::Admit => None,
    }
}

/// The repository here a role's worktree is made of: the one it has one of
/// already, wherever the project is found here by now (its user may have
/// cloned it since) — what its last work is on, and git's own record of the
/// worktree, are there. Else [`locate`].
async fn checkout_for(
    state: &AppState,
    from: &str,
    project: &str,
    known: Option<&Hosted>,
) -> ApiResult<PathBuf> {
    let had = known
        .map(Hosted::record)
        .filter(|r| !r.folder.is_empty() && !r.checkout.is_empty());
    if let Some(r) = had {
        let git = state.machines.moves.git();
        let (folder, checkout) = (PathBuf::from(r.folder), PathBuf::from(r.checkout));
        let kept = tokio::task::spawn_blocking(move || {
            let (_, main) = code::checkouts(&git, &folder).ok()?;
            crate::claude::paths::same_dir(&main, &checkout).then_some(checkout)
        });
        if let Some(checkout) = kept.await.ok().flatten() {
            return Ok(checkout);
        }
    }
    locate(state, from, project).await
}

/// `POST /peer/teams/roles/prepare`: may the role start here now (this
/// computer's admission, with every role session it runs), where its
/// worktree is, under which account, whether the lead's newer code would
/// be taken, and what a snapshot may leave out. Nothing is written but the
/// admission's own record. A role that works in place: [`prepare_in_place`]
/// (its answer says `inPlace`, so the lead's computer knows this one read
/// the request so).
pub async fn prepare(
    state: &AppState,
    ctx: &ClientContext,
    from: &str,
    b: PrepareBody,
) -> ApiResult<Value> {
    check_ids(&b.binding, &b.team, &b.role)?;
    if owned::validate_model(&b.model).ok().as_deref() != Some(b.model.as_str()) {
        return Err(bad("The model."));
    }
    if b.priority > 3 || b.resume.as_deref().is_some_and(|r| !owned::is_uuid(r)) {
        return Err(bad("The priority or the session."));
    }
    tools_on(state)?;
    if let Some(p) = &b.in_place {
        return prepare_in_place(state, ctx, from, &b, p).await;
    }
    if b.assistant.is_some() {
        check_control(state, ctx)?;
    }
    let known = state.machines.work.roles.get(&b.binding);
    let checkout = checkout_for(state, from, &b.project, known.as_deref()).await?;
    let (account, account_name) = chatgpt::account(state, b.assistant, &b.account)?;
    if let Some(h) = &known {
        let r = h.record();
        if r.lead != from || r.team != b.team || r.role != b.role || r.in_place.is_some() {
            return Err(mismatch());
        }
        if liveness(state, &r).0 {
            return Ok(json!({
                "admitted": true,
                "alive": true,
                "known": true,
                "session": r.session,
                "folder": r.folder,
                "checkout": r.checkout,
                "os": crate::machines::protocol::this_os(),
                "account": account_name,
            }));
        }
    }
    let running = launcher::running_workers(state).await;
    let req = StartRequest {
        project: checkout.display().to_string(),
        role: b.role.clone(),
        model: b.model.clone(),
        priority: b.priority,
        account: Some(account),
        lead: false,
        team: Some(super::team_there(from, &b.team)),
        assistant: b.assistant,
    };
    if let Some(reasons) = room(state, known.as_ref(), &req, &running).await {
        return Ok(json!({
            "admitted": false,
            "reasons": reasons,
            "known": known.is_some(),
        }));
    }
    let record = known.as_ref().map(|h| h.record());
    let folder = match record.as_ref().filter(|r| !r.folder.is_empty()) {
        Some(r) => PathBuf::from(&r.folder),
        None => state
            .machines
            .work
            .roles
            .dir_of(&b.binding)
            .ok_or_else(|| ApiError::internal("This build has no data folder."))?
            .join(tree_name(&b.project_name, &b.project)),
    };
    let can_resume = match (&b.resume, &record) {
        (Some(id), Some(r)) => resumable(state, r, id, b.assistant).await,
        _ => false,
    };
    // What it did for a task it lost goes back first, to a lead that keeps
    // each task's work apart.
    let (record, results) = match &known {
        Some(h) if b.at.is_some() && !b.held => {
            let _one = h.work.lock().await;
            let results = give_back(state, h).await?;
            (Some(h.record()), Some(results))
        }
        _ => (record, None),
    };
    let wants_code = match &record {
        None => true,
        Some(r) if r.needs_code() => true,
        Some(_) if b.held => false,
        // At that commit already, with nothing on it.
        Some(r) if b.at.is_some() && r.last.is_none() && r.base == b.at => false,
        Some(r) => unchanged(state, r).await,
    };
    let git = state.machines.moves.git();
    let (c, w) = (checkout.clone(), b.binding.clone());
    let haves = tokio::task::spawn_blocking(move || code::haves(&git, &c, Some(&w)))
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?
        .map_err(|e| ApiError::unprocessable("role_failed", e.to_string()))?;
    Ok(json!({
        "admitted": true,
        "alive": false,
        "known": record.is_some(),
        "resumable": can_resume,
        "wantsCode": wants_code,
        "results": results,
        "checkout": checkout.display().to_string(),
        "folder": folder.display().to_string(),
        "os": crate::machines::protocol::this_os(),
        "account": account_name,
        "haves": haves.haves,
        "shallow": haves.shallow,
    }))
}

// ─── its session ───────────────────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartBody {
    /// The id its session runs under: a new one, or `resume`'s.
    pub session_id: String,
    /// Resume this session's conversation (it must be here).
    #[serde(default)]
    pub resume: Option<String>,
    /// It goes on with a task it holds.
    #[serde(default)]
    pub held: bool,
    /// The lead sent its code (`POST /peer/teams/roles` and the files).
    #[serde(default)]
    pub code: bool,
    /// How many of the role's results the lead took, by a lead that keeps
    /// each as a branch of its own task: none of them is lost when the
    /// worktree moves to newer code. A lead from before that names none: it
    /// keeps one branch for the role, which goes on from its last result.
    #[serde(default)]
    pub taken: Option<u32>,
    /// The task it starts with, and whether that is a review.
    #[serde(default)]
    pub task: Option<u64>,
    #[serde(default)]
    pub review: bool,
    pub spec: RoleSpec,
    /// Its first message: its task packet, or nothing.
    #[serde(default)]
    pub prompt: String,
    #[serde(default)]
    pub account: AccountAsk,
    /// It works in place: where (the folder its record names) and the
    /// team's other folders here its session may use now.
    #[serde(default)]
    pub in_place: Option<InPlace>,
    /// The lead tells its role what a pause here held for the session it had before
    /// (`held` of the answer). An older one does not: the pause keeps it.
    #[serde(default)]
    pub takes_held: bool,
}

fn check_relative(list: &[String], globs: bool) -> bool {
    list.len() <= 100
        && list
            .iter()
            .all(|p| templates::is_inside_relative(p) && (globs || !p.contains(['*', '?', '['])))
}

/// The tools of other apps another computer names for a role: exact names of
/// other servers' tools alone, as many as a template names.
fn tool_names(asked: Vec<String>) -> Vec<String> {
    let exact = |t: &String| crate::orchestration::outside::is_name(t);
    let named = asked.into_iter().filter(exact);
    named.take(templates::MAX_OUTSIDE_TOOLS).collect()
}

/// A role spec from another computer: every field checked before a session
/// sees it.
fn check_spec(s: &RoleSpec) -> ApiResult<()> {
    let name_ok = !s.session_name.is_empty()
        && s.session_name.len() <= 120
        && !s.session_name.starts_with(['-', '/', '.'])
        && s.session_name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '/'));
    if !name_ok {
        return Err(bad("The session's name."));
    }
    if s.charter.chars().count() > templates::CHARTER_MAX + 10_000 || s.charter.contains('\0') {
        return Err(bad("The charter."));
    }
    if let Some(a) = &s.agents {
        let ok = a.as_object().is_some_and(|o| {
            o.len() <= templates::MAX_ROLES
                && o.iter()
                    .all(|(k, v)| templates::is_id(k, templates::ROLE_ID_MAX) && v.is_object())
        }) && serde_json::to_vec(a).is_ok_and(|b| b.len() <= MAX_AGENTS_BYTES);
        if !ok {
            return Err(bad("The role definitions."));
        }
    }
    let globs = check_relative(&s.paths, true) && check_relative(&s.owns, true);
    if !globs || !check_relative(&s.add_dirs, false) {
        return Err(bad("The role's paths."));
    }
    for tools in [&s.uses, &s.tools] {
        if tool_names(tools.clone()).len() != tools.len() {
            return Err(bad("The tools of other apps."));
        }
    }
    if !owned::PERMISSION_MODES.contains(&s.permission_mode.as_str()) {
        return Err(bad("The permission mode."));
    }
    if owned::validate_model(&s.model).ok().as_deref() != Some(s.model.as_str()) {
        return Err(bad("The model."));
    }
    let effort_ok = |e: &str| match s.assistant {
        Some(_) => crate::chatgpt::threads::check_effort(e).is_ok(),
        None => owned::EFFORT_LEVELS.contains(&e),
    };
    if s.effort.as_deref().is_some_and(|e| !effort_ok(e)) {
        return Err(bad("The effort."));
    }
    if s.fallback_model.as_deref().is_some_and(|f| {
        f.len() > 300
            || f.split(',')
                .any(|m| owned::validate_model(m.trim()).ok().as_deref() != Some(m.trim()))
    }) {
        return Err(bad("The fallback model."));
    }
    if s.budget_usd
        .is_some_and(|b| !(b > 0.0 && b <= templates::BUDGET_MAX_USD))
    {
        return Err(bad("The budget."));
    }
    if s.priority > 3 {
        return Err(bad("The priority."));
    }
    Ok(())
}

/// Writes the team's role definitions next to the role's worktree (0600).
fn write_agents(state: &AppState, binding: &str, agents: Option<&Value>) -> Option<PathBuf> {
    let a = agents?;
    let path = state.machines.work.roles.dir_of(binding)?.join(AGENTS_FILE);
    match crate::persist::write_json_private(&path, a) {
        Ok(()) => Some(path),
        Err(e) => {
            tracing::warn!(binding, error = %e, "a remote role's definitions could not be written");
            None
        }
    }
}

/// `POST /peer/teams/roles/{binding}/start`: the lead's code (when it sent
/// some) set up, this computer's admission asked again, then the role's
/// owned session started in its worktree — the same options a local role
/// gets (its name, charter, the one set of settings, the team tools by exact
/// name, the guard's callback, the role definitions) — or resumed there.
/// Records the spawn until the app turns task sessions on.
///
/// A role ChatGPT runs is only opened: its conversation's id, which ChatGPT
/// gives, is in the answer, and its first message comes as the next ones do
/// ([`message`]), once the lead claimed the task for that id.
///
/// A role that works in place takes no code: its folder is checked again
/// (`control`, trusted, a repository for a worktree role, in no other
/// team) and its session starts in it as a local role's does — in its
/// worktree when Claude Code made it before, else in the folder with
/// `-w <role>` when the role uses one.
pub async fn start(
    state: &AppState,
    ctx: &ClientContext,
    from: &str,
    binding: &str,
    b: StartBody,
) -> ApiResult<Value> {
    let h = hosted_of(state, binding, from)?;
    check_spec(&b.spec)?;
    if !owned::is_uuid(&b.session_id)
        || b.resume.as_deref().is_some_and(|r| r != b.session_id)
        || b.prompt.len() > owned::MAX_TEXT_BYTES
        || b.prompt.contains('\0')
        || b.account.name.len() > 200
    {
        return Err(bad("The session, its first message or the account."));
    }
    let theirs = b.spec.assistant;
    if theirs.is_some() {
        check_control(state, ctx)?;
        // It asks before it changes anything, and is told what to do later.
        if b.spec.permission_mode != "default" || !b.prompt.is_empty() {
            return Err(bad("The permission mode or the first message."));
        }
    }
    let dangerous = owned::is_dangerous_mode(Some(&b.spec.permission_mode));
    check_dangerous(state, ctx, dangerous)?;
    tools_on(state)?;
    let _one = h.work.lock().await;
    let r = h.record();
    // In place or on the lead's code: as its record was made, never the
    // other way for the same binding.
    let asked_same = match (&r.in_place, &b.in_place) {
        (Some(_), Some(p)) => path_shaped(&p.folder) && same_place(&r, p),
        (None, None) => true,
        _ => false,
    };
    if !asked_same {
        return Err(mismatch());
    }
    if r.in_place.is_some() {
        check_control(state, ctx)?;
    }
    if liveness(state, &r).0 {
        let mut started = json!({
            "state": "started",
            "session": r.session,
            "folder": r.folder,
            "status": status_view(state, &h),
        });
        if let Some(head) = head_in_place(state, &r).await {
            started["head"] = json!(head);
        }
        return Ok(started);
    }
    // Its last session stopped as it started (its team tools did not load
    // here, or Claude Code ended by itself): not again for a while, as each
    // try is a Claude Code start.
    if let Some(stop) = r
        .session
        .as_deref()
        .and_then(|s| state.control.stopped_at_start(s))
        .filter(|s| m::now() - s.at < launcher::retry_ms(s))
    {
        return Err(ApiError::conflict(
            "role_not_started",
            format!(
                "Its last session on {} stopped as it started: {}. It can start there again {} \
                 min after that.",
                m::this_name(state),
                stop.why.trim_end_matches('.'),
                launcher::retry_ms(&stop) / 60_000
            ),
        ));
    }
    if r.in_place.is_none() {
        if b.code {
            h.update(|r| r.state = HostState::Starting);
            publish(state);
            take_code(state, &h, b.held, b.taken).await?;
        }
        if let Some(task) = b.task.filter(|_| !b.held) {
            h.update(|r| {
                r.set_for = Some(task);
                r.for_review = b.review;
            });
        }
        if h.peek(HostedRecord::needs_code) {
            return Err(ApiError::conflict(
                "role_no_code",
                "The lead's code is not here yet: send it first.",
            ));
        }
    }
    let r = h.record();
    let (account, account_name) = chatgpt::account(state, theirs, &b.account)?;
    // Its folder (and the others its session may use), as at every start
    // of a session here.
    let place = match &b.in_place {
        Some(p) => Some(check_place(state, from, &r.team, &r.role, &account, p)?),
        None => None,
    };
    let running = launcher::running_workers(state).await;
    let req = StartRequest {
        project: r.checkout.clone(),
        role: r.role.clone(),
        model: b.spec.model.clone(),
        priority: b.spec.priority,
        account: Some(account.clone()),
        lead: false,
        team: Some(super::team_there(from, &r.team)),
        assistant: theirs,
    };
    if let Some(reasons) = room(state, Some(&h), &req, &running).await {
        h.update(|r| {
            if r.state != HostState::Error {
                r.state = HostState::Stopped;
            }
        });
        publish(state);
        return Ok(json!({ "state": "waiting", "reasons": reasons }));
    }
    // In place: where the work of the task it starts with begins, read
    // before its session can change anything (the lead's board keeps it).
    let head = head_in_place(state, &r).await;
    let account = Under {
        id: account,
        name: account_name,
    };
    let started = match theirs {
        Some(_) => {
            let folder = place.as_ref().map_or(&r.folder, |p| &p.folder);
            let before = b.resume.as_deref();
            let open = chatgpt::open(state, &r, &b.spec, folder, before).await?;
            Started {
                session: open.id,
                mode: b.spec.permission_mode.clone(),
                resumed: open.resumed,
            }
        }
        None => claude_session(state, ctx, &h, &b, place.as_ref(), &account).await?,
    };
    let session = started.session;
    // What ChatGPT never answered went to the lead's computer for this one
    // ([`left`]).
    if let Some(before) = r.session.as_deref().filter(|_| b.spec.stands_in) {
        state.chatgpt.threads.answered_elsewhere(before);
    }
    // Another session has the role: what was to go on in the last one by itself goes
    // to it, and nobody goes on with that beside it.
    let mut held = Vec::new();
    if let Some(before) = r.session.as_deref().filter(|s| *s != session) {
        crate::claude::schedule::follow(state, before, &session);
        if b.takes_held {
            held = crate::claude::usage_guard::let_go(state, before).await;
        }
    }
    let now = m::now();
    let spec = b.spec.clone();
    h.update(|r| {
        if let Some(old) = r.session.take().filter(|o| *o != session) {
            r.previous.push(old);
            if r.previous.len() > 10 {
                let excess = r.previous.len() - 10;
                r.previous.drain(..excess);
            }
        }
        r.session = Some(session.clone());
        r.state = HostState::Running;
        r.error = None;
        r.started_at = Some(now);
        r.stopped_at = None;
        r.heard_at = now;
        r.permission_mode = started.mode.clone();
        r.model = Some(spec.model.clone());
        r.effort = spec.effort.clone();
        r.assistant = spec.assistant;
        r.paths = spec.paths.clone();
        r.owns = spec.owns.clone();
        r.read_only = spec.read_only;
        r.dangerous = dangerous;
        r.asks_ungated = ctx.may_dangerous();
        r.account = theirs.is_none().then(|| account.id.clone());
        r.account_name = theirs.is_none().then(|| account.name.clone());
        r.via_lan = Some(matches!(ctx.principal, Principal::Peer { lan: true, .. }));
        r.spec = Some(spec);
        if let Some(p) = place {
            // The team's other folders it may use, as of this start.
            r.in_place = Some(p);
        }
    });
    state.machines.work.roles.save(&h);
    audit(state, "machine.role.start", &h.record());
    publish(state);
    let mut answer = json!({
        "state": "started",
        "session": session,
        "resumed": started.resumed,
        "folder": r.folder,
        "base": h.peek(|r| r.base.clone()),
        "status": status_view(state, &h),
    });
    if let Some(head) = head {
        answer["head"] = json!(head);
    }
    // (The lead's computer tells them its role.)
    if !held.is_empty() {
        answer["held"] = json!(held);
    }
    Ok(answer)
}

/// The account of this computer a role's session runs under.
struct Under {
    id: String,
    name: String,
}

/// A role's session as it started here.
struct Started {
    session: String,
    mode: String,
    /// It goes on in the role's last conversation.
    resumed: bool,
}

/// Start (or resume) the owned session of a role Claude runs, for
/// [`start`], in its worktree or in `place`.
async fn claude_session(
    state: &AppState,
    ctx: &ClientContext,
    h: &Arc<Hosted>,
    b: &StartBody,
    place: Option<&InPlace>,
    account: &Under,
) -> ApiResult<Started> {
    let r = h.record();
    if let Some(id) = &b.resume {
        if !resumable(state, &r, id, None).await {
            return Err(ApiError::conflict(
                "role_not_resumable",
                "That conversation can't be resumed here now.",
            ));
        }
    }
    let dangerous = owned::is_dangerous_mode(Some(&b.spec.permission_mode));
    let may_dangerous = dangerous && ctx.may_dangerous();
    let mode = owned::launch_mode(
        Some(&b.spec.permission_mode),
        Caller {
            may_dangerous,
            // Only the mode is decided here. The folder is the role's own
            // worktree in our data folder, or one `check_place` took as a
            // caller away from this desktop's would be.
            desktop: true,
        },
    )?;
    let account_env = state
        .accounts
        .env(&account.id)
        .map_err(owned::account_error)?;
    // Where it starts, with `-w` or not, and what its `addDirs` are
    // relative to: its worktree in our data folder; in place, as a local
    // role — its own worktree once Claude Code made it (a resumed
    // conversation is there too), else the folder, with `-w <role>` when
    // the role uses one, also for a conversation whose worktree somebody
    // deleted.
    let (cwd, worktree, dirs_in) = match place {
        None => (r.folder.clone(), None, PathBuf::from(&r.folder)),
        Some(p) => {
            let tree = p.base(&r.role);
            let made = p.worktree && Path::new(&tree).is_dir();
            let (cwd, worktree) = match made {
                true => (tree, None),
                false => (p.folder.clone(), p.worktree.then(|| r.role.clone())),
            };
            (cwd, worktree, PathBuf::from(&p.folder))
        }
    };
    let lost = match place.filter(|_| worktree.is_some() && b.resume.is_some()) {
        Some(p) => crate::orchestration::work::left_behind(state, &p.folder, &r.role).await,
        None => None,
    };
    let prompt = match lost {
        Some(lost) => format!("{lost}\n\n{}", b.prompt),
        None => b.prompt.clone(),
    };
    let launch = RoleLaunch {
        name: b.spec.session_name.clone(),
        charter: b.spec.charter.clone(),
        mode: mode.clone(),
        read_only: b.spec.read_only,
        // Its own extra folders, then the team's other folders here.
        add_dirs: b
            .spec
            .add_dirs
            .iter()
            .map(|d| dirs_in.join(d).to_string_lossy().into_owned())
            .chain(place.iter().flat_map(|p| p.add_folders.iter().cloned()))
            .collect(),
        account: account.id.clone(),
        may_dangerous,
        asks: !b.spec.sources.is_empty(),
    };
    let agents = write_agents(state, &h.binding, b.spec.agents.as_ref());
    let choice = ModelChoice::new(&b.spec.model, b.spec.effort.as_deref());
    let resume = b.resume.clone().map(|id| (id, false));
    let mut opts = launcher::launch_options(
        &launch,
        &choice,
        cwd,
        resume.clone(),
        b.resume.is_none().then(|| b.session_id.clone()),
        worktree,
        agents.clone(),
        prompt.clone(),
        b.spec.budget_usd,
    );
    opts.account_env = account_env;
    opts.fallback_model = b.spec.fallback_model.clone();
    let session = b.session_id.clone();
    if !state.machines.work.tasks.sessions_live() {
        // Checked as it would be, then only recorded.
        crate::machines::lease::check_launch(state, &session)
            .map_err(|e| ApiError::conflict("role_not_started", e.to_string()))?;
        let argv = crate::claude::control::headless_args(&session, &opts, &mode);
        state.machines.work.roles.record_spawn(json!({
            "binding": h.binding,
            "team": r.team,
            "role": r.role,
            "session": session,
            "resume": b.resume,
            "cwd": opts.cwd,
            "folder": r.folder,
            "inPlace": place.is_some(),
            "worktree": opts.worktree,
            "addDirs": opts.add_dirs,
            "name": opts.name,
            "settings": opts.settings_json,
            "allowedTools": opts.allowed_tools,
            "disallowedTools": opts.disallowed_tools,
            "agentsFile": agents.as_ref().map(|p| p.display().to_string()),
            "charter": opts.append_system_prompt,
            "guardHooks": opts.guard_hooks,
            "paths": b.spec.paths,
            "owns": b.spec.owns,
            "readOnly": b.spec.read_only,
            "permissionMode": mode,
            "model": opts.model,
            "effort": opts.effort,
            "account": account.id,
            "accountName": account.name,
            "prompt": prompt,
            "argv": argv,
        }));
    } else {
        state
            .control
            .spawn(state, opts)
            .await
            .map_err(owned::spawn_error)?;
    }
    Ok(Started {
        session,
        mode,
        resumed: b.resume.is_some(),
    })
}

// ─── its status, messages, stop and removal ────────────────────────────────────

/// Whether a role's session here runs without permission prompts now: what
/// it was started in, or what its running session was switched to since.
fn unprompted(state: &AppState, r: &HostedRecord) -> bool {
    r.dangerous
        || r.session.as_deref().is_some_and(|s| {
            let mode = owned::live_state(state, s).and_then(|l| l.permission_mode);
            owned::is_dangerous_mode(mode.as_deref()) || state.chatgpt.threads.is_unprompted(s)
        })
}

/// Whether a pause holds a role's session here (a plan limit's, or one by
/// hand): it starts no turn until it goes on.
fn paused(state: &AppState, r: &HostedRecord) -> bool {
    r.session
        .as_deref()
        .is_some_and(|s| runner::paused(state, s).is_some())
}

/// A role's status as the lead reads it.
pub fn status_view(state: &AppState, h: &Hosted) -> Value {
    let r = h.record();
    let (alive, busy) = liveness(state, &r);
    json!({
        "binding": r.binding,
        "state": r.state,
        "alive": alive,
        "busy": busy,
        "unprompted": alive && unprompted(state, &r),
        "paused": alive && paused(state, &r),
        "session": r.session,
        "results": r.results,
        "resultTask": r.result_task,
        "landed": r.landed,
        "denials": r.denials,
        "error": r.error,
        "keptNote": r.kept_note,
        "folder": r.folder,
        "checkout": r.checkout,
        "inPlace": r.in_place.is_some(),
        "accountName": r.account_name,
        "startedAt": r.started_at,
        "stoppedAt": r.stopped_at,
    })
}

#[derive(Debug, Default, Deserialize)]
pub struct StatusQuery {
    /// The results the lead took.
    #[serde(default)]
    pub landed: Option<u32>,
    /// Say where a role that works in place is (`head`): the lead hands
    /// it a task, whose work starts there.
    #[serde(default)]
    pub head: bool,
}

/// `GET /peer/teams/roles/{binding}?landed=&head=`: its status; `landed`
/// tells this computer which results the lead took, `head` asks where a
/// role that works in place is now (the commit, `head`). `placeWanted` and
/// `placeDue`: another team waits here for its place, which the lead's
/// computer gives back by stopping it (docs/ROUTING.md).
pub async fn status(
    state: &AppState,
    from: &str,
    binding: &str,
    q: StatusQuery,
) -> ApiResult<Value> {
    let h = hosted_of(state, binding, from)?;
    let now = m::now();
    let landed = q
        .landed
        .filter(|n| h.peek(|r| *n > r.landed && *n <= r.results));
    h.update(|r| {
        r.heard_at = now;
        if let Some(n) = landed {
            r.landed = n;
        }
    });
    if landed.is_some() {
        state.machines.work.roles.save(&h);
    }
    let mut v = status_view(state, &h);
    // Whether its session sits quiet between turns (the lead's computer
    // asks it for its result after a while), and how long it has been
    // silent in its turn (a stall there); an older one reads neither. A
    // span, not a time: the two clocks may differ.
    let r = h.record();
    if let Some(s) = r.session.as_deref().filter(|_| liveness(state, &r).0) {
        // (Not while it waits for an answer it asked for in the background.)
        let asked = state.mcp.asks().waits(s, crate::claude::registry::now_ms());
        v["quiet"] = json!(!asked && runner::quiet(state, s).await);
        let own = m::self_id(state).unwrap_or_default();
        let awaits = state.mcp.asks().awaited(s);
        let now = crate::claude::registry::now_ms();
        let awaits: Vec<Value> = awaits.iter().map(|a| a.to_lead(&own, now)).collect();
        if !awaits.is_empty() {
            v["awaits"] = json!(awaits);
        }
        if let Some(since) = runner::silent_since(state, s).await {
            v["silentMs"] = json!((crate::claude::registry::now_ms() - since).max(0));
        }
        let running = crate::orchestration::launcher::running_workers(state).await;
        let team = super::team_there(from, &r.team);
        let (wanted, due) = crate::orchestration::capacity::place_wanted(state, &team, &running);
        v["placeWanted"] = json!(wanted);
        v["placeDue"] = json!(due);
        v["limited"] = json!(runner::is_limited(state, s));
        // What a role ChatGPT runs waits for between turns: its plan.
        if r.assistant.is_some() {
            let model = state.chatgpt.threads.model_of(s);
            v["waits"] = json!(elsewhere::used_up_here(state, model.as_deref()));
            let told = crate::chatgpt::fallback::unanswered(state, s).0;
            v["unanswered"] = json!(!told.is_empty());
        }
    }
    if q.head {
        if let Some(head) = head_in_place(state, &h.record()).await {
            v["head"] = json!(head);
        }
    }
    Ok(v)
}

#[derive(Debug, Deserialize)]
pub struct MessageBody {
    pub text: String,
    /// A team message somebody wrote (`team_send`, the team's thread): who,
    /// as the log names them. Absent: Mother Claude's own word (a task's
    /// packet, a board notice).
    #[serde(default)]
    pub from: Option<String>,
    /// The sessions its team may ask from now on, as this computer reaches
    /// them (an older lead says them only as the role starts).
    #[serde(default)]
    pub sources: Option<Vec<crate::orchestration::sources::Source>>,
    /// With them, the tools of other apps its role uses from now on, and those
    /// that run without a card (an older lead says none).
    #[serde(default)]
    pub uses: Vec<String>,
    #[serde(default)]
    pub tools: Vec<String>,
    /// … and whether it is never asked in Bypass permissions
    /// ([`super::unasked_now`]; an older lead: it is).
    #[serde(default)]
    pub unasked: bool,
    /// The model and effort its session takes its next task with
    /// (`launcher::tune`).
    #[serde(default)]
    pub tune: Option<crate::orchestration::launcher::tune::Ask>,
    /// Of Mother Claude's own words: what of them was written to the role, for
    /// whoever has it next should ChatGPT never answer (none: all of it).
    #[serde(default)]
    pub written: Option<Vec<Part>>,
}

/// `POST /peer/teams/roles/{binding}/left {ms?, taken?}`.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct LeftBody {
    /// How long ago its session was handed the task it is at (the two clocks may
    /// differ). Absent: it is at none.
    pub ms: Option<i64>,
    /// The lead has what was left: this one forgets it.
    pub taken: bool,
}

/// What the conversation of a role ChatGPT runs here leaves to whoever has that
/// next ([`Leaves`]), its plan being used up.
pub async fn left(state: &AppState, from: &str, binding: &str, b: LeftBody) -> ApiResult<Leaves> {
    let r = hosted_of(state, binding, from)?.record();
    let Some(session) = r.session.filter(|_| r.assistant.is_some()) else {
        return Ok(Leaves::default());
    };
    if b.taken {
        state.chatgpt.threads.answered_elsewhere(&session);
        return Ok(Leaves::default());
    }
    let since = b.ms.map(|ms| m::now() - ms.max(0));
    Ok(crate::chatgpt::fallback::leaves(state, &session, since).await)
}

/// `POST /peer/teams/roles/{binding}/message {text, from?}`: the lead's
/// message to the role's session, queued behind a running turn as any
/// message to an owned session is. Mother Claude's own word (its next task's
/// packet, a board notice) comes with the right of whoever started the team;
/// a team message (`from`) with its sender's (`X-MC-Acting`), as the
/// composer's messages do: a session that runs without permission prompts
/// *now* takes it only with the dangerous right (`403 dangerous_blocked`),
/// one a sender without it queues behind a turn is taken back should the
/// session stop asking first (`owned::send_as`), and a paused session takes
/// none (`409 role_paused`: the lead's computer hands it over when the
/// session goes on).
pub async fn message(
    state: &AppState,
    ctx: &ClientContext,
    from: &str,
    binding: &str,
    b: MessageBody,
) -> ApiResult<Value> {
    let h = hosted_of(state, binding, from)?;
    if let Some(sources) = b.sources.filter(|_| b.from.is_none()) {
        let may = ctx.may_dangerous();
        h.update(|r| {
            r.asks_ungated = may;
            if let Some(spec) = r.spec.as_mut() {
                spec.uses = tool_names(b.uses);
                spec.tools = tool_names(b.tools);
                // (Kept as it was said: this computer's grant counts at each
                // call, not as it is now.)
                spec.unasked = b.unasked;
                spec.sources = sources;
                spec.sources
                    .truncate(crate::orchestration::sources::SOURCES_MAX);
            }
        });
        state.machines.work.roles.save(&h);
        if b.unasked {
            // What waits here since is answered.
            crate::pending::settle_unasked(state).await;
        }
        if b.text.trim().is_empty() {
            return Ok(json!({ "kept": true }));
        }
    }
    if let Some(ask) = b.tune.filter(|_| b.from.is_none()) {
        let r = h.record();
        // (A conversation of ChatGPT's is one its own switch let begin.)
        let live = state.machines.work.tasks.sessions_live() || r.assistant.is_some();
        let took = match r.session.as_deref().filter(|_| live) {
            Some(s) => crate::orchestration::launcher::tune::take(state, s, &ask).await,
            None => None,
        };
        if b.text.trim().is_empty() {
            return Ok(json!({ "took": took.map(|t| t.said()) }));
        }
    }
    if b.text.trim().is_empty() || b.text.len() > owned::MAX_TEXT_BYTES || b.text.contains('\0') {
        return Err(bad("The message."));
    }
    let r = h.record();
    let session = match (liveness(state, &r).0, r.session.clone()) {
        (true, Some(s)) => s,
        _ => {
            return Err(ApiError::conflict(
                "role_not_running",
                "The role's session is not running here.",
            ))
        }
    };
    let sender = b.from.as_deref().map(|f| clean_label(f, 200));
    match &sender {
        // Whatever it is told then runs with nobody approving it.
        None => check_dangerous(state, ctx, r.dangerous)?,
        Some(_) => {
            if unprompted(state, &r) && !ctx.may_dangerous() {
                return Err(ApiError::dangerous_blocked(format!(
                    "The role's session runs without permission prompts on {}: a message to it \
                     needs its sender's dangerous right, and {}'s Dangerous permission for the \
                     team's computer.",
                    m::this_name(state),
                    m::this_name(state)
                )));
            }
            if paused(state, &r) {
                return Err(ApiError::conflict(
                    "role_paused",
                    "The role's session is paused here: it takes the message when it goes on.",
                ));
            }
        }
    }
    let now = m::now();
    h.update(|r| r.heard_at = now);
    if r.assistant.is_some() {
        use crate::chatgpt::threads;
        match (sender.is_none(), b.written) {
            (true, Some(written)) => {
                threads::send_for_role(state, &session, &b.text, written).await?;
            }
            (own, _) => {
                let may = own || ctx.may_dangerous();
                threads::send(state, may, &session, &b.text, &[]).await?;
            }
        }
    } else if state.machines.work.tasks.sessions_live() {
        match &sender {
            None => owned::send(state, &session, &b.text, &[]).await?,
            Some(_) => owned::send_as(state, ctx.may_dangerous(), &session, &b.text, &[]).await?,
        };
    } else {
        let mut said = json!({
            "binding": h.binding,
            "session": session,
            "text": b.text,
        });
        if let Some(who) = &sender {
            said["from"] = json!(who);
            said["mayDangerous"] = json!(ctx.may_dangerous());
        }
        state.machines.work.roles.record_message(said);
    }
    Ok(json!({ "delivered": true }))
}

/// Whether `session` is the stopped session of a role this computer runs for
/// another computer's lead: that one starts it again ([`wake_with`]).
pub fn stopped_here(state: &AppState, session: &str) -> bool {
    let its = state.machines.work.roles.of_session(session);
    its.is_some_and(|h| {
        let r = h.record();
        r.session.as_deref() == Some(session) && !liveness(state, &r).0
    })
}

/// A message (from this computer's own dashboard, or a phone paired with
/// it) to the session of a role this computer runs for another computer's
/// lead, while that session is stopped here: resuming it is the lead's —
/// its launcher, with the role's options — so the message goes to the
/// lead's computer (`/peer/teams/roles/wake`, with the binding), which
/// resumes it here and sends it on. `None`: not such a session, or it
/// runs (the message goes to it as any message does).
pub async fn wake_with(
    state: &AppState,
    may_dangerous: bool,
    session: &str,
    text: &str,
) -> ApiResult<Option<crate::claude::model::MessageReceipt>> {
    if runner::is_up(state, session) {
        return Ok(None);
    }
    let Some(h) = state.machines.work.roles.of_session(session) else {
        return Ok(None);
    };
    let r = h.record();
    if r.session.as_deref() != Some(session) || liveness(state, &r).0 {
        return Ok(None);
    }
    if r.dangerous && !may_dangerous {
        return Err(ApiError::dangerous_blocked(
            "This role's session runs without approvals: resuming it needs the dangerous right.",
        ));
    }
    m::using(state)?;
    let lead = m::peer_name(state, &r.lead);
    let body = json!({
        "binding": r.binding,
        "secret": r.secret,
        "team": r.team,
        "role": r.role,
        "session": session,
        "text": text,
    });
    let acting = m::acting::machine_header(&m::this_name(state), may_dangerous);
    match moves::call(
        state,
        &r.lead,
        "POST",
        "/peer/teams/roles/wake",
        Some(&body),
        &acting,
        RELAY,
    )
    .await
    {
        Ok((200, v)) => serde_json::from_value(v["receipt"].clone())
            .map(Some)
            .map_err(|_| ApiError::internal(format!("{lead} answered oddly."))),
        Ok((404, v)) if v.pointer("/error/code").is_none() => Err(ApiError::conflict(
            "update_needed",
            format!(
                "This team role's session is resumed from {lead}: update Mother Claude there to \
                 resume it with a message from here, or send it from there."
            ),
        )),
        Ok((s, v)) => Err(moves::refusal(s, &v, &lead)),
        Err(e) => Err(ApiError::new(
            axum::http::StatusCode::BAD_GATEWAY,
            "machine_unreachable",
            format!("{lead} can't be reached right now ({e}): the role's session is resumed from there."),
        )),
    }
}

#[derive(Debug, Default, Deserialize)]
pub struct StopBody {
    #[serde(default)]
    pub why: String,
}

/// Stops a role's session here (between turns or not); its worktree and
/// record stay, so the lead can start it again. (In place nothing but the
/// session is touched, here or in [`remove_here`].)
pub(crate) async fn stop_here(state: &AppState, h: &Arc<Hosted>, why: &str) {
    let r = h.record();
    if let Some(s) = r.session.as_deref() {
        if liveness(state, &r).0 {
            if r.assistant.is_some() {
                runner::stop(state, s, why).await;
            } else if state.machines.work.tasks.sessions_live() {
                let _ = state.control.stop_and_wait(s, STOP_WAIT).await;
                crate::pending::withdraw_session(state, s, why).await;
            } else {
                state.machines.work.roles.record_stop(s);
            }
        }
    }
    let now = m::now();
    h.update(|r| {
        if r.state != HostState::Error {
            r.state = HostState::Stopped;
        }
        r.stopped_at = Some(now);
    });
    state.machines.work.roles.save(h);
    audit(state, "machine.role.stop", &h.record());
    publish(state);
}

/// `POST /peer/teams/roles/{binding}/stop {why}`: the lead stops it (a
/// stop by hand, its idle stop, the team's stop).
pub async fn stop(state: &AppState, from: &str, binding: &str, b: StopBody) -> ApiResult<Value> {
    let h = hosted_of(state, binding, from)?;
    let why = clean_label(&b.why, 200);
    let why = if why.is_empty() {
        "its team's lead stopped it".to_string()
    } else {
        why
    };
    stop_here(state, &h, &why).await;
    Ok(status_view(state, &h))
}

/// Takes a role away here: its session stopped, its worktree and refs
/// removed, its record and folder gone. A role that worked in place leaves
/// its folder and its worktree exactly as they are — they are the user's,
/// and Claude Code's — and only what Mother Claude kept of it goes (its
/// record and role definitions, in our data folder).
pub(crate) async fn remove_here(state: &AppState, h: &Arc<Hosted>) {
    stop_here(state, h, "its team no longer runs it here").await;
    let r = h.record();
    audit(state, "machine.role.remove", &r);
    state.machines.work.roles.forget(&h.binding);
    if r.in_place.is_none() {
        let git = state.machines.moves.git();
        let (checkout, folder, binding) = (
            PathBuf::from(&r.checkout),
            PathBuf::from(&r.folder),
            r.binding.clone(),
        );
        let done = tokio::task::spawn_blocking(move || {
            code::remove_task_tree(&git, &checkout, &folder, &binding)
        })
        .await;
        if let Ok(Err(e)) = done {
            tracing::warn!(binding = %r.binding, error = %e, "a role's worktree could not be removed");
        }
    }
    if let Some(dir) = state.machines.work.roles.dir_of(&r.binding) {
        let _ = std::fs::remove_dir_all(dir);
    }
    publish(state);
}

/// `DELETE /peer/teams/roles/{binding}`: the lead's team no longer runs the
/// role here (it was removed).
pub async fn remove(state: &AppState, from: &str, binding: &str) -> ApiResult<Value> {
    let h = hosted_of(state, binding, from)?;
    remove_here(state, &h).await;
    Ok(json!({ "removed": true }))
}

/// Stops what `machine` runs here (all computers' with `None`): Machines was
/// turned off, the computer revoked, or its `run` grant taken back.
pub fn stop_from(state: &AppState, machine: Option<&str>, why: &str) {
    for h in state.machines.work.roles.all() {
        let hit = h.peek(|r| machine.is_none_or(|m| m == r.lead)) && liveness(state, &h.record()).0;
        if hit {
            let (st, why) = (state.clone(), why.to_string());
            if let Ok(rt) = tokio::runtime::Handle::try_current() {
                rt.spawn(async move { stop_here(&st, &h, &why).await });
            }
        }
    }
}

/// After `machine`'s grants changed here: each role it runs here stops when
/// the `run` grant's column that let it in is gone — and one that works in
/// place when the `control` grant's is.
pub fn grants_changed(state: &AppState, machine: &str) {
    for h in state.machines.work.roles.all() {
        let r = h.record();
        if r.lead != machine || !liveness(state, &r).0 {
            continue;
        }
        let may = |grant: Grant| super::grants_now(state, &r, grant);
        let why = if !may(Grant::Run) {
            "This computer took back the Run permission."
        } else if r.in_place.is_some() && !may(Grant::Control) {
            "This computer took back the Drive permission."
        } else {
            continue;
        };
        let st = state.clone();
        if let Ok(rt) = tokio::runtime::Handle::try_current() {
            rt.spawn(async move { stop_here(&st, &h, why).await });
        }
    }
}

/// The lead's launcher stops its roles' idle sessions itself (the
/// template's minutes). One whose lead has not been heard from for the
/// launcher's default minutes — its computer is off or away — and that sits
/// idle with nothing to do (no turn, approval, queued message, background
/// work or wakeup) is stopped here, by the same rule
/// (`launcher::idle_stop_due`); the lead starts it again when it has work.
/// Answers the bindings stopped.
pub async fn stop_unattended(state: &AppState, now: i64) -> Vec<String> {
    let minutes = templates::DEFAULT_IDLE_STOP_MINUTES;
    let mut out = Vec::new();
    for h in state.machines.work.roles.all() {
        let r = h.record();
        let Some(session) = r.session.clone() else {
            continue;
        };
        let heard = r.heard_at.max(r.started_at.unwrap_or(0));
        if !liveness(state, &r).0 || !launcher::idle_stop_due(heard, now, minutes) {
            continue;
        }
        let idle = state.pending.list(&session).is_empty()
            && (!state.machines.work.tasks.sessions_live()
                || (runner::busy(state, &session) == Some(false)
                    && state.activity.between(&session).is_none()));
        if !idle {
            continue;
        }
        stop_here(
            state,
            &h,
            "its team's lead was not heard from while it sat idle",
        )
        .await;
        out.push(h.binding.clone());
    }
    out
}

// ─── the role's board calls, through the lead ──────────────────────────────────

/// What of a call a board from before [`super::WHOLE_TEXTS`] would cut: the
/// first text longer than it keeps, by its name, with the most it may be there.
fn cut_there(tool: &str, args: &Value) -> Option<String> {
    let long = |v: &Value, max: usize| v.as_str().is_some_and(|s| s.chars().count() > max);
    let says = |what: String, max: usize| format!("{what} (at most {max} characters there)");
    let one = |key: &str, what: &str, max: usize| {
        long(&args[key], max).then(|| says(what.to_string(), max))
    };
    let item = |key: &str, text: Option<&str>, what: &str| {
        let items = args[key].as_array()?;
        let at = items
            .iter()
            .position(|v| long(text.map_or(v, |t| &v[t]), 500))?;
        Some(says(format!("{what} {}", at + 1), 500))
    };
    match tool {
        "task_create" => one("title", "the title", 200)
            .or_else(|| one("goal", "the goal", 8_000))
            .or_else(|| item("acceptance", None, "acceptance criterion"))
            .or_else(|| item("constraints", None, "constraint")),
        "task_update" => {
            // (A set-aside task's note was a line beside its time.)
            let note = if args["later"].is_null() { 2_000 } else { 500 };
            one("note", "the note", note)
                .or_else(|| one("blocked", "what it is blocked on", 2_000))
                .or_else(|| one("forUser", "what your user does", 500))
        }
        "task_done" => one("summary", "the summary", 8_000)
            .or_else(|| item("concerns", None, "concern"))
            .or_else(|| item("acceptance", Some("note"), "the note of answer")),
        "task_review" => one("summary", "the summary", 2_000)
            .or_else(|| item("findings", Some("text"), "finding"))
            .or_else(|| item("cannotVerify", None, "what you could not check, item")),
        _ => None,
    }
}

/// A team tool the role session here called: done on the lead's board, on
/// the lead's computer, with the binding — and for `task_done`, what it did
/// taken first, so the lead can make it the role's branch (in place: where
/// its work stands in its folder, which is all that goes).
pub async fn relay(
    state: &AppState,
    h: &Arc<Hosted>,
    tool: &str,
    args: Value,
) -> Result<ToolOutput, ToolError> {
    let r = h.record();
    let lead = m::peer_name(state, &r.lead);
    if let Err(e) = m::using(state) {
        return Err(ToolError::new(
            e.code,
            format!("{} The board is on {lead}.", e.message),
        ));
    }
    // An older board would take the note and leave the time out unsaid.
    let given = |k: &str| args.get(k).is_some_and(|v| !v.is_null());
    let aside = tool == "task_update" && (given("later") || given("forUser"));
    if aside && !super::sets_aside(state, &r.lead) {
        return Err(ToolError::new(
            "update_needed",
            format!(
                "The board is on {lead}, whose Mother Claude is older and sets no task aside. Say \
                 what it waits for with task_update (blocked, need: decision): your lead decides \
                 when you go on."
            ),
        ));
    }
    let cut = cut_there(tool, &args).filter(|_| !super::keeps_whole(state, &r.lead));
    if let Some(what) = cut {
        return Err(ToolError::new(
            "too_long",
            format!(
                "The board is on {lead}, whose Mother Claude is older and would cut {what} without \
                 a word. Nothing was saved. Say it shorter, or split it."
            ),
        ));
    }
    let mut body = json!({
        "binding": r.binding,
        "secret": r.secret,
        "team": r.team,
        "role": r.role,
        "session": r.session,
        "tool": tool,
        "args": args,
    });
    if tool == "task_done" && r.in_place.is_some() {
        if let Some(read) = work_there(state, &r).await {
            // A worker in a worktree of its own commits its work first, as on
            // the lead's computer: its review reads commits.
            let failed = args.get("outcome").and_then(Value::as_str) == Some("failed");
            if let (Some(s), true, false) = (&read.state, read.own, failed) {
                if s.is_dirty() {
                    return Err(ToolError::new(
                        "uncommitted",
                        crate::orchestration::work::commit_first(s),
                    ));
                }
            }
            body["work"] = json!(read.work);
        }
    } else if tool == "task_claim" && r.in_place.is_some() {
        // Where the task's work starts, should this claim hand it the task.
        if let Some(head) = head_in_place(state, &r).await {
            body["head"] = json!(head);
        }
    } else if tool == "task_done" {
        // What is half done holds no work to take yet: its role ends that
        // first, unless it gives the task up.
        let failed = args.get("outcome").and_then(Value::as_str) == Some("failed");
        if let (Some(what), false) = (half_done(state, &r).await, failed) {
            return Err(ToolError::new(
                "uncommitted",
                format!(
                    "Your worktree is in the middle of {what}: end it first (finish it, or \
                     --abort it), then finish the task again."
                ),
            ));
        }
        let task = crate::orchestration::mcp::task_id(&args).ok();
        match collect(state, h, task).await {
            Ok(Some(seq)) => body["result"] = json!(seq),
            Ok(None) => body["nothing"] = json!(true),
            Err(e) => {
                tracing::warn!(binding = %r.binding, error = %e, "a remote role's work could not be taken");
                body["notTaken"] = json!(e);
            }
        }
    }
    let acting = m::acting::machine_header(&m::this_name(state), false);
    match moves::call(state, &r.lead, "POST", "/peer/teams/board", Some(&body), &acting, RELAY).await
    {
        Ok((200, v)) => {
            // The results the lead took (they are not sent again).
            let now = m::now();
            let landed = v
                .get("landed")
                .and_then(Value::as_u64)
                .map(|n| u32::try_from(n).unwrap_or(0))
                .filter(|n| h.peek(|r| *n > r.landed && *n <= r.results));
            h.update(|r| {
                r.heard_at = now;
                if let Some(n) = landed {
                    r.landed = n;
                }
            });
            if landed.is_some() {
                state.machines.work.roles.save(h);
            }
            relayed(v)
        }
        Ok((404, v)) if v.pointer("/error/code").is_none() => Err(ToolError::new(
            "update_needed",
            format!("Update Mother Claude on {lead}: its board does not take calls from other computers yet."),
        )),
        // An older Mother Claude there: it has no such tool yet.
        Ok((404, v)) if v.pointer("/error/code").and_then(Value::as_str) == Some("unknown_tool") => {
            Err(ToolError::new(
                "update_needed",
                format!(
                    "The team's board is on {lead}, whose Mother Claude does not know {tool} yet \
                     (it is older than this computer's). Report on the board instead: task_update \
                     with a note, or blocked with your question."
                ),
            ))
        }
        Ok((s, v)) => {
            let e = moves::refusal(s, &v, &lead);
            Err(ToolError::new(e.code, e.message))
        }
        Err(e) => Err(ToolError::new(
            "unreachable",
            format!(
                "The team's board is on {lead}, which can't be reached right now ({e}). Try again \
                 in a moment; your work stays here."
            ),
        )),
    }
}

/// What is half done in the role's worktree, in words, if anything.
async fn half_done(state: &AppState, r: &HostedRecord) -> Option<&'static str> {
    let (git, folder) = (state.machines.moves.git(), PathBuf::from(&r.folder));
    tokio::task::spawn_blocking(move || code::half_done(&git, &folder))
        .await
        .ok()?
        .ok()?
}

/// The lead's answer to a board call: the tool's JSON, or its refusal.
fn relayed(v: Value) -> Result<ToolOutput, ToolError> {
    match v.get("error") {
        Some(e) => Err(ToolError::new(
            e.get("code")
                .and_then(Value::as_str)
                .unwrap_or("denied")
                .to_string(),
            e.get("message")
                .and_then(Value::as_str)
                .unwrap_or("The lead's board refused it.")
                .to_string(),
        )),
        None => Ok(ToolOutput::json(
            v.get("result").cloned().unwrap_or(Value::Null),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A board on a computer from before texts were kept whole cut them: what
    /// it would cut is named, and nothing it keeps.
    #[test]
    fn what_an_older_board_would_cut_is_named() {
        let text = |n: usize| "é".repeat(n);
        let cut = |tool: &str, args: Value| cut_there(tool, &args);
        for (tool, short, long, what) in [
            (
                "task_update",
                json!({ "id": 1, "note": text(2_000), "later": null }),
                json!({ "id": 1, "note": text(2_001) }),
                "the note (at most 2000 characters there)",
            ),
            (
                "task_update",
                json!({ "id": 1, "note": text(500), "later": "1h", "forUser": text(500) }),
                json!({ "id": 1, "note": text(501), "later": "1h" }),
                "the note (at most 500 characters there)",
            ),
            (
                "task_done",
                json!({ "id": 1, "summary": text(8_000), "concerns": [text(500)],
                        "acceptance": [{ "item": 1, "status": "passed" }] }),
                json!({ "id": 1, "summary": "In.",
                        "acceptance": [{ "item": 1, "note": "ok" }, { "item": 2, "note": text(501) }] }),
                "the note of answer 2 (at most 500 characters there)",
            ),
            (
                "task_review",
                json!({ "id": 1, "summary": text(2_000), "findings": [{ "text": text(500) }] }),
                json!({ "id": 1, "findings": [{ "text": "a" }, { "text": text(501) }] }),
                "finding 2 (at most 500 characters there)",
            ),
            (
                "task_create",
                json!({ "title": text(200), "goal": text(8_000), "acceptance": [text(500)] }),
                json!({ "title": "x", "goal": "y", "constraints": [text(501)] }),
                "constraint 1 (at most 500 characters there)",
            ),
        ] {
            assert_eq!(cut(tool, short), None, "{tool}");
            assert_eq!(cut(tool, long).as_deref(), Some(what), "{tool}");
        }
        assert_eq!(cut("team_send", json!({ "message": text(9_000) })), None);
    }

    fn spec() -> RoleSpec {
        RoleSpec {
            session_name: "app/windows".into(),
            charter: "# Team role: Windows".into(),
            agents: Some(json!({ "lead": { "prompt": "x" }, "windows": { "prompt": "y" } })),
            paths: vec!["src/win/**".into()],
            owns: vec!["src/**".into()],
            read_only: false,
            add_dirs: vec!["tools".into()],
            permission_mode: "acceptEdits".into(),
            model: "sonnet".into(),
            effort: Some("medium".into()),
            fallback_model: None,
            budget_usd: Some(5.0),
            priority: 2,
            assistant: None,
            sources: Vec::new(),
            uses: vec!["mcp__studio__film_status".into()],
            tools: Vec::new(),
            unasked: false,
            stands_in: false,
        }
    }

    #[test]
    fn a_spec_from_another_computer_is_checked_field_by_field() {
        assert!(check_spec(&spec()).is_ok());
        let cases: Vec<RoleSpec> = vec![
            RoleSpec {
                tools: vec!["mcp__studio__film_status,Bash".into()],
                ..spec()
            },
            RoleSpec {
                uses: vec!["mcp__plugin_mother-claude_mc__machine_run".into()],
                ..spec()
            },
            RoleSpec {
                session_name: "--danger".into(),
                ..spec()
            },
            RoleSpec {
                session_name: "app/win dows".into(),
                ..spec()
            },
            RoleSpec {
                paths: vec!["/etc/**".into()],
                ..spec()
            },
            RoleSpec {
                paths: vec!["../x/**".into()],
                ..spec()
            },
            RoleSpec {
                add_dirs: vec!["src/*".into()],
                ..spec()
            },
            RoleSpec {
                permission_mode: "yolo".into(),
                ..spec()
            },
            RoleSpec {
                model: "--model".into(),
                ..spec()
            },
            RoleSpec {
                effort: Some("turbo".into()),
                ..spec()
            },
            RoleSpec {
                fallback_model: Some("sonnet,--x".into()),
                ..spec()
            },
            RoleSpec {
                budget_usd: Some(0.0),
                ..spec()
            },
            RoleSpec {
                priority: 9,
                ..spec()
            },
            RoleSpec {
                agents: Some(json!(["not", "an", "object"])),
                ..spec()
            },
            RoleSpec {
                agents: Some(json!({ "Bad Id": {} })),
                ..spec()
            },
        ];
        for s in cases {
            assert!(check_spec(&s).is_err(), "{s:?}");
        }
    }

    #[test]
    fn the_worktree_is_named_for_the_project_never_with_a_dot_first() {
        assert_eq!(tree_name("", "/Users/me/my app"), "my-app");
        assert_eq!(tree_name(".hidden", "/x"), "hidden");
        assert_eq!(clean_label("a\u{1b}b  ", 10), "ab");
    }
}
