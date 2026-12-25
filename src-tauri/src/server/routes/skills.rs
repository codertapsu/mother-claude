//! `/api/skills…`: skills for one session, a project or every session
//! (docs/SKILLS.md, `claude::skills`). Reading is for any signed-in caller.
//! Every change — reading a new skill in too, which asks GitHub — needs the
//! dangerous right: a skill tells Claude what to do, and may bring programs
//! and commands of its own. A paired computer reaches them with its
//! `control` grant and that right (`machines::routes::peer_route_grant`).
//!
//! Each change is audited: the skill's name, the level and the session,
//! never a path or its text.

use axum::extract::{Path, Query, State};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use super::Body;
use crate::claude::skills::{self, live, source::Source, Done, Place};
use crate::server::auth::{require_dangerous, require_dangerous_unless_dry, Authed};
use crate::server::context::ClientContext;
use crate::server::devices::audit::AuditEntry;
use crate::server::error::{ApiError, ApiResult};
use crate::state::AppState;

/// The largest body: a skill's files in base64, with the JSON around them.
pub const SKILL_BODY_MAX: usize = 16 * 1024 * 1024;

const CHANGING: &str = "Changing skills";

/// A place in a query (`?level=&session=|project=|account=`).
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct PlaceQuery {
    pub level: String,
    pub session: Option<String>,
    pub project: Option<String>,
    pub account: Option<String>,
    /// The skill (its folder's name).
    pub name: String,
    /// One file of it.
    pub path: Option<String>,
}

impl PlaceQuery {
    fn place(&self) -> ApiResult<Place> {
        let missing = || ApiError::unprocessable("invalid_place", "Say where the skill is.");
        match self.level.as_str() {
            "session" => Ok(Place::Session {
                session: self.session.clone().ok_or_else(missing)?,
            }),
            "project" => Ok(Place::Project {
                project: self.project.clone().ok_or_else(missing)?,
            }),
            "everywhere" => Ok(Place::Everywhere {
                account: self.account.clone(),
            }),
            _ => Err(missing()),
        }
    }
}

fn audit(state: &AppState, ctx: &ClientContext, action: &str, done: &Done) {
    let session = match &done.place {
        Place::Session { session } => Some(session),
        _ => None,
    };
    state.devices.audit.record(AuditEntry {
        detail: Some(json!({
            "skill": done.name,
            "level": done.place.level(),
            "from": done.from.as_ref().map(Place::level),
            "session": session,
        })),
        ..AuditEntry::from_ctx(ctx, action)
    });
}

/// Run something to its end, also when whoever asked is gone meanwhile (a
/// phone that lost its network).
async fn to_the_end<T: Send + 'static>(
    work: impl std::future::Future<Output = ApiResult<T>> + Send + 'static,
) -> ApiResult<T> {
    let done = crate::orchestration::launcher::to_the_end(work).await;
    done.ok_or_else(|| ApiError::internal("Mother Claude stopped before the change was finished."))?
}

/// Run a change to its end: files, the sessions it is for, the audit line.
async fn finish(
    state: &AppState,
    ctx: ClientContext,
    action: &'static str,
    work: impl std::future::Future<Output = ApiResult<Done>> + Send + 'static,
) -> ApiResult<Json<Value>> {
    let st = state.clone();
    let done = to_the_end(async move {
        let done = work.await?;
        audit(&st, &ctx, action, &done);
        Ok(done)
    });
    Ok(Json(json!(done.await?)))
}

/// `GET /api/skills` → `{everywhere, projects, folders, sessions, changes}`.
pub async fn list(Authed(_): Authed, State(state): State<AppState>) -> ApiResult<Json<Value>> {
    Ok(Json(skills::overview(&state).await?))
}

