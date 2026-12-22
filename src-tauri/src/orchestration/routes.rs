//! The Teams page's HTTP routes (`/api/team-templates*`, `/api/teams*`).
//!
//! Who may do what: anyone authenticated reads, starts, pauses and stops
//! teams and roles, works the board (creating, assigning, reprioritising and
//! cancelling tasks, setting and closing goals — a phone can follow and
//! steer a team) and reads and writes in the team's thread; writing
//! templates, changing a running team's roles and settings
//! (`super::roster`) and answering a role its lead asked for
//! (`super::requests`) are the desktop's or a paired device's (`ManageData`,
//! never the local-script token); starting a team with a role that runs
//! without permission prompts needs the dangerous right, and so do giving
//! a role to a session that runs without them, giving such a role to a
//! session Mother Claude runs, writing to such a role, and an edit that
//! makes one, gives a role another computer or has Mother Claude run a
//! gate anew. Every change is audited
//! (`team.*`; a message by its SHA-256, never its text) and a device's is
//! told to the desktop.

use std::collections::BTreeMap;

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use super::board::{
    Actor, AnswerDraft, BoardError, Decision, Goal, GoalChangeKind, GoalDraft, GoalPatch,
    GoalStatus, TaskDraft, TaskPatch,
};
use super::teams::{self, RoleOverride, Starter, Team, TeamFolder};
use super::templates::{self, Check, Template, TemplateError, GATE_CHECK};
use crate::claude::owned::{self, Caller, EFFORT_LEVELS, PERMISSION_MODES};
use crate::server::auth::{note_device_action, require_dangerous, Authed, ManageData};
use crate::server::context::ClientContext;
use crate::server::devices::audit::AuditEntry;
use crate::server::error::{ApiError, ApiResult};
use crate::server::routes::Body;
use crate::state::AppState;

/// Templates carry charters: larger bodies than the default limit.
pub const TEMPLATE_BODY_MAX: usize = 1024 * 1024;

/// The teams' routes, merged into the protected `/api` router (every one
/// passes `auth::require_api_principal`, then its own guard).
pub fn router() -> axum::Router<AppState> {
    use axum::extract::DefaultBodyLimit;
    use axum::routing::{get, post};
    axum::Router::new()
        .route(
            "/team-templates",
            get(list_templates)
                .post(create_template)
                .layer(DefaultBodyLimit::max(TEMPLATE_BODY_MAX)),
        )
        .route(
            "/team-templates/validate",
            post(validate_template).layer(DefaultBodyLimit::max(TEMPLATE_BODY_MAX)),
        )
        .route(
            "/team-templates/{id}",
            axum::routing::put(put_template)
                .delete(delete_template)
                .layer(DefaultBodyLimit::max(TEMPLATE_BODY_MAX)),
        )
        .route("/team-templates/{id}/duplicate", post(duplicate_template))
        .route("/team-templates/{id}/revisions", get(list_revisions))
        .route("/team-templates/{id}/revisions/{n}", get(get_revision))
        .route(
            "/team-templates/{id}/revisions/{n}/restore",
            post(restore_revision),
        )
        .route("/team-template-proposals", get(super::proposals::list))
        .route(
            "/team-template-proposals/{id}",
            axum::routing::delete(super::proposals::dismiss),
        )
        .route(
            "/teams",
            get(list_teams)
                .post(start_team)
                .layer(DefaultBodyLimit::max(TEMPLATE_BODY_MAX)),
        )
        .route("/teams/events", get(observed))
        .route("/teams/needs", get(super::needs::list))
        .route("/teams/projects", post(super::projects::create))
        .route("/teams/{id}", get(get_team).delete(delete_team))
        .route("/teams/{id}/stop", post(stop_team))
        .route("/teams/{id}/resume", post(resume_team))
        .route("/teams/{id}/pause", post(pause_team))
        .route("/teams/{id}/unpause", post(unpause_team))
        .route(
            "/teams/{id}/roles",
            post(super::roster::add_role).layer(DefaultBodyLimit::max(TEMPLATE_BODY_MAX)),
        )
        .route(
            "/teams/{id}/roles/{role}",
            axum::routing::patch(super::roster::change_role)
                .delete(super::roster::remove_role)
                .layer(DefaultBodyLimit::max(TEMPLATE_BODY_MAX)),
        )
        .route(
            "/teams/{id}/settings",
            axum::routing::patch(super::roster::change_settings)
                .layer(DefaultBodyLimit::max(TEMPLATE_BODY_MAX)),
        )
        .route("/teams/{id}/template", get(super::roster::template))
        .route("/teams/{id}/revisions", get(super::roster::list_revisions))
        .route(
            "/teams/{id}/revisions/{n}",
            get(super::roster::get_revision),
        )
        .route("/teams/{id}/role-requests", get(super::requests::list))
        .route(
            "/teams/{id}/role-requests/{request}",
            post(super::requests::decide),
        )
        .route("/teams/{id}/roles/{role}/start", post(start_role))
        .route("/teams/{id}/roles/{role}/stop", post(stop_role))
        .route(
            "/teams/{id}/roles/{role}/take",
            post(take_role).delete(release_role),
        )
        .route(
            "/teams/{id}/tasks",
            get(list_tasks)
                .post(create_task)
                .layer(DefaultBodyLimit::max(TEMPLATE_BODY_MAX)),
        )
        .route(
            "/teams/{id}/tasks/{task}",
            get(get_task)
                .patch(patch_task)
                .layer(DefaultBodyLimit::max(TEMPLATE_BODY_MAX)),
        )
        .route("/teams/{id}/tasks/{task}/diff", get(task_diff))
        .route(
            "/teams/{id}/tasks/{task}/deliverables/{n}",
            get(task_deliverable),
        )
        .route(
            "/teams/{id}/tasks/{task}/gate",
            get(get_gate).post(run_gate).delete(cancel_gate),
        )
        .route(
            "/teams/{id}/tasks/{task}/review",
            post(review_task).layer(DefaultBodyLimit::max(TEMPLATE_BODY_MAX)),
        )
        .route(
            "/teams/{id}/goals",
            get(list_goals)
                .post(create_goal)
                .layer(DefaultBodyLimit::max(TEMPLATE_BODY_MAX)),
        )
        .route(
            "/teams/{id}/goals/{goal}",
            get(get_goal)
                .patch(patch_goal)
                .layer(DefaultBodyLimit::max(TEMPLATE_BODY_MAX)),
        )
        .route("/teams/{id}/goals/{goal}/send-back", post(send_back_goal))
        .route(
            "/teams/{id}/goals/{goal}/suggestions/{s}/apply",
            post(super::suggestions::apply),
        )
        .route(
            "/teams/{id}/goals/{goal}/suggestions/{s}/dismiss",
            post(super::suggestions::dismiss),
        )
        .route(
            "/teams/{id}/goals/{goal}/questions/{q}",
            post(answer_question),
        )
        .route("/teams/{id}/goals/{goal}/review", post(review_goal))
        .route(
            "/teams/{id}/goals/{goal}/gate",
            get(get_goal_gate).delete(cancel_goal_gate),
        )
        .route("/teams/{id}/goals/{goal}/diff", get(goal_diff))
        .route(
            "/teams/{id}/goals/{goal}/retrospective",
            get(super::retro::retrospective),
        )
        .route("/teams/{id}/decisions", get(list_decisions))
        .route(
            "/teams/{id}/routines",
            get(super::routines::list)
                .post(super::routines::create)
                .layer(DefaultBodyLimit::max(TEMPLATE_BODY_MAX)),
        )
        .route(
            "/teams/{id}/routines/preview",
            post(super::routines::preview),
        )
        .route(
            "/teams/{id}/routines/{routine}",
            axum::routing::patch(super::routines::update)
                .delete(super::routines::remove)
                .layer(DefaultBodyLimit::max(TEMPLATE_BODY_MAX)),
        )
        .route(
            "/teams/{id}/routines/{routine}/run",
            post(super::routines::run_now),
        )
        .route(
            "/teams/{id}/routines/{routine}/history",
            get(super::routines::history),
        )
        .route(
            "/teams/{id}/messages",
            get(list_messages).post(post_message),
        )
        .route("/teams/{id}/activity", get(super::activity::activity))
        .route("/teams/{id}/costs", get(super::activity::costs))
}

fn now_ms() -> i64 {
    crate::claude::registry::now_ms()
}

fn template_error(e: TemplateError) -> ApiError {
    match &e {
        TemplateError::NotFound(_) | TemplateError::NoRevision(..) => {
            ApiError::not_found(e.code(), e.to_string())
        }
        TemplateError::Exists(_) | TemplateError::Builtin(_) => {
            ApiError::conflict(e.code(), e.to_string())
        }
        TemplateError::Invalid(_) => ApiError::unprocessable(e.code(), e.to_string()),
        TemplateError::Io(_) => ApiError::internal(e.to_string()),
    }
}

pub(super) fn board_error(e: BoardError) -> ApiError {
    match &e {
        BoardError::NotFound(_) => ApiError::not_found("task_not_found", e.to_string()),
        BoardError::Denied(_) => ApiError::forbidden("denied", e.to_string()),
        BoardError::Invalid(_) => ApiError::unprocessable("invalid_task", e.to_string()),
        BoardError::Conflict(_) => ApiError::conflict("task_conflict", e.to_string()),
        BoardError::NoGoal(_) => ApiError::not_found("goal_not_found", e.to_string()),
        BoardError::NoQuestion(..) => ApiError::not_found("question_not_found", e.to_string()),
        BoardError::NoSuggestion(..) => ApiError::not_found("suggestion_not_found", e.to_string()),
        BoardError::Moved(_) | BoardError::PlanChanged(_) => {
            ApiError::conflict(e.code(), e.to_string())
        }
    }
}

/// [`board_error`] for the goal routes.
fn goal_error(e: BoardError) -> ApiError {
    match &e {
        BoardError::Invalid(_) => ApiError::unprocessable("invalid_goal", e.to_string()),
        BoardError::Conflict(_) => ApiError::conflict("goal_conflict", e.to_string()),
        _ => board_error(e),
    }
}

/// How the history and the audit name the caller.
pub(super) fn who(state: &AppState, ctx: &ClientContext) -> String {
    if let Some(id) = ctx.device_id() {
        return state
            .devices
            .get(id)
            .map(|d| d.name)
            .unwrap_or_else(|| "a paired device".into());
    }
    if ctx.is_desktop() {
        "desktop".into()
    } else {
        ctx.principal.label().to_string()
    }
}

pub(super) fn audit(state: &AppState, ctx: &ClientContext, action: &str, detail: Value) {
    state.devices.audit.record(AuditEntry {
        detail: Some(detail),
        ..AuditEntry::from_ctx(ctx, action)
    });
}

pub(super) fn team_of(state: &AppState, id: &str) -> ApiResult<Team> {
    if !teams::is_team_id(id) {
        return Err(ApiError::not_found("team_not_found", "No such team."));
    }
    state
        .teams
        .get(id)
        .ok_or_else(|| ApiError::not_found("team_not_found", "No such team."))
}

