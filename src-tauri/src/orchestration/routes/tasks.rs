//! The board's tasks: their checks, their change, their verdicts.

use super::goals::goal_verdict;
use super::*;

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
) -> ApiResult<Json<super::super::board::Task>> {
    let team = team_of(&state, &id)?;
    state
        .teams
        .boards
        .read(&team.project, |b| b.get(task).cloned())
        .map(Json)
        .ok_or_else(|| board_error(BoardError::NotFound(task)))
}

/// `GET /api/teams/{id}/tasks/{task}/gate?check=&from=&max=` → the task's
/// last gate run and a page of its log (`from`: a byte, from the end when
/// negative; the last 64 KiB by default) — of the check `check` when that
/// runs on another computer.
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
    let page = q.page(&state, &team, GateOf::Task(task), &gate);
    Ok(Json(json!({ "gate": gate, "log": page })))
}

/// A page of a gate's log, by default.
pub(super) const GATE_PAGE: usize = 64 * 1024;

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct GateQuery {
    /// A check that runs on another computer: its log.
    pub(super) check: Option<String>,
    pub(super) from: Option<i64>,
    pub(super) max: Option<usize>,
}

impl GateQuery {
    /// The page asked for of the log of `of`'s run `gate`.
    pub(super) fn page(
        &self,
        state: &AppState,
        team: &Team,
        of: GateOf,
        gate: &GateRun,
    ) -> Option<crate::machines::work::output::Page> {
        super::super::gate::log_page(
            state,
            &team.id,
            of,
            gate,
            self.check.as_deref(),
            self.from.unwrap_or(-(GATE_PAGE as i64)),
            self.max.unwrap_or(GATE_PAGE),
        )
    }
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
    super::super::delegation::on_change(&state, &id, change).await;
    super::super::delegation::on_changes(&state, &id, settled).await;
    Ok((StatusCode::ACCEPTED, Json(out)).into_response())
}

