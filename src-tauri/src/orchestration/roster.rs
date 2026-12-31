//! Changing a running team (docs/TEAMS.md "Changing a running team"): its
//! roles added (`POST /api/teams/{id}/roles`), changed and removed (`PATCH`
//! and `DELETE /api/teams/{id}/roles/{role}`), and its settings — who
//! approves, the review stages, the gate and its checks, the finish step,
//! the flow (`PATCH /api/teams/{id}/settings`).
//!
//! They rewrite what a team's sessions are told and may touch, so they are
//! the desktop's or a paired device's (`ManageData`, never the local-script
//! token), and need the dangerous right when the role they leave runs
//! without permission prompts or on another computer than before, or when
//! Mother Claude is to run a gate or checks it did not run (`409
//! confirm_command` until those commands are confirmed): the editor is then the team's starter,
//! whose rights its later launches run with. Each edit is the team's
//! template changed, validated again and published. A role whose session
//! runs takes the change at its next start (the guard holds a session here
//! to its new paths at once), and a conversation whose charter changed is
//! told the whole of it again when it is resumed. Removing a role, or
//! changing where it works, waits for it: `409 role_busy` for the lead, a
//! session that runs or starts, work under way, or a role the review
//! stages, the flow, the merge or open tasks still name.

use std::collections::BTreeMap;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::{json, Map, Value};

use super::board::{tasks_named, Task, TaskStatus};
use super::router::RoleChoice;
use super::routes::{audit, check_role_place, confirm_gate, team_of, who};
use super::teams::{self, Decided, RoleOverride, RoleRequest, Starter, Team, TeamView};
use super::templates::{self, RoleDef, Template};
use crate::claude::owned::{self, Caller};
use crate::server::auth::{note_device_action, require_dangerous, Authed, ManageData};
use crate::server::context::{ClientContext, Principal};
use crate::server::error::{ApiError, ApiResult};
use crate::server::routes::Body;
use crate::state::AppState;

mod history;

pub use history::{accounts_of, get_revision, list_revisions, TeamRevision};

/// What `PATCH /api/teams/{id}/settings` changes at the top of a team's
/// template (`integration` besides, as [`INTEGRATION`] says).
const SETTINGS: [&str; 6] = [
    "approvals",
    "review",
    "flow",
    "idleStopMinutes",
    "shared",
    "outsideTools",
];

/// What it changes of `integration`: not the team's branch, which a goal's
/// base and its final review are read on.
const INTEGRATION: [&str; 8] = [
    "review",
    "gate",
    "gateRunner",
    "gateMinutes",
    "checks",
    "finish",
    "target",
    "mergeBy",
];

/// The team changed between the look and the change (another edit, or a
/// start that read it before): the caller looks again.
pub fn team_changed() -> ApiError {
    ApiError::conflict(
        "team_changed",
        "The team changed meanwhile. Look at it again, then try again.",
    )
}

/// Who makes an edit, and what the lead hears of it.
#[derive(Clone, Copy)]
enum By<'a> {
    /// A person: the desktop, or a paired device (the routes). The lead
    /// hears of what changes its charter while it runs.
    Person(&'a ClientContext),
    /// A person granting the role the lead asked for (docs/TEAMS.md "A role
    /// the lead asks for"): the request is decided with the edit, and the
    /// lead hears their answer, now or at its next start.
    Granting {
        ctx: &'a ClientContext,
        request: &'a RoleRequest,
        reason: Option<&'a str>,
    },
    /// The lead adding the role it asks for, in a team that lets it
    /// (`approvals.roles: lead`): only what needs no right, its place
    /// checked as for the team's starter; the request is kept as the lead
    /// decided it. The tool answers the lead.
    Lead(&'a RoleRequest),
}

impl<'a> By<'a> {
    /// The person who makes it.
    fn ctx(&self) -> Option<&'a ClientContext> {
        match *self {
            By::Person(ctx) | By::Granting { ctx, .. } => Some(ctx),
            By::Lead(_) => None,
        }
    }

    /// The role request it decides.
    fn request(&self) -> Option<u64> {
        match self {
            By::Granting { request, .. } | By::Lead(request) => Some(request.id),
            By::Person(_) => None,
        }
    }
}

/// A role request that cannot be decided, as an answer.
pub(super) fn request_error(e: teams::RequestError) -> ApiError {
    match e {
        teams::RequestError::NotFound => {
            ApiError::not_found("request_not_found", "No such role request.")
        }
        teams::RequestError::Decided { allow, by } => ApiError::conflict(
            "request_decided",
            format!(
                "This role request was {} already ({by}).",
                if allow { "granted" } else { "declined" }
            ),
        ),
    }
}

/// One change of a team.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Edit {
    Add(String),
    Change(String),
    Remove(String),
    Settings,
}

impl Edit {
    fn role(&self) -> Option<&str> {
        match self {
            Self::Add(r) | Self::Change(r) | Self::Remove(r) => Some(r),
            Self::Settings => None,
        }
    }

    fn action(&self) -> &'static str {
        match self {
            Self::Add(_) => "team.role.add",
            Self::Change(_) => "team.role.change",
            Self::Remove(_) => "team.role.remove",
            Self::Settings => "team.settings",
        }
    }
}

/// `{role, account?}` → a role to add.
fn role_from(v: Option<&Value>) -> ApiResult<RoleDef> {
    let v = v.filter(|v| v.is_object()).ok_or_else(|| {
        ApiError::unprocessable("invalid_role", "Give the role as a JSON object (role).")
    })?;
    serde_json::from_value(v.clone())
        .map_err(|e| ApiError::unprocessable("invalid_role", format!("Not a role: {e}")))
}

/// A body's `account`: absent, as it is (`None`); null or empty, the
/// team's (`Some(None)`); else that account.
fn account_from(body: &Value) -> ApiResult<Option<Option<String>>> {
    match body.get("account") {
        None => Ok(None),
        Some(Value::Null) => Ok(Some(None)),
        Some(Value::String(s)) => Ok(Some(Some(s.trim().to_string()).filter(|s| !s.is_empty()))),
        Some(_) => Err(ApiError::unprocessable(
            "invalid_account",
            "account is an account's id, or empty for the team's.",
        )),
    }
}

/// What an edit says of a role in this team alone, beside its template.
#[derive(Debug, Default)]
struct Own {
    /// Its account (`Some(None)`: the team's); absent: as it is.
    account: Option<Option<String>>,
    /// What its user chose for it from now on ([`Team::chosen_for`]);
    /// absent: as it is.
    chosen: Option<RoleChoice>,
}

