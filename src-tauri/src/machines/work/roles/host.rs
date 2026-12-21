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
    WorkThere, AGENTS_FILE, IN_DIR, RESULTS_DIR,
};
use crate::claude::owned::{self, Caller};
use crate::machines::chunks::{self, AppendError, Refusal};
use crate::machines::code::{self, TaskResult, TaskResultRequest, TaskTip};
use crate::machines::work::target::{check_control, check_dangerous, locate, FileSpec};
use crate::machines::work::tasks::target::{task_account, AccountAsk};
use crate::machines::{self as m, moves};
use crate::mcp::{ToolError, ToolOutput};
use crate::orchestration::capacity::{self, Admission, StartRequest};
use crate::orchestration::launcher::{self, RoleLaunch};
use crate::orchestration::router::ModelChoice;
use crate::orchestration::templates;
use crate::server::context::{ClientContext, Principal};
use crate::server::error::{ApiError, ApiResult};
use crate::state::AppState;

/// At most this many files in the lead's code.
const MAX_FILES: usize = 10_000;
/// The largest file it may hold.
const MAX_FILE: u64 = 1 << 40;
/// The incoming files' list, in the role's `.in` folder.
const MANIFEST: &str = "manifest.json";
/// How long a stopped session gets to end.
const STOP_WAIT: Duration = Duration::from_secs(15);
/// How long a board call through the lead may take (the tool's own limit
/// is 120 s).
const RELAY: Duration = Duration::from_secs(110);
/// The largest set of role definitions.
const MAX_AGENTS_BYTES: usize = 256 * 1024;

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
    code::safe_name(&name)
}

fn is_sha256(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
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

/// Whether the worktree holds nothing the lead has not got back: as its
/// last result left it, or as the code it got.
async fn unchanged(state: &AppState, r: &HostedRecord) -> bool {
    let (Some(base), Some(base_tree)) = (r.base.clone(), r.base_tree.clone()) else {
        return true;
    };
    let folder = PathBuf::from(&r.folder);
    if !folder.join(".git").is_file() {
        return true;
    }
    let (git, last) = (state.machines.moves.git(), r.last.clone());
    tokio::task::spawn_blocking(move || {
        code::task_unchanged(&git, &folder, &base, &base_tree, last.as_ref())
    })
    .await
    .ok()
    .and_then(Result::ok)
    .unwrap_or(false)
}

/// Whether `id` was one of the role's sessions here and its conversation
/// can be resumed (its transcript is here, nothing else holds it).
async fn resumable(state: &AppState, r: &HostedRecord, id: &str) -> bool {
    let ours = r.session.as_deref() == Some(id) || r.previous.iter().any(|p| p == id);
    ours && owned::is_uuid(id)
        && state.transcript_path(id).await.is_some_and(|p| p.is_file())
        && !owned::live_elsewhere(state, id).await
}

// ─── a role in place ───────────────────────────────────────────────────────────

/// A folder another computer names: a path's shape before anything looks
/// at it. A plain one, with no `.` or `..` part: whether Claude Code was
/// trusted in a folder and which team it is in are asked about the path as
/// it is written, and `/trusted/../other` is `/other` under another name.
fn path_shaped(f: &str) -> bool {
    !f.trim().is_empty()
        && f.len() <= 4096
        && !f.chars().any(char::is_control)
        && !crate::claude::paths::has_dot_segments(f)
}

/// One of a team's folders here, as a session start by somebody who is not
/// at this desktop finds it: it exists and Claude Code was trusted in it,
/// in the config directory of the account the role runs under. Said in
/// words the lead's computer can show (they name the folder and this
/// computer).
fn folder_here(state: &AppState, account: &str, folder: &str) -> ApiResult<String> {
    let home = state
        .accounts
        .home(account)
        .unwrap_or_else(|| state.home.clone());
    let caller = Caller {
        may_dangerous: false,
        desktop: false,
    };
    let this = m::this_name(state);
    let shown = clean_label(folder, 300);
    owned::launch_cwd(&home, folder, caller).map_err(|e| match e.code.as_str() {
        "untrusted_cwd" => ApiError::forbidden(
            "untrusted_cwd",
            format!(
                "Claude Code has not been trusted in {shown} on {this} yet: open that folder \
                 once in Claude Code there, then start the role again."
            ),
        ),
        _ => ApiError::unprocessable(
            "invalid_cwd",
            format!("{shown} is not a folder on {this}: say where the team's folder is there."),
        ),
    })
}

/// The roles other computers' teams run in place in `folder` here (as it
/// is written, or as the two resolve): a folder is in one team at a time,
/// so neither a team started here nor another team's role takes it too.
pub fn in_place_in(state: &AppState, folder: &str) -> Vec<HostedRecord> {
    let same = |other: &str| {
        crate::claude::paths::same_path(other, folder)
            || crate::claude::paths::same_dir(Path::new(other), Path::new(folder))
    };
    state
        .machines
        .work
        .roles
        .all()
        .into_iter()
        .map(|h| h.record())
        .filter(|r| r.in_place.as_ref().is_some_and(|p| same(&p.folder)))
        .collect()
}

/// Where a role works in place, checked as at every start of a session
/// here: the folder (and the team's other folders its session may use)
/// exists and Claude Code was trusted in it; a role with a worktree of its
/// own needs a repository's top; no team here and no other team's role
/// works in it (a folder is in one team at a time). The place as this
/// computer writes it.
fn check_place(
    state: &AppState,
    from: &str,
    team: &str,
    role: &str,
    account: &str,
    p: &InPlace,
) -> ApiResult<InPlace> {
    if !path_shaped(&p.folder)
        || p.add_folders.len() > templates::MAX_FOLDERS
        || !p.add_folders.iter().all(|f| path_shaped(f))
    {
        return Err(bad("The role's folder."));
    }
    let this = m::this_name(state);
    let folder = folder_here(state, account, &p.folder)?;
    if p.worktree && !Path::new(&folder).join(".git").exists() {
        return Err(ApiError::unprocessable(
            "not_a_git_repository",
            format!(
                "The {role} role works in a git worktree of its own, and {folder} on {this} is \
                 not a git repository (its top folder)."
            ),
        ));
    }
    let taken = |by: String, hint: &str| {
        ApiError::conflict(
            "folder_in_team",
            format!(
                "{folder} on {this} is in {by} already: a folder is in one team at a time.{hint}"
            ),
        )
    };
    if let Some(t) = state.teams.using_folder(&folder) {
        return Err(taken(format!("the {} team there", t.label), ""));
    }
    // A role another computer's team runs here. Its team may be gone (it
    // was removed while this computer could not be told, and has not been
    // asked again yet): what frees the folder then is said with it.
    let gone = format!(
        " If that team is gone, remove its role on {this} under Computers › Activity › Team roles."
    );
    let others = in_place_in(state, &folder);
    if let Some(r) = others.iter().find(|r| r.lead != from || r.team != team) {
        let whose = match r.lead == from {
            true => format!("your {} team", r.team_label),
            false => format!(
                "the {} team of {}",
                r.team_label,
                m::peer_name(state, &r.lead)
            ),
        };
        return Err(taken(whose, &gone));
    }
    let mut add_folders = Vec::new();
    for f in &p.add_folders {
        let f = folder_here(state, account, f)?;
        if crate::claude::paths::same_path(&f, &folder) || add_folders.contains(&f) {
            continue;
        }
        add_folders.push(f);
    }
    Ok(InPlace {
        folder,
        worktree: p.worktree,
        add_folders,
    })
}

/// Whether a role's record is of the place a request names: the same
/// folder, with or without a worktree of its own.
fn same_place(r: &HostedRecord, p: &InPlace) -> bool {
    r.in_place.as_ref().is_some_and(|have| {
        have.worktree == p.worktree && crate::claude::paths::same_path(&have.folder, &p.folder)
    })
}

/// The folder on the lead's computer that code sync keeps the same as
/// `folder` here (a pair both computers turned on, `folder` in it or it in
/// `folder`): what the role changes here travels there like anyone's edits.
fn synced_with(state: &AppState, from: &str, folder: &str) -> Option<String> {
    use crate::machines::sync::inside;
    state.machines.sync.read(|f| {
        f.pairs
            .iter()
            .find(|p| {
                p.machine == from
                    && p.active()
                    && (inside(folder, &p.folder) || inside(&p.folder, folder))
            })
            .map(|p| p.there.clone())
    })
}

/// [`prepare`] for a role that works in place: this computer's `control`
/// grant, the folder checked ([`check_place`]), then its own admission with
/// that folder as the project. No code is asked for.
async fn prepare_in_place(
    state: &AppState,
    ctx: &ClientContext,
    from: &str,
    b: &PrepareBody,
    p: &InPlace,
) -> ApiResult<Value> {
    check_control(state, ctx)?;
    let (account, account_name) = task_account(state, &b.account)?;
    let place = check_place(state, from, &b.team, &b.role, &account, p)?;
    let base = place.base(&b.role);
    let synced = synced_with(state, from, &place.folder);
    let known = state.machines.work.roles.get(&b.binding);
    if let Some(h) = &known {
        let r = h.record();
        if r.lead != from || r.team != b.team || r.role != b.role || !same_place(&r, &place) {
            return Err(mismatch());
        }
        if liveness(state, &r).0 {
            return Ok(json!({
                "admitted": true,
                "alive": true,
                "known": true,
                "inPlace": true,
                "session": r.session,
                "folder": r.folder,
                "checkout": r.checkout,
                "os": crate::machines::protocol::this_os(),
                "account": account_name,
                "synced": synced,
            }));
        }
    }
    let running = launcher::running_workers(state).await;
    let req = StartRequest {
        project: place.folder.clone(),
        role: b.role.clone(),
        model: b.model.clone(),
        priority: b.priority,
        account: Some(account),
        lead: false,
    };
    if let Admission::Wait { reasons } = capacity::admit(state, &req, &running) {
        return Ok(json!({
            "admitted": false,
            "reasons": reasons,
            "known": known.is_some(),
            "inPlace": true,
        }));
    }
    let record = known.as_ref().map(|h| h.record());
    let can_resume = match (&b.resume, &record) {
        (Some(id), Some(r)) => resumable(state, r, id).await,
        _ => false,
    };
    Ok(json!({
        "admitted": true,
        "alive": false,
        "known": record.is_some(),
        "resumable": can_resume,
        "wantsCode": false,
        "inPlace": true,
        "checkout": place.folder,
        "folder": base,
        "os": crate::machines::protocol::this_os(),
        "account": account_name,
        "synced": synced,
    }))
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
    let checkout = locate(state, from, &b.project).await?;
    let (account, account_name) = task_account(state, &b.account)?;
    let known = state.machines.work.roles.get(&b.binding);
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
    };
    if let Admission::Wait { reasons } = capacity::admit(state, &req, &running) {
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
        (Some(id), Some(r)) => resumable(state, r, id).await,
        _ => false,
    };
    let wants_code = match &record {
        None => true,
        Some(r) => r.base.is_none() || (!b.held && unchanged(state, r).await),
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
        "checkout": checkout.display().to_string(),
        "folder": folder.display().to_string(),
        "os": crate::machines::protocol::this_os(),
        "account": account_name,
        "haves": haves.haves,
        "shallow": haves.shallow,
    }))
}