fn template_from(body: Value) -> ApiResult<Template> {
    let mut v = body.get("template").cloned().unwrap_or(body);
    let Some(o) = v.as_object_mut() else {
        return Err(ApiError::unprocessable(
            "invalid_template",
            "A template is a JSON object.",
        ));
    };
    // The list's own fields, which an editor may send back with what it
    // read: never kept with the template (a stale count would make a save
    // that changes nothing look changed).
    for listed in ["builtin", "report", "revisions"] {
        o.remove(listed);
    }
    serde_json::from_value(v)
        .map_err(|e| ApiError::unprocessable("invalid_template", format!("Not a template: {e}")))
}

// ─────────────────────────────── templates ───────────────────────────────

/// What a template's roles name of the paired computers: a warning for each
/// computer no pairing matches (a start refuses them).
fn machine_warnings(state: &AppState, t: &Template) -> Vec<templates::Issue> {
    templates::machine_warnings(t, &|spec| {
        crate::machines::work::roles::spec_warning(state, spec)
    })
}

/// `GET /api/team-templates` → `{templates: [{…template, builtin, report}]}`.
pub async fn list_templates(Authed(_ctx): Authed, State(state): State<AppState>) -> Json<Value> {
    let mut all = state.teams.templates.all();
    for e in &mut all {
        let extra = machine_warnings(&state, &e.template);
        e.report.warnings.extend(extra);
    }
    Json(json!({ "templates": all }))
}

/// `POST /api/team-templates/validate` (a template) → `{ok, errors,
/// warnings}`: what saving it would say, without saving.
pub async fn validate_template(
    Authed(_ctx): Authed,
    State(state): State<AppState>,
    Body(body): Body<Value>,
) -> Json<Value> {
    match template_from(body) {
        Ok(t) => {
            let mut r = templates::validate(&t);
            r.warnings.extend(machine_warnings(&state, &t));
            Json(json!({ "ok": r.ok(), "errors": r.errors, "warnings": r.warnings }))
        }
        Err(e) => Json(json!({
            "ok": false,
            "errors": [{ "path": "", "message": e.message }],
            "warnings": [],
        })),
    }
}

/// `POST /api/team-templates` (a template, or `{template, proposal}`) →
/// `201` the template. A proposal it names (`proposal`: the import sheet
/// read the template from it) goes once the template is saved.
pub async fn create_template(
    ManageData(ctx): ManageData,
    State(state): State<AppState>,
    Body(mut body): Body<Value>,
) -> ApiResult<Response> {
    let proposal = body
        .as_object_mut()
        .and_then(|o| o.remove("proposal"))
        .and_then(|v| v.as_str().map(str::to_string))
        .filter(|p| super::proposals::is_proposal_id(p));
    let t = template_from(body)?;
    let saved = state
        .teams
        .templates
        .save(t, true)
        .map_err(template_error)?;
    let from = proposal.filter(|p| state.teams.proposals.remove(p));
    let mut detail = json!({ "template": saved.id });
    if let Some(p) = &from {
        detail["proposal"] = json!(p);
    }
    audit(&state, &ctx, "team.template.create", detail);
    note_device_action(
        &state,
        &ctx,
        &format!("added the team template {:?}", saved.name),
    );
    super::delegation::publish_templates(&state);
    if from.is_some() {
        super::proposals::publish(&state);
    }
    Ok((StatusCode::CREATED, Json(saved)).into_response())
}

/// `PUT /api/team-templates/{id}` (a template) → the template.
pub async fn put_template(
    ManageData(ctx): ManageData,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Body(body): Body<Value>,
) -> ApiResult<Json<Template>> {
    let t = template_from(body)?;
    if t.id != id {
        return Err(ApiError::unprocessable(
            "template_id_mismatch",
            "The template's id is the one in the address (duplicate it to change the id).",
        ));
    }
    let saved = state
        .teams
        .templates
        .save(t, false)
        .map_err(template_error)?;
    audit(
        &state,
        &ctx,
        "team.template.update",
        json!({ "template": saved.id }),
    );
    note_device_action(
        &state,
        &ctx,
        &format!("changed the team template {:?}", saved.name),
    );
    super::delegation::publish_templates(&state);
    Ok(Json(saved))
}

