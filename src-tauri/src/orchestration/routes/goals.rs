//! The board's goals: their plans, their checks, their final review, the
//! lead's questions; and the decisions the board keeps.

use super::tasks::{diff_asked, go_on_without, GateQuery, SkipBody};
use super::*;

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
    super::super::work::goal_diff(&state, &team, goal, &asked)
        .await
        .map(Json)
        .map_err(super::super::work::DiffError::into_api)
}

/// `POST /api/teams/{id}/goals/{goal}/review` (a verdict, as on a task) →
/// the goal: the user's verdict on the goal's whole change at any stage of
/// its final review (`Board::review_goal`; docs/TEAMS.md "Finishing a
/// goal").
pub async fn review_goal(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Path((id, goal)): Path<(String, u64)>,
    Body(draft): Body<super::super::board::VerdictDraft>,
) -> ApiResult<Json<Goal>> {
    let team = team_of(&state, &id)?;
    goal_verdict(&state, &ctx, &team, goal, draft)
        .await
        .map(Json)
}

/// The user's verdict in goal `g`'s final review: recorded, audited, and
/// what it sets off.
pub(super) async fn goal_verdict(
    state: &AppState,
    ctx: &ClientContext,
    team: &Team,
    g: u64,
    draft: super::super::board::VerdictDraft,
) -> ApiResult<Goal> {
    let actor = Actor::User(who(state, ctx));
    let rule = team.review_rule();
    // What the goal's sheet showed: the change up to the branch as it is.
    let head = super::super::delegation::branch_tip(state, team).await;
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
    super::super::delegation::on_goal_change(state, &team.id, change).await;
    super::super::delegation::on_changes(state, &team.id, settled).await;
    Ok(shown(state, team, &out))
}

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

/// `GET /api/teams/{id}/goals/{goal}/gate?check=&from=&max=` → the last run
/// of the checks on the goal's whole change and a page of its log, as a
/// task's.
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
    let page = q.page(&state, &team, GateOf::Goal(goal), &gate);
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
    if !super::super::gate::cancel_whole(&state, &team, goal, &by).await {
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

/// `POST /api/teams/{id}/goals/{goal}/gate/skip {machine}` → the goal: the
/// checks on its whole change go on without a computer that keeps them
/// waiting, as a task's (`…/tasks/{task}/gate/skip`). The goal keeps that
/// for good.
pub async fn skip_goal_gate(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Path((id, goal)): Path<(String, u64)>,
    Body(body): Body<SkipBody>,
) -> ApiResult<Json<Goal>> {
    let team = team_of(&state, &id)?;
    go_on_without(&state, &ctx, &team, GateOf::Goal(goal), &body.machine).await?;
    state
        .teams
        .boards
        .read(&team.project, |b| b.goal(goal).map(|g| b.shown_goal(g)))
        .map(Json)
        .ok_or_else(|| board_error(BoardError::NoGoal(goal)))
}

/// The file `n` (from 1) of what `check` made of goal `goal`, and where it
/// is: `404 package_not_found` once the goal names none, or it is gone.
fn package_of(
    state: &AppState,
    team: &Team,
    goal: u64,
    check: &str,
    n: usize,
) -> ApiResult<(std::path::PathBuf, super::super::board::PackageFile)> {
    super::super::gate::package_file(state, team, goal, check, n).ok_or_else(|| {
        ApiError::not_found(
            "package_not_found",
            format!("Goal {goal} has no such file, or it is no longer kept."),
        )
    })
}

/// `GET /api/teams/{id}/goals/{goal}/packages/{check}/{n}` → the `n`th file
/// (from 1) of what a check on the goal's whole change made, to save: never
/// shown, its bytes as they came.
pub async fn get_package(
    Authed(_ctx): Authed,
    State(state): State<AppState>,
    Path((id, goal, check, n)): Path<(String, u64, String, usize)>,
) -> ApiResult<Response> {
    use tokio::io::AsyncReadExt;
    let team = team_of(&state, &id)?;
    let (path, file) = package_of(&state, &team, goal, &check, n)?;
    let open = tokio::fs::File::open(&path)
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    let bytes = futures_util::stream::try_unfold(open, |mut f| async move {
        let mut part = vec![0u8; 256 * 1024];
        let read = f.read(&mut part).await?;
        part.truncate(read);
        let next = (read > 0).then(|| (axum::body::Bytes::from(part), f));
        Ok::<_, std::io::Error>(next)
    });
    Ok((
        [
            (header::CONTENT_TYPE, "application/octet-stream".to_string()),
            (header::CONTENT_LENGTH, file.size.to_string()),
            (header::CONTENT_DISPOSITION, saved_as(file.name())),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_string()),
            (header::CACHE_CONTROL, "no-store".to_string()),
        ],
        axum::body::Body::from_stream(bytes),
    )
        .into_response())
}