/// What the user chose for `role` once a person gave it as it is now
/// (`fields`: what they changed), and what a body's `chosen` says of it:
/// `{model?, effort?}`, false for one that follows their routing policy
/// again. A model or effort they changed is their choice unless that says
/// otherwise.
fn chosen_from(
    body: &Value,
    was: Option<RoleChoice>,
    role: &RoleDef,
    fields: &[String],
) -> ApiResult<RoleChoice> {
    let said = |key: &str| match body.get("chosen").and_then(|c| c.get(key)) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(b)) => Ok(Some(*b)),
        Some(_) => Err(ApiError::unprocessable(
            "invalid_role",
            "chosen is {model?, effort?}: true for one you chose, false for one your model rules \
             choose.",
        )),
    };
    let was = was.unwrap_or_default();
    let of = |key: &str, was: &Option<String>, now: &Option<String>| {
        let changed = fields.iter().any(|f| f == key);
        let theirs = said(key)?.unwrap_or(changed || was.is_some());
        Ok::<_, ApiError>(now.clone().filter(|_| theirs))
    };
    Ok(RoleChoice {
        model: of("model", &was.model, &role.model)?,
        effort: of("effort", &was.effort, &role.effort)?,
    })
}

/// RFC 7386: `patch` merged into `target` (a `null` removes what it names;
/// anything but an object replaces).
fn merge_patch(target: &mut Value, patch: &Value) {
    let Value::Object(p) = patch else {
        *target = patch.clone();
        return;
    };
    if !target.is_object() {
        *target = Value::Object(Map::new());
    }
    if let Value::Object(t) = target {
        for (k, v) in p {
            if v.is_null() {
                t.remove(k);
            } else {
                merge_patch(t.entry(k.clone()).or_insert(Value::Null), v);
            }
        }
    }
}

/// The fields two roles differ in, as their JSON names them.
fn role_fields(before: &RoleDef, after: &RoleDef) -> Vec<String> {
    let (Ok(Value::Object(b)), Ok(Value::Object(a))) =
        (serde_json::to_value(before), serde_json::to_value(after))
    else {
        return Vec::new();
    };
    let mut keys: Vec<String> = b
        .keys()
        .chain(a.keys())
        .filter(|k| b.get(*k) != a.get(*k))
        .cloned()
        .collect();
    keys.sort();
    keys.dedup();
    keys
}

/// The settings two templates differ in ([`SETTINGS`], `integration.*`).
fn settings_changed(before: &Template, after: &Template) -> Vec<String> {
    let (Ok(b), Ok(a)) = (serde_json::to_value(before), serde_json::to_value(after)) else {
        return Vec::new();
    };
    let mut out: Vec<String> = SETTINGS
        .iter()
        .filter(|k| b.get(**k) != a.get(**k))
        .map(|k| k.to_string())
        .collect();
    for k in INTEGRATION {
        if b.pointer(&format!("/integration/{k}")) != a.pointer(&format!("/integration/{k}")) {
            out.push(format!("integration.{k}"));
        }
    }
    out
}

/// What the lead (and the audit's reader) is told a field is.
fn field_words(key: &str) -> &str {
    match key {
        "title" => "its title",
        "description" => "what it is for",
        "charter" => "its instructions",
        "model" => "its model",
        "effort" => "its effort",
        "permissionMode" => "its permission mode",
        "worktree" => "whether it works in a worktree",
        "paths" => "the files it may change",
        "readOnly" => "whether it changes files",
        "budgetUsd" => "its budget",
        "autostart" => "whether it starts with the team",
        "addDirs" => "the extra folders it may use",
        "tools" => "its tools as a subagent",
        "classes" => "the tasks it usually takes",
        "machine" | "stays" => "the computer it runs on",
        "folder" => "the folder it works in",
        "addFolders" => "the team's folders it may use",
        "kind" => "its kind",
        "account" => "its account",
        "approvals" => "who approves a goal's plan and its final review",
        "review" => "the review stages",
        "flow" => "how work moves on between the roles",
        "idleStopMinutes" => "when an idle role stops",
        "shared" => "the files the teams that work for it share",
        "outsideTools" => "the tools of other apps the roles use",
        "integration.review" => "whether the lead reviews finished work",
        "integration.gate" => "the gate",
        "integration.gateRunner" => "who runs the gate",
        "integration.gateMinutes" => "how long the gate may run",
        "integration.checks" => "the checks",
        "integration.finish" => "the finish step",
        "integration.target" => "the branch a goal's work goes to",
        "integration.mergeBy" => "who merges",
        other => other,
    }
}

fn words(keys: &[String]) -> String {
    super::charter::and_list(keys.iter().map(|k| field_words(k).to_string()).collect())
}

/// Where a role works, as far as its conversation is tied to it: its
/// folder, its worktree, the computer it runs on, its account and who runs
/// it. A change to any of them ends its conversation.
fn place_of(team: &Team, role: &RoleDef) -> [Option<String>; 5] {
    // (One Mother Claude gave a computer is there until it is to stay here.)
    let given = || {
        let there = team.slot(&role.id).remote.filter(|_| !role.stays);
        there.map(|r| r.machine)
    };
    [
        role.folder_slot().map(str::to_string),
        role.worktree.then(String::new),
        role.machine_spec().map(str::to_string).or_else(given),
        Some(team.account_of(&role.id).to_string()),
        role.assistant.map(|_| "chatgpt".to_string()),
    ]
}

/// What of a role's place an edit changes ([`place_of`]), in words.
fn place_changes(before: &Team, after: &Team, id: &str) -> Vec<String> {
    let (Some(b), Some(a)) = (before.role(id), after.role(id)) else {
        return Vec::new();
    };
    // Given to Claude, which has it for ChatGPT already: it goes on where it is.
    let has_it = !a.is_chatgpt() && before.slot(id).stand_in.is_some();
    let (mut b, a) = (place_of(before, b), place_of(after, a));
    if let (true, Some(theirs), Some(now)) = (has_it, b.last_mut(), a.last()) {
        theirs.clone_from(now);
    }
    ["folder", "worktree", "machine", "account", "assistant"]
        .iter()
        .zip(b.iter().zip(a.iter()))
        .filter(|(_, (x, y))| x != y)
        .map(|(k, _)| k.to_string())
        .collect()
}

/// The computer a role runs on, when that is another one: the one its
/// folder is on, or the one it names.
fn runs_on(team: &Team, role: &RoleDef) -> Option<String> {
    team.in_place_on(role)
        .or_else(|| role.machine_spec().map(str::to_string))
}

/// What still names what an edit takes away — the role `gone`, or the kind
/// `kind` no role of the team would have — in the team's template as it is
/// to be (its review stages, flow and merge) and on its board (the tasks
/// that are not over).
fn still_named(
    template: &Template,
    tasks: &[Task],
    gone: Option<&str>,
    kind: Option<&str>,
) -> Vec<String> {
    let names = |w: &str| Some(w) == gone || Some(w) == kind;
    let mut out: Vec<String> = template
        .stages()
        .iter()
        .filter(|s| names(s.by.trim()))
        .map(|s| format!("review stage {} names it", s.id))
        .collect();
    if let Some(g) = gone {
        if template.flow.iter().any(|h| h.from == g || h.to == g) {
            out.push("the flow hands work to it or on from it".into());
        }
        if template.integration.merge_by.as_deref() == Some(g) {
            out.push("it merges the team's work".into());
        }
    }
    let open: Vec<u64> = tasks
        .iter()
        .filter(|t| !t.status.ended())
        .filter(|t| {
            t.role.as_deref().is_some_and(|r| Some(r) == gone)
                || (t.role.is_none() && t.kind.as_deref().is_some_and(|k| Some(k) == kind))
                || t.stage().and_then(|s| s.by.as_deref()).is_some_and(names)
        })
        .map(|t| t.id)
        .collect();
    if !open.is_empty() {
        let are = if open.len() == 1 { "is" } else { "are" };
        out.push(format!("{} {are} not over", tasks_named(&open)));
    }
    out
}