/// `DELETE /api/team-templates/{id}` → `204`.
pub async fn delete_template(
    ManageData(ctx): ManageData,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    state.teams.templates.remove(&id).map_err(template_error)?;
    audit(
        &state,
        &ctx,
        "team.template.delete",
        json!({ "template": id }),
    );
    note_device_action(&state, &ctx, &format!("removed the team template {id:?}"));
    super::delegation::publish_templates(&state);
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /api/team-templates/{id}/revisions` → `{revisions: [{n, savedAt,
/// replacedAt, name, roles}]}`, the newest first: the versions its saves
/// replaced (a built-in has none).
pub async fn list_revisions(
    Authed(_ctx): Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let all = state
        .teams
        .templates
        .revisions(&id)
        .map_err(template_error)?;
    let rows: Vec<Value> = all
        .iter()
        .map(|r| {
            json!({
                "n": r.n,
                "savedAt": r.saved_at,
                "replacedAt": r.replaced_at,
                "name": r.value.name,
                "roles": r.value.roles.len(),
            })
        })
        .collect();
    Ok(Json(json!({ "revisions": rows })))
}

/// `GET /api/team-templates/{id}/revisions/{n}` → `{n, savedAt, replacedAt,
/// template, report}`: one earlier version whole, and what validation says
/// of it now.
pub async fn get_revision(
    Authed(_ctx): Authed,
    State(state): State<AppState>,
    Path((id, n)): Path<(String, u32)>,
) -> ApiResult<Json<Value>> {
    let r = state
        .teams
        .templates
        .revision(&id, n)
        .map_err(template_error)?;
    let mut report = templates::validate(&r.value);
    report.warnings.extend(machine_warnings(&state, &r.value));
    Ok(Json(json!({
        "n": r.n,
        "savedAt": r.saved_at,
        "replacedAt": r.replaced_at,
        "template": r.value,
        "report": report,
    })))
}

/// `POST /api/team-templates/{id}/revisions/{n}/restore` → the template:
/// that version saved as the newest, as a save is (validated; the version
/// it replaces kept in its turn).
pub async fn restore_revision(
    ManageData(ctx): ManageData,
    State(state): State<AppState>,
    Path((id, n)): Path<(String, u32)>,
) -> ApiResult<Json<Template>> {
    let saved = state
        .teams
        .templates
        .restore(&id, n)
        .map_err(template_error)?;
    audit(
        &state,
        &ctx,
        "team.template.restore",
        json!({ "template": saved.id, "revision": n }),
    );
    note_device_action(
        &state,
        &ctx,
        &format!(
            "brought back version {n} of the team template {:?}",
            saved.name
        ),
    );
    super::delegation::publish_templates(&state);
    Ok(Json(saved))
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct DuplicateBody {
    pub name: Option<String>,
}

/// `POST /api/team-templates/{id}/duplicate {name?}` → `201` the copy.
pub async fn duplicate_template(
    ManageData(ctx): ManageData,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Body(body): Body<DuplicateBody>,
) -> ApiResult<Response> {
    let copy = state
        .teams
        .templates
        .duplicate(&id, body.name.as_deref())
        .map_err(template_error)?;
    audit(
        &state,
        &ctx,
        "team.template.create",
        json!({ "template": copy.id, "from": id }),
    );
    note_device_action(
        &state,
        &ctx,
        &format!("duplicated the team template {id:?}"),
    );
    super::delegation::publish_templates(&state);
    Ok((StatusCode::CREATED, Json(copy)).into_response())
}

// ─────────────────────────────── teams ───────────────────────────────

/// `GET /api/teams` → `{teams: [TeamView]}`.
pub async fn list_teams(Authed(_ctx): Authed, State(state): State<AppState>) -> Json<Value> {
    let mut views = Vec::new();
    for t in state.teams.all() {
        views.push(teams::view(&state, &t).await);
    }
    views.sort_by_key(|v| std::cmp::Reverse(v.created_at));
    Json(json!({ "teams": views }))
}

/// `GET /api/teams/events` → `{events: [...]}`: what interactive sessions'
/// agent teams reported through the hooks (observe only).
pub async fn observed(Authed(_ctx): Authed, State(state): State<AppState>) -> Json<Value> {
    let mut events = state.teams.observed();
    events.reverse();
    Json(json!({ "events": events }))
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct StartBody {
    pub project: String,
    pub template: String,
    pub account: Option<String>,
    pub overrides: BTreeMap<String, RoleOverride>,
    pub brief: Option<String>,
    /// Where the template's folders are, by slot id.
    pub folders: BTreeMap<String, FolderBody>,
    /// What waits for whose approval in this team, in place of what the
    /// template says.
    pub approvals: Option<templates::Approvals>,
    /// The SHA-256 of the gate's command, as the person was shown it: a
    /// team whose gate Mother Claude runs starts only with it
    /// (`409 confirm_command`).
    pub accept_command: Option<String>,
    /// The template's routines its team keeps, by their place in it (from
    /// 0): none unless chosen.
    pub routines: Vec<usize>,
}

/// What a resume may carry.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ResumeBody {
    /// As [`StartBody::accept_command`].
    pub accept_command: Option<String>,
}

/// Where a team's checks run, in the words of its confirmation: on each
/// worker's finished task, and — for one marked `whole` — on a goal's whole
/// change before its final review, in a folder of Mother Claude's own.
fn where_checks_run(checks: &[Check]) -> &'static str {
    match (
        checks.iter().any(|c| !c.whole),
        checks.iter().any(|c| c.whole),
    ) {
        (true, true) => {
            "in each worker's worktree after the tasks they check, and on each goal's whole \
             change before its final review"
        }
        (false, true) => {
            "on each goal's whole change before its final review, in a folder of its own"
        }
        _ => "in each worker's worktree after the tasks they check",
    }
}

/// A team whose gate Mother Claude runs (`Template::runs_unasked`, docs/
/// TEAMS.md "The gate"): run on every worker's finished task with nobody's
/// approval, so it starts (`what`) only for a caller with the dangerous
/// right, on commands the classifier lets through where they would run
/// (`folder`), and once the person confirmed those very commands — the
/// SHA-256 of their list as `acceptCommand`, else `409 confirm_command
/// {command, sha256}`, `command` each on a line of its own, and with
/// checks besides the gate `commands`, each with its check's id and title.
/// The SHA-256 the team keeps; `None` for any other team.
pub(super) fn confirm_gate(
    ctx: &ClientContext,
    template: &Template,
    folder: &str,
    accept: Option<&str>,
    what: &str,
) -> ApiResult<Option<String>> {
    if !template.runs_unasked() {
        return Ok(None);
    }
    if !ctx.may_dangerous() {
        require_dangerous(ctx, what)?;
    }
    let checks = template.checks();
    let gate_alone = matches!(checks.as_slice(), [c] if c.id == GATE_CHECK);
    let env = crate::pending::DangerEnv::current(Some(folder));
    for c in &checks {
        if let Some(why) = crate::pending::sensitive_command(&c.cmd, &env) {
            let which = match c.id == GATE_CHECK {
                true => "this gate".to_string(),
                false => format!("the check {}", c.id),
            };
            return Err(ApiError::unprocessable(
                "gate_dangerous",
                format!(
                    "Mother Claude does not run {which} itself: the command {why}. Have the lead \
                     run it (gateRunner \"lead\"), or change it."
                ),
            ));
        }
    }
    let sha = template.checks_sha256().unwrap_or_default();
    if !accept.is_some_and(|a| a.trim().eq_ignore_ascii_case(&sha)) {
        let cmds: Vec<&str> = checks.iter().map(|c| c.cmd.as_str()).collect();
        let e = match gate_alone {
            true => ApiError::conflict(
                "confirm_command",
                "Mother Claude runs this team's gate itself, in each worker's worktree after \
                 every task it finishes: code nobody approves at each run. Read the command, and \
                 confirm it only if you trust it.",
            ),
            false => ApiError::conflict(
                "confirm_command",
                format!(
                    "Mother Claude runs this team's checks itself, {}: code nobody approves at \
                     each run. Read every command, and confirm them only if you trust them all.",
                    where_checks_run(&checks)
                ),
            )
            .with(
                "commands",
                json!(checks
                    .iter()
                    .map(|c| json!({ "id": c.id, "title": c.title, "cmd": c.cmd }))
                    .collect::<Vec<_>>()),
            ),
        };
        return Err(e
            .with("command", json!(cmds.join("\n")))
            .with("sha256", json!(sha)));
    }
    require_dangerous(ctx, what)?;
    Ok(Some(sha))
}

/// Where one of a team's folders is, as a start names it.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FolderBody {
    pub path: String,
    /// The paired computer it is on (its id or its name); absent or empty:
    /// this computer.
    pub machine: Option<String>,
}

/// The paired computer a folder's `machine` names: by its id, else by the
/// name it shows here or the one it gave itself.
fn computer_named(state: &AppState, named: &str) -> Option<crate::machines::store::PeerRecord> {
    let named = named.trim();
    state.machines.store_read(|f| {
        f.peer(named).cloned().or_else(|| {
            f.peers
                .iter()
                .find(|p| {
                    p.display_name().eq_ignore_ascii_case(named)
                        || p.name.eq_ignore_ascii_case(named)
                })
                .cloned()
        })
    })
}

/// A folder on another computer, as a team keeps it: a full path the way
/// that computer writes one, plainly (no `.` or `..`, nothing at its end).
/// Whether it is there and may be used is that computer's to say, when a
/// role starts in it.
fn folder_there(raw: &str, os: &str) -> Result<String, String> {
    use crate::claude::paths::{clean_folder, PathForm};
    let raw = raw.trim();
    if raw.chars().count() > 4096 || raw.chars().any(char::is_control) {
        return Err("that is not a folder's path".into());
    }
    let form = match os.trim() {
        // A computer that never said: as the path is written.
        "" => PathForm::of_path(raw).ok_or_else(|| format!("{raw} is not a full path"))?,
        os => PathForm::of_os(os),
    };
    clean_folder(raw, form).map_err(|why| match why.split_once(", which a folder pair") {
        Some((dots, _)) => dots.to_string(),
        None => why,
    })
}

/// What frees a folder that a team of another computer works in here when
/// that team is gone: it was removed while this computer could not be told,
/// and its computer has not asked again yet (it does, for 30 days).
const HOSTED_TEAM_GONE: &str =
    "If that team is gone, remove its role under Computers › Activity › Team roles.";

/// A team of another computer that works in `folder` here already (one of
/// its roles, in place): its label and that computer's name.
fn hosted_team_in(state: &AppState, folder: &str) -> Option<(String, String)> {
    crate::machines::work::roles::host::in_place_in(state, folder)
        .into_iter()
        .next()
        .map(|r| {
            let label = match r.team_label.trim() {
                "" => r.team.clone(),
                l => l.to_string(),
            };
            (label, crate::machines::peer_name(state, &r.lead))
        })
}

/// The folders a team is started with (docs/TEAMS.md "Several folders"):
/// each one names a slot of the template; every slot that is not optional
/// has one; none equals, holds or sits inside the home folder or another
/// one on its computer; none is another team's. One on this computer is a
/// folder this caller may start a session in. One on a paired computer
/// (`machine`) is kept as that computer writes it and checked there when a
/// role starts in it; that computer must run team roles in place (`409
/// update_needed`).
fn check_folders(
    state: &AppState,
    template: &Template,
    home: &crate::claude::ClaudeHome,
    caller: Caller,
    project: &str,
    asked: &BTreeMap<String, FolderBody>,
) -> ApiResult<BTreeMap<String, TeamFolder>> {
    let mut out: BTreeMap<String, TeamFolder> = BTreeMap::new();
    for (id, f) in asked {
        let Some(slot) = template.folder(id) else {
            return Err(ApiError::unprocessable(
                "folder_unknown",
                format!("The template names no folder {id:?}."),
            )
            .with("folder", id.clone()));
        };
        if f.path.trim().is_empty() {
            // Left out: the same as not naming it.
            continue;
        }
        let named = f
            .machine
            .as_deref()
            .map(str::trim)
            .filter(|m| !m.is_empty())
            // This computer by its own name or id: a folder here.
            .filter(|m| !crate::machines::work::roles::names_this(state, m));
        if let Some(named) = named {
            let Some(peer) = computer_named(state, named) else {
                return Err(ApiError::unprocessable(
                    "machine_unknown",
                    format!(
                        "The {} folder: no paired computer is called {named:?}. Pair it in \
                         Computers first.",
                        slot.title
                    ),
                )
                .with("folder", id.clone()));
            };
            let name = peer.display_name().to_string();
            let path = folder_there(&f.path, &peer.os).map_err(|why| {
                ApiError::unprocessable(
                    "invalid_cwd",
                    format!("The {} folder on {name}: {why}.", slot.title),
                )
                .with("folder", id.clone())
            })?;
            // Never on a guess: an older Mother Claude there would run the
            // role on a copy of the lead's code instead.
            if !crate::machines::work::roles::carries_in_place(state, &peer.id) {
                return Err(ApiError::conflict(
                    "update_needed",
                    crate::machines::work::roles::in_place_update(&name),
                )
                .with("folder", id.clone())
                .with("machine", peer.id.clone()));
            }
            out.insert(
                id.clone(),
                TeamFolder {
                    path,
                    machine: Some(peer.id.clone()),
                    machine_name: Some(name),
                    ..Default::default()
                },
            );
            continue;
        }
        let path =
            owned::launch_cwd(home, &f.path, caller).map_err(|e| e.with("folder", id.clone()))?;
        out.insert(
            id.clone(),
            TeamFolder {
                path,
                ..Default::default()
            },
        );
    }
    for slot in &template.folders {
        if !slot.optional && !out.contains_key(&slot.id) {
            return Err(ApiError::unprocessable(
                "folder_missing",
                format!("Say where the {} folder is.", slot.title),
            )
            .with("folder", slot.id.clone()));
        }
    }
    let title = |id: &str| {
        template
            .folder(id)
            .map_or(id, |f| f.title.as_str())
            .to_string()
    };
    let bound: Vec<(&String, &TeamFolder)> = out.iter().collect();
    for (i, (id, f)) in bound.iter().enumerate() {
        // The home folder is on this computer: only a folder here can
        // overlap it.
        if f.machine.is_none() && teams::folders_overlap_here(&f.path, project) {
            return Err(ApiError::unprocessable(
                "folder_overlap",
                format!(
                    "The {} folder is the team's home folder, or one is inside the other: give \
                     each its own folder.",
                    title(id)
                ),
            )
            .with("folder", (*id).clone()));
        }
        // Two folders overlap on one computer: here as they resolve, on
        // another as they are written.
        let overlaps = |o: &TeamFolder| match (&f.machine, &o.machine) {
            (None, None) => teams::folders_overlap_here(&f.path, &o.path),
            (Some(a), Some(b)) => a == b && teams::folders_overlap(&f.path, &o.path),
            _ => false,
        };
        if let Some((other, _)) = bound[..i].iter().find(|(_, o)| overlaps(o)) {
            return Err(ApiError::unprocessable(
                "folder_overlap",
                format!(
                    "The {} and {} folders are the same folder, or one is inside the other: \
                     give each its own folder.",
                    title(other),
                    title(id)
                ),
            )
            .with("folder", (*id).clone()));
        }
        let taken = match &f.machine {
            Some(m) => state.teams.using_folder_on(m, &f.path),
            None => state.teams.using_folder(&f.path),
        };
        if let Some(t) = taken {
            return Err(ApiError::conflict(
                "folder_in_team",
                format!(
                    "The {} folder is in the {} team already: a folder is in one team at a time.",
                    title(id),
                    t.label
                ),
            )
            .with("folder", (*id).clone())
            .with("team", t.id));
        }
        // A team of another computer works in it here.
        if let Some((label, lead)) = hosted_team_in(state, &f.path).filter(|_| f.machine.is_none())
        {
            return Err(ApiError::conflict(
                "folder_in_team",
                format!(
                    "The {} folder is in the {label} team of {lead} already: a folder is in one \
                     team at a time. {HOSTED_TEAM_GONE}",
                    title(id)
                ),
            )
            .with("folder", (*id).clone()));
        }
    }
    Ok(out)
}

/// What a role needs where it works, checked when its team starts and
/// again when it is added or changed (`folder`: [`Team::folder_of`]; `own`:
/// its own account, when that is not the team's). Under its own account it
/// may start a session in its folder here (for a caller away from the
/// desktop the folder must be trusted there too); a worktree role's folder
/// here is a git repository; a role whose folder is on another computer
/// names no other computer (it runs where its folder is); and one that runs
/// on another computer at the code of its folder here matches a paired
/// computer, its folder a repository (its code travels as git).
pub(super) fn check_role_place(
    state: &AppState,
    role: &templates::RoleDef,
    folder: Option<&teams::RoleFolder>,
    own: Option<&str>,
    caller: Caller,
) -> ApiResult<()> {
    let here = folder
        .filter(|f| f.machine.is_none())
        .map(|f| f.path.as_str());
    if let (Some(own), Some(here)) = (own, here) {
        let home = state
            .accounts
            .home(own)
            .unwrap_or_else(|| state.home.clone());
        owned::launch_cwd(&home, here, caller).map_err(|e| e.with("role", role.id.clone()))?;
    }
    let is_repo = |folder: &str| std::path::Path::new(folder).join(".git").exists();
    if let Some(here) = here.filter(|h| role.worktree && !is_repo(h)) {
        return Err(ApiError::unprocessable(
            "not_a_git_repository",
            if role.folder_slot().is_some() {
                format!(
                    "The {} role works in a git worktree, and {here} is not a git repository \
                     (its top folder).",
                    role.title
                )
            } else {
                "A role of this template works in a git worktree, and this folder is not a git \
                 repository (its top folder)."
                    .to_string()
            },
        )
        .with("role", role.id.clone()));
    }
    if role.lead {
        return Ok(());
    }
    // A role whose folder is on another computer works there, in place: it
    // runs where its folder is, and nowhere else.
    let there = folder.and_then(|f| f.machine.as_deref().zip(f.machine_name.as_deref()));
    if let Some((machine, name)) = there {
        let other = role
            .machine_spec()
            .filter(|spec| !crate::machines::work::roles::spec_names(state, spec, machine));
        if let Some(spec) = other {
            return Err(ApiError::unprocessable(
                "machine_mismatch",
                format!(
                    "The {} role's folder is on {name}, and the role names another computer \
                     ({spec}): a role runs where its folder is. Leave its computer out, or name \
                     {name}.",
                    role.title
                ),
            )
            .with("role", role.id.clone()));
        }
        return Ok(());
    }
    // A role on another computer: a paired computer must match it (online
    // and its permissions are its start's business), and it works at its
    // folder's code, which travels as git.
    let (Some(spec), Some(here)) = (role.machine_spec(), here) else {
        return Ok(());
    };
    if let Some(why) = crate::machines::work::roles::spec_warning(state, spec) {
        return Err(ApiError::unprocessable(
            "machine_unknown",
            format!("The {} role: {why}", role.title),
        )
        .with("role", role.id.clone()));
    }
    if !is_repo(here) {
        return Err(ApiError::unprocessable(
            "not_a_git_repository",
            if role.folder_slot().is_some() {
                format!(
                    "The {} role runs on another computer, at its folder's code: {here} must be \
                     a git repository (its top folder).",
                    role.title
                )
            } else {
                format!(
                    "The {} role runs on another computer, at the project's code: this folder \
                     must be a git repository (its top folder).",
                    role.title
                )
            },
        )
        .with("role", role.id.clone()));
    }
    Ok(())
}

fn check_override(role: &str, o: &RoleOverride) -> ApiResult<()> {
    let bad = |what: &str| {
        ApiError::unprocessable(
            "invalid_override",
            format!("The {role} role's {what} is not one Claude Code takes."),
        )
    };
    if let Some(m) = &o.model {
        owned::validate_model(m).map_err(|_| bad("model"))?;
    }
    if o.effort
        .as_deref()
        .is_some_and(|e| !EFFORT_LEVELS.contains(&e))
    {
        return Err(bad("effort"));
    }
    if o.permission_mode
        .as_deref()
        .is_some_and(|m| !PERMISSION_MODES.contains(&m))
    {
        return Err(bad("permission mode"));
    }
    if o.budget_usd
        .is_some_and(|b| !(b > 0.0 && b <= templates::BUDGET_MAX_USD))
    {
        return Err(bad("budget"));
    }
    if o.machine.as_deref().is_some_and(|m| {
        m.chars().count() > templates::MACHINE_MAX || m.chars().any(char::is_control)
    }) {
        return Err(bad("computer"));
    }
    Ok(())
}

/// `POST /api/teams {project, template, account?, overrides?, brief?}` →
/// `201` the team: a template applied to a project folder and an account
/// (a role may have its own: `overrides.<role>.account`).
pub async fn start_team(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Body(mut body): Body<StartBody>,
) -> ApiResult<Response> {
    // A role's own account, as given; an empty one is the team's.
    for o in body.overrides.values_mut() {
        o.account = o
            .account
            .take()
            .map(|a| a.trim().to_string())
            .filter(|a| !a.is_empty());
    }
    let (mut template, _) = state
        .teams
        .templates
        .get(body.template.trim())
        .ok_or_else(|| ApiError::not_found("template_not_found", "No such template."))?;
    // Its examples are for whoever starts a team: the team never reads them.
    template.examples.clear();
    for (role, o) in &body.overrides {
        if template.role(role).is_none() {
            return Err(ApiError::unprocessable(
                "invalid_override",
                format!("The template has no role {role:?}."),
            ));
        }
        check_override(role, o)?;
    }
    template.roles = template
        .roles
        .iter()
        .map(|r| {
            body.overrides
                .get(&r.id)
                .map(|o| o.apply(r))
                .unwrap_or_else(|| r.clone())
        })
        .collect();
    if let Some(a) = body.approvals.take() {
        template.approvals = a;
    }
    let report = templates::validate(&template);
    if let Some(e) = report.first_error() {
        return Err(ApiError::unprocessable("invalid_template", e));
    }
    if template.needs_dangerous() {
        require_dangerous(
            &ctx,
            "Starting a team with a role that runs without permission prompts",
        )?;
    }
    let account = match body
        .account
        .as_deref()
        .map(str::trim)
        .filter(|a| !a.is_empty())
    {
        Some(a) => a.to_string(),
        None => state.accounts.account_for_cwd(body.project.trim()),
    };
    state.accounts.env(&account).map_err(owned::account_error)?;
    // A role's own account: one of this computer's, with its sign-in here
    // (`422 unknown_account`, `409 account_token_missing`).
    for (role, o) in &body.overrides {
        if let Some(a) = &o.account {
            state
                .accounts
                .env(a)
                .map_err(|e| owned::account_error(e).with("role", role.clone()))?;
        }
    }
    let home = state
        .accounts
        .home(&account)
        .unwrap_or_else(|| state.home.clone());
    let caller = Caller::of(&ctx);
    let project = owned::launch_cwd(&home, &body.project, caller)?;
    if let Some(existing) = state.teams.for_project(&project) {
        return Err(ApiError::conflict(
            "team_exists",
            "This project has a team already: resume it, or remove it first.",
        )
        .with("team", existing.id));
    }
    if let Some(existing) = state.teams.using_folder(&project) {
        return Err(ApiError::conflict(
            "folder_in_team",
            format!(
                "This folder is in the {} team already: a folder is in one team at a time.",
                existing.label
            ),
        )
        .with("team", existing.id));
    }
    if let Some((label, lead)) = hosted_team_in(&state, &project) {
        return Err(ApiError::conflict(
            "folder_in_team",
            format!(
                "This folder is in the {label} team of {lead} already: a folder is in one team \
                 at a time. {HOSTED_TEAM_GONE}"
            ),
        ));
    }
    let folders = check_folders(&state, &template, &home, caller, &project, &body.folders)?;
    // What each role needs where it works.
    for role in &template.roles {
        let own = body
            .overrides
            .get(&role.id)
            .and_then(|o| o.account.as_deref())
            .filter(|a| *a != account);
        let folder = teams::folder_in(&project, &folders, role);
        check_role_place(&state, role, folder.as_ref(), own, caller)?;
    }
    // Last, once nothing else is refused: what its gate runs, confirmed.
    let gate_sha256 = confirm_gate(
        &ctx,
        &template,
        &project,
        body.accept_command.as_deref(),
        "Starting a team whose gate Mother Claude runs",
    )?;
    let brief = body
        .brief
        .as_deref()
        .map(|b| super::board::clean(b, super::board::BRIEF_MAX))
        .filter(|b| !b.is_empty());
    let starter = who(&state, &ctx);
    // The template's routines its starter chose, for the roles the team
    // has (a role whose optional folder was left out has none).
    let roster: Vec<super::board::RoleRef> = template
        .roles
        .iter()
        .filter(|r| teams::folder_in(&project, &folders, r).is_some())
        .map(templates::RoleDef::role_ref)
        .collect();
    let routines = super::routines::chosen(&template, &roster, &body.routines, &starter, now_ms())?;
    // They are the team's own from now on: its copy of the template offers
    // none, so no later edit of the team is checked against routines its
    // starter did not choose.
    template.routines.clear();
    // The brief is a goal of the board: the lead hears of it once, as of
    // every goal, and the board's work is for it.
    let brief_goal = match &brief {
        Some(b) => {
            let draft = GoalDraft {
                title: super::board::title_of(b),
                brief: b.clone(),
                plan_ref: None,
                status: None,
                after: Vec::new(),
            };
            let actor = Actor::User(starter.clone());
            let rule = super::board::GoalRule::default();
            let made = state.teams.boards.mutate(&project, |board| {
                board.create_goal(draft, &actor, &rule, now_ms())
            });
            Some(made.map_err(goal_error)?)
        }
        None => None,
    };
    let label = state.teams.new_label(&project);
    let team = Team {
        id: teams::new_team_id(),
        project: project.clone(),
        label,
        template_id: template.id.clone(),
        template,
        account,
        overrides: body.overrides,
        folders,
        created_at: now_ms(),
        stopped: false,
        starter: Starter {
            desktop: ctx.is_desktop(),
            may_dangerous: ctx.may_dangerous(),
            label: starter,
        },
        roles: BTreeMap::new(),
        brief,
        brief_goal: brief_goal.as_ref().map(|c| c.goal.id),
        gate_sha256,
        role_requests: Vec::new(),
        paused: None,
        routines,
        extra: BTreeMap::new(),
    };
    let id = team.id.clone();
    state.teams.insert(team.clone());
    audit(
        &state,
        &ctx,
        "team.start",
        json!({
            "team": id,
            "project": project,
            "template": team.template_id,
            "folders": team.folders.len(),
            "goal": team.brief_goal,
            "gateCommandSha256": team.gate_sha256,
            "routines": team.routines.len(),
        }),
    );
    note_device_action(
        &state,
        &ctx,
        &format!("started a {} team on {}", team.template.name, team.label),
    );
    if let Some(change) = brief_goal {
        super::delegation::on_goal_change(&state, &id, change).await;
    }
    super::delegation::publish_team(&state, &id).await;
    state.teams.nudge();
    let view = teams::view(&state, &team).await;
    Ok((StatusCode::CREATED, Json(view)).into_response())
}

/// `GET /api/teams/{id}` → the team.
pub async fn get_team(
    Authed(_ctx): Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<teams::TeamView>> {
    let team = team_of(&state, &id)?;
    Ok(Json(teams::view(&state, &team).await))
}

/// `POST /api/teams/{id}/stop`: every owned role session stops (between
/// turns or not), foreign ones give their roles back; nothing starts until
/// it is resumed.
pub async fn stop_team(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<teams::TeamView>> {
    let team = team_of(&state, &id)?;
    // Stopped first: the loop starts nothing for it from here.
    state.teams.update(&id, |t| t.stopped = true);
    audit(&state, &ctx, "team.stop", json!({ "team": id }));
    note_device_action(&state, &ctx, &format!("stopped the team on {}", team.label));
    // Every role, even when the caller goes away meanwhile.
    let (st, team_id, roles) = (state.clone(), id.clone(), team.template.roles.clone());
    super::launcher::to_the_end(async move {
        for role in &roles {
            super::launcher::stop_role(&st, &team_id, &role.id, "the team was stopped").await;
        }
        for role in &roles {
            st.teams.with_runtime(&team_id, &role.id, |r| {
                r.waiting = None;
                r.pending_notices.clear();
            });
        }
        // A pause ends with it: what it held went with the sessions.
        super::pause::end_with_stop(&st, &team_id).await;
        super::delegation::publish_team(&st, &team_id).await;
    })
    .await;
    let team = team_of(&state, &id)?;
    Ok(Json(teams::view(&state, &team).await))
}

/// `POST /api/teams/{id}/pause {now?, confirmed?}`: the team's sessions
/// here pause at their safe moment (`now`: at once), the others are told
/// to stop between steps, and nothing of it starts, is handed out, stops as
/// idle or is written to until it goes on (docs/TEAMS.md "Pausing a
/// team"). `409 confirm_pause` (with `roles`: what runs in each) until the
/// person confirms; `409 team_stopped`. Asked again: `now` hurries the
/// sessions that still wait for their moment.
pub async fn pause_team(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Body(body): Body<super::pause::PauseBody>,
) -> ApiResult<Json<teams::TeamView>> {
    let team = team_of(&state, &id)?;
    let by = who(&state, &ctx);
    let was = team.paused.is_some();
    // Every role, even when the caller goes away meanwhile.
    let (st, t, b) = (state.clone(), team.clone(), body.clone());
    super::launcher::to_the_end(async move { super::pause::pause(&st, &t, &by, &b).await })
        .await
        .unwrap_or(Ok(()))?;
    if !was {
        audit(
            &state,
            &ctx,
            "team.pause",
            json!({ "team": id, "now": body.now }),
        );
        note_device_action(&state, &ctx, &format!("paused the team on {}", team.label));
    }
    super::delegation::publish_team(&state, &id).await;
    let team = team_of(&state, &id)?;
    Ok(Json(teams::view(&state, &team).await))
}

/// `POST /api/teams/{id}/unpause`: a paused team goes on — its sessions
/// resumed and told what stopped, what waited for its roles handed over,
/// its work handed out again. `409 not_paused`.
pub async fn unpause_team(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<teams::TeamView>> {
    let team = team_of(&state, &id)?;
    let (st, t) = (state.clone(), team.clone());
    super::launcher::to_the_end(async move { super::pause::go_on(&st, &t).await })
        .await
        .unwrap_or(Ok(()))?;
    audit(&state, &ctx, "team.unpause", json!({ "team": id }));
    note_device_action(
        &state,
        &ctx,
        &format!("let the team on {} go on", team.label),
    );
    super::delegation::publish_team(&state, &id).await;
    let team = team_of(&state, &id)?;
    Ok(Json(teams::view(&state, &team).await))
}

/// A paused team starts no role, and gives none to a session.
fn not_paused(team: &Team) -> ApiResult<()> {
    match team.paused {
        Some(_) => Err(ApiError::conflict(
            "team_paused",
            "The team is paused: continue it first.",
        )),
        None => Ok(()),
    }
}

/// `POST /api/teams/{id}/resume {acceptCommand?}`: a stopped team runs
/// again (its lead and the roles with work start as capacity allows). One
/// whose gate Mother Claude runs asks for its command to be confirmed
/// again (`409 confirm_command`).
pub async fn resume_team(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Body(body): Body<ResumeBody>,
) -> ApiResult<Json<teams::TeamView>> {
    let team = team_of(&state, &id)?;
    if team.template.needs_dangerous() {
        require_dangerous(
            &ctx,
            "Resuming a team with a role that runs without permission prompts",
        )?;
    }
    let gate_sha256 = confirm_gate(
        &ctx,
        &team.template,
        &team.project,
        body.accept_command.as_deref(),
        "Resuming a team whose gate Mother Claude runs",
    )?;
    state.teams.update(&id, |t| {
        t.stopped = false;
        t.gate_sha256 = gate_sha256.clone();
    });
    audit(
        &state,
        &ctx,
        "team.resume",
        json!({ "team": id, "gateCommandSha256": gate_sha256 }),
    );
    note_device_action(&state, &ctx, &format!("resumed the team on {}", team.label));
    state.teams.nudge();
    super::delegation::publish_team(&state, &id).await;
    let team = team_of(&state, &id)?;
    Ok(Json(teams::view(&state, &team).await))
}

/// `DELETE /api/teams/{id}` → `204`: forget a stopped team (its board stays
/// with the project).
pub async fn delete_team(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    let team = team_of(&state, &id)?;
    if !team.stopped {
        return Err(ApiError::conflict(
            "team_running",
            "Stop the team before removing it.",
        ));
    }
    // A role whose start (or take) is under way would be bound into a team
    // that is gone: its session would run as a role nobody manages.
    if team
        .template
        .roles
        .iter()
        .any(|r| state.teams.runtime(&id, &r.id).starting)
    {
        return Err(ApiError::conflict(
            "role_starting",
            "A role of this team is starting. Try again in a moment.",
        ));
    }
    // Its roles on other computers: their worktrees and records go there
    // (when that computer can be reached), the bindings with them.
    let remote: Vec<String> = team
        .roles
        .iter()
        .filter(|(_, s)| s.remote.is_some())
        .map(|(r, _)| r.clone())
        .collect();
    if !remote.is_empty() {
        let (st, gone) = (state.clone(), team.clone());
        tokio::spawn(async move {
            for role in remote {
                crate::machines::work::roles::lead::remove(&st, &gone, &role).await;
            }
        });
    }
    state.teams.remove(&id);
    // Its thread and its gate's logs go with it (the board stays with the
    // project).
    state.teams.threads.remove(&id);
    super::gate::forget_team(&state, &team).await;
    audit(&state, &ctx, "team.remove", json!({ "team": id }));
    note_device_action(&state, &ctx, &format!("removed the team on {}", team.label));
    super::delegation::publish_removed(&state, &id);
    Ok(StatusCode::NO_CONTENT)
}

fn role_of(team: &Team, role: &str) -> ApiResult<()> {
    team.role(role).map(|_| ()).ok_or_else(|| {
        ApiError::not_found("role_not_found", format!("No role {role:?} in this team."))
    })
}

/// `POST /api/teams/{id}/roles/{role}/start` → `{state, sessionId?,
/// reasons?}`: start (or resume) the role's session now, capacity allowing.
pub async fn start_role(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Path((id, role)): Path<(String, String)>,
) -> ApiResult<Json<Value>> {
    let team = team_of(&state, &id)?;
    role_of(&team, &role)?;
    if team.stopped {
        return Err(ApiError::conflict("team_stopped", "Resume the team first."));
    }
    not_paused(&team)?;
    if let Some(why) = team.role(&role).and_then(|r| team.no_folder(r)) {
        return Err(ApiError::conflict("role_no_folder", why));
    }
    state.teams.update(&id, |t| {
        t.roles.entry(role.clone()).or_default().wanted = true;
    });
    audit(
        &state,
        &ctx,
        "team.role.start",
        json!({ "team": id, "role": role }),
    );
    let running = super::launcher::running_workers(&state).await;
    let me = team.role(&role).map(|r| r.role_ref());
    let next = state.teams.boards.read(&team.project, |b| {
        me.as_ref().and_then(|r| b.next_for(r)).map(|t| t.id)
    });
    let out = match super::launcher::start_role(&state, &id, &role, next, &running).await {
        Ok(sid) => json!({ "state": "started", "sessionId": sid }),
        Err(super::launcher::StartError::Waiting(reasons)) => {
            json!({ "state": "waiting", "reasons": reasons })
        }
        Err(super::launcher::StartError::Refused(m)) => {
            return Err(ApiError::conflict("role_not_started", m))
        }
        Err(super::launcher::StartError::Failed(m)) => {
            return Err(ApiError::unprocessable("role_not_started", m))
        }
    };
    Ok(Json(out))
}

/// `POST /api/teams/{id}/roles/{role}/stop`: stop the role's owned session
/// (a foreign one gives the role back instead).
pub async fn stop_role(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Path((id, role)): Path<(String, String)>,
) -> ApiResult<Json<teams::TeamView>> {
    let team = team_of(&state, &id)?;
    role_of(&team, &role)?;
    super::launcher::stop_role(&state, &id, &role, "stopped from the Teams page").await;
    audit(
        &state,
        &ctx,
        "team.role.stop",
        json!({ "team": id, "role": role }),
    );
    let team = team_of(&state, &id)?;
    Ok(Json(teams::view(&state, &team).await))
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TakeBody {
    pub session_id: String,
}

/// `POST /api/teams/{id}/roles/{role}/take {sessionId}`: a live session
/// takes the role. One started elsewhere is never started or stopped by
/// Mother Claude; its packet and the board's notices reach it through the
/// hooks relay, and the guard holds it to the role's paths. One Mother
/// Claude runs is restarted between turns as the role's session
/// ([`super::take`]), and is the launcher's from then on. Either way the
/// tasks the role's earlier session still held go back to the board.
pub async fn take_role(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Path((id, role)): Path<(String, String)>,
    Body(body): Body<TakeBody>,
) -> ApiResult<Json<teams::TeamView>> {
    let team = team_of(&state, &id)?;
    role_of(&team, &role)?;
    not_paused(&team)?;
    if let Some(why) = team.role(&role).and_then(|r| team.no_folder(r)) {
        return Err(ApiError::conflict("role_no_folder", why));
    }
    // A role whose folder is on another computer works there: no session of
    // this computer is in its folder.
    if let Some(on) = team.role(&role).and_then(|r| team.in_place_on(r)) {
        return Err(ApiError::conflict(
            "role_elsewhere",
            format!(
                "That role's folder is on {}: a session on this computer cannot take it.",
                crate::machines::peer_name(&state, &on)
            ),
        ));
    }
    let sid = body.session_id.trim().to_string();
    if !owned::is_uuid(&sid) {
        return Err(ApiError::unprocessable(
            "invalid_session_id",
            "Name a session.",
        ));
    }
    let s = state.find_session(&sid).await;
    // One Mother Claude runs (the list may not show it yet): restarted as
    // the role's session.
    let ours = state.control.controls(&sid) || state.is_owned(&sid).await;
    if ours || s.as_ref().is_some_and(|s| s.owned) {
        return take_owned(&state, &ctx, &team, &role, &sid).await;
    }
    let s = s.ok_or_else(|| ApiError::no_such_session(&sid))?;
    if !s.live {
        return Err(ApiError::conflict(
            "session_not_live",
            "Only a running session can take a role.",
        ));
    }
    // The role's folder: the team's project unless the role names another.
    if !crate::claude::paths::is_within_recorded(&s.cwd, &team.project_of(&role)) {
        return Err(ApiError::conflict(
            "other_project",
            "That session works in another folder than the team's project.",
        ));
    }
    if !crate::server::hooks::is_active(&state, &sid) {
        return Err(ApiError::conflict(
            "hooks_inactive",
            "Sessions started elsewhere is not on in that session (turn it on on the desktop, \
             on the Sessions started elsewhere page, then run /reload-plugins there): Mother \
             Claude could neither guard its edits nor hand it tasks.",
        ));
    }
    if crate::server::hooks::effective_bypass(&state, &s).await {
        require_dangerous(
            &ctx,
            "Giving a role to a session without permission prompts",
        )?;
    }
    if let Some(b) = state.teams.binding(&sid) {
        return Err(ApiError::conflict(
            "session_has_role",
            format!("That session holds the {} role already.", b.role),
        ));
    }
    let slot = team.slot(&role);
    if teams::liveness(&state, &slot).await.0 {
        return Err(ApiError::conflict(
            "role_taken",
            "The role's session runs: stop it first.",
        ));
    }
    // Claimed as a start claims it, and bound in the same breath: never
    // while the role starts or is being given to another session, and
    // never over a session that got it since the look above.
    let bound = {
        let claimed = match state.teams.claim_start(&team, &role) {
            teams::StartClaim::Claimed => true,
            teams::StartClaim::Starting => false,
            teams::StartClaim::Changed => return Err(super::roster::team_changed()),
        };
        let as_seen = claimed
            && state
                .teams
                .get(&id)
                .is_some_and(|t| t.slot(&role).session_id == slot.session_id);
        if as_seen {
            state.teams.bind(&id, &role, &sid, true, now_ms());
        }
        if claimed {
            state.teams.with_runtime(&id, &role, |r| r.starting = false);
        }
        as_seen
    };
    if !bound {
        return Err(ApiError::conflict(
            "role_taken",
            "The role is starting, or was just given to another session.",
        ));
    }
    // The role is the session's now: what follows runs to its end even
    // when the caller goes away (an audit line missing, a session never
    // told its charter).
    let st = state.clone();
    super::launcher::to_the_end(async move {
        audit(
            &st,
            &ctx,
            "team.role.take",
            json!({ "team": team.id, "role": role, "session": sid }),
        );
        note_device_action(
            &st,
            &ctx,
            &format!("gave the {role} role of {} to a session", team.label),
        );
        super::take::release_earlier(&st, &team, &role, &sid).await;
        // It is told today's charter below, and the lead of every open
        // goal: its conversation heard of none.
        st.teams.update(&team.id, |t| {
            if let Some(s) = t.roles.get_mut(&role) {
                s.charter_rev = Some(super::charter::CHARTER_REV);
                s.charter_changed = false;
                s.goals_told.clear();
            }
        });
        // Its charter (it has none of its own), in messages the relay takes
        // whole, then its next task.
        if let Some(now) = st.teams.get(&team.id) {
            if let Some(r) = now.role(&role) {
                for part in super::charter::charter_for_relay(&now, r) {
                    if !super::delegation::deliver(&st, &now, &role, &part).await {
                        break;
                    }
                }
                if r.lead {
                    use super::launcher::Told;
                    super::delegation::tell_goals(&st, &team.id, Told::NewConversation).await;
                }
            }
        }
        st.teams.nudge();
        super::delegation::publish_team(&st, &team.id).await;
    })
    .await;
    let team = team_of(&state, &id)?;
    Ok(Json(teams::view(&state, &team).await))
}

/// [`take_role`] for a session Mother Claude runs: the dangerous right when
/// the role or the session runs without permission prompts, then the
/// restart ([`super::take::owned`], which refuses before anything stops).
async fn take_owned(
    state: &AppState,
    ctx: &ClientContext,
    team: &Team,
    role: &str,
    sid: &str,
) -> ApiResult<Json<teams::TeamView>> {
    if let Some(what) = team
        .role(role)
        .and_then(|r| super::take::dangerous_part(state, r, sid))
    {
        require_dangerous(ctx, what)?;
    }
    // Audited, and the device's action noted, where it runs to its end.
    super::take::owned(state, ctx, &team.id, role, sid).await?;
    let team = team_of(state, &team.id)?;
    Ok(Json(teams::view(state, &team).await))
}

/// `DELETE /api/teams/{id}/roles/{role}/take`: a foreign session gives the
/// role back (its tasks return to the board).
pub async fn release_role(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Path((id, role)): Path<(String, String)>,
) -> ApiResult<Json<teams::TeamView>> {
    let team = team_of(&state, &id)?;
    role_of(&team, &role)?;
    if !team.slot(&role).foreign {
        return Err(ApiError::conflict(
            "not_foreign",
            "The role's session is one Mother Claude runs: stop it instead.",
        ));
    }
    super::launcher::release_role(&state, &id, &role).await;
    audit(
        &state,
        &ctx,
        "team.role.release",
        json!({ "team": id, "role": role }),
    );
    let team = team_of(&state, &id)?;
    Ok(Json(teams::view(&state, &team).await))
}

// ─────────────────────────────── the board ───────────────────────────────

/// `GET /api/teams/{id}/tasks` → `{tasks: [Task]}` (newest first).
pub async fn list_tasks(
    Authed(_ctx): Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let team = team_of(&state, &id)?;
    let mut tasks = state.teams.boards.read(&team.project, |b| b.tasks.clone());
    tasks.sort_by_key(|t| std::cmp::Reverse(t.id));
    Ok(Json(json!({ "tasks": tasks })))
}

/// `GET /api/teams/{id}/tasks/{task}` → the task.
pub async fn get_task(
    Authed(_ctx): Authed,
    State(state): State<AppState>,
    Path((id, task)): Path<(String, u64)>,
) -> ApiResult<Json<super::board::Task>> {
    let team = team_of(&state, &id)?;
    state
        .teams
        .boards
        .read(&team.project, |b| b.get(task).cloned())
        .map(Json)
        .ok_or_else(|| board_error(BoardError::NotFound(task)))
}

/// `GET /api/teams/{id}/tasks/{task}/gate?from=&max=` → the task's last
/// gate run and a page of its log (`from`: a byte, from the end when
/// negative; the last 64 KiB by default).
pub async fn get_gate(
    Authed(_ctx): Authed,
    State(state): State<AppState>,
    Path((id, task)): Path<(String, u64)>,
    Query(q): Query<GateQuery>,
) -> ApiResult<Json<Value>> {
    let team = team_of(&state, &id)?;
    let gate = state
        .teams
        .boards
        .read(&team.project, |b| b.get(task).map(|t| t.gate.clone()))
        .ok_or_else(|| board_error(BoardError::NotFound(task)))?
        .ok_or_else(|| {
            ApiError::not_found("gate_not_run", format!("Task {task}'s gate never ran."))
        })?;
    let page = super::gate::log_path(&state, &team.id, task, gate.run).and_then(|p| {
        crate::machines::work::output::read_page(
            &p,
            q.from.unwrap_or(-(GATE_PAGE as i64)),
            q.max.unwrap_or(GATE_PAGE),
        )
        .ok()
    });
    Ok(Json(json!({ "gate": gate, "log": page })))
}

/// A page of a gate's log, by default.
const GATE_PAGE: usize = 64 * 1024;

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct GateQuery {
    from: Option<i64>,
    max: Option<usize>,
}

/// `POST /api/teams/{id}/tasks/{task}/gate` → `202` the task: its gate
/// runs again (a task in review whose gate does not run; the dangerous
/// right — it runs code nobody approves at each run).
pub async fn run_gate(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Path((id, task)): Path<(String, u64)>,
) -> ApiResult<Response> {
    let team = team_of(&state, &id)?;
    let held = state
        .teams
        .boards
        .read(&team.project, |b| b.get(task).cloned())
        .ok_or_else(|| board_error(BoardError::NotFound(task)))?;
    let rule = team.review_rule();
    let Some(gate) = rule.gates(&held) else {
        return Err(ApiError::conflict(
            "gate_not_ours",
            match team.template.runs_unasked() {
                true => format!(
                    "Mother Claude runs this team's gate only in a worker's own worktree on this \
                     computer: the lead runs it for task {task}."
                ),
                false => "Mother Claude does not run this team's gate: the lead runs it.".into(),
            },
        ));
    };
    let changed = held.result.as_ref().and_then(|r| r.changed.as_ref());
    let steps = gate.steps_for(&held, changed);
    if steps.is_empty() {
        return Err(ApiError::conflict(
            "gate_not_ours",
            format!(
                "None of this team's checks is for task {task}: none is for its role's folder, \
                 its class and the files it changed."
            ),
        ));
    }
    require_dangerous(&ctx, "Running a team's gate")?;
    let by = Actor::User(who(&state, &ctx));
    let change = state
        .teams
        .boards
        .mutate_settled(&team.project, |b| b.gate_again(task, steps, &by, now_ms()))
        .map_err(|e| match e {
            BoardError::Conflict(m) => ApiError::conflict("gate_not_now", m),
            e => board_error(e),
        })?;
    let (change, settled) = change;
    audit(
        &state,
        &ctx,
        "team.gate.again",
        json!({ "team": id, "task": task, "run": change.task.gate.as_ref().map(|g| g.run) }),
    );
    let out = change.task.clone();
    super::delegation::on_change(&state, &id, change).await;
    super::delegation::on_changes(&state, &id, settled).await;
    Ok((StatusCode::ACCEPTED, Json(out)).into_response())
}

/// `DELETE /api/teams/{id}/tasks/{task}/gate` → the task: its gate stops
/// (one that waits ends at once, one that runs has its processes ended),
/// and its review goes on without it.
pub async fn cancel_gate(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Path((id, task)): Path<(String, u64)>,
) -> ApiResult<Json<super::board::Task>> {
    let team = team_of(&state, &id)?;
    if !state
        .teams
        .boards
        .read(&team.project, |b| b.get(task).is_some())
    {
        return Err(board_error(BoardError::NotFound(task)));
    }
    let by = who(&state, &ctx);
    if !super::gate::cancel(&state, &team, task, &by).await {
        return Err(ApiError::conflict(
            "gate_not_running",
            format!("Task {task}'s gate does not run, nor wait to."),
        ));
    }
    audit(
        &state,
        &ctx,
        "team.gate.cancel",
        json!({ "team": id, "task": task }),
    );
    state
        .teams
        .boards
        .read(&team.project, |b| b.get(task).cloned())
        .map(Json)
        .ok_or_else(|| board_error(BoardError::NotFound(task)))
}

/// What a diff route is asked: `file` (repeated) for those files'
/// patches, `max` for their byte budget, `from=lastReview` (a task's) for
/// what changed since its last verdict.
fn diff_asked(query: Option<String>) -> ApiResult<super::work::Asked> {
    let mut asked = super::work::Asked::default();
    for (k, v) in url::form_urlencoded::parse(query.unwrap_or_default().as_bytes()) {
        match k.as_ref() {
            "file" => asked.files.push(v.into_owned()),
            "max" => {
                asked.max = Some(v.trim().parse().map_err(|_| {
                    ApiError::unprocessable("invalid_diff", "max is a number of bytes.")
                })?)
            }
            "from" => {
                asked.since_review = match v.as_ref() {
                    "base" => false,
                    "lastReview" => true,
                    _ => {
                        return Err(ApiError::unprocessable(
                            "invalid_diff",
                            "from is base or lastReview.",
                        ))
                    }
                }
            }
            _ => {}
        }
    }
    Ok(asked)
}

/// `GET /api/teams/{id}/tasks/{task}/diff?file=&max=&from=` → what the
/// task's work changed (`work::task_diff`).
pub async fn task_diff(
    Authed(_ctx): Authed,
    State(state): State<AppState>,
    Path((id, task)): Path<(String, u64)>,
    axum::extract::RawQuery(query): axum::extract::RawQuery,
) -> ApiResult<Json<Value>> {
    let team = team_of(&state, &id)?;
    let asked = diff_asked(query)?;
    super::work::task_diff(&state, &team, task, &asked)
        .await
        .map(Json)
        .map_err(super::work::DiffError::into_api)
}

/// `GET /api/teams/{id}/tasks/{task}/deliverables/{n}` → the `n`th file
/// (from 1) the task names to deliver, as Mother Claude's check at its
/// `task_done` found it: text or an image, never a web page
/// (`deliverables::read`).
pub async fn task_deliverable(
    Authed(_ctx): Authed,
    State(state): State<AppState>,
    Path((id, task, n)): Path<(String, u64, usize)>,
) -> ApiResult<Json<Value>> {
    let team = team_of(&state, &id)?;
    super::deliverables::read(&state, &team, task, n)
        .await
        .map(Json)
        .map_err(super::deliverables::ReadError::into_api)
}

/// `GET /api/teams/{id}/goals/{goal}/diff?file=&max=` → what the goal's
/// work changed as a whole (`work::goal_diff`).
pub async fn goal_diff(
    Authed(_ctx): Authed,
    State(state): State<AppState>,
    Path((id, goal)): Path<(String, u64)>,
    axum::extract::RawQuery(query): axum::extract::RawQuery,
) -> ApiResult<Json<Value>> {
    let team = team_of(&state, &id)?;
    let asked = diff_asked(query)?;
    if asked.since_review {
        return Err(ApiError::unprocessable(
            "invalid_diff",
            "from=lastReview is a task's: a goal's diff starts where its plan was approved.",
        ));
    }
    super::work::goal_diff(&state, &team, goal, &asked)
        .await
        .map(Json)
        .map_err(super::work::DiffError::into_api)
}

/// `POST /api/teams/{id}/tasks` (a draft) → `201` the task.
pub async fn create_task(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Body(mut draft): Body<TaskDraft>,
) -> ApiResult<Response> {
    let team = team_of(&state, &id)?;
    if let Some(m) = &draft.model {
        owned::validate_model(&m.model)?;
    }
    super::board::classify_draft(&state, &mut draft).await;
    let actor = Actor::User(who(&state, &ctx));
    let roles = team.roster();
    let change = state
        .teams
        .boards
        .mutate(&team.project, |b| b.create(draft, &actor, &roles, now_ms()))
        .map_err(board_error)?;
    let task = change.task.clone();
    audit(
        &state,
        &ctx,
        "team.task.create",
        json!({ "team": id, "task": task.id }),
    );
    note_device_action(
        &state,
        &ctx,
        &format!("added task {} to the team on {}", task.id, team.label),
    );
    super::delegation::on_change(&state, &id, change).await;
    Ok((StatusCode::CREATED, Json(task)).into_response())
}

/// `PATCH /api/teams/{id}/tasks/{task}` (a patch) → the task: reprioritise,
/// reassign, edit, cancel, accept or send back.
pub async fn patch_task(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Path((id, task)): Path<(String, u64)>,
    Body(body): Body<Value>,
) -> ApiResult<Json<super::board::Task>> {
    let team = team_of(&state, &id)?;
    super::mcp::strict_status(&body).map_err(|m| ApiError::unprocessable("invalid_task", m))?;
    let patch: TaskPatch = serde_json::from_value(body)
        .map_err(|e| ApiError::unprocessable("invalid_task", e.to_string()))?;
    if let Some(m) = &patch.model {
        owned::validate_model(&m.model)?;
    }
    let actor = Actor::User(who(&state, &ctx));
    let roles = team.roster();
    let rule = team.review_rule();
    // A task done, ended or opened again may let others start, or stop them.
    let (change, settled) = state
        .teams
        .boards
        .mutate_settled(&team.project, |b| {
            b.update_with(task, patch, &actor, &roles, &rule, now_ms())
        })
        .map_err(board_error)?;
    let out = change.task.clone();
    audit(
        &state,
        &ctx,
        "team.task.update",
        json!({ "team": id, "task": task, "status": out.status.as_str() }),
    );
    note_device_action(
        &state,
        &ctx,
        &format!("changed task {task} of the team on {}", team.label),
    );
    if !change.kinds.is_empty() {
        super::delegation::on_change(&state, &id, change).await;
    }
    super::delegation::on_changes(&state, &id, settled).await;
    Ok(Json(out))
}

/// `POST /api/teams/{id}/tasks/{task}/review` (a verdict: `verdict`,
/// `spec`, `summary`, `findings`, `cannotVerify`, `ruling`) → the task: the
/// user's verdict at a stage that is theirs or the lead's, or on a task the
/// lead reviews without stages (`Board::review`). A goal's final review
/// task takes it as its goal's (`POST …/goals/{goal}/review`).
pub async fn review_task(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Path((id, task)): Path<(String, u64)>,
    Body(draft): Body<super::board::VerdictDraft>,
) -> ApiResult<Json<super::board::Task>> {
    let team = team_of(&state, &id)?;
    if let Some(g) = state
        .teams
        .boards
        .read(&team.project, |b| b.reviewed_goal(task))
    {
        goal_verdict(&state, &ctx, &team, g, draft).await?;
        return state
            .teams
            .boards
            .read(&team.project, |b| b.get(task).cloned())
            .map(Json)
            .ok_or_else(|| board_error(BoardError::NotFound(task)));
    }
    let actor = Actor::User(who(&state, &ctx));
    let rule = team.review_rule();
    let (changes, settled) = state
        .teams
        .boards
        .mutate_settled(&team.project, |b| {
            b.review(task, draft, &actor, &rule, now_ms())
        })
        .map_err(board_error)?;
    let out = changes
        .last()
        .map(|c| c.task.clone())
        .ok_or_else(|| board_error(BoardError::NotFound(task)))?;
    let verdict = out.verdicts.last().map(|v| v.verdict);
    audit(
        &state,
        &ctx,
        "team.task.review",
        json!({ "team": id, "task": out.id, "verdict": verdict }),
    );
    note_device_action(
        &state,
        &ctx,
        &format!(
            "gave a verdict on task {} of the team on {}",
            out.id, team.label
        ),
    );
    super::delegation::on_changes(&state, &id, changes).await;
    super::delegation::on_changes(&state, &id, settled).await;
    Ok(Json(out))
}

/// `POST /api/teams/{id}/goals/{goal}/review` (a verdict, as on a task) →
/// the goal: the user's verdict on the goal's whole change at any stage of
/// its final review (`Board::review_goal`; docs/TEAMS.md "Finishing a
/// goal").
pub async fn review_goal(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Path((id, goal)): Path<(String, u64)>,
    Body(draft): Body<super::board::VerdictDraft>,
) -> ApiResult<Json<Goal>> {
    let team = team_of(&state, &id)?;
    goal_verdict(&state, &ctx, &team, goal, draft)
        .await
        .map(Json)
}

/// The user's verdict in goal `g`'s final review: recorded, audited, and
/// what it sets off.
async fn goal_verdict(
    state: &AppState,
    ctx: &ClientContext,
    team: &Team,
    g: u64,
    draft: super::board::VerdictDraft,
) -> ApiResult<Goal> {
    let actor = Actor::User(who(state, ctx));
    let rule = team.review_rule();
    // What the goal's sheet showed: the change up to the branch as it is.
    let head = super::delegation::branch_tip(state, team).await;
    let (change, settled) = state
        .teams
        .boards
        .mutate_settled(&team.project, |b| {
            b.review_goal(g, draft, &actor, &rule, head, now_ms())
        })
        .map_err(goal_error)?;
    let out = change.goal.clone();
    let verdict = out
        .review
        .as_ref()
        .and_then(|r| r.verdicts.last())
        .map(|v| v.verdict);
    audit(
        state,
        ctx,
        "team.goal.review",
        json!({ "team": team.id, "goal": g, "verdict": verdict }),
    );
    note_device_action(
        state,
        ctx,
        &format!(
            "gave a verdict in the final review of goal {g} of the team on {}",
            team.label
        ),
    );
    super::delegation::on_goal_change(state, &team.id, change).await;
    super::delegation::on_changes(state, &team.id, settled).await;
    Ok(shown(state, team, &out))
}

// ─────────────────────────────── goals ───────────────────────────────

/// `GET /api/teams/{id}/goals` → `{goals: [Goal]}`: the board's goals, the
/// open ones oldest first, then the ended ones newest first.
pub async fn list_goals(
    Authed(_ctx): Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let team = team_of(&state, &id)?;
    let goals: Vec<Goal> = state.teams.boards.read(&team.project, |b| {
        b.goals_in_order()
            .into_iter()
            .map(|g| b.shown_goal(g))
            .collect()
    });
    Ok(Json(json!({ "goals": goals })))
}

/// `GET /api/teams/{id}/goals/{goal}` → the goal.
pub async fn get_goal(
    Authed(_ctx): Authed,
    State(state): State<AppState>,
    Path((id, goal)): Path<(String, u64)>,
) -> ApiResult<Json<Goal>> {
    let team = team_of(&state, &id)?;
    state
        .teams
        .boards
        .read(&team.project, |b| b.goal(goal).map(|g| b.shown_goal(g)))
        .map(Json)
        .ok_or_else(|| board_error(BoardError::NoGoal(goal)))
}

/// `GET /api/teams/{id}/goals/{goal}/gate?from=&max=` → the last run of
/// the checks on the goal's whole change and a page of its log (`from`: a
/// byte, from the end when negative; the last 64 KiB by default).
pub async fn get_goal_gate(
    Authed(_ctx): Authed,
    State(state): State<AppState>,
    Path((id, goal)): Path<(String, u64)>,
    Query(q): Query<GateQuery>,
) -> ApiResult<Json<Value>> {
    let team = team_of(&state, &id)?;
    let gate = state
        .teams
        .boards
        .read(&team.project, |b| {
            b.goal(goal)
                .map(|g| g.review.as_ref().and_then(|r| r.gate.clone()))
        })
        .ok_or_else(|| board_error(BoardError::NoGoal(goal)))?
        .ok_or_else(|| {
            ApiError::not_found(
                "gate_not_run",
                format!("No checks ran on goal {goal}'s whole change."),
            )
        })?;
    let page = super::gate::whole_log_path(&state, &team.id, goal, gate.run).and_then(|p| {
        crate::machines::work::output::read_page(
            &p,
            q.from.unwrap_or(-(GATE_PAGE as i64)),
            q.max.unwrap_or(GATE_PAGE),
        )
        .ok()
    });
    Ok(Json(json!({ "gate": gate, "log": page })))
}

/// `DELETE /api/teams/{id}/goals/{goal}/gate` → the goal: the run of the
/// checks on its whole change stops (one that waits ends at once, one that
/// runs has its processes ended), and its final review goes on without it.
pub async fn cancel_goal_gate(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Path((id, goal)): Path<(String, u64)>,
) -> ApiResult<Json<Goal>> {
    let team = team_of(&state, &id)?;
    if !state
        .teams
        .boards
        .read(&team.project, |b| b.goal(goal).is_some())
    {
        return Err(board_error(BoardError::NoGoal(goal)));
    }
    let by = who(&state, &ctx);
    if !super::gate::cancel_whole(&state, &team, goal, &by).await {
        return Err(ApiError::conflict(
            "gate_not_running",
            format!("No checks run on goal {goal}'s whole change, nor wait to."),
        ));
    }
    audit(
        &state,
        &ctx,
        "team.gate.cancel",
        json!({ "team": id, "goal": goal }),
    );
    state
        .teams
        .boards
        .read(&team.project, |b| b.goal(goal).map(|g| b.shown_goal(g)))
        .map(Json)
        .ok_or_else(|| board_error(BoardError::NoGoal(goal)))
}

/// `goal` as the screens are given it ([`super::board::Board::shown_goal`]):
/// with its plan's revision while it is in planning.
fn shown(state: &AppState, team: &Team, goal: &Goal) -> Goal {
    state
        .teams
        .boards
        .read(&team.project, |b| b.shown_goal(goal))
}

/// `POST /api/teams/{id}/goals {title, brief?, planRef?, status?, after?}`
/// → `201` the goal; the lead hears of it (and starts for it) as of the
/// brief.
pub async fn create_goal(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Body(body): Body<Value>,
) -> ApiResult<Response> {
    let team = team_of(&state, &id)?;
    super::mcp::strict_goal_status(&body)
        .map_err(|m| ApiError::unprocessable("invalid_goal", m))?;
    let draft: GoalDraft = serde_json::from_value(body)
        .map_err(|e| ApiError::unprocessable("invalid_goal", e.to_string()))?;
    let actor = Actor::User(who(&state, &ctx));
    // A goal the user sets active has its plan approved from the start.
    let rule = super::delegation::goal_rule(&state, &team, None, draft.status, false).await;
    let change = state
        .teams
        .boards
        .mutate(&team.project, |b| {
            b.create_goal(draft, &actor, &rule, now_ms())
        })
        .map_err(goal_error)?;
    let goal = change.goal.clone();
    audit(
        &state,
        &ctx,
        "team.goal.create",
        json!({ "team": id, "goal": goal.id }),
    );
    note_device_action(
        &state,
        &ctx,
        &format!("added goal {} to the team on {}", goal.id, team.label),
    );
    super::delegation::on_goal_change(&state, &id, change).await;
    Ok((StatusCode::CREATED, Json(shown(&state, &team, &goal))).into_response())
}

/// `PATCH /api/teams/{id}/goals/{goal} {title?, brief?, status?, planRef?,
/// report?, pullRequest?, ruling?, after?}` → the goal: edit it, put it
/// after other goals, approve its plan (status active, from planning: its
/// tasks start, once what it comes after is done), close it (done, with a
/// report — the user may whatever its final review and finish step say;
/// its finish is recorded as Mother Claude finds it) or cancel it (its open
/// tasks with it).
pub async fn patch_goal(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Path((id, goal)): Path<(String, u64)>,
    Body(body): Body<Value>,
) -> ApiResult<Json<Goal>> {
    let team = team_of(&state, &id)?;
    super::mcp::strict_goal_status(&body)
        .map_err(|m| ApiError::unprocessable("invalid_goal", m))?;
    let patch: GoalPatch = serde_json::from_value(body)
        .map_err(|e| ApiError::unprocessable("invalid_goal", e.to_string()))?;
    let actor = Actor::User(who(&state, &ctx));
    let ordered = patch.after.is_some();
    let rule = super::delegation::goal_rule(&state, &team, Some(goal), patch.status, ordered).await;
    let (change, settled) = state
        .teams
        .boards
        .mutate_settled(&team.project, |b| {
            b.update_goal(goal, patch, &actor, &rule, now_ms())
        })
        .map_err(goal_error)?;
    let out = change.goal.clone();
    let approved = change.is(GoalChangeKind::Status)
        && change.before == GoalStatus::Planning
        && out.status == GoalStatus::Active;
    let closed = change.is(GoalChangeKind::Status) && out.status == GoalStatus::Done;
    audit(
        &state,
        &ctx,
        if approved {
            "team.goal.approve"
        } else if closed {
            "team.goal.done"
        } else {
            "team.goal.update"
        },
        json!({
            "team": id,
            "goal": goal,
            "status": out.status.as_str(),
            "tasks": change.tasks.iter().map(|c| c.task.id).collect::<Vec<_>>(),
        }),
    );
    note_device_action(
        &state,
        &ctx,
        &if approved {
            format!(
                "approved the plan of goal {goal} of the team on {}",
                team.label
            )
        } else {
            format!("changed goal {goal} of the team on {}", team.label)
        },
    );
    super::delegation::on_goal_change(&state, &id, change).await;
    super::delegation::on_changes(&state, &id, settled).await;
    Ok(Json(shown(&state, &team, &out)))
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct DecisionsQuery {
    pub goal: Option<u64>,
    pub task: Option<u64>,
}

/// `GET /api/teams/{id}/decisions?goal=&task=` → `{decisions: [Decision]}`:
/// the rulings recorded on the team's board, oldest first — those on a goal
/// (given on it, or on a task of it then) or on a task, when named.
pub async fn list_decisions(
    Authed(_ctx): Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(q): Query<DecisionsQuery>,
) -> ApiResult<Json<Value>> {
    let team = team_of(&state, &id)?;
    let decisions: Vec<Decision> = state.teams.boards.read(&team.project, |b| {
        b.decisions_for(q.goal, q.task)
            .into_iter()
            .cloned()
            .collect()
    });
    Ok(Json(json!({ "decisions": decisions })))
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SendBackBody {
    /// What to change in the plan.
    pub note: String,
}

/// `POST /api/teams/{id}/goals/{goal}/send-back {note}` → the goal: the
/// plan the lead asked the user to approve goes back to it with what to
/// change (`409 goal_conflict` when none waits).
pub async fn send_back_goal(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Path((id, goal)): Path<(String, u64)>,
    Body(body): Body<SendBackBody>,
) -> ApiResult<Json<Goal>> {
    let team = team_of(&state, &id)?;
    let actor = Actor::User(who(&state, &ctx));
    let change = state
        .teams
        .boards
        .mutate(&team.project, |b| {
            b.send_back(goal, &body.note, &actor, now_ms())
        })
        .map_err(goal_error)?;
    let out = change.goal.clone();
    audit(
        &state,
        &ctx,
        "team.goal.send_back",
        json!({ "team": id, "goal": goal }),
    );
    note_device_action(
        &state,
        &ctx,
        &format!(
            "sent the plan of goal {goal} of the team on {} back",
            team.label
        ),
    );
    super::delegation::on_goal_change(&state, &id, change).await;
    Ok(Json(shown(&state, &team, &out)))
}

/// `POST /api/teams/{id}/goals/{goal}/questions/{q} {picked?, text?}` → the
/// goal: the user's answer to a question the lead asked on it — the options
/// picked (their numbers, from 1) and what they wrote (`404
/// question_not_found`; `409 goal_conflict` once it is answered or
/// withdrawn, or its goal ended; `422 invalid_goal` for an answer it does
/// not take). The lead hears it.
pub async fn answer_question(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Path((id, goal, q)): Path<(String, u64, u64)>,
    Body(body): Body<AnswerDraft>,
) -> ApiResult<Json<Goal>> {
    let team = team_of(&state, &id)?;
    let actor = Actor::User(who(&state, &ctx));
    let change = state
        .teams
        .boards
        .mutate(&team.project, |b| {
            b.answer_question(goal, q, body, &actor, now_ms())
        })
        .map_err(goal_error)?;
    let out = change.goal.clone();
    audit(
        &state,
        &ctx,
        "team.goal.answer",
        json!({ "team": id, "goal": goal, "question": q }),
    );
    note_device_action(
        &state,
        &ctx,
        &format!(
            "answered question {q} on goal {goal} of the team on {}",
            team.label
        ),
    );
    super::delegation::on_goal_change(&state, &id, change).await;
    Ok(Json(shown(&state, &team, &out)))
}

// ─────────────────────────────── the thread ───────────────────────────────

/// `GET /api/teams/{id}/messages` → `{messages: [Message]}`: what the
/// team's roles and the user wrote to each other, oldest first (the last
/// 200).
pub async fn list_messages(
    Authed(_ctx): Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    let team = team_of(&state, &id)?;
    Ok(Json(
        json!({ "messages": state.teams.threads.messages(&team.id) }),
    ))
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MessageBody {
    /// A role's id, `lead`, or `all`.
    pub to: String,
    pub text: String,
    /// The task it is about.
    pub task: Option<u64>,
}

/// `POST /api/teams/{id}/messages {to, text, task?}` → `201 {message,
/// delivered, waiting?, skipped?}`: the user writes to a role, to the lead
/// or to every role. A role that runs without permission prompts takes it
/// only from a caller with the dangerous right; to every role, such roles
/// are left out and named in `skipped`.
pub async fn post_message(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Body(body): Body<MessageBody>,
) -> ApiResult<Response> {
    use super::delegation::{Author, SendError};
    let team = team_of(&state, &id)?;
    let from = Author::User(who(&state, &ctx));
    let sent = super::delegation::message(
        &state,
        &team,
        &from,
        &body.to,
        &body.text,
        body.task,
        ctx.may_dangerous(),
    )
    .await
    .map_err(|e| match &e {
        SendError::Stopped => ApiError::conflict("team_stopped", e.to_string()),
        SendError::Invalid(_) => ApiError::unprocessable("invalid_message", e.to_string()),
        SendError::Denied(_) => ApiError::forbidden("denied", e.to_string()),
        SendError::Dangerous(_) => ApiError::dangerous_blocked(e.to_string()),
        SendError::TooMany(secs) => ApiError::too_many_requests(*secs, e.to_string()),
    })?;
    if !sent.ungated.is_empty() {
        ctx.note_dangerous("Writing to a team role that runs without permission prompts");
    }
    // The text stays out of the audit: its SHA-256 only.
    audit(
        &state,
        &ctx,
        "team.message",
        json!({
            "team": id,
            "to": sent.message.to,
            "task": sent.message.task,
            "message": sent.message.id,
            "textSha256": crate::claude::secrets::sha256_hex(sent.message.text.as_bytes()),
            "delivered": sent.delivered,
            "waiting": sent.waiting.iter().map(|w| w.role.clone()).collect::<Vec<_>>(),
        }),
    );
    note_device_action(
        &state,
        &ctx,
        &format!("wrote in the thread of the team on {}", team.label),
    );
    Ok((StatusCode::CREATED, Json(sent)).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_saved_template_keeps_none_of_the_lists_own_fields() {
        let listed = json!({
            "id": "mine", "name": "Mine", "roles": [], "builtin": false,
            "report": {"errors": [], "warnings": []}, "revisions": 3, "notes": "kept",
        });
        for body in [listed.clone(), json!({ "template": listed })] {
            let t = template_from(body).expect("a template");
            assert_eq!(t.id, "mine");
            let back = serde_json::to_value(&t).unwrap();
            for field in ["builtin", "report", "revisions"] {
                assert!(back.get(field).is_none(), "{field} kept: {back}");
            }
            // A field of the template's own that this version does not know
            // is kept, as ever.
            assert_eq!(back["notes"], "kept");
        }
        assert!(template_from(json!([1])).is_err());
    }

    #[test]
    fn a_folder_on_another_computer_is_a_full_plain_path_as_that_computer_writes_one() {
        let ok = |raw: &str, os: &str| folder_there(raw, os).expect(raw);
        assert_eq!(ok("D:\\dev\\api\\", "windows"), "D:\\dev\\api");
        assert_eq!(ok("d:/dev//api", "windows"), "D:\\dev\\api");
        assert_eq!(ok(" /Users/me/api/ ", "macos"), "/Users/me/api");
        assert_eq!(ok("/srv/api", "linux"), "/srv/api");
        // A computer that never said its system: as the path is written.
        assert_eq!(ok("C:\\api", ""), "C:\\api");
        assert_eq!(ok("/api", ""), "/api");
        // Not a full path, not that computer's kind of path, or one that
        // climbs: said in words a person can act on.
        for (raw, os, why) in [
            ("api", "macos", "api is not a full path"),
            ("~/api", "macos", "~/api is not a full path"),
            ("api", "", "api is not a full path"),
            (
                "/Users/me/api",
                "windows",
                "/Users/me/api is not a Windows path (one like D:\\dev or \\\\server\\share)",
            ),
            (
                "D:\\dev",
                "macos",
                "D:\\dev is not a macOS or Linux path (one like /Users/me/dev)",
            ),
            (
                "/Users/me/../other",
                "macos",
                "/Users/me/../other names . or ..",
            ),
            (
                "D:\\dev\\.\\api",
                "windows",
                "D:\\dev\\.\\api names . or ..",
            ),
        ] {
            assert_eq!(
                folder_there(raw, os),
                Err(why.to_string()),
                "{raw} on {os:?}"
            );
        }
        assert!(folder_there("/a\u{7}b", "macos").is_err());
        assert!(folder_there(&format!("/{}", "a".repeat(5000)), "macos").is_err());
    }
}