// ─── the lead's code coming in ─────────────────────────────────────────────────

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BeginBody {
    pub binding: String,
    /// The binding's secret, when the lead mints it (kept here; the lead
    /// keeps its hash). A binding this computer knows needs none.
    #[serde(default)]
    pub secret: Option<String>,
    pub team: String,
    #[serde(default)]
    pub team_label: String,
    pub role: String,
    #[serde(default)]
    pub role_title: String,
    pub project: String,
    #[serde(default)]
    pub project_name: String,
    /// Commits the lead has (results leave them out).
    #[serde(default)]
    pub haves: Vec<String>,
    #[serde(default)]
    pub files: Vec<FileSpec>,
    /// It works in place (no files come): where, and under which account
    /// its folder is checked.
    #[serde(default)]
    pub in_place: Option<InPlace>,
    #[serde(default)]
    pub account: AccountAsk,
}

fn check_files(files: &[FileSpec], dir: &Path) -> ApiResult<()> {
    if files.len() > MAX_FILES {
        return Err(bad("Too many files."));
    }
    let mut seen = std::collections::HashSet::new();
    for f in files {
        if moves::file_path(dir, &f.name).is_none()
            || f.name == crate::claude::backup::session_pack::FILE
            || f.name == moves::ignored::FILE
            || !seen.insert(f.name.as_str())
        {
            return Err(bad("A file this computer does not take."));
        }
        if f.size > MAX_FILE || !is_sha256(&f.sha256) {
            return Err(bad("A file's size or hash."));
        }
    }
    if !files.iter().any(|f| f.name == code::META) {
        return Err(bad("The code has no record."));
    }
    Ok(())
}