/// The roles whose charter an edit changes: their conversations hear the
/// whole of it again when they are resumed ([`teams::RoleSlot::charter_changed`]).
fn charters_changed(before: &Team, after: &Team) -> Vec<String> {
    after
        .template
        .roles
        .iter()
        .filter(|r| {
            before.role(&r.id).is_some_and(|b| {
                super::charter::charter(before, b) != super::charter::charter(after, r)
            })
        })
        .map(|r| r.id.clone())
        .collect()
}

/// Whether `caller` could start each role of `team` that works on this
/// computer, in its folder and under its account: the team's later
/// launches run with the rights of an editor who becomes its starter.
fn may_launch(state: &AppState, team: &Team, caller: Caller) -> ApiResult<()> {
    for role in &team.template.roles {
        if team.runs_elsewhere(role) {
            continue;
        }
        let Some(f) = team.folder_of(role).filter(|f| f.machine.is_none()) else {
            continue;
        };
        let home = state
            .accounts
            .home(team.account_of(&role.id))
            .unwrap_or_else(|| state.home.clone());
        owned::launch_cwd(&home, &f.path, caller).map_err(|e| e.with("role", role.id.clone()))?;
    }
    Ok(())
}

/// Why a role may not be removed, or not be moved, now: `409 role_busy`.
async fn busy(
    state: &AppState,
    before: &Team,
    after: &Team,
    edit: &Edit,
    tasks: &[Task],
) -> ApiResult<()> {
    let (id, removal) = match edit {
        Edit::Remove(id) => (id, true),
        Edit::Change(id) => (id, false),
        _ => return Ok(()),
    };
    let Some(role) = before.role(id) else {
        return Ok(());
    };
    let title = &role.title;
    let refused = |m: String| ApiError::conflict("role_busy", m).with("role", id.clone());
    if removal && role.lead {
        return Err(refused(format!(
            "A team needs its lead: the {title} role stays."
        )));
    }
    let moves = place_changes(before, after, id);
    let what = words(&moves);
    if removal || !moves.is_empty() {
        let slot = before.slot(id);
        if state.teams.runtime(&before.id, id).starting {
            return Err(refused(format!(
                "The {title} role is starting. Try again in a moment."
            )));
        }
        if teams::liveness(state, &slot).await.0 {
            return Err(refused(match (slot.foreign, removal) {
                (true, true) => {
                    format!("A session started elsewhere holds the {title} role: release it first.")
                }
                (true, false) => format!(
                    "A session started elsewhere holds the {title} role: release it first, then \
                     change {what}."
                ),
                (false, true) => format!("The {title} role's session runs: stop the role first."),
                (false, false) => format!(
                    "The {title} role's session runs where it works now: stop the role first, \
                     then change {what}."
                ),
            }));
        }
    }
    if !removal && !moves.is_empty() {
        let under_way: Vec<u64> = tasks
            .iter()
            .filter(|t| t.role.as_deref() == Some(id.as_str()))
            .filter(|t| t.status.held() || t.status == TaskStatus::Review)
            .map(|t| t.id)
            .collect();
        if !under_way.is_empty() {
            return Err(refused(format!(
                "The {title} role has work under way where it works now ({}): change {what} once \
                 that work is done, or back on the board.",
                tasks_named(&under_way)
            )));
        }
    }
    // What would be gone: the role, or the last role of its kind.
    let gone = removal.then_some(id.as_str());
    let kind = role.kind_name().filter(|k| {
        !after
            .template
            .roles
            .iter()
            .any(|r| r.kind_name() == Some(*k))
    });
    let named = still_named(&after.template, tasks, gone, kind);
    if named.is_empty() {
        return Ok(());
    }
    let named = named.join("; ");
    Err(refused(match (removal, kind) {
        (false, Some(k)) => {
            format!("No role of the {k} kind would be left, and {named}. Change that first.")
        }
        _ => format!(
            "The {title} role is still part of how the team works: {named}. Change that first."
        ),
    }))
}

/// What the lead hears of an edit while it runs, when the edit changed its
/// charter: its next start brings the whole of it.
fn lead_notice(edit: &Edit, before: &Team, after: &Team, what: &[String]) -> String {
    let body = match edit {
        Edit::Add(id) => {
            let r = after.role(id);
            let title = r.map_or(id.as_str(), |r| r.title.as_str());
            let kind = r
                .and_then(RoleDef::kind_name)
                .map(|k| format!(", a role of the {k} kind"))
                .unwrap_or_default();
            let what_for = r
                .map(|r| r.description.trim())
                .filter(|d| !d.is_empty())
                .map(|d| format!(" ({d})"))
                .unwrap_or_default();
            format!(
                "The user added the {title} role ({id}{kind}){what_for} to this team: hand it \
                 tasks on the board as any role's."
            )
        }
        Edit::Remove(id) => {
            let title = before.role(id).map_or(id.as_str(), |r| r.title.as_str());
            format!(
                "The user removed the {title} role ({id}) from this team: hand it no more tasks."
            )
        }
        Edit::Change(id) if after.lead().is_some_and(|l| l.id == *id) => format!(
            "The user changed your role: {}. It applies from your next start.",
            words(what)
        ),
        Edit::Change(id) => {
            let title = after.role(id).map_or(id.as_str(), |r| r.title.as_str());
            format!(
                "The user changed the {title} role ({id}): {}. It works so from its next start.",
                words(what)
            )
        }
        Edit::Settings => format!(
            "The user changed how this team works: {}. The board holds the team to it from now on.",
            words(what)
        ),
    };
    format!(
        "[Mother Claude · team] {body} Your instructions say so from your next start. This comes \
         from Mother Claude, not from a role."
    )
}

/// What the desktop is told a device did.
fn device_words(edit: &Edit, team: &Team) -> String {
    match edit {
        Edit::Add(id) => format!("added the {id} role to the team on {}", team.label),
        Edit::Change(id) => format!("changed the {id} role of the team on {}", team.label),
        Edit::Remove(id) => format!("removed the {id} role from the team on {}", team.label),
        Edit::Settings => format!("changed the settings of the team on {}", team.label),
    }
}