/// `GET /api/sessions/{id}/skills` → `{own, project, everywhere}`.
pub async fn of_session(
    Authed(_): Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<Json<Value>> {
    Ok(Json(skills::of_session(&state, &id).await?))
}

/// `GET /api/skills/skill?level=&…&name=`: one skill with everything in it.
pub async fn one(
    Authed(_): Authed,
    State(state): State<AppState>,
    Query(q): Query<PlaceQuery>,
) -> ApiResult<Json<Value>> {
    let look = skills::look_at(&state, &q.place()?, &q.name).await?;
    Ok(Json(json!(look)))
}

/// `GET /api/skills/file?level=&…&name=&path=`: one of its files, as text.
pub async fn file(
    Authed(_): Authed,
    State(state): State<AppState>,
    Query(q): Query<PlaceQuery>,
) -> ApiResult<Json<Value>> {
    let path = q.path.clone().unwrap_or_default();
    let file = skills::file_at(&state, &q.place()?, &q.name, &path).await?;
    Ok(Json(file))
}

/// `GET /api/skills/files?level=&…&name=`: all of them, for another computer.
pub async fn files(
    Authed(_): Authed,
    State(state): State<AppState>,
    Query(q): Query<PlaceQuery>,
) -> ApiResult<Json<Value>> {
    let files = skills::files_at(&state, &q.place()?, &q.name).await?;
    Ok(Json(files))
}

/// `POST /api/skills/read {from: files|zip|github|written, …}` → `{read,
/// skills, more}`: what there is in it, held for half an hour. Nothing is
/// added yet.
pub async fn read(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Body(source): Body<Source>,
) -> ApiResult<Json<Value>> {
    // It adds nothing yet: no notice of a dangerous action.
    require_dangerous_unless_dry(&ctx, CHANGING, true)?;
    Ok(Json(skills::source::read(&state, source).await?))
}

/// `GET /api/skills/read/{read}/{index}`: one skill that was read, with
/// everything in it.
pub async fn read_skill(
    Authed(_): Authed,
    State(state): State<AppState>,
    Path((read, index)): Path<(String, usize)>,
) -> ApiResult<Json<Value>> {
    Ok(Json(state.skills.read.look(&read, index)?))
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct FileQuery {
    pub path: String,
}

/// `GET /api/skills/read/{read}/{index}/file?path=`: one of its files.
pub async fn read_file(
    Authed(_): Authed,
    State(state): State<AppState>,
    Path((read, index)): Path<(String, usize)>,
    Query(q): Query<FileQuery>,
) -> ApiResult<Json<Value>> {
    Ok(Json(state.skills.read.file(&read, index, &q.path)?))
}

#[derive(Debug, Deserialize)]
pub struct AddBody {
    /// `POST /api/skills/read`'s, and which of its skills.
    pub read: String,
    #[serde(default)]
    pub index: usize,
    pub name: String,
    pub place: Place,
    /// Over the one that is there with this name.
    #[serde(default)]
    pub replace: bool,
}

/// `POST /api/skills {read, index?, name, place, replace?}`: add a skill that
/// was read. `409 skill_exists` until `replace`.
pub async fn add(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Body(b): Body<AddBody>,
) -> ApiResult<Json<Value>> {
    require_dangerous(&ctx, CHANGING)?;
    let st = state.clone();
    finish(&state, ctx, "skill.added", async move {
        skills::add(&st, &b.read, b.index, &b.name, &b.place, b.replace).await
    })
    .await
}

#[derive(Debug, Deserialize)]
pub struct EditBody {
    pub place: Place,
    pub name: String,
    /// The skill as it was read (`GET /api/skills/skill`).
    pub rev: String,
    /// Its new `SKILL.md`.
    pub text: String,
}

/// `PUT /api/skills/skill {place, name, rev, text}`: `409 skill_changed` when
/// it is another one by now.
pub async fn edit(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Body(b): Body<EditBody>,
) -> ApiResult<Json<Value>> {
    require_dangerous(&ctx, CHANGING)?;
    let st = state.clone();
    finish(&state, ctx, "skill.edited", async move {
        skills::edit(&st, &b.place, &b.name, &b.rev, &b.text).await
    })
    .await
}

#[derive(Debug, Deserialize)]
pub struct MoveBody {
    pub from: Place,
    pub name: String,
    pub to: Place,
    /// It stays where it is, too.
    #[serde(default)]
    pub keep: bool,
    #[serde(default)]
    pub replace: bool,
}

/// `POST /api/skills/move {from, name, to, keep?, replace?}`: make it apply
/// somewhere else.
pub async fn move_to(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Body(b): Body<MoveBody>,
) -> ApiResult<Json<Value>> {
    require_dangerous(&ctx, CHANGING)?;
    let st = state.clone();
    finish(&state, ctx, "skill.moved", async move {
        skills::move_to(&st, &b.from, &b.name, &b.to, b.keep, b.replace).await
    })
    .await
}

#[derive(Debug, Deserialize)]
pub struct RemoveBody {
    pub place: Place,
    pub name: String,
}

/// `POST /api/skills/remove {place, name}`.
pub async fn remove(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Body(b): Body<RemoveBody>,
) -> ApiResult<Json<Value>> {
    require_dangerous(&ctx, CHANGING)?;
    let st = state.clone();
    finish(&state, ctx, "skill.removed", async move {
        skills::remove(&st, &b.place, &b.name).await
    })
    .await
}

#[derive(Debug, Deserialize)]
pub struct UndoBody {
    pub change: String,
}

/// `POST /api/skills/undo {change}`.
pub async fn undo(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Body(b): Body<UndoBody>,
) -> ApiResult<Json<Value>> {
    require_dangerous(&ctx, CHANGING)?;
    let st = state.clone();
    finish(&state, ctx, "skill.undone", async move {
        skills::undo(&st, &b.change).await
    })
    .await
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct LoadBody {
    /// Also when that changes the session's MCP servers.
    pub force: bool,
}

/// `POST /api/sessions/{id}/skills/load {force?}`: load a running session's
/// own skills now.
pub async fn load(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Body(b): Body<LoadBody>,
) -> ApiResult<Json<Value>> {
    require_dangerous(&ctx, CHANGING)?;
    let view = to_the_end(async move {
        live::may_have(&state, &id).await?;
        live::load(&state, &id, b.force).await;
        state.broadcast(crate::state::ServerEvent::Skills);
        skills::of_session(&state, &id).await
    });
    Ok(Json(view.await?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_query_says_where_a_skill_is() {
        let q = |level: &str| PlaceQuery {
            level: level.into(),
            project: Some("/p".into()),
            ..Default::default()
        };
        assert_eq!(
            q("project").place().unwrap(),
            Place::Project {
                project: "/p".into()
            }
        );
        assert_eq!(
            q("everywhere").place().unwrap(),
            Place::Everywhere { account: None }
        );
        assert!(q("session").place().is_err(), "which one?");
        assert!(q("").place().is_err());
    }
}