fn check_begin(b: &BeginBody) -> ApiResult<()> {
    check_ids(&b.binding, &b.team, &b.role)?;
    if b.secret.as_deref().is_some_and(|s| !is_sha256(s)) {
        return Err(bad("The binding's secret."));
    }
    if b.project.is_empty()
        || b.project.len() > 4096
        || !crate::claude::paths::is_absolute_anywhere(&b.project)
        || b.project_name.len() > 300
        || b.team_label.len() > 200
        || b.role_title.len() > 200
    {
        return Err(bad("The project or the team."));
    }
    if b.haves.len() > code::MAX_HAVES || b.haves.iter().any(|h| !code::is_oid(h)) {
        return Err(bad("The commits the lead has."));
    }
    Ok(())
}

fn have_of(dir: &Path, name: &str) -> u64 {
    moves::file_path(dir, name).map_or(0, |p| chunks::have(&p))
}

/// A role's record as it is first made here, for the lead's computer
/// `from`.
#[allow(clippy::too_many_arguments)]
fn new_record(
    state: &AppState,
    from: &str,
    b: &BeginBody,
    secret: String,
    checkout: String,
    folder: String,
    in_place: Option<InPlace>,
    via_lan: bool,
) -> HostedRecord {
    let now = m::now();
    HostedRecord {
        binding: b.binding.clone(),
        lead: from.to_string(),
        lead_name: m::peer_name(state, from),
        team: b.team.clone(),
        team_label: clean_label(&b.team_label, 64),
        role: b.role.clone(),
        role_title: clean_label(&b.role_title, 60),
        project: b.project.clone(),
        project_name: if b.project_name.is_empty() {
            crate::machines::setup::folders::name_of(&b.project)
        } else {
            clean_label(&b.project_name, 200)
        },
        checkout,
        folder,
        // In place nothing comes: its session starts next.
        state: match in_place {
            Some(_) => HostState::Starting,
            None => HostState::Sending,
        },
        in_place,
        session: None,
        previous: Vec::new(),
        error: None,
        permission_mode: String::new(),
        model: None,
        effort: None,
        account_name: None,
        paths: Vec::new(),
        read_only: false,
        dangerous: false,
        denials: 0,
        results: 0,
        result_task: None,
        landed: 0,
        kept_note: None,
        created_at: now,
        started_at: None,
        stopped_at: None,
        heard_at: now,
        via_lan: Some(via_lan),
        updated_at: now,
        secret,
        account: None,
        base: None,
        base_tree: None,
        haves: b.haves.clone(),
        last: None,
        result_files: Vec::new(),
        result_base: None,
        spec: None,
    }
}

/// [`begin`] for a role that works in place: no code comes, so this only
/// makes the role here the first time, with its binding's secret — after
/// this computer's `control` grant and the folder's checks.
async fn begin_in_place(
    state: &AppState,
    ctx: &ClientContext,
    from: &str,
    b: &BeginBody,
    p: &InPlace,
) -> ApiResult<Value> {
    check_control(state, ctx)?;
    if !b.files.is_empty() {
        return Err(bad("A role that works in place takes no code."));
    }
    let (account, _) = task_account(state, &b.account)?;
    let place = check_place(state, from, &b.team, &b.role, &account, p)?;
    let roles = &state.machines.work.roles;
    let via_lan = matches!(ctx.principal, Principal::Peer { lan: true, .. });
    match roles.get(&b.binding) {
        Some(h) => {
            let r = h.record();
            if r.lead != from
                || r.team != b.team
                || r.role != b.role
                || !same_place(&r, &place)
                || b.secret
                    .as_deref()
                    .is_some_and(|s| !super::same_text(&r.secret, s))
            {
                return Err(mismatch());
            }
            h.update(|r| r.via_lan = Some(via_lan));
            roles.save(&h);
        }
        None => {
            let Some(secret) = b.secret.clone() else {
                return Err(bad("A new role binding comes with its secret."));
            };
            let record = new_record(
                state,
                from,
                b,
                secret,
                place.folder.clone(),
                place.base(&b.role),
                Some(place),
                via_lan,
            );
            let h = roles
                .insert(record)
                .ok_or_else(|| ApiError::conflict("role_exists", "That role is known here."))?;
            roles.save(&h);
            audit(state, "machine.role.asked", &h.record());
            publish(state);
        }
    }
    Ok(json!({ "files": [], "inPlace": true }))
}

/// `POST /peer/teams/roles`: the lead's code is coming for a role (made
/// here the first time, with its binding). Answers what arrived of each
/// file. A role that works in place: [`begin_in_place`].
pub async fn begin(
    state: &AppState,
    ctx: &ClientContext,
    from: &str,
    b: BeginBody,
) -> ApiResult<Value> {
    check_begin(&b)?;
    if let Some(p) = &b.in_place {
        return begin_in_place(state, ctx, from, &b, p).await;
    }
    let roles = &state.machines.work.roles;
    let dir = roles
        .dir_of(&b.binding)
        .ok_or_else(|| ApiError::internal("This build has no data folder."))?;
    let in_dir = dir.join(IN_DIR);
    check_files(&b.files, &in_dir)?;
    let checkout = locate(state, from, &b.project).await?;
    let via_lan = matches!(ctx.principal, Principal::Peer { lan: true, .. });
    match roles.get(&b.binding) {
        Some(h) => {
            let r = h.record();
            if r.lead != from
                || r.team != b.team
                || r.role != b.role
                || r.in_place.is_some()
                || b.secret
                    .as_deref()
                    .is_some_and(|s| !super::same_text(&r.secret, s))
            {
                return Err(mismatch());
            }
            if liveness(state, &r).0 {
                return Err(ApiError::conflict(
                    "role_running",
                    "The role's session runs here: no new code while it works.",
                ));
            }
            h.update(|r| {
                r.haves = b.haves.clone();
                r.checkout = checkout.display().to_string();
                r.via_lan = Some(via_lan);
            });
            roles.save(&h);
        }
        None => {
            let Some(secret) = b.secret.clone() else {
                return Err(bad("A new role binding comes with its secret."));
            };
            let folder = dir.join(tree_name(&b.project_name, &b.project));
            let record = new_record(
                state,
                from,
                &b,
                secret,
                checkout.display().to_string(),
                folder.display().to_string(),
                None,
                via_lan,
            );
            let h = roles
                .insert(record)
                .ok_or_else(|| ApiError::conflict("role_exists", "That role is known here."))?;
            roles.save(&h);
            audit(state, "machine.role.asked", &h.record());
            publish(state);
        }
    }
    let _ = std::fs::remove_dir_all(&in_dir);
    std::fs::create_dir_all(&in_dir).map_err(|e| ApiError::internal(e.to_string()))?;
    crate::claude::transfer::private_dir(&dir);
    crate::claude::transfer::private_dir(&in_dir);
    crate::persist::write_json_private(&in_dir.join(MANIFEST), &b.files)
        .map_err(|e| ApiError::internal(e.to_string()))?;
    let files: Vec<Value> = b
        .files
        .iter()
        .map(|f| json!({ "name": f.name, "have": have_of(&in_dir, &f.name).min(f.size) }))
        .collect();
    Ok(json!({ "files": files }))
}