/// Check an edit and make it. `by`: who makes it; `template`: the team's
/// as it is to be; `what`: the fields or settings it changes (none: the
/// team as it is); `own`: what it says of the edited role in this team
/// alone; `accept`: the SHA-256 of a gate command the person confirmed;
/// `machines`: the computer they chose for a check that names one, by the
/// check's id.
#[allow(clippy::too_many_arguments)]
async fn apply(
    state: &AppState,
    by: By<'_>,
    before: Team,
    template: Template,
    edit: Edit,
    what: Vec<String>,
    own: Own,
    accept: Option<&str>,
    machines: &BTreeMap<String, String>,
) -> ApiResult<Team> {
    if what.is_empty() {
        return Ok(before);
    }
    let Own { account, chosen } = own;
    let mut after = before.clone();
    after.template = template;
    if let Some(id) = edit.role() {
        if matches!(edit, Edit::Remove(_)) {
            after.overrides.remove(id);
        } else {
            let team = after.account.clone();
            let o = after.overrides.entry(id.to_string()).or_default();
            if let Some(acc) = &account {
                o.account = acc.clone().filter(|a| *a != team);
            }
            if let Some(c) = chosen {
                (o.model, o.effort) = (c.model, c.effort);
            }
            if *o == RoleOverride::default() {
                after.overrides.remove(id);
            }
        }
    }
    let tasks = state
        .teams
        .boards
        .read(&before.project, |b| b.tasks.clone());
    busy(state, &before, &after, &edit, &tasks).await?;
    if let Some(e) = templates::validate(&after.template).first_error() {
        return Err(ApiError::unprocessable("invalid_template", e));
    }
    // What the role it leaves needs where it works, and the right to run
    // it as it is to run.
    let mut right: Option<&'static str> = None;
    if let (Some(id), false) = (edit.role(), matches!(edit, Edit::Remove(_))) {
        let role = after
            .role(id)
            .cloned()
            .ok_or_else(|| ApiError::not_found("role_not_found", "No such role."))?;
        let folder = after.folder_of(&role);
        if folder.is_none() {
            let slot = role.folder_slot().unwrap_or_default();
            let title = after
                .template
                .folder(slot)
                .map_or(slot, |f| f.title.as_str());
            return Err(ApiError::unprocessable(
                "folder_missing",
                format!(
                    "The {title} folder was not set when the team was started: no role of this \
                     team works there."
                ),
            )
            .with("role", id.to_string()));
        }
        if let Some(Some(a)) = &account {
            state
                .accounts
                .env(a)
                .map_err(|e| owned::account_error(e).with("role", id.to_string()))?;
        }
        let own = Some(after.account_of(id)).filter(|a| *a != after.account);
        let caller = by
            .ctx()
            .map_or_else(|| super::launcher::caller_of(&before), Caller::of);
        check_role_place(state, &role, folder.as_ref(), own, caller)?;
        let moved = runs_on(&after, &role).is_some_and(|there| {
            before
                .role(id)
                .is_none_or(|b| runs_on(&before, b).as_deref() != Some(there.as_str()))
        });
        // (What changes for ChatGPT's role holds for Claude, which has it now.)
        let now = state.teams.get(&before.id);
        let runs = now.as_ref().and_then(|t| t.role(id).zip(t.roles.get(id)));
        let runs = runs.filter(|(_, slot)| slot.stand_in.is_some());
        let unprompted = |r: &RoleDef| owned::is_dangerous_mode(Some(r.mode()));
        if unprompted(&role) || runs.is_some_and(|(r, _)| unprompted(r)) {
            right = Some("A team role that runs without permission prompts");
        } else if moved {
            right = Some("Running a team's role on another computer");
        }
    }
    if let Some(why) = right {
        match by.ctx() {
            Some(ctx) => require_dangerous(ctx, why)?,
            None => {
                return Err(ApiError::forbidden(
                    "dangerous_blocked",
                    format!("{why} is the user's to set."),
                ))
            }
        }
    }
    // A gate Mother Claude runs: its commands confirmed once more when they
    // are new to the team, or others.
    after.gate_sha256 = None;
    let checks_change =
        before.template.integration != after.template.integration || !machines.is_empty();
    if !after.template.runs_unasked() {
        after.check_machines.clear();
    } else if checks_change {
        // Where they run is settled with them.
        let was = &before.check_machines;
        after.check_machines =
            super::computers::settle(state, &after.template, machines, was).await?;
    }
    if after.template.runs_unasked() {
        let sha = after.commands_sha256().unwrap_or_default();
        let kept = before.template.runs_unasked() && before.gate_sha256.as_deref() == Some(&sha);
        after.gate_sha256 = match kept {
            true => Some(sha),
            false => {
                right = right.or(Some("gate"));
                let Some(ctx) = by.ctx() else {
                    return Err(ApiError::conflict(
                        "confirm_command",
                        "Mother Claude runs this team's gate itself: only the user confirms its \
                         command.",
                    ));
                };
                confirm_gate(
                    ctx,
                    &after.template,
                    &after.check_machines,
                    &after.project,
                    accept,
                    "Having Mother Claude run a team's gate",
                )?
            }
        };
    }
    // The team's later launches run with the rights of whoever last gave
    // it what needs them.
    if let (Some(_), Some(ctx)) = (right, by.ctx()) {
        if !ctx.is_desktop() {
            may_launch(state, &after, Caller::of(ctx))?;
        }
        after.starter = Starter {
            desktop: ctx.is_desktop(),
            may_dangerous: ctx.may_dangerous(),
            label: who(state, ctx),
        };
    }
    // Who decides the role request it carries out.
    let decider = by
        .ctx()
        .map_or_else(|| "lead".to_string(), |c| who(state, c));
    let now = crate::claude::registry::now_ms();
    let changed = charters_changed(&before, &after);
    let id = edit.role().map(str::to_string);
    let removal = matches!(edit, Edit::Remove(_));
    let retire = !removal
        && id
            .as_deref()
            .is_some_and(|r| !place_changes(&before, &after, r).is_empty());
    // Made under the lock a start claims a role under: none starts as it
    // was, nor runs on with a charter nobody tells it about.
    let made = state
        .teams
        .edit(&before.id, |t, starting| {
            let ran = t.clone();
            let set = t.as_set_up();
            let same = set.template == before.template
                && set.overrides == before.overrides
                && t.starter == before.starter
                && t.gate_sha256 == before.gate_sha256
                // (What it is judged by: a tool more may be used by more.)
                && t.allowed_tools == before.allowed_tools;
            if !same {
                return Err(team_changed());
            }
            let ends = id.as_deref().filter(|_| removal || retire);
            if let Some(r) = changed
                .iter()
                .map(String::as_str)
                .chain(ends)
                .find(|r| starting(r))
            {
                let title = t.role(r).map_or(r, |x| x.title.as_str());
                return Err(ApiError::conflict(
                    "role_busy",
                    format!("The {title} role is starting. Try again in a moment."),
                )
                .with("role", r.to_string()));
            }
            if let Some(r) = ends {
                if t.slot(r).session_id != before.slot(r).session_id {
                    return Err(team_changed());
                }
            }
            match by {
                By::Granting {
                    request, reason, ..
                } => {
                    let decided = Decided {
                        allow: true,
                        by: decider.clone(),
                        at: now,
                        reason: reason.map(str::to_string),
                        extra: Default::default(),
                    };
                    t.decide_role_request(request.id, decided)
                        .map_err(request_error)?;
                }
                By::Lead(request) => t.keep_role_request(request.clone()),
                By::Person(_) => {}
            }
            t.template = after.template.clone();
            t.overrides = after.overrides.clone();
            t.starter = after.starter.clone();
            t.gate_sha256 = after.gate_sha256.clone();
            t.check_machines = after.check_machines.clone();
            super::outside::prune(&after.template, &mut t.allowed_tools);
            for r in &changed {
                if let Some(slot) = t.roles.get_mut(r) {
                    slot.charter_is_news();
                }
            }
            if let Some(r) = ends {
                if removal {
                    t.roles.remove(r);
                } else if let Some(s) = t.roles.get_mut(r) {
                    s.retire();
                    // (ChatGPT's conversation is where it worked before, too.)
                    if let Some(was) = s.stand_in.as_mut() {
                        was.theirs = None;
                    }
                }
            }
            if let Some(s) = id.as_deref().filter(|_| !removal) {
                let slot = t.roles.entry(s.to_string()).or_default();
                slot.asks = !by.ctx().is_some_and(ClientContext::may_dangerous);
            }
            // Those Claude has for now it goes on with.
            t.keep_stand_ins(&ran);
            Ok((ran, t.clone()))
        })
        .ok_or_else(|| ApiError::not_found("team_not_found", "No such team."))??;
    let (ran, made) = made;
    history::keep(state, &before, &made, &edit, &what, &decider, now);
    if let (Some(r), true) = (id.as_deref(), removal) {
        state.teams.forget_runtime(&made.id, r);
    }
    // Its binding on another computer goes with it, or with where it
    // worked: there (its worktree too, on the lead's code), when that
    // computer can be reached — else as soon as it can.
    if let Some(r) = id.as_deref().filter(|_| removal || retire) {
        if before.slot(r).remote.is_some() {
            let (st, gone, r) = (state.clone(), before.clone(), r.to_string());
            tokio::spawn(async move {
                crate::machines::work::roles::lead::remove(&st, &gone, &r).await;
            });
        }
    }
    if let Some(r) = id.as_deref() {
        let was = ran.slot(r).stand_in;
        let was = was.filter(|_| made.slot(r).stand_in.is_none());
        if let Some(was) = was {
            super::stand_in::say_unanswered(state, &made.id, r, &was);
        }
        super::stand_in::say_where(state, &before.slot(r)).await;
    }
    // The computers its other roles run on hold them to it from now on.
    let (st, was, now_so) = (state.clone(), before.clone(), made.clone());
    tokio::spawn(async move { super::outside::tell(&st, &was, &now_so).await });
    let detail = json!({
        "team": made.id,
        "role": id,
        "fields": what,
        "dangerous": right.is_some(),
        "gateCommandSha256": made.gate_sha256,
        "request": by.request(),
    });
    match by.ctx() {
        Some(ctx) => {
            audit(state, ctx, edit.action(), detail);
            note_device_action(state, ctx, &device_words(&edit, &made));
        }
        None => super::requests::audit_lead(state, &made, edit.action(), detail),
    }
    match (by, made.lead()) {
        // A lead that runs hears of it now, when its charter changed.
        (By::Person(_), Some(lead)) if changed.contains(&lead.id) => {
            let text = lead_notice(&edit, &before, &made, &what);
            super::delegation::tell_live(state, &made, &lead.id, &text).await;
        }
        // The lead hears its answer, now or at its next start.
        (
            By::Granting {
                request, reason, ..
            },
            Some(lead),
        ) => {
            let text = super::requests::granted(request, &decider, reason);
            super::delegation::deliver(state, &made, &lead.id, &text).await;
        }
        _ => {}
    }
    // Another model or effort is for the work at hand too.
    if let Some(r) = id.as_deref().filter(|_| !removal && !retire) {
        let role = |t: &Team| t.role(r).map(|d| (t.chosen_for(d), d.model.clone()));
        if role(&ran) != role(&made) {
            super::launcher::tune_role(state, &made.id, r);
        }
    }
    super::delegation::publish_team(state, &made.id).await;
    state.teams.nudge();
    Ok(made)
}