/// The header that has a browser save what it gets as `name`: in ASCII, and
/// as it is (RFC 6266).
fn saved_as(name: &str) -> String {
    let plain: String = name
        .chars()
        .map(|c| match c {
            ' '..='~' if !matches!(c, '"' | '\\' | '%') => c,
            _ => '_',
        })
        .collect();
    let whole: String = name
        .bytes()
        .map(|b| match b {
            b'0'..=b'9' | b'A'..=b'Z' | b'a'..=b'z' | b'-' | b'.' | b'_' | b'~' => {
                char::from(b).to_string()
            }
            b => format!("%{b:02X}"),
        })
        .collect();
    format!("attachment; filename=\"{plain}\"; filename*=UTF-8''{whole}")
}

/// `POST /api/teams/{id}/goals/{goal}/packages/{check}/{n}/reveal` → `204`:
/// that file selected in Finder or File Explorer on this computer. Mother
/// Claude never opens one itself.
pub async fn reveal_package(
    DesktopOnly(_ctx): DesktopOnly,
    State(state): State<AppState>,
    Path((id, goal, check, n)): Path<(String, u64, String, usize)>,
) -> ApiResult<StatusCode> {
    use crate::claude::reveal::Target;
    let team = team_of(&state, &id)?;
    let (path, _) = package_of(&state, &team, goal, &check, n)?;
    let shown = tokio::task::spawn_blocking(move || state.reveal.reveal(&Target::File(path)))
        .await
        .map_err(|e| ApiError::internal(e.to_string()))?;
    shown.map_err(|e| ApiError::internal(format!("The file manager could not be opened: {e}")))?;
    Ok(StatusCode::NO_CONTENT)
}

/// `goal` as the screens are given it ([`super::super::board::Board::shown_goal`]):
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
    super::super::mcp::strict_goal_status(&body)
        .map_err(|m| ApiError::unprocessable("invalid_goal", m))?;
    let draft: GoalDraft = serde_json::from_value(body)
        .map_err(|e| ApiError::unprocessable("invalid_goal", e.to_string()))?;
    let actor = Actor::User(who(&state, &ctx));
    // A goal the user sets active has its plan approved from the start.
    let rule = super::super::delegation::goal_rule(&state, &team, None, draft.status, false).await;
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
    super::super::delegation::on_goal_change(&state, &id, change).await;
    Ok((StatusCode::CREATED, Json(shown(&state, &team, &goal))).into_response())
}

/// `PATCH /api/teams/{id}/goals/{goal} {title?, brief?, status?, planRef?,
/// report?, pullRequest?, ruling?, after?}` → the goal: edit it, put it
/// after other goals, approve its plan (status active, from planning: its
/// tasks start, once what it comes after is done), close it (done, with a
/// report — the user may whatever its final review and finish step say;
/// its finish is recorded as Mother Claude finds it) or cancel it (its open
/// tasks with it; `409 confirm_links`, with `links`, while another team
/// waits for it or works on a task of it, until `confirmLinks`).
pub async fn patch_goal(
    Authed(ctx): Authed,
    State(state): State<AppState>,
    Path((id, goal)): Path<(String, u64)>,
    Body(mut body): Body<Value>,
) -> ApiResult<Json<Goal>> {
    let team = team_of(&state, &id)?;
    let confirmed = links_confirmed(&mut body);
    super::super::mcp::strict_goal_status(&body)
        .map_err(|m| ApiError::unprocessable("invalid_goal", m))?;
    let patch: GoalPatch = serde_json::from_value(body)
        .map_err(|e| ApiError::unprocessable("invalid_goal", e.to_string()))?;
    if patch.status == Some(GoalStatus::Cancelled) {
        super::super::links::check_goal(&state, &team, goal, confirmed)?;
    }
    let actor = Actor::User(who(&state, &ctx));
    let ordered = patch.after.is_some();
    let rule =
        super::super::delegation::goal_rule(&state, &team, Some(goal), patch.status, ordered).await;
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
    super::super::delegation::on_goal_change(&state, &id, change).await;
    super::super::delegation::on_changes(&state, &id, settled).await;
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
    super::super::delegation::on_goal_change(&state, &id, change).await;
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
    super::super::delegation::on_goal_change(&state, &id, change).await;
    Ok(Json(shown(&state, &team, &out)))
}

#[cfg(test)]
mod tests {
    use super::saved_as;

    #[test]
    fn a_file_is_saved_by_its_name_whatever_is_in_it() {
        assert_eq!(
            saved_as("app 1.0.msi"),
            "attachment; filename=\"app 1.0.msi\"; filename*=UTF-8''app%201.0.msi"
        );
        assert_eq!(
            saved_as("a\"\r\nb%.é"),
            "attachment; filename=\"a___b_._\"; filename*=UTF-8''a%22%0D%0Ab%25.%C3%A9"
        );
    }
}