/// `PUT /peer/teams/roles/{binding}/files/{name}?offset=N`: the next chunk.
pub async fn put_chunk(
    state: &AppState,
    from: &str,
    binding: &str,
    name: &str,
    offset: u64,
    bytes: axum::body::Bytes,
) -> ApiResult<Value> {
    let h = hosted_of(state, binding, from)?;
    let in_dir = state
        .machines
        .work
        .roles
        .dir_of(&h.binding)
        .map(|d| d.join(IN_DIR))
        .ok_or_else(|| ApiError::internal("This build has no data folder."))?;
    let manifest: Option<Vec<FileSpec>> = crate::persist::read_json(&in_dir.join(MANIFEST));
    let f = manifest
        .and_then(|l| l.into_iter().find(|f| f.name == name))
        .ok_or_else(|| ApiError::not_found("not_found", "No such file in this code."))?;
    let path = moves::file_path(&in_dir, name)
        .ok_or_else(|| ApiError::unprocessable("role_bad_request", "No such file."))?;
    let _one = state.machines.work.roles.chunks.lock().await;
    let written =
        tokio::task::spawn_blocking(move || chunks::append(&path, offset, &bytes, f.size))
            .await
            .map_err(|e| ApiError::internal(e.to_string()))?
            .map_err(|e| match e {
                AppendError::Refused(Refusal::Offset(size)) => ApiError::conflict(
                    "offset_mismatch",
                    "This computer has another part of the file.",
                )
                .with("size", size),
                AppendError::Refused(Refusal::TooLong) => ApiError::unprocessable(
                    "role_bad_request",
                    "The file is longer than the lead said.",
                ),
                AppendError::Refused(Refusal::TooLarge) => {
                    ApiError::unprocessable("role_bad_request", "A chunk is at most 8 MiB.")
                }
                AppendError::Io(e) => {
                    ApiError::internal(format!("The file could not be written here: {e}"))
                }
            })?;
    Ok(json!({ "name": name, "size": written }))
}

/// The code that came in, fetched into this computer's checkout and the
/// role's worktree set to it — made the first time; later moved to the
/// lead's newer code only when it holds nothing the lead has not got back
/// and the role does not go on with a task it holds (else it keeps its own
/// work, and says so).
async fn take_code(state: &AppState, h: &Arc<Hosted>, held: bool) -> ApiResult<()> {
    let r = h.record();
    // Never in a folder that is not a worktree of ours: this resets it.
    if r.in_place.is_some() {
        return Err(mismatch());
    }
    let in_dir = state
        .machines
        .work
        .roles
        .dir_of(&h.binding)
        .map(|d| d.join(IN_DIR))
        .ok_or_else(|| ApiError::internal("This build has no data folder."))?;
    let files: Vec<FileSpec> =
        crate::persist::read_json(&in_dir.join(MANIFEST)).ok_or_else(|| {
            ApiError::conflict(
                "role_incomplete",
                "The lead's code did not come here: send it again.",
            )
        })?;
    let d = in_dir.clone();
    tokio::task::spawn_blocking(move || -> Result<(), String> {
        for f in &files {
            let path = moves::file_path(&d, &f.name).ok_or("a file has no place")?;
            chunks::finish(&path, f.size, &f.sha256)?;
        }
        Ok(())
    })
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?
    .map_err(|why| {
        ApiError::conflict(
            "role_incomplete",
            format!("The lead's code did not arrive whole: {why}."),
        )
    })?;
    let fresh = r.base.is_none() || !Path::new(&r.folder).join(".git").is_file();
    // Nothing in it the lead has not got back (as its last result left it,
    // or as the code it got)…
    let returned = !fresh && !held && unchanged(state, &r).await;
    let git = state.machines.moves.git();
    let (checkout, code_dir, folder, binding, last_tip) = (
        PathBuf::from(&r.checkout),
        in_dir.join("code"),
        PathBuf::from(&r.folder),
        h.binding.clone(),
        r.last.as_ref().map(|l| l.tip.clone()),
    );
    let made = tokio::task::spawn_blocking(move || {
        let f = code::fetch_snapshot(&git, &checkout, &code_dir, &binding)?;
        // …and the lead's newer code holds what came back (it merged the
        // role's branch): only then is the role's own work not lost.
        let merged = match &last_tip {
            Some(tip) => code::contains(&git, &checkout, tip, &f.meta.snap)?,
            None => true,
        };
        let moved = fresh || (returned && merged);
        if moved {
            code::reset_work_tree(&git, &checkout, &folder, &f.meta.snap)?;
        }
        Ok::<_, code::CodeError>((f.meta.snap, f.meta.wt_tree, moved))
    })
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?;
    let _ = std::fs::remove_dir_all(&in_dir);
    let (snap, tree, may_move) = match made {
        Ok(x) => x,
        Err(e) => {
            let why = format!("The lead's code could not be set up here: {e}");
            h.update(|r| {
                r.state = HostState::Error;
                r.error = Some(why.clone());
            });
            state.machines.work.roles.save(h);
            publish(state);
            return Err(ApiError::unprocessable("role_failed", why));
        }
    };
    h.update(|r| {
        if may_move {
            r.base = Some(snap.clone());
            r.base_tree = Some(tree.clone());
            // The next result still descends from the last one (the branch
            // only moves forward), and counts as unchanged until the role
            // changes something in the newer code.
            r.last = r.last.take().map(|l| TaskTip {
                head: Some(snap.clone()),
                wt_tree: tree.clone(),
                snap: l.snap,
                tip: l.tip,
            });
            r.kept_note = None;
        } else {
            r.kept_note = Some(if held {
                "It goes on with the task it holds, in its worktree as it left it.".into()
            } else {
                "Its worktree holds work the lead has not merged yet: it kept it rather than take \
                 the lead's newer code (once the lead merges the role's branch, its next start \
                 takes it)."
                    .into()
            });
        }
    });
    state.machines.work.roles.save(h);
    Ok(())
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
}