/// `DELETE /api/teams/{id}/tasks/{task}/gate` → the task: its gate stops
/// (one that waits ends at once, one that runs has its processes ended),
/// and its review goes on without it.
pub async fn cancel_gate(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Path((id, task)): Path<(String, u64)>,
) -> ApiResult<Json<super::super::board::Task>> {
    let team = team_of(&state, &id)?;
    if !state
        .teams
        .boards
        .read(&team.project, |b| b.get(task).is_some())
    {
        return Err(board_error(BoardError::NotFound(task)));
    }
    let by = who(&state, &ctx);
    if !super::super::gate::cancel(&state, &team, task, &by).await {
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

/// The computer to go on without.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct SkipBody {
    /// The paired computer's id, or its name.
    pub(super) machine: String,
}

/// The checks of `of` go on without the computer `named`, which keeps them
/// waiting: `409 gate_not_waiting` when nothing of them waits for it.
pub(super) async fn go_on_without(
    state: &AppState,
    ctx: &ClientContext,
    team: &Team,
    of: GateOf,
    named: &str,
) -> ApiResult<()> {
    let steps = state.teams.boards.read(&team.project, |b| {
        b.gate_run(of).map(|g| g.steps.clone()).unwrap_or_default()
    });
    let named = named.trim();
    let of_it = |s: &&GateStep| {
        s.machine.as_deref() == Some(named) || s.machine_name.eq_ignore_ascii_case(named)
    };
    let step = steps.iter().filter(|s| s.machine.is_some()).find(of_it);
    let Some((machine, name)) = step.and_then(|s| Some((s.machine.clone()?, &s.machine_name)))
    else {
        return Err(ApiError::conflict(
            "gate_not_waiting",
            "None of these checks waits for that computer.",
        ));
    };
    let by = Actor::User(who(state, ctx)).label();
    super::super::gate::go_on_without(state, team, of, &machine, &by)
        .await
        .map_err(|e| match e {
            BoardError::Conflict(m) => ApiError::conflict("gate_not_waiting", m),
            e => board_error(e),
        })?;
    let (what, id) = match of {
        GateOf::Task(t) => ("task", t),
        GateOf::Goal(g) => ("goal", g),
    };
    audit(
        state,
        ctx,
        "team.gate.skip",
        json!({ "team": team.id, what: id, "machine": machine, "computer": name }),
    );
    note_device_action(
        state,
        ctx,
        &format!(
            "went on without the checks on {name} for {what} {id} of the team on {}",
            team.label
        ),
    );
    Ok(())
}

/// `POST /api/teams/{id}/tasks/{task}/gate/skip {machine}` → the task: its
/// checks go on without a computer that keeps them waiting. That is no
/// pass: the task says who decided so, and its review reads it.
pub async fn skip_gate(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Path((id, task)): Path<(String, u64)>,
    Body(body): Body<SkipBody>,
) -> ApiResult<Json<super::super::board::Task>> {
    let team = team_of(&state, &id)?;
    go_on_without(&state, &ctx, &team, GateOf::Task(task), &body.machine).await?;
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
pub(super) fn diff_asked(query: Option<String>) -> ApiResult<super::super::work::Asked> {
    let mut asked = super::super::work::Asked::default();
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
    super::super::work::task_diff(&state, &team, task, &asked)
        .await
        .map(Json)
        .map_err(super::super::work::DiffError::into_api)
}

/// `GET /api/teams/{id}/tasks/{task}/deliverables/{n}` → the `n`th file
/// (from 1) the task names to deliver, as Mother Claude's check at its
/// `task_done` found it: text or an image, or what it is besides
/// (`deliverables::read`).
pub async fn task_deliverable(
    Authed(_ctx): Authed,
    State(state): State<AppState>,
    Path((id, task, n)): Path<(String, u64, usize)>,
) -> ApiResult<Json<Value>> {
    let team = team_of(&state, &id)?;
    super::super::deliverables::read(&state, &team, task, n)
        .await
        .map(Json)
        .map_err(super::super::deliverables::ReadError::into_api)
}

/// `GET /api/teams/{id}/tasks/{task}/deliverables/{n}/open` → `{url, mime,
/// size}`: the address to play or save that file from, whatever its size
/// (`server::media`) — or `{coming: {have, size}}` while it is on its way from
/// another computer: ask again (`deliverables::open`). A read, as the file
/// itself is: a page that waits asks each second.
pub async fn open_deliverable(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Path((id, task, n)): Path<(String, u64, usize)>,
) -> ApiResult<Json<Value>> {
    let team = team_of(&state, &id)?;
    super::super::deliverables::open(&state, &ctx, &team, task, n)
        .await
        .map(Json)
        .map_err(super::super::deliverables::ReadError::into_api)
}

/// `POST /api/teams/{id}/tasks/{task}/deliverables/{n}/reveal` → `204`: that
/// file selected in Finder or File Explorer on this computer, where its
/// role's folder has it (`deliverables::place_of`). Mother Claude never
/// opens one itself.
pub async fn reveal_deliverable(
    DesktopOnly(_ctx): DesktopOnly,
    State(state): State<AppState>,
    Path((id, task, n)): Path<(String, u64, usize)>,
) -> ApiResult<StatusCode> {
    use crate::claude::reveal::Target;
    let team = team_of(&state, &id)?;
    let shown = tokio::task::spawn_blocking(move || {
        super::super::deliverables::place_of(&state, &team, task, n)
            .map(|path| state.reveal.reveal(&Target::File(path)))
    })
    .await
    .map_err(|e| ApiError::internal(e.to_string()))?;
    shown
        .map_err(super::super::deliverables::ReadError::into_api)?
        .map_err(|e| ApiError::internal(format!("The file manager could not be opened: {e}")))?;
    Ok(StatusCode::NO_CONTENT)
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
    super::super::links::resolve(&state, &team, &mut draft)
        .map_err(|m| ApiError::unprocessable("invalid_task", m))?;
    super::super::board::classify_draft(&state, &mut draft).await;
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
    super::super::delegation::on_change(&state, &id, change).await;
    Ok((StatusCode::CREATED, Json(task)).into_response())
}

/// `PATCH /api/teams/{id}/tasks/{task}` (a patch) → the task: reprioritise,
/// reassign, edit, cancel, accept or send back. Cancelling one another team
/// works on: `409 confirm_links` (with `links`) until `confirmLinks`.
pub async fn patch_task(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Path((id, task)): Path<(String, u64)>,
    Body(mut body): Body<Value>,
) -> ApiResult<Json<super::super::board::Task>> {
    let team = team_of(&state, &id)?;
    let confirmed = links_confirmed(&mut body);
    super::super::mcp::strict_status(&body)
        .map_err(|m| ApiError::unprocessable("invalid_task", m))?;
    let patch: TaskPatch = serde_json::from_value(body)
        .map_err(|e| ApiError::unprocessable("invalid_task", e.to_string()))?;
    if let Some(m) = &patch.model {
        owned::validate_model(&m.model)?;
    }
    if patch.status == Some(TaskStatus::Cancelled) {
        super::super::links::check_task(&state, &team, task, confirmed)?;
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
        super::super::delegation::on_change(&state, &id, change).await;
    }
    super::super::delegation::on_changes(&state, &id, settled).await;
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
    Body(draft): Body<super::super::board::VerdictDraft>,
) -> ApiResult<Json<super::super::board::Task>> {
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
    super::super::delegation::on_changes(&state, &id, changes).await;
    super::super::delegation::on_changes(&state, &id, settled).await;
    Ok(Json(out))
}
