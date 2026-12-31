//! What the lead's suggestions at a goal's close would do to its team
//! (docs/TEAMS.md "Suggestions"): each is checked against the team's
//! template as the lead gives it — the role it names, the rounds, the stage
//! or the check, with the template's own — so only a change the team would
//! take waits for the user, and the lead hears at once what it would not.
//! Applying one is the user's own roster edit (`orchestration::roster`),
//! with every check such an edit has, on the team as it is then; dismissing
//! one leaves the team as it is.

use axum::extract::{Path, State};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

use super::board::{Actor, BoardError, Goal, Suggestion, SuggestionKind, SuggestionState};
use super::roster;
use super::routes::{audit, board_error, team_of, who};
use super::teams::{self, Team};
use super::templates::{self, GateRunner, Review, Template};
use crate::claude::registry::now_ms;
use crate::server::auth::{note_device_action, ManageData};
use crate::server::error::{ApiError, ApiResult};
use crate::server::routes::Body;
use crate::state::AppState;

/// `charter` with `line` at its end, as a paragraph of its own.
pub fn appended(charter: &str, line: &str) -> String {
    let charter = charter.trim_end();
    let line = line.trim();
    match charter.is_empty() {
        true => line.to_string(),
        false => format!("{charter}\n\n{line}"),
    }
}

/// Template `t` with suggestion `s` applied: a line at the end of a role's
/// charter, the review rounds set, a stage or a check added after the
/// team's. Refused, with why, when it would change nothing or the template
/// would not take it (a problem [`templates::validate`] finds that `t`
/// does not have).
pub fn applied(t: &Template, s: &Suggestion) -> Result<Template, String> {
    let mut new = t.clone();
    match s.kind {
        SuggestionKind::CharterAppend => {
            let role = s.role.as_deref().unwrap_or_default();
            let Some(r) = new.roles.iter_mut().find(|r| r.id == role) else {
                return Err(format!(
                    "Your team has no role {role:?} (team_roles lists them)."
                ));
            };
            if r.charter.contains(s.text.trim()) {
                return Err(format!("{role}'s charter says this already."));
            }
            r.charter = appended(&r.charter, &s.text);
        }
        SuggestionKind::ReviewRounds => {
            let Some(n) = s.rounds() else {
                return Err("The review rounds are a number.".into());
            };
            if t.task_stages().is_empty() && t.integration.gate_runner != Some(GateRunner::Auto) {
                return Err(
                    "Your team has no review stages its tasks go through and no gate Mother \
                     Claude runs: its review rounds change nothing."
                        .into(),
                );
            }
            if n == t.max_rounds() {
                return Err(format!("Your team's review rounds are {n} already."));
            }
            new.review.get_or_insert_with(Review::default).max_rounds = Some(n);
        }
        SuggestionKind::Stage => {
            let Some(stage) = s.stage() else {
                return Err("The stage is not one a template takes.".into());
            };
            new.review
                .get_or_insert_with(Review::default)
                .stages
                .push(stage);
        }
        SuggestionKind::Check => {
            let Some(check) = s.check() else {
                return Err("The check is not one a template takes.".into());
            };
            new.integration.checks.push(check);
        }
        SuggestionKind::Other => {
            return Err(
                "Mother Claude does not know this kind of suggestion: it cannot be applied.".into(),
            )
        }
    }
    let before = templates::validate(t);
    let after = templates::validate(&new);
    if let Some(e) = after.errors.iter().find(|e| !before.errors.contains(e)) {
        return Err(match e.path.is_empty() {
            true => e.message.clone(),
            false => format!("{}: {}", e.path, e.message),
        });
    }
    Ok(new)
}

/// Whether team `team` would take suggestion `s` (`applied`), and a check
/// it adds is one Mother Claude would run in the team's home folder
/// (`pending::sensitive_command`). The refusal says which and why.
pub fn check(team: &Team, s: &Suggestion) -> Result<(), String> {
    applied(&team.template, s)?;
    if let Some(c) = s.check() {
        let env = crate::pending::DangerEnv::current(Some(&team.project));
        if let Some(why) = crate::pending::sensitive_command(&c.cmd, &env) {
            return Err(format!(
                "Mother Claude would never run the check {}: the command {why}.",
                c.id
            ));
        }
    }
    Ok(())
}

/// What applying a suggestion takes besides (`POST …/apply`).
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ApplyBody {
    /// The SHA-256 of the commands a check Mother Claude runs makes it run
    /// (`409 confirm_command`), as a start and a settings edit take it.
    pub accept_command: Option<String>,
    /// The template the team was made from changes too, as a new version
    /// of it (one of the user's: a built-in never changes).
    pub also_template: bool,
}

/// Suggestion `s` on goal `goal` of `team`, and the goal's title.
fn suggestion_of(state: &AppState, team: &Team, goal: u64, s: u64) -> ApiResult<Suggestion> {
    state
        .teams
        .boards
        .read(&team.project, |b| {
            let g = b.goal(goal).ok_or(BoardError::NoGoal(goal))?;
            g.suggestions
                .iter()
                .find(|x| x.id == s)
                .cloned()
                .ok_or(BoardError::NoSuggestion(goal, s))
        })
        .map_err(board_error)
}