fn check_relative(list: &[String], globs: bool) -> bool {
    list.len() <= 100
        && list
            .iter()
            .all(|p| templates::is_inside_relative(p) && (globs || !p.contains(['*', '?', '['])))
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
    if !check_relative(&s.paths, true) || !check_relative(&s.add_dirs, false) {
        return Err(bad("The role's paths."));
    }
    if !owned::PERMISSION_MODES.contains(&s.permission_mode.as_str()) {
        return Err(bad("The permission mode."));
    }
    if owned::validate_model(&s.model).ok().as_deref() != Some(s.model.as_str()) {
        return Err(bad("The model."));
    }
    if s.effort
        .as_deref()
        .is_some_and(|e| !owned::EFFORT_LEVELS.contains(&e))
    {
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
/// gets (its name, charter, `{"crossSessionInbound":"accept"}`, the team
/// tools by exact name, the guard's callback, the role definitions) — or
/// resumed there. Records the spawn until the app turns task sessions on.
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
    // Its last session stopped as it started, as its team tools did not
    // load here: not again for a while (each try is a Claude Code start).
    if let Some(stop) = r
        .session
        .as_deref()
        .and_then(|s| state.control.stopped_at_start(s))
        .filter(|s| m::now() - s.at < launcher::PLUGIN_RETRY_MS)
    {
        return Err(ApiError::conflict(
            "role_not_started",
            format!(
                "Its last session on {} stopped as it started: {}. It can start there again {} \
                 min after that.",
                m::this_name(state),
                stop.why,
                launcher::PLUGIN_RETRY_MS / 60_000
            ),
        ));
    }
    if r.in_place.is_none() {
        if b.code {
            h.update(|r| r.state = HostState::Starting);
            publish(state);
            take_code(state, &h, b.held).await?;
        }
        if h.peek(|r| r.base.is_none()) {
            return Err(ApiError::conflict(
                "role_no_code",
                "The lead's code is not here yet: send it first.",
            ));
        }
    }
    let r = h.record();
    let (account, account_name) = task_account(state, &b.account)?;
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
    };
    if let Admission::Wait { reasons } = capacity::admit(state, &req, &running) {
        h.update(|r| {
            if r.state != HostState::Error {
                r.state = HostState::Stopped;
            }
        });
        publish(state);
        return Ok(json!({ "state": "waiting", "reasons": reasons }));
    }
    if let Some(id) = &b.resume {
        if !resumable(state, &r, id).await {
            return Err(ApiError::conflict(
                "role_not_resumable",
                "That conversation can't be resumed here now.",
            ));
        }
    }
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
    let account_env = state.accounts.env(&account).map_err(owned::account_error)?;
    // Where it starts, with `-w` or not, and what its `addDirs` are
    // relative to: its worktree in our data folder; in place, as a local
    // role — its own worktree once Claude Code made it (a resumed
    // conversation is there too), else the folder, with `-w <role>` when
    // the role uses one.
    let (cwd, worktree, dirs_in) = match &place {
        None => (r.folder.clone(), None, PathBuf::from(&r.folder)),
        Some(p) => {
            let tree = p.base(&r.role);
            let made = p.worktree && Path::new(&tree).is_dir();
            let (cwd, worktree) = match (made, b.resume.is_some()) {
                (true, _) => (tree, None),
                (false, true) => (p.folder.clone(), None),
                (false, false) => (p.folder.clone(), p.worktree.then(|| r.role.clone())),
            };
            (cwd, worktree, PathBuf::from(&p.folder))
        }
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
        account: account.clone(),
        may_dangerous,
    };
    let agents = write_agents(state, binding, b.spec.agents.as_ref());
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
        b.prompt.clone(),
        b.spec.budget_usd,
    );
    opts.account_env = account_env;
    opts.fallback_model = b.spec.fallback_model.clone();
    let session = b.session_id.clone();
    // In place: where the work of the task it starts with begins, read
    // before its session can change anything (the lead's board keeps it).
    let head = head_in_place(state, &r).await;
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
            "readOnly": b.spec.read_only,
            "permissionMode": mode,
            "model": opts.model,
            "effort": opts.effort,
            "account": account,
            "accountName": account_name,
            "prompt": b.prompt,
            "argv": argv,
        }));
    } else {
        state
            .control
            .spawn(state, opts)
            .await
            .map_err(owned::spawn_error)?;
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
        r.permission_mode = mode.clone();
        r.model = Some(spec.model.clone());
        r.effort = spec.effort.clone();
        r.paths = spec.paths.clone();
        r.read_only = spec.read_only;
        r.dangerous = dangerous;
        r.account = Some(account.clone());
        r.account_name = Some(account_name.clone());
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
    let mut started = json!({
        "state": "started",
        "session": session,
        "folder": r.folder,
        "base": h.peek(|r| r.base.clone()),
        "status": status_view(state, &h),
    });
    if let Some(head) = head {
        started["head"] = json!(head);
    }
    Ok(started)
}

// ─── its status, messages, stop and removal ────────────────────────────────────

/// Whether a role's session here runs without permission prompts now: what
/// it was started in, or what its running session was switched to since.
fn unprompted(state: &AppState, r: &HostedRecord) -> bool {
    r.dangerous
        || r.session.as_deref().is_some_and(|s| {
            let mode = owned::live_state(state, s).and_then(|l| l.permission_mode);
            owned::is_dangerous_mode(mode.as_deref())
        })
}