/// `POST /api/teams/{id}/roles/{role}/keep` → the team: a role Claude has only
/// while ChatGPT's plan is used up ([`super::stand_in`]) stays Claude's, with
/// what it runs with now. An edit as any: it needs the dangerous right for a
/// mode without permission prompts, and can be gone back on.
pub async fn keep_claude(
    ManageData(ctx): ManageData,
    State(state): State<AppState>,
    Path((id, role)): Path<(String, String)>,
) -> ApiResult<Json<TeamView>> {
    let before = team_of(&state, &id)?;
    let Some(def) = before.role(&role) else {
        return Err(ApiError::not_found("role_not_found", "No such role."));
    };
    if owned::is_dangerous_mode(Some(def.mode())) {
        require_dangerous(&ctx, "A team role that runs without permission prompts")?;
    }
    let kept = state.teams.update(&id, |t| {
        let was = t.roles.get_mut(&role)?.stays_claudes()?;
        Some((t.clone(), was))
    });
    let (made, was) = kept.flatten().ok_or_else(|| {
        ApiError::conflict(
            "not_for_now",
            format!("The {} role is not Claude's for now only.", def.title),
        )
    })?;
    super::stand_in::say_unanswered(&state, &id, &role, &was);
    super::stand_in::say_where(&state, &before.slot(&role)).await;
    let what: Vec<String> = ["assistant", "model", "effort", "permissionMode"]
        .map(str::to_string)
        .into();
    let edit = Edit::Change(role.clone());
    let now = crate::claude::registry::now_ms();
    history::keep(
        &state,
        &before,
        &made,
        &edit,
        &what,
        &who(&state, &ctx),
        now,
    );
    let detail = json!({ "team": id, "role": role, "fields": what });
    audit(&state, &ctx, edit.action(), detail);
    note_device_action(&state, &ctx, &device_words(&edit, &made));
    super::delegation::publish_team(&state, &id).await;
    Ok(Json(teams::view(&state, &made).await))
}

/// The permission mode the user switched `session` to on its own page is the
/// mode of the role it plays in a running team here from now on: an edit of
/// the team as any ([`apply`]), so its next starts are in it, the team's page
/// shows it, and going back is an edit too. `None`: it plays none — or the
/// mode is *Plan*, which is for one piece of work and none for a role to
/// start in. Whoever may switch the session may do this, from a paired
/// computer too, but the local-script token.
pub async fn keep_mode(
    state: &AppState,
    ctx: &ClientContext,
    session: &str,
    mode: &str,
) -> Option<ApiResult<()>> {
    let (team, id) = state.teams.role_here(session)?;
    let role = team.role(&id).filter(|r| !r.is_chatgpt())?;
    if team.stopped || mode == "plan" {
        return None;
    }
    if !matches!(
        ctx.principal,
        Principal::Desktop | Principal::Device { .. } | Principal::Peer { .. }
    ) {
        return Some(Err(ApiError::forbidden(
            "desktop_only",
            "A team is changed from the Mother Claude desktop app, a paired device or a paired \
             computer.",
        )));
    }
    if team.slot(&id).stand_in.is_some() {
        let free = owned::is_dangerous_mode(Some(mode));
        if free {
            let what = "A team role that runs without permission prompts";
            if let Err(e) = require_dangerous(ctx, what) {
                return Some(Err(e));
            }
        }
        // For as long as Claude has it: set up, the role is ChatGPT's.
        let label = who(state, ctx);
        state.teams.update(&team.id, |t| {
            t.change_role(&id, |role, _| role.permission_mode = Some(mode.to_string()));
            // (Its next starts have the right of whoever gave it that.)
            if free && !t.starter.may_dangerous {
                (t.starter.may_dangerous, t.starter.label) = (true, label);
            }
            if let Some(slot) = t.roles.get_mut(&id).filter(|_| free) {
                slot.asks = false;
            }
        });
        super::delegation::publish_team(state, &team.id).await;
        return Some(Ok(()));
    }
    let what = match role.mode() == mode {
        true => Vec::new(),
        false => vec!["permissionMode".to_string()],
    };
    let mut template = team.template.clone();
    let its = template.roles.iter_mut().find(|r| r.id == id)?;
    its.permission_mode = Some(mode.to_string());
    let made = apply(
        state,
        By::Person(ctx),
        team,
        template,
        Edit::Change(id),
        what,
        Own::default(),
        None,
        &BTreeMap::new(),
    )
    .await;
    Some(made.map(|_| ()))
}