/// A suggestion decided already, as an answer.
fn decided(s: &Suggestion) -> ApiResult<()> {
    if s.is_open() {
        return Ok(());
    }
    Err(ApiError::conflict(
        "suggestion_decided",
        format!(
            "This suggestion was {} already{}.",
            match s.state {
                SuggestionState::Applied => "applied",
                _ => "dismissed",
            },
            s.decided
                .as_ref()
                .map(|d| format!(" ({})", d.by))
                .unwrap_or_default()
        ),
    ))
}

/// The SHA-256 of a suggestion's text, as the audit keeps it.
fn text_sha256(s: &Suggestion) -> Option<String> {
    (!s.text.is_empty()).then(|| crate::claude::secrets::sha256_hex(s.text.as_bytes()))
}

/// `POST /api/teams/{id}/goals/{goal}/suggestions/{s}/apply
/// {acceptCommand?, alsoTemplate?}` → `{team, goal, template?}`: the user
/// applies a suggestion of the lead's as their own edit of the team — a
/// role's charter changed, or its settings — with every check such an edit
/// has (`orchestration::roster`: the dangerous right where it needs it,
/// `409 role_busy`, a check's command confirmed with `409
/// confirm_command`), on the team as it is now (`422
/// suggestion_not_applicable` when it would not take it any longer; `409
/// suggestion_decided` once applied or dismissed). With `alsoTemplate`,
/// the user's template the team was made from changes too, as a new
/// version (`409 builtin_template` for a built-in, as every template route
/// says), checked before the team changes. The audit keeps the text's
/// SHA-256, never the text.
pub async fn apply(
    ManageData(ctx): ManageData,
    State(state): State<AppState>,
    Path((id, goal, s)): Path<(String, u64, u64)>,
    Body(body): Body<ApplyBody>,
) -> ApiResult<Json<Value>> {
    let team = team_of(&state, &id)?.as_set_up();
    let sugg = suggestion_of(&state, &team, goal, s)?;
    decided(&sugg)?;
    let not_applicable = |e: String| ApiError::unprocessable("suggestion_not_applicable", e);
    let template = applied(&team.template, &sugg).map_err(not_applicable)?;
    // The template the team was made from, checked before the team changes.
    let also = match body.also_template {
        false => None,
        true => {
            let (stored, builtin) =
                state
                    .teams
                    .templates
                    .get(&team.template.id)
                    .ok_or_else(|| {
                        ApiError::not_found(
                            "template_not_found",
                            "The template this team was made from is gone: apply it to the team \
                         alone.",
                        )
                    })?;
            if builtin {
                return Err(ApiError::conflict(
                    "builtin_template",
                    "This team was made from a built-in template, which never changes: apply \
                     it to the team alone, or save the team's template as your own first.",
                ));
            }
            Some(
                applied(&stored, &sugg)
                    .map_err(|e| not_applicable(format!("Your template would not take it: {e}")))?,
            )
        }
    };
    let role = (sugg.kind == SuggestionKind::CharterAppend)
        .then(|| sugg.role.clone())
        .flatten();
    let changed = roster::edit_as(
        &state,
        &ctx,
        team,
        template,
        role,
        body.accept_command.as_deref(),
    )
    .await?;
    let actor = Actor::User(who(&state, &ctx));
    let change = state.teams.boards.mutate(&changed.project, |b| {
        b.decide_suggestion(goal, s, SuggestionState::Applied, &actor, now_ms())
    });
    let saved = match also {
        None => None,
        Some(t) => match state.teams.templates.save(t, false) {
            Ok(t) => {
                audit(
                    &state,
                    &ctx,
                    "team.template.update",
                    json!({ "template": t.id }),
                );
                super::delegation::publish_templates(&state);
                Some(t)
            }
            Err(e) => {
                tracing::warn!(error = %e, "a suggestion's template change was not saved");
                None
            }
        },
    };
    audit(
        &state,
        &ctx,
        "team.suggestion.apply",
        json!({
            "team": id, "goal": goal, "suggestion": s, "kind": sugg.kind.as_str(),
            "role": sugg.role, "textSha256": text_sha256(&sugg),
            "template": saved.as_ref().map(|t| t.id.clone()),
        }),
    );
    note_device_action(
        &state,
        &ctx,
        &format!(
            "applied suggestion {s} of goal {goal} to the team on {}",
            changed.label
        ),
    );
    let mut out = json!({ "team": teams::view(&state, &changed).await });
    if let Ok(change) = change {
        out["goal"] = json!(change.goal.clone());
        super::delegation::on_goal_change(&state, &id, change).await;
    }
    if body.also_template {
        out["template"] = json!(saved);
    }
    Ok(Json(out))
}