/// Whether a pause holds a role's session here (a plan limit's, or one by
/// hand): it starts no turn until it goes on.
fn paused(state: &AppState, r: &HostedRecord) -> bool {
    r.session
        .as_deref()
        .is_some_and(|s| crate::claude::usage_guard::paused_summary(state, s).is_some())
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
/// role that works in place is now (the commit, `head`).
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
        v["quiet"] = json!(crate::orchestration::teams::session_quiet(state, s).await);
        if let Some(since) = crate::orchestration::teams::silent_since(state, s).await {
            v["silentMs"] = json!((crate::claude::registry::now_ms() - since).max(0));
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
    if state.machines.work.tasks.sessions_live() {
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
    if state.control.controls(session) {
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
            if state.machines.work.tasks.sessions_live() {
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
    use crate::machines::grants::Grant;
    for h in state.machines.work.roles.all() {
        let (hit, lan, in_place) = h.peek(|r| (r.lead == machine, r.via_lan, r.in_place.is_some()));
        if !hit || !liveness(state, &h.record()).0 {
            continue;
        }
        let may = |grant: Grant| match lan {
            Some(lan) => state.machines.allows(machine, grant, lan),
            None => {
                state.machines.allows(machine, grant, true)
                    || state.machines.allows(machine, grant, false)
            }
        };
        let why = if !may(Grant::Run) {
            "This computer took back the Run permission."
        } else if in_place && !may(Grant::Control) {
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
                || (state.control.is_idle(&session) == Some(true)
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

// ─── what it did ───────────────────────────────────────────────────────────────

/// What the role's session did since the last result, taken for task `task`
/// (a snapshot of its worktree, its bundle ready for the lead): the newest
/// result the lead has not taken yet — this one, or an earlier one when
/// nothing changed since — or `None`.
pub(crate) async fn collect(
    state: &AppState,
    h: &Arc<Hosted>,
    task: Option<u64>,
) -> Result<Option<u32>, String> {
    let _one = h.work.lock().await;
    let r = h.record();
    // In place nothing is taken: its work stays in its folder.
    if r.in_place.is_some() {
        return Ok(None);
    }
    let (Some(base), Some(base_tree), Some(dir)) = (
        r.base.clone(),
        r.base_tree.clone(),
        state.machines.work.roles.dir_of(&h.binding),
    ) else {
        return Ok(None);
    };
    let seq = r.results + 1;
    let results = dir.join(RESULTS_DIR);
    let res_dir = results.join(seq.to_string());
    let _ = std::fs::remove_dir_all(&res_dir);
    // The lead has the last result once it took it.
    let mut haves = r.haves.clone();
    if r.landed >= r.results {
        if let Some(l) = &r.last {
            haves.insert(0, l.snap.clone());
            haves.insert(0, l.tip.clone());
        }
    }
    let req = TaskResultRequest {
        task: h.binding.clone(),
        epoch: m::now().max(1) as u64,
        machine: m::this_name(state),
        out_dir: res_dir.join("code"),
        base: base.clone(),
        base_tree,
        last: r.last.clone(),
        haves,
    };
    let git = state.machines.moves.git();
    let folder = PathBuf::from(&r.folder);
    let rd = res_dir.clone();
    let taken = tokio::task::spawn_blocking(
        move || -> Result<Option<(TaskTip, Vec<FileSpec>)>, String> {
            std::fs::create_dir_all(&rd).map_err(|e| e.to_string())?;
            crate::claude::transfer::private_dir(&rd);
            match code::task_result(&git, &folder, &req).map_err(|e| e.to_string())? {
                TaskResult::Unchanged => {
                    let _ = std::fs::remove_dir_all(&rd);
                    Ok(None)
                }
                TaskResult::Made { meta, tip } => {
                    let files = crate::machines::work::source::files_of(&rd, &meta)?;
                    let files: Vec<FileSpec> = files
                        .into_iter()
                        .filter_map(|v| serde_json::from_value(v).ok())
                        .collect();
                    Ok(Some((tip, files)))
                }
            }
        },
    )
    .await
    .map_err(|e| e.to_string())??;
    let Some((tip, files)) = taken else {
        // Nothing new: the newest result, if the lead has not taken it.
        return Ok((r.results > r.landed).then_some(r.results));
    };
    h.update(|r| {
        r.results = seq;
        r.last = Some(tip);
        r.result_files = files;
        r.result_base = Some(base);
        r.result_task = task;
    });
    // Older results' files go: the lead takes the newest.
    if let Ok(entries) = std::fs::read_dir(&results) {
        for e in entries.flatten() {
            let older = e
                .file_name()
                .to_string_lossy()
                .parse::<u32>()
                .is_ok_and(|n| n < seq);
            if older {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
    }
    state.machines.work.roles.save(h);
    audit(state, "machine.role.result", &h.record());
    publish(state);
    Ok(Some(seq))
}

/// `GET /peer/teams/roles/{binding}/result`: the newest result's files, tip,
/// the code it was made on and the task it was made for.
pub async fn result_info(state: &AppState, from: &str, binding: &str) -> ApiResult<Value> {
    let h = hosted_of(state, binding, from)?;
    let r = h.record();
    if r.results == 0 || r.last.is_none() {
        return Err(ApiError::not_found(
            "no_result",
            "The role has no result yet.",
        ));
    }
    Ok(json!({
        "seq": r.results,
        "files": r.result_files,
        "last": r.last,
        "base": r.result_base,
        "task": r.result_task,
    }))
}

#[derive(Debug, Deserialize)]
pub struct BytesQuery {
    pub seq: u32,
    #[serde(default)]
    pub offset: Option<u64>,
}

/// `GET /peer/teams/roles/{binding}/result/files/{name}?seq=&offset=`: up to
/// 8 MiB of one of the newest result's files.
pub async fn result_bytes(
    state: &AppState,
    from: &str,
    binding: &str,
    name: &str,
    q: BytesQuery,
) -> ApiResult<Vec<u8>> {
    let h = hosted_of(state, binding, from)?;
    let r = h.record();
    if q.seq != r.results {
        return Err(ApiError::conflict(
            "result_replaced",
            "A newer result replaced that one: take the newest.",
        ));
    }
    let f = r
        .result_files
        .iter()
        .find(|f| f.name == name)
        .ok_or_else(|| ApiError::not_found("not_found", "No such file in the result."))?;
    let dir = state
        .machines
        .work
        .roles
        .dir_of(binding)
        .map(|d| d.join(RESULTS_DIR).join(q.seq.to_string()))
        .ok_or_else(|| ApiError::internal("This build has no data folder."))?;
    let path = moves::file_path(&dir, name)
        .ok_or_else(|| ApiError::not_found("not_found", "No such file in the result."))?;
    let size = f.size;
    let offset = q.offset.unwrap_or(0).min(size);
    let n = ((size - offset) as usize).min(chunks::CHUNK);
    tokio::task::spawn_blocking(move || chunks::read_chunk(&path, offset, n))
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?
        .map_err(|e| ApiError::internal(e.to_string()))
}

/// Where a role that works in place reads as it works here: its own
/// worktree once Claude Code made it (`true`), else the folder itself —
/// before the worktree is made, the commit Claude Code makes it from.
fn checkout_in_place(r: &HostedRecord) -> Option<(PathBuf, bool)> {
    let place = r.in_place.as_ref()?;
    let tree = place.base(&r.role);
    Some(if place.worktree && Path::new(&tree).is_dir() {
        (PathBuf::from(tree), true)
    } else {
        (PathBuf::from(&place.folder), false)
    })
}

/// The commit a role that works in place is at here now
/// ([`checkout_in_place`]): where the work of a task it is handed starts.
/// `None`: no commit, no repository, or git failed (logged).
async fn head_in_place(state: &AppState, r: &HostedRecord) -> Option<String> {
    let (path, _) = checkout_in_place(r)?;
    let git = state.machines.moves.git();
    match tokio::task::spawn_blocking(move || code::head_of(&git, &path)).await {
        Ok(Ok(head)) => head,
        Ok(Err(code::CodeError::NotARepository(_))) => None,
        Ok(Err(e)) => {
            tracing::warn!(binding = %r.binding, error = %e, "where a role's work starts could not be read");
            None
        }
        Err(e) => {
            tracing::warn!(binding = %r.binding, error = %e, "where a role's work starts could not be read");
            None
        }
    }
}

/// What [`work_there`] read.
struct ReadThere {
    /// What the lead's board is told.
    work: WorkThere,
    /// The checkout as git read it; none when it is no repository.
    state: Option<code::HeadState>,
    /// It is the role's own worktree.
    own: bool,
}

/// Where a role that works in place stands in its folder, for the lead's
/// board at `task_done`: the branch and the commit git names there and the
/// tracked files left uncommitted, read as a role's checkout on the lead's
/// computer is (`code::head_state`: the repository's filters never run).
/// Read only; nothing is taken or sent.
async fn work_there(state: &AppState, r: &HostedRecord) -> Option<ReadThere> {
    let (at, own) = checkout_in_place(r)?;
    let dir = at.to_string_lossy().into_owned();
    let git = state.machines.moves.git();
    let read = tokio::task::spawn_blocking(move || code::head_state(&git, &at)).await;
    match read {
        Ok(Ok(s)) => Some(ReadThere {
            work: WorkThere {
                folder: dir,
                branch: s.branch.clone(),
                head: s.head.clone(),
                changed: u32::try_from(s.dirty_count).unwrap_or(u32::MAX),
                no_git: false,
            },
            state: Some(s),
            own,
        }),
        Ok(Err(code::CodeError::NotARepository(_))) => Some(ReadThere {
            work: WorkThere {
                folder: dir,
                no_git: true,
                ..WorkThere::default()
            },
            state: None,
            own,
        }),
        Ok(Err(e)) => {
            tracing::warn!(binding = %r.binding, error = %e, "a role's folder could not be read");
            None
        }
        Err(e) => {
            tracing::warn!(binding = %r.binding, error = %e, "a role's folder could not be read");
            None
        }
    }
}

/// `POST /peer/teams/roles/{binding}/diff`: what the lead asks of a
/// task's work in the folder of a role that works in place here.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffBody {
    /// Where the task's work started: a commit this computer read as the
    /// task was handed out.
    pub base: String,
    /// Where it ended (read here at its `task_done`); none: where the
    /// role's checkout is now.
    #[serde(default)]
    pub head: Option<String>,
    /// Only these files' patches (at most `code::MAX_ASKED`).
    #[serde(default)]
    pub files: Vec<String>,
    /// The patches' byte budget (at most `code::MAX_BUDGET`).
    #[serde(default)]
    pub max: Option<usize>,
}

/// `POST /peer/teams/roles/{binding}/diff`: the diff of a task's work in
/// the folder of a role that works in place here, for its lead's board
/// (`task_diff`) — which keeps the two commits, both read here — or from
/// the first up to where the role's checkout is now (`now`). The lead's
/// computer needs this computer's `run` and `control` grants, as for the
/// role's start. Read as every diff Mother Claude reads
/// (`code::range_diff`): full object ids that this folder's repository
/// holds, relative paths matched literally, and no diff program, text
/// conversion or filter of the repository's ever run.
pub async fn diff(
    state: &AppState,
    ctx: &ClientContext,
    from: &str,
    binding: &str,
    b: DiffBody,
) -> ApiResult<Value> {
    let h = hosted_of(state, binding, from)?;
    let r = h.record();
    let Some(place) = r.in_place.clone() else {
        return Err(ApiError::conflict(
            "role_not_in_place",
            "That role works at your computer's code: its work is on your computer.",
        ));
    };
    check_control(state, ctx)?;
    let asked_ok = code::is_oid(&b.base)
        && b.head.as_deref().is_none_or(code::is_oid)
        && b.files.len() <= code::MAX_ASKED
        && b.files.iter().all(|f| code::safe_rel_path(f))
        && b.max.is_none_or(|m| m <= code::MAX_BUDGET);
    if !asked_ok {
        return Err(ApiError::unprocessable(
            "invalid_diff",
            format!(
                "A diff is asked with two full commit ids, at most {} relative paths and a \
                 budget of at most {} bytes.",
                code::MAX_ASKED,
                code::MAX_BUDGET
            ),
        ));
    }
    let this = m::this_name(state);
    let (head, now) = match b.head.clone() {
        Some(head) => (head, false),
        None => match head_in_place(state, &r).await {
            Some(head) => (head, true),
            None => {
                return Err(ApiError::conflict(
                    "no_head",
                    format!(
                        "The role's checkout of {} on {this} has no commit to read now.",
                        place.folder
                    ),
                ))
            }
        },
    };
    let git = state.machines.moves.git();
    // The repository's own folder: its worktrees share its commits.
    let (repo, base, files, max, until) = (
        PathBuf::from(&place.folder),
        b.base.clone(),
        b.files.clone(),
        b.max,
        head.clone(),
    );
    let read = tokio::task::spawn_blocking(move || {
        code::range_diff(
            &git,
            &repo,
            &code::DiffRequest {
                base: &base,
                head: &until,
                files: &files,
                max,
            },
        )
    })
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?;
    match read {
        Ok(d) => Ok(json!({ "diff": d, "now": now })),
        Err(code::CodeError::NotARepository(_)) => Err(ApiError::unprocessable(
            "not_a_git_repository",
            format!("{} on {this} is not a git repository.", place.folder),
        )),
        Err(code::CodeError::Invalid {
            what: "commit (not in this repository)",
            value,
        }) => Err(ApiError::unprocessable(
            "commit_unknown",
            format!(
                "The commit {} is not in the repository of {} on {this}.",
                &value[..12.min(value.len())],
                place.folder
            ),
        )),
        Err(e @ code::CodeError::Invalid { .. }) => {
            Err(ApiError::unprocessable("invalid_diff", e.to_string()))
        }
        Err(e) => Err(ApiError::unprocessable("git_failed", e.to_string())),
    }
}

/// `POST /peer/teams/roles/{binding}/deliverables`: what the lead asks of
/// the files a task of a role that works in place here names to deliver.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeliverablesBody {
    /// The files, relative to the role's checkout here (at most
    /// `code::MAX_DELIVERABLES`).
    pub paths: Vec<String>,
    /// When the task was first handed out (milliseconds, the lead's
    /// clock): a file last written well before then reads as unchanged.
    #[serde(default)]
    pub since: Option<i64>,
}

/// `POST /peer/teams/roles/{binding}/deliverables`: the files a task of a
/// role that works in place here names to deliver, each as it is in the
/// role's checkout here — its worktree, else its folder — as a folder's
/// files are checked on the lead's computer (`code::in_folder`: inside the
/// checkout once links are resolved, a regular file, not empty, written
/// since the task was first handed out). Nothing is read but their size,
/// time and, up to 5 MiB, their SHA-256. The lead's computer needs this
/// computer's `run` and `control` grants, as for the diff.
pub async fn deliverables(
    state: &AppState,
    ctx: &ClientContext,
    from: &str,
    binding: &str,
    b: DeliverablesBody,
) -> ApiResult<Value> {
    let h = hosted_of(state, binding, from)?;
    let r = h.record();
    if r.in_place.is_none() {
        return Err(ApiError::conflict(
            "role_not_in_place",
            "That role works at your computer's code: its work is on your computer.",
        ));
    }
    check_control(state, ctx)?;
    if b.paths.len() > code::MAX_DELIVERABLES || !b.paths.iter().all(|p| code::safe_rel_path(p)) {
        return Err(ApiError::unprocessable(
            "invalid_deliverables",
            format!(
                "A task's deliverables are at most {} relative paths, each inside the role's \
                 folder.",
                code::MAX_DELIVERABLES
            ),
        ));
    }
    let Some((at, _)) = checkout_in_place(&r) else {
        return Err(ApiError::conflict(
            "role_not_in_place",
            "That role has no folder here.",
        ));
    };
    let (paths, since) = (b.paths, b.since);
    let read = tokio::task::spawn_blocking(move || code::in_folder(&at, &paths, since))
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    match read {
        Ok(found) => Ok(json!({ "delivered": found })),
        Err(e) => Err(ApiError::unprocessable(
            "folder_unreadable",
            format!(
                "The role's folder on {} could not be read: {e}",
                m::this_name(state)
            ),
        )),
    }
}

/// `POST /peer/teams/roles/{binding}/deliverable`'s body: one file a task
/// of a role that works in place here delivered.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeliverableBody {
    /// Relative to the role's checkout here.
    pub path: String,
}

/// `POST /peer/teams/roles/{binding}/deliverable`: one file a task of a
/// role that works in place here delivered, as it is in the role's
/// checkout here now (`code::read_in_folder`: inside the checkout once
/// links are resolved, a regular file) — `{state, size, sha256, data}`,
/// its bytes in base64 up to 5 MiB — for the lead's computer to show
/// (`orchestration::deliverables`). Never a file whose name usually holds
/// secrets, or one in a config directory or Mother Claude's data folder
/// here (`403 deliverable_refused`). The lead's computer needs this
/// computer's `run` and `control` grants, as for the diff.
pub async fn deliverable(
    state: &AppState,
    ctx: &ClientContext,
    from: &str,
    binding: &str,
    b: DeliverableBody,
) -> ApiResult<Value> {
    use base64::Engine as _;
    let h = hosted_of(state, binding, from)?;
    let r = h.record();
    if r.in_place.is_none() {
        return Err(ApiError::conflict(
            "role_not_in_place",
            "That role works at your computer's code: its work is on your computer.",
        ));
    }
    check_control(state, ctx)?;
    if !code::safe_rel_path(&b.path) {
        return Err(ApiError::unprocessable(
            "invalid_deliverables",
            "A task's deliverable is a relative path inside the role's folder.",
        ));
    }
    let this = m::this_name(state);
    let name = b.path.rsplit('/').next().unwrap_or(&b.path);
    if crate::extension::upload::secret_file(name) {
        return Err(ApiError::forbidden(
            "deliverable_refused",
            format!("{name} usually holds secrets: {this} never shows it to another computer."),
        ));
    }
    let Some((at, _)) = checkout_in_place(&r) else {
        return Err(ApiError::conflict(
            "role_not_in_place",
            "That role has no folder here.",
        ));
    };
    let rel = b.path.clone();
    let read =
        tokio::task::spawn_blocking(move || code::read_in_folder(&at, &rel, code::HASHED_MAX))
            .await
            .map_err(|e| ApiError::internal(e.to_string()))?
            .map_err(|e| {
                ApiError::unprocessable(
                    "folder_unreadable",
                    format!("The role's folder on {this} could not be read: {e}"),
                )
            })?;
    let forbidden = crate::extension::upload::config_dirs(state);
    if read.real.as_deref().is_some_and(|real| {
        forbidden
            .iter()
            .any(|d| dunce::simplified(real).starts_with(d))
    }) {
        return Err(ApiError::forbidden(
            "deliverable_refused",
            format!(
                "{} is in a Claude Code configuration folder or Mother Claude's own data on \
                 {this}: never shown.",
                b.path
            ),
        ));
    }
    let data = read
        .bytes
        .as_deref()
        .map(|bytes| base64::engine::general_purpose::STANDARD.encode(bytes));
    Ok(json!({
        "state": read.state,
        "size": read.size,
        "sha256": read.sha256,
        "data": data,
    }))
}

// ─── the role's board calls, through the lead ──────────────────────────────────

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
        let task = crate::orchestration::mcp::task_id(&args).ok();
        match collect(state, h, task).await {
            Ok(Some(seq)) => body["result"] = json!(seq),
            Ok(None) => {}
            Err(e) => {
                tracing::warn!(binding = %r.binding, error = %e, "a remote role's work could not be taken")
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

    fn spec() -> RoleSpec {
        RoleSpec {
            session_name: "app/windows".into(),
            charter: "# Team role: Windows".into(),
            agents: Some(json!({ "lead": { "prompt": "x" }, "windows": { "prompt": "y" } })),
            paths: vec!["src/win/**".into()],
            read_only: false,
            add_dirs: vec!["tools".into()],
            permission_mode: "acceptEdits".into(),
            model: "sonnet".into(),
            effort: Some("medium".into()),
            fallback_model: None,
            budget_usd: Some(5.0),
            priority: 2,
        }
    }

    #[test]
    fn a_spec_from_another_computer_is_checked_field_by_field() {
        assert!(check_spec(&spec()).is_ok());
        let cases: Vec<RoleSpec> = vec![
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

    /// A folder another computer names is a plain path: one that climbs
    /// (`..`) would be asked about under the name of a folder it only
    /// passes through, a trusted one for instance.
    #[test]
    fn a_folder_another_computer_names_is_a_plain_path() {
        for ok in [
            "/Users/me/app",
            r"D:\code\shop-api",
            "D:/code/shop.api",
            "/a/b..c",
        ] {
            assert!(path_shaped(ok), "{ok}");
        }
        for bad in [
            "",
            "  ",
            "/Users/me/app/../other",
            "/Users/me/app/..",
            "/Users/me/./app",
            r"D:\code\app\..\other",
            "/Users/me/a\u{7}pp",
        ] {
            assert!(!path_shaped(bad), "{bad:?}");
        }
        assert!(!path_shaped(&"a".repeat(4097)));
    }
}