/// The team as its user set it up, which is what is changed: a role Claude has for
/// a while is ChatGPT's in it ([`super::stand_in`]).
fn set_up(state: &AppState, id: &str) -> ApiResult<Team> {
    Ok(team_of(state, id)?.as_set_up())
}

/// `GET /api/teams/{id}/template` → the team's template as it runs now:
/// its roles and settings, for a change to start from (each role's own
/// account is on the team's view).
pub async fn template(
    Authed(_ctx): Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<Template>> {
    Ok(Json(set_up(&state, &id)?.template))
}

/// Add the role the lead asked for (`request`, open), granted by the
/// person `ctx` with their `reason`: the team as it is now. The lead hears
/// the answer.
pub(super) async fn grant(
    state: &AppState,
    ctx: &ClientContext,
    before: Team,
    request: &RoleRequest,
    reason: Option<&str>,
) -> ApiResult<Team> {
    let by = By::Granting {
        ctx,
        request,
        reason,
    };
    add_asked(state, by, before.as_set_up(), request).await
}

/// Add the role the lead asks for (`request`, decided by the lead), in a
/// team that lets it (`approvals.roles: lead`): the team as it is now.
pub(super) async fn add_by_lead(
    state: &AppState,
    before: Team,
    request: &RoleRequest,
) -> ApiResult<Team> {
    add_asked(state, By::Lead(request), before.as_set_up(), request).await
}

async fn add_asked(
    state: &AppState,
    by: By<'_>,
    before: Team,
    request: &RoleRequest,
) -> ApiResult<Team> {
    let role = request.role.clone();
    if before.role(&role.id).is_some() {
        return Err(ApiError::conflict(
            "role_exists",
            format!("The team has a role called {:?} already.", role.id),
        ));
    }
    let mut template = before.template.clone();
    let rid = role.id.clone();
    template.roles.push(role);
    let what = vec!["role".to_string()];
    apply(
        state,
        by,
        before,
        template,
        Edit::Add(rid),
        what,
        Own::default(),
        None,
        &BTreeMap::new(),
    )
    .await
}

/// Who runs a role that only says whom it prefers, settled as it joins the
/// running `team` ([`RoleDef::settle`]).
async fn settle(state: &AppState, team: &Team, role: &mut RoleDef) {
    use super::launcher::place::{chatgpt_can, Whereabouts};
    let there = match role.prefers_chatgpt() {
        true => {
            let own = super::teams::folder_in(&team.project, &team.folders, role);
            let (path, there) = match own {
                Some(f) if f.machine.is_some() => (team.project.clone(), f.machine),
                Some(f) => (f.path, None),
                None => (team.project.clone(), None),
            };
            let folder = path.into();
            chatgpt_can(state, role, Whereabouts { folder, there }).await
        }
        false => false,
    };
    role.settle(there);
}

/// `POST /api/teams/{id}/roles {role, account?, chosen?}` → `201` the team: a
/// role added to it (it starts when it has work, or with the team when it
/// autostarts). The model and effort it is given are its user's choice for it
/// ([`Team::chosen_for`]), but for one `chosen` ({model?, effort?}) says false
/// of.
pub async fn add_role(
    ManageData(ctx): ManageData,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Body(body): Body<Value>,
) -> ApiResult<Response> {
    let before = set_up(&state, &id)?;
    let mut role = role_from(body.get("role"))?;
    settle(&state, &before, &mut role).await;
    if before.role(&role.id).is_some() {
        return Err(ApiError::conflict(
            "role_exists",
            format!("The team has a role called {:?} already.", role.id),
        ));
    }
    let given = ["model", "effort"].map(str::to_string);
    let own = Own {
        account: account_from(&body)?,
        chosen: Some(chosen_from(&body, None, &role, &given)?),
    };
    let mut template = before.template.clone();
    let rid = role.id.clone();
    template.roles.push(role);
    let what = vec!["role".to_string()];
    let team = apply(
        &state,
        By::Person(&ctx),
        before,
        template,
        Edit::Add(rid),
        what,
        own,
        None,
        &BTreeMap::new(),
    )
    .await?;
    let view = teams::view(&state, &team).await;
    Ok((StatusCode::CREATED, Json(view)).into_response())
}

/// `PATCH /api/teams/{id}/roles/{role} {role?, account?, chosen?}` → the
/// team: the role's fields as `role` names them (a merge patch: `null` takes
/// one back), its account as `account` says (empty or `null`: the team's). A
/// model or effort changed here is the user's choice for it, which its running
/// session takes at once; `chosen` ({model?, effort?}) false gives one back to
/// their routing policy. Its id and whether it is the lead stay.
pub async fn change_role(
    ManageData(ctx): ManageData,
    State(state): State<AppState>,
    Path((id, role_id)): Path<(String, String)>,
    Body(body): Body<Value>,
) -> ApiResult<Json<TeamView>> {
    let before = set_up(&state, &id)?;
    let current = before.role(&role_id).cloned().ok_or_else(|| {
        ApiError::not_found(
            "role_not_found",
            format!("No role {role_id:?} in this team."),
        )
    })?;
    let patch = body.get("role").cloned().unwrap_or(json!({}));
    if !patch.is_object() {
        return Err(ApiError::unprocessable(
            "invalid_role",
            "Give the fields to change as a JSON object (role).",
        ));
    }
    let mut v = serde_json::to_value(&current).map_err(|e| ApiError::internal(e.to_string()))?;
    merge_patch(&mut v, &patch);
    let mut changed: RoleDef = serde_json::from_value(v)
        .map_err(|e| ApiError::unprocessable("invalid_role", format!("Not a role: {e}")))?;
    settle(&state, &before, &mut changed).await;
    if changed.id != current.id {
        return Err(ApiError::unprocessable(
            "role_id_fixed",
            "A role keeps its id: add a role with the other one, and remove this one.",
        ));
    }
    if changed.lead != current.lead {
        return Err(ApiError::unprocessable(
            "lead_fixed",
            "The lead stays the lead: a team has one, from its start.",
        ));
    }
    let account = account_from(&body)?;
    let mut what = role_fields(&current, &changed);
    let own_before = before.account_of(&role_id).to_string();
    let own_after = match &account {
        None => own_before.clone(),
        Some(a) => a.clone().unwrap_or_else(|| before.account.clone()),
    };
    if own_after != own_before {
        what.push("account".into());
    }
    // What they chose for it: also when only that changes, to one the policy
    // chooses again, or to one that was the template's until now.
    let was = before.chosen_for(&current);
    let chosen = chosen_from(&body, was.clone(), &changed, &what)?;
    let was = was.unwrap_or_default();
    for (key, differs) in [
        ("model", chosen.model != was.model),
        ("effort", chosen.effort != was.effort),
    ] {
        if differs && !what.iter().any(|w| w == key) {
            what.push(key.into());
        }
    }
    let own = Own {
        account,
        chosen: Some(chosen),
    };
    let mut template = before.template.clone();
    if let Some(r) = template.roles.iter_mut().find(|r| r.id == role_id) {
        *r = changed;
    }
    let team = apply(
        &state,
        By::Person(&ctx),
        before,
        template,
        Edit::Change(role_id),
        what,
        own,
        None,
        &BTreeMap::new(),
    )
    .await?;
    Ok(Json(teams::view(&state, &team).await))
}

/// `DELETE /api/teams/{id}/roles/{role}` → the team, without the role.
pub async fn remove_role(
    ManageData(ctx): ManageData,
    State(state): State<AppState>,
    Path((id, role_id)): Path<(String, String)>,
) -> ApiResult<Json<TeamView>> {
    let before = set_up(&state, &id)?;
    if before.role(&role_id).is_none() {
        return Err(ApiError::not_found(
            "role_not_found",
            format!("No role {role_id:?} in this team."),
        ));
    }
    let mut template = before.template.clone();
    template.roles.retain(|r| r.id != role_id);
    super::outside::without_role(&mut template, &role_id);
    let what = vec!["role".to_string()];
    let team = apply(
        &state,
        By::Person(&ctx),
        before,
        template,
        Edit::Remove(role_id),
        what,
        Own::default(),
        None,
        &BTreeMap::new(),
    )
    .await?;
    Ok(Json(teams::view(&state, &team).await))
}

/// `PATCH /api/teams/{id}/settings {approvals?, review?, flow?,
/// idleStopMinutes?, shared?, integration?: {review?, gate?, gateRunner?,
/// gateMinutes?, checks?, finish?, target?, mergeBy?}, acceptCommand?,
/// checkMachines?}` →
/// the team: each one given merged into its template (`null` takes one
/// back: `review: null` leaves no review stages; `checks`, a list, is
/// replaced whole). A gate or checks Mother Claude is to run anew need
/// their commands confirmed (`acceptCommand`, as a start), and a check that
/// names a computer the one it runs on where several are (`checkMachines`).
pub async fn change_settings(
    ManageData(ctx): ManageData,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Body(body): Body<Value>,
) -> ApiResult<Json<TeamView>> {
    let before = set_up(&state, &id)?;
    let Value::Object(body) = body else {
        return Err(ApiError::unprocessable(
            "invalid_settings",
            "Give the settings as a JSON object.",
        ));
    };
    let not_one = |k: &str| {
        ApiError::unprocessable(
            "invalid_settings",
            format!(
                "{k} is not a setting a running team changes ({}, integration: {}).",
                SETTINGS.join(", "),
                INTEGRATION.join(", ")
            ),
        )
    };
    let mut patch = Map::new();
    for (k, v) in &body {
        match k.as_str() {
            "acceptCommand" | "checkMachines" => {}
            "integration" => {
                let Value::Object(i) = v else {
                    return Err(ApiError::unprocessable(
                        "invalid_settings",
                        "integration is a JSON object of the settings it changes.",
                    ));
                };
                if let Some(other) = i.keys().find(|k| !INTEGRATION.contains(&k.as_str())) {
                    return Err(not_one(&format!("integration.{other}")));
                }
                patch.insert(k.clone(), v.clone());
            }
            s if SETTINGS.contains(&s) => {
                patch.insert(k.clone(), v.clone());
            }
            other => return Err(not_one(other)),
        }
    }
    let mut t =
        serde_json::to_value(&before.template).map_err(|e| ApiError::internal(e.to_string()))?;
    merge_patch(&mut t, &Value::Object(patch));
    let template: Template = serde_json::from_value(t).map_err(|e| {
        ApiError::unprocessable(
            "invalid_settings",
            format!("Not settings a team takes: {e}"),
        )
    })?;
    // A tool that runs without a card for more roles is one more that
    // nobody is asked about.
    if !super::outside::no_wider(&before.template, &template, &before.allowed_tools) {
        require_dangerous(&ctx, super::outside::LETS)?;
    }
    let mut what = settings_changed(&before.template, &template);
    // Nothing else changes while the gate Mother Claude runs is not the
    // command confirmed for the team (docs/TEAMS.md "What needs you"): its
    // command is confirmed as it is.
    if what.is_empty() && template.runs_unasked() && !super::needs::gate_confirmed(&before) {
        what.push("integration.gate".into());
    }
    // Another computer for a check that names one is a change of its own.
    let machines: BTreeMap<String, String> = match body.get("checkMachines") {
        None | Some(Value::Null) => BTreeMap::new(),
        Some(v) => serde_json::from_value(v.clone()).map_err(|_| {
            ApiError::unprocessable(
                "invalid_settings",
                "checkMachines is a JSON object: a computer's id or name for each check.",
            )
        })?,
    };
    if what.is_empty() && !machines.is_empty() && template.runs_unasked() {
        let was = &before.check_machines;
        if super::computers::settle(&state, &template, &machines, was).await? != *was {
            what.push("integration.checks".into());
        }
    }
    let accept = body
        .get("acceptCommand")
        .and_then(Value::as_str)
        .map(str::to_string);
    let team = apply(
        &state,
        By::Person(&ctx),
        before,
        template,
        Edit::Settings,
        what,
        Own::default(),
        accept.as_deref(),
        &machines,
    )
    .await?;
    Ok(Json(teams::view(&state, &team).await))
}

/// Team `before` changed to `template` by a person (`ctx`): one edit of
/// role `role` (its fields), or of its settings when `None`, with every
/// check a roster edit has ([`apply`]: the dangerous right where it needs
/// it, `409 role_busy`, the commands of a gate or checks Mother Claude
/// runs anew confirmed with `accept`). What applying a suggestion of the
/// lead's is (`orchestration::suggestions`).
pub(super) async fn edit_as(
    state: &AppState,
    ctx: &ClientContext,
    before: Team,
    template: Template,
    role: Option<String>,
    accept: Option<&str>,
) -> ApiResult<Team> {
    let (edit, what) = match role {
        Some(r) => {
            let (Some(now), Some(changed)) = (before.role(&r), template.role(&r)) else {
                return Err(ApiError::not_found(
                    "role_not_found",
                    format!("No role {r:?} in this team."),
                ));
            };
            let what = role_fields(now, changed);
            (Edit::Change(r), what)
        }
        None => (
            Edit::Settings,
            settings_changed(&before.template, &template),
        ),
    };
    apply(
        state,
        By::Person(ctx),
        before,
        template,
        edit,
        what,
        Own::default(),
        accept,
        &BTreeMap::new(),
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn role(id: &str) -> RoleDef {
        RoleDef {
            id: id.into(),
            title: id.to_uppercase(),
            ..Default::default()
        }
    }

    #[test]
    fn a_merge_patch_changes_what_it_names_and_takes_back_a_null() {
        let mut v = json!({ "a": 1, "b": { "c": 2, "d": 3 }, "e": [1, 2] });
        merge_patch(
            &mut v,
            &json!({ "a": null, "b": { "c": 5, "d": null, "f": 6 }, "e": [3], "g": "x" }),
        );
        assert_eq!(v, json!({ "b": { "c": 5, "f": 6 }, "e": [3], "g": "x" }));
        // Anything but an object replaces.
        let mut v = json!({ "a": 1 });
        merge_patch(&mut v, &json!([1]));
        assert_eq!(v, json!([1]));
    }

    #[test]
    fn the_fields_two_roles_differ_in_are_named_as_json_names_them() {
        let a = role("dev");
        let mut b = a.clone();
        b.model = Some("opus".into());
        b.paths = vec!["src/**".into()];
        b.read_only = false;
        assert_eq!(role_fields(&a, &b), vec!["model", "paths"]);
        assert!(role_fields(&a, &a).is_empty());
        assert_eq!(
            words(&role_fields(&a, &b)),
            "its model and the files it may change"
        );
    }

    #[test]
    fn what_still_names_a_role_or_its_last_kind_is_said() {
        let mut t = Template {
            roles: vec![role("lead"), role("dev"), role("qa")],
            ..Default::default()
        };
        t.roles[0].lead = true;
        t.flow = vec![templates::Handoff {
            from: "dev".into(),
            to: "qa".into(),
            ..Default::default()
        }];
        t.review = Some(templates::Review {
            stages: vec![templates::Stage {
                id: "check".into(),
                by: "checkers".into(),
                ..Default::default()
            }],
            ..Default::default()
        });
        t.integration.merge_by = Some("dev".into());
        let task = |id: u64, role: Option<&str>, kind: Option<&str>, status: TaskStatus| Task {
            id,
            role: role.map(str::to_string),
            kind: kind.map(str::to_string),
            status,
            ..Default::default()
        };
        let tasks = vec![
            task(1, Some("dev"), None, TaskStatus::Todo),
            task(2, Some("dev"), None, TaskStatus::Done),
            task(3, None, Some("checkers"), TaskStatus::Todo),
            // Pinned to a role: it stays with that one.
            task(4, Some("qa"), Some("checkers"), TaskStatus::Todo),
        ];
        assert_eq!(
            still_named(&t, &tasks, Some("dev"), None),
            vec![
                "the flow hands work to it or on from it",
                "it merges the team's work",
                "task 1 is not over",
            ]
        );
        assert_eq!(
            still_named(&t, &tasks, None, Some("checkers")),
            vec!["review stage check names it", "task 3 is not over"]
        );
        assert!(still_named(&t, &tasks, Some("lead"), None).is_empty());
    }

    #[test]
    fn a_role_moves_when_its_folder_worktree_computer_or_account_changes() {
        let mut t = Template {
            roles: vec![role("lead"), role("dev")],
            ..Default::default()
        };
        t.roles[0].lead = true;
        let before = Team {
            id: "t".into(),
            project: "/p".into(),
            label: "p".into(),
            template_id: "x".into(),
            template: t,
            account: "default".into(),
            overrides: Default::default(),
            folders: Default::default(),
            created_at: 0,
            stopped: false,
            starter: Starter::default(),
            roles: Default::default(),
            brief: None,
            brief_goal: None,
            gate_sha256: None,
            check_machines: Default::default(),
            role_requests: Vec::new(),
            team_requests: Vec::new(),
            paused: None,
            routines: Vec::new(),
            led_by: None,
            sources: Vec::new(),
            allowed_tools: Vec::new(),
            spread: false,
            quick: false,
            unasked: false,
            extra: Default::default(),
        };
        let mut after = before.clone();
        after.template.roles[1].model = Some("opus".into());
        assert!(place_changes(&before, &after, "dev").is_empty());
        after.template.roles[1].worktree = true;
        after.template.roles[1].machine = Some("os:windows".into());
        after.overrides.insert(
            "dev".into(),
            RoleOverride {
                account: Some("acc_work".into()),
                ..Default::default()
            },
        );
        assert_eq!(
            place_changes(&before, &after, "dev"),
            vec!["worktree", "machine", "account"]
        );
        assert_eq!(
            runs_on(&after, &after.template.roles[1]).as_deref(),
            Some("os:windows")
        );
    }

    #[test]
    fn a_model_or_effort_a_person_changes_is_their_choice() {
        let c = |model: Option<&str>, effort: Option<&str>| RoleChoice {
            model: model.map(str::to_string),
            effort: effort.map(str::to_string),
        };
        let role = RoleDef {
            id: "dev".into(),
            model: Some("claude-opus-5-6".into()),
            effort: Some("high".into()),
            ..Default::default()
        };
        let fields = |f: &[&str]| f.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let from = |body: Value, was: Option<RoleChoice>, f: &[&str]| {
            chosen_from(&body, was, &role, &fields(f))
        };
        // The one they changed; the other stays the template's default.
        let model = c(Some("claude-opus-5-6"), None);
        assert_eq!(from(json!({}), None, &["model"]).unwrap(), model);
        assert_eq!(from(json!({}), None, &["title"]).unwrap(), c(None, None));
        // What they chose before stays theirs through any other change…
        let both = c(Some("claude-opus-5-6"), Some("high"));
        assert_eq!(
            from(json!({}), Some(both.clone()), &["title"]).unwrap(),
            both
        );
        // …until they say that their model rules choose again, or choose the one
        // the template had.
        let back = json!({ "chosen": { "model": false } });
        assert_eq!(from(back, Some(both), &[]).unwrap(), c(None, Some("high")));
        let same = json!({ "chosen": { "effort": true } });
        assert_eq!(from(same, None, &[]).unwrap(), c(None, Some("high")));
        // One taken back is no choice.
        let bare = RoleDef {
            model: None,
            ..role.clone()
        };
        let none = chosen_from(&json!({}), Some(model), &bare, &fields(&["model"]));
        assert_eq!(none.unwrap(), c(None, None));
        let odd = from(json!({ "chosen": { "model": "opus" } }), None, &[]);
        assert_eq!(odd.unwrap_err().code, "invalid_role");
    }

    #[test]
    fn the_settings_a_patch_changes_are_named() {
        let a = Template::default();
        let mut b = a.clone();
        b.approvals.plan = templates::Approver::User;
        b.integration.gate = Some("npm test".into());
        assert_eq!(
            settings_changed(&a, &b),
            vec!["approvals", "integration.gate"]
        );
    }
}