/// `POST /api/teams/{id}/goals/{goal}/suggestions/{s}/dismiss` → the goal:
/// the user leaves a suggestion of the lead's as it is (`409
/// suggestion_decided` once applied or dismissed).
pub async fn dismiss(
    ManageData(ctx): ManageData,
    State(state): State<AppState>,
    Path((id, goal, s)): Path<(String, u64, u64)>,
) -> ApiResult<Json<Goal>> {
    let team = team_of(&state, &id)?;
    decided(&suggestion_of(&state, &team, goal, s)?)?;
    let actor = Actor::User(who(&state, &ctx));
    let change = state
        .teams
        .boards
        .mutate(&team.project, |b| {
            b.decide_suggestion(goal, s, SuggestionState::Dismissed, &actor, now_ms())
        })
        .map_err(board_error)?;
    let out = change.goal.clone();
    audit(
        &state,
        &ctx,
        "team.suggestion.dismiss",
        json!({ "team": id, "goal": goal, "suggestion": s }),
    );
    note_device_action(
        &state,
        &ctx,
        &format!(
            "dismissed suggestion {s} of goal {goal} of the team on {}",
            team.label
        ),
    );
    super::delegation::on_goal_change(&state, &id, change).await;
    Ok(Json(out))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::orchestration::board::{suggestions_of, SuggestionDraft};
    use serde_json::json;

    fn one(d: SuggestionDraft) -> Suggestion {
        suggestions_of(&[d]).unwrap().remove(0)
    }

    fn draft(kind: SuggestionKind, value: serde_json::Value) -> SuggestionDraft {
        SuggestionDraft {
            kind,
            value: Some(value),
            why: "Seen twice in goal 3.".into(),
            ..Default::default()
        }
    }

    fn software() -> Template {
        templates::builtins()
            .into_iter()
            .find(|t| t.id == "software-delivery")
            .expect("the built-in")
    }

    #[test]
    fn a_suggestion_is_the_template_changed_or_why_the_team_would_not_take_it() {
        let t = software();
        // A line at the end of a role's charter, a paragraph of its own.
        let line = one(SuggestionDraft {
            kind: SuggestionKind::CharterAppend,
            role: Some("frontend".into()),
            text: "Run the linter before task_done.".into(),
            why: "Two send-backs for lint in goal 3.".into(),
            ..Default::default()
        });
        let new = applied(&t, &line).unwrap();
        let charter = &new.role("frontend").unwrap().charter;
        assert!(
            charter.ends_with("\n\nRun the linter before task_done."),
            "{charter}"
        );
        assert_eq!(
            charter.trim_end_matches("\n\nRun the linter before task_done."),
            t.role("frontend").unwrap().charter.trim_end()
        );
        // ...once: a charter that says it already, or a role the team lacks.
        assert_eq!(
            applied(&new, &line).unwrap_err(),
            "frontend's charter says this already."
        );
        let nobody = Suggestion {
            role: Some("designer".into()),
            ..line.clone()
        };
        assert_eq!(
            applied(&t, &nobody).unwrap_err(),
            "Your team has no role \"designer\" (team_roles lists them)."
        );

        // The rounds: set, unless they are those already.
        let rounds = one(draft(SuggestionKind::ReviewRounds, json!(2)));
        assert_eq!(applied(&t, &rounds).unwrap().max_rounds(), 2);
        let same = one(draft(
            SuggestionKind::ReviewRounds,
            json!(templates::DEFAULT_MAX_ROUNDS),
        ));
        assert_eq!(
            applied(&t, &same).unwrap_err(),
            "Your team's review rounds are 3 already."
        );
        let mut plain = t.clone();
        plain.review = None;
        plain.integration.gate_runner = None;
        assert!(applied(&plain, &rounds)
            .unwrap_err()
            .contains("its review rounds change nothing"));

        // A stage after the team's: the template's own rules hold.
        let stage = one(draft(
            SuggestionKind::Stage,
            json!({ "id": "security", "by": "reviewer", "focus": "Auth and secrets.",
                    "paths": ["server/auth/"] }),
        ));
        let new = applied(&t, &stage).unwrap();
        assert_eq!(new.stages().last().unwrap().id, "security");
        assert_eq!(new.stages().len(), t.stages().len() + 1);
        let twice = applied(&new, &stage).unwrap_err();
        assert!(twice.starts_with("review.stages["), "{twice}");
        let stranger = one(draft(
            SuggestionKind::Stage,
            json!({ "id": "ux", "by": "designer" }),
        ));
        let e = applied(&t, &stranger).unwrap_err();
        assert!(e.starts_with("review.stages["), "{e}");

        // A check after the team's, as a template takes one.
        let check = one(draft(
            SuggestionKind::Check,
            json!({ "id": "lint", "title": "Lint", "cmd": "npm run lint", "paths": ["src/"] }),
        ));
        let new = applied(&t, &check).unwrap();
        assert_eq!(new.integration.checks.last().unwrap().cmd, "npm run lint");
        let empty = one(draft(
            SuggestionKind::Check,
            json!({ "id": "lint", "cmd": " " }),
        ));
        let e = applied(&t, &empty).unwrap_err();
        assert!(e.starts_with("integration.checks["), "{e}");

        // A kind a newer version wrote is never applied.
        let newer = Suggestion {
            kind: SuggestionKind::Other,
            ..line
        };
        assert!(applied(&t, &newer)
            .unwrap_err()
            .contains("cannot be applied"));
    }
}
