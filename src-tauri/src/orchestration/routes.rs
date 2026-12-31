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
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::board::{
    Actor, AnswerDraft, BoardError, Decision, GateOf, GateRun, GateStep, Goal, GoalChangeKind,
    GoalDraft, GoalPatch, GoalStatus, TaskDraft, TaskPatch, TaskStatus,
};
use super::computers;
use super::teams::{self, RoleOverride, Starter, Team, TeamFolder};
use super::templates::{self, Check, Template, TemplateError, GATE_CHECK};
use crate::claude::model::Assistant;
use crate::claude::owned::{self, Caller, EFFORT_LEVELS, PERMISSION_MODES};
use crate::server::auth::{note_device_action, require_dangerous, Authed, DesktopOnly, ManageData};
use crate::server::context::{ClientContext, Principal};
use crate::server::devices::audit::AuditEntry;
use crate::server::error::{ApiError, ApiResult};
use crate::server::routes::Body;
use crate::state::AppState;

mod application;
mod goals;
mod library;
mod roles;
mod running;
mod sheet;
mod start;
mod tasks;
mod thread;

use application::{pause_application, stop_application, unpause_application};
use goals::{
    answer_question, cancel_goal_gate, create_goal, get_goal, get_goal_gate, get_package,
    goal_diff, list_decisions, list_goals, patch_goal, reveal_package, review_goal, send_back_goal,
    skip_goal_gate,
};
use library::{
    create_template, delete_template, duplicate_template, get_revision, list_revisions,
    list_templates, put_template, restore_revision, validate_template,
};
use roles::{release_role, start_role, stop_role, take_role};
use running::{
    delete_team, get_team, list_teams, observed, pause_team, quick_team, resume_team, spread_team,
    stop_sessions, stop_team, unpause_team,
};
pub(super) use sheet::{template_of, SheetBody};
pub(super) use start::FolderBody;
pub(super) use start::{check_role_place, confirm_gate};
use start::{start_team, who_runs};
use tasks::{
    cancel_gate, create_task, get_gate, get_task, list_tasks, open_deliverable, patch_task,
    reveal_deliverable, review_task, run_gate, skip_gate, task_deliverable, task_diff,
};
use thread::{list_messages, post_message};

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
        .route("/teams/assistants", post(who_runs))
        .route("/teams/tools", post(super::outside::before_start))
        .route("/teams/models", post(sheet::models))
        .route("/teams/projects", post(super::projects::create))
        .route("/teams/copies", post(super::copies::create))
        .route("/teams/{id}", get(get_team).delete(delete_team))
        .route(
            "/teams/{id}/link",
            axum::routing::patch(super::links::change),
        )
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
            "/teams/{id}/team-requests",
            get(super::links::list_requests),
        )
        .route(
            "/teams/{id}/team-requests/{request}",
            axum::routing::post(super::links::decide_request),
        )
        .route(
            "/teams/{id}/role-requests/{request}",
            post(super::requests::decide),
        )
        .route(
            "/teams/{id}/sources",
            axum::routing::put(super::sources::put),
        )
        .route(
            "/teams/{id}/tools",
            get(super::outside::list).put(super::outside::put),
        )
        .route("/teams/{id}/spread", axum::routing::put(spread_team))
        .route("/teams/{id}/quick", axum::routing::put(quick_team))
        .route(
            "/teams/{id}/unasked",
            axum::routing::put(super::unasked::put),
        )
        .route("/teams/{id}/roles/{role}/start", post(start_role))
        .route("/teams/{id}/roles/{role}/stop", post(stop_role))
        .route(
            "/teams/{id}/roles/{role}/keep",
            post(super::roster::keep_claude),
        )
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
            "/teams/{id}/tasks/{task}/deliverables/{n}/open",
            get(open_deliverable),
        )
        .route(
            "/teams/{id}/tasks/{task}/deliverables/{n}/reveal",
            post(reveal_deliverable),
        )
        .route(
            "/teams/{id}/tasks/{task}/gate",
            get(get_gate).post(run_gate).delete(cancel_gate),
        )
        .route("/teams/{id}/tasks/{task}/gate/skip", post(skip_gate))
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
        .route("/teams/{id}/goals/{goal}/gate/skip", post(skip_goal_gate))
        .route(
            "/teams/{id}/goals/{goal}/packages/{check}/{n}",
            get(get_package),
        )
        .route(
            "/teams/{id}/goals/{goal}/packages/{check}/{n}/reveal",
            post(reveal_package),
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
        .route("/teams/{id}/application", get(super::application::read))
        .route("/teams/{id}/application/pause", post(pause_application))
        .route("/teams/{id}/application/unpause", post(unpause_application))
        .route("/teams/{id}/application/stop", post(stop_application))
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
/// Whether the body says the person saw what of other teams a cancel
/// touches (`confirmLinks`, taken out of it).
fn links_confirmed(body: &mut Value) -> bool {
    let said = body.as_object_mut().and_then(|o| o.remove("confirmLinks"));
    said.is_some_and(|v| v == true)
}

pub(super) fn who(state: &AppState, ctx: &ClientContext) -> String {
    if let Some(id) = ctx.device_id() {
        return state
            .devices
            .get(id)
            .map(|d| d.name)
            .unwrap_or_else(|| "a paired device".into());
    }
    if let Principal::Peer { machine, .. } = &ctx.principal {
        return crate::machines::peer_name(state, machine);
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
