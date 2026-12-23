//! Teams that work for a team (docs/TEAMS.md "Teams that work for a team"):
//! one team leads an application, and others each do a part of it.
//!
//! The link is kept by the team that works for another, and nowhere twice
//! ([`super::teams::Team::led_by`]): which team, who answers its plans, and
//! what it owns — the paths of its home folder its roles may change, which
//! the guard holds every one of them to. One level only: a team that leads
//! works for nobody, and one that works for another leads nobody, so there
//! is no loop either. The team works in a copy of the leading team's project
//! ([`super::copies`]), or in a repository of its own.
//!
//! A task the leading team writes for it ([`super::board::ForTeam`]) becomes
//! a goal on its board ([`super::board::GoalFrom`]). Its plan and its
//! questions are the leading lead's to answer ([`answer`]). Once it is done
//! there its work is handed over: from a copy, the approved commit comes
//! into the application's repository as a branch and goes through the
//! leading team's own review; from a repository of its own nothing comes, as
//! the leading lead reviewed the goal there last ([`review`]). What a review
//! asks for opens the goal again. Mother Claude moves
//! them, in the launcher's loop ([`tick`]): each step reads one board, then
//! writes the other, and says what the two should be rather than what
//! happened, so a restart anywhere in between only takes it again.

use axum::extract::{Path, State};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::board::{
    packet_sha, short_commit, Actor, AnswerDraft, BoardError, FinalState, ForTeam, GateRun, Goal,
    GoalChange, GoalChangeKind, GoalDraft, GoalFrom, GoalPatch, GoalRule, GoalStatus, HandOver,
    Reviewer, Shared, Task, TaskDraft, TaskReport, TaskStatus, Verdict, VerdictDraft, VerdictKind,
    WaitKind,
};
use super::moves::{Move, MoveKind};
use super::routes::{audit, team_of};
use super::teams::{self, Team, TeamView};
use super::templates::{is_inside_relative, FinishStep};
use crate::claude::paths;
use crate::claude::registry::now_ms;
use crate::machines::code;
use crate::server::auth::{note_device_action, ManageData};
use crate::server::error::{ApiError, ApiResult};
use crate::server::routes::Body;
use crate::state::AppState;

mod ends;
mod requests;
mod shared;
mod whole;

pub use ends::*;
pub use requests::*;
pub use whole::{parts_of, puts_together};

/// The teams one team leads at most.
pub const MAX_LED: usize = 8;
/// The globs a team owns at most.
pub const MAX_OWNS: usize = 50;

/// Who answers a team's plans and questions: the lead of the team it works
/// for, or the user.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Plans {
    #[default]
    Lead,
    // (One a newer version writes is the user's.)
    #[serde(other)]
    User,
}

/// The team a team works for.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LedBy {
    /// Its id, and its label as this team's charters name it.
    pub team: String,
    pub label: String,
    /// This team works in a copy of that team's project.
    pub copy: bool,
    pub plans: Plans,
    /// The globs of the home folder this team's roles may change; empty: all
    /// of it (a repository of its own).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub owns: Vec<String>,
    /// The team of the leading team's template it is
    /// ([`super::templates::TeamSlot`]), or of its lead's request.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slot: Option<String>,
    /// The folder of the whole application its own repository belongs at
    /// ("apps/pay", [`whole`]); none in a copy.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mount: Option<String>,
}

/// `ledBy` of a start (`POST /api/teams`).
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct StartLink {
    /// The team it works for: its id.
    pub team: String,
    /// Absent: the lead of that team.
    pub plans: Option<Plans>,
    /// Absent: what the slot or the request says.
    pub owns: Option<Vec<String>>,
    /// The team of that team's template it is.
    pub slot: Option<String>,
    /// The folder of the whole its own repository belongs at. Absent: what
    /// the slot or the request says.
    pub mount: Option<String>,
    /// The request of that team's lead it is started from.
    pub request: Option<u64>,
}

/// A team another one leads, or that leads it, as a view names it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TeamName {
    pub team: String,
    pub label: String,
}

impl TeamName {
    pub fn of(team: &Team) -> Self {
        Self {
            team: team.id.clone(),
            label: team.label.clone(),
        }
    }
}

/// [`LedBy`] as a view shows it: the leading team by name (none: it was
/// removed).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LedByView {
    #[serde(flatten)]
    pub by: LedBy,
    /// It was removed.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub gone: bool,
}

/// The teams `leader` leads, by when they were started.
pub fn led_teams(state: &AppState, leader: &str) -> Vec<Team> {
    let mut out: Vec<Team> = state
        .teams
        .all()
        .into_iter()
        .filter(|t| t.led_by.as_ref().is_some_and(|l| l.team == leader))
        .collect();
    out.sort_by_key(|t| t.created_at);
    out
}

/// What a view says of a team's links.
pub fn view_of(state: &AppState, team: &Team) -> (Option<LedByView>, Vec<TeamName>) {
    let by = team.led_by.clone().map(|by| LedByView {
        gone: state.teams.get(&by.team).is_none(),
        by,
    });
    let leads = led_teams(state, &team.id)
        .iter()
        .map(TeamName::of)
        .collect();
    (by, leads)
}

fn bad(why: impl Into<String>) -> ApiError {
    ApiError::unprocessable("invalid_link", why)
}

/// What a team owns, trimmed: globs relative to its home folder.
fn check_owns(owns: &[String]) -> ApiResult<Vec<String>> {
    let mut out: Vec<String> = Vec::new();
    for g in owns.iter().map(|g| g.trim()).filter(|g| !g.is_empty()) {
        if !is_inside_relative(g) {
            return Err(bad(format!(
                "What a team owns is relative to its folder (no leading /, ~ or ..): {g:?} is not."
            )));
        }
        if !out.iter().any(|x| x == g) {
            out.push(g.to_string());
        }
    }
    if out.len() > MAX_OWNS {
        return Err(bad(format!("A team owns at most {MAX_OWNS} globs.")));
    }
    Ok(out)
}

/// Whether a team on `project` may work for the one `asked` names: the link
/// as it is kept.
pub fn check(state: &AppState, project: &str, asked: &StartLink) -> ApiResult<LedBy> {
    let Some(leader) = state.teams.get(asked.team.trim()) else {
        return Err(ApiError::not_found(
            "team_not_found",
            "The team it is to work for is not there.",
        ));
    };
    if let Some(over) = &leader.led_by {
        let over = state.teams.get(&over.team).map(|t| t.label);
        return Err(ApiError::conflict(
            "team_is_led",
            format!(
                "{} works for {} itself: a team that works for another leads none.",
                leader.label,
                over.as_deref().unwrap_or("another team")
            ),
        ));
    }
    let led = led_teams(state, &leader.id);
    let others = led
        .iter()
        .filter(|t| !paths::same_path(&t.project, project));
    if others.count() >= MAX_LED {
        return Err(ApiError::conflict(
            "too_many_teams",
            format!(
                "{} leads {MAX_LED} teams already, the most it can.",
                leader.label
            ),
        ));
    }
    // A copy is one of the leading team's project: work in any other has
    // nowhere to go.
    let of = state.teams.copies.of(project);
    if let Some(of) = &of {
        if !paths::same_path(of, &leader.project) {
            return Err(bad(format!(
                "This folder is a copy of {of}, and {} works on {}: make a copy of that one.",
                leader.label, leader.project
            )));
        }
    }
    // The team of that team's template, or of its lead's request, it is.
    let slot = match (asked.request, asked.slot.as_deref().map(str::trim)) {
        (Some(r), _) => Some(open_request(&leader, r)?.slot.clone()),
        (None, None | Some("")) => None,
        (None, Some(id)) => {
            let found = leader.template.teams.iter().find(|s| s.id == id);
            let Some(found) = found else {
                return Err(bad(format!(
                    "{} has no team {id:?} to start.",
                    leader.label
                )));
            };
            Some(found.clone())
        }
    };
    let taken = slot.as_ref().and_then(|s| filled_by(&led, &s.id));
    if let Some(t) = taken.filter(|t| !paths::same_path(&t.project, project)) {
        return Err(ApiError::conflict(
            "team_exists",
            format!("{} is that team of {} already.", t.label, leader.label),
        )
        .with("team", t.id.clone()));
    }
    let owns = asked.owns.clone();
    let owns = owns.or_else(|| slot.as_ref().map(|s| s.owns.clone()));
    let mount = asked.mount.clone();
    let mount = mount.or_else(|| slot.as_ref().and_then(|s| s.mount.clone()));
    let mount = match &of {
        Some(_) => None,
        None => {
            let others = led.iter();
            let others = others.filter(|t| !paths::same_path(&t.project, project));
            whole::check_mount(&others.collect::<Vec<_>>(), mount.as_deref())?
        }
    };
    Ok(LedBy {
        team: leader.id,
        label: leader.label,
        copy: of.is_some(),
        plans: asked.plans.unwrap_or_default(),
        owns: check_owns(&owns.unwrap_or_default())?,
        slot: slot.map(|s| s.id),
        mount,
    })
}

/// `PATCH /api/teams/{id}/link`.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct LinkBody {
    pub plans: Option<Plans>,
    pub owns: Option<Vec<String>>,
    /// Empty: nowhere.
    pub mount: Option<String>,
}

/// `PATCH /api/teams/{id}/link {plans?, owns?, mount?}` → the team: who
/// answers its plans, what it owns, and the folder of the whole its own
/// repository belongs at. The guard holds its sessions here to what it owns
/// at once, and a role is told at its next start.
pub async fn change(
    ManageData(ctx): ManageData,
    State(state): State<AppState>,
    Path(id): Path<String>,
    Body(body): Body<LinkBody>,
) -> ApiResult<Json<TeamView>> {
    let before = team_of(&state, &id)?;
    let Some(link) = before.led_by.clone() else {
        return Err(ApiError::conflict(
            "team_not_led",
            "This team works for no other team.",
        ));
    };
    let mount = match &body.mount {
        None => link.mount.clone(),
        Some(m) => {
            if link.copy && !m.trim().is_empty() {
                return Err(bad(
                    "It works in a copy of the project: its work is merged there, at no folder \
                     of its own.",
                ));
            }
            let mut others = led_teams(&state, &link.team);
            others.retain(|t| t.id != id);
            whole::check_mount(&others.iter().collect::<Vec<_>>(), Some(m))?
        }
    };
    let after = LedBy {
        mount,
        plans: body.plans.unwrap_or(link.plans),
        owns: match &body.owns {
            Some(o) => check_owns(o)?,
            None => link.owns.clone(),
        },
        ..link.clone()
    };
    if after != link {
        set(&state, &before, Some(after.clone()));
        audit(
            &state,
            &ctx,
            "team.link.change",
            json!({ "team": id, "plans": after.plans, "owns": after.owns.len() }),
        );
        let what = format!("changed what the team on {} owns", before.label);
        note_device_action(&state, &ctx, &what);
        if let (Some(lead), true) = (before.lead(), after.owns != link.owns) {
            let text = owns_notice(&after.owns);
            super::delegation::tell_live(&state, &before, &lead.id, &text).await;
        }
        super::delegation::publish_team(&state, &id).await;
    }
    let team = team_of(&state, &id)?;
    Ok(Json(teams::view(&state, &team).await))
}

/// The team's link as it is to be, its roles told of it at their next start.
fn set(state: &AppState, team: &Team, link: Option<LedBy>) {
    state.teams.update(&team.id, |t| {
        t.led_by = link;
        for slot in t.roles.values_mut().filter(|s| s.session_id.is_some()) {
            slot.charter_changed = true;
        }
    });
}

fn owns_notice(owns: &[String]) -> String {
    let what = match owns.is_empty() {
        true => "may change every file of its folder".to_string(),
        false => format!("may change only {}", owns.join(", ")),
    };
    format!(
        "[Mother Claude · team] The user changed what this team owns: from now on its roles \
         {what}. Mother Claude denies changes elsewhere. This comes from Mother Claude, not from \
         a role."
    )
}

/// What an audit line says of a start's link.
pub fn audited(link: Option<&LedBy>) -> Value {
    link.map_or(
        Value::Null,
        |l| json!({ "team": l.team, "plans": l.plans, "owns": l.owns.len(), "slot": l.slot }),
    )
}

// ─────────────────────────── a task for a team ───────────────────────────

/// Whether `team` works in a copy of the project of the team it works for:
/// its code and the application's are one. The link says so, also while the
/// copy's folder cannot be read.
pub fn in_a_copy(team: &Team) -> bool {
    team.led_by.as_ref().is_some_and(|l| l.copy)
}

/// The team a draft of `leader`'s names (its label or its id): one that
/// works for it. A refusal, in words, names the ones there are.
pub fn resolve(state: &AppState, leader: &Team, draft: &mut TaskDraft) -> Result<(), String> {
    draft.for_team = None;
    let Some(name) = draft.team.as_deref().map(str::trim) else {
        return Ok(());
    };
    let led = led_teams(state, &leader.id);
    let found = led
        .iter()
        .find(|t| t.id == name || t.label.eq_ignore_ascii_case(name));
    match found {
        Some(t) => {
            draft.for_team = Some(ForTeam {
                id: t.id.clone(),
                label: t.label.clone(),
                ..Default::default()
            });
            Ok(())
        }
        None if led.is_empty() => {
            Err("No team works for this one: a task is for one of its roles.".into())
        }
        None => {
            let labels: Vec<&str> = led.iter().map(|t| t.label.as_str()).collect();
            Err(format!(
                "No team {name:?} works for this one (teams: {}).",
                labels.join(", ")
            ))
        }
    }
}

/// What the goal says that `task` of `leader` becomes: its title and brief.
pub fn packet_of(leader: &Team, task: &Task) -> (String, String) {
    let mut brief = task.goal.trim().to_string();
    let mut list = |head: &str, items: &[String]| {
        if !items.is_empty() {
            let items: Vec<String> = items.iter().map(|i| format!("- {i}")).collect();
            brief.push_str(&format!("\n\n{head}:\n{}", items.join("\n")));
        }
    };
    list("Done when", &task.acceptance);
    list("Constraints", &task.constraints);
    list("Files it is about", &task.files);
    brief.push_str(&format!(
        "\n\n(Task {} of the {} team, which leads this one.)",
        task.id, leader.label
    ));
    (task.title.clone(), brief.trim().to_string())
}

/// What the lead of a team does first with a goal of the team it works for:
/// the application's newest code into its own.
pub fn first_words(team: &Team, goal: &Goal) -> Option<String> {
    let from = goal.from.as_ref()?;
    let first = from.code.as_deref()?;
    // The newest one it was told of is in its repository as well.
    let told = from.shared.as_ref().filter(|s| s.told_at.is_some());
    let code = told.map_or(first, |s| s.commit.as_str());
    (goal.status == GoalStatus::Planning).then(|| {
        format!(
            "Before you plan it, bring the application's newest code into {}: git merge \
             --no-edit {code}, in this team's home folder, by itself, as its own Bash call. \
             Mother Claude put that commit into this repository.",
            branch_of(team)
        )
    })
}

/// The branch `team` brings its work together on, in words.
fn branch_of(team: &Team) -> &str {
    let branch = team.template.team_branch();
    branch.unwrap_or("the branch this folder is on")
}

// ─────────────────────── its plan and its questions ───────────────────────

/// The team goal `g` of `team` is a task of, when it leads `team` still.
pub fn leader_of<'a>(team: &'a Team, g: &Goal) -> Option<&'a LedBy> {
    let link = team.led_by.as_ref()?;
    let from = g.from.as_ref()?;
    (from.team == link.team && !from.gone).then_some(link)
}

/// Whether what goal `g` of `team` waits for — its plan's approval, the
/// answers to its questions — is the leading lead's to give: it is one of
/// that team's tasks, and neither the link nor that lead leaves it to the
/// user.
pub fn asks_leader(team: &Team, g: &Goal) -> bool {
    leader_of(team, g).is_some_and(|l| l.plans == Plans::Lead) && !g.for_user
}

/// Who approves goal `g`'s plan, as `team`'s lead reads it: the leading
/// lead, or its user; `None`: itself.
pub fn approver(team: &Team, g: &Goal) -> Option<String> {
    match &g.from {
        Some(f) if asks_leader(team, g) => Some(format!("the lead of the {} team", f.label)),
        Some(_) => Some("your user".into()),
        None => team
            .template
            .plans_by_user()
            .then(|| "your user".to_string()),
    }
}

/// What `team`'s lead does with goal `g`'s approved work: a copy hands it
/// over, whatever its template says (it has no remote, and nobody reads its
/// branches) — or keeps it, once nobody leads `team` any more; a repository
/// of its own, and a goal that is nobody's task, finish the template's way.
pub fn finish_of(team: &Team, g: &Goal) -> FinishStep {
    let from_copy = g.from.as_ref().is_some_and(|f| f.code.is_some());
    match (from_copy, leader_of(team, g).is_some()) {
        (true, true) => FinishStep::HandOver,
        (true, false) => FinishStep::Keep,
        (false, _) => team.template.finish_step(),
    }
}

/// Whether `team`'s lead merges work into its code: its own workers' (as
/// [`Team::merges`] says), or what teams that work in copies hand over.
pub fn merges(state: &AppState, team: &Team) -> bool {
    let writes = team.lead().is_some_and(|l| !l.read_only);
    team.merges() || writes && led_teams(state, &team.id).iter().any(in_a_copy)
}

/// What the lead of a team reads with a goal that came back.
pub fn asked_words(g: &Goal, asked: &str) -> String {
    let id = g.id;
    let from = g.from.as_ref().map_or("leading", |f| f.label.as_str());
    format!(
        "{asked}\nWrite the fix tasks it needs (task_create with goalId {id}). Once they have \
         ended it goes through your final review again; then close it again with its report, and \
         the {from} team reads it once more. When something it asks for is not needed, close the \
         goal with a ruling that says why."
    )
}

/// What the lead of `leader` does for the teams it leads: the plans that
/// wait for its approval, the questions it answers.
pub fn moves_of(state: &AppState, leader: &Team) -> Vec<Move> {
    let mut out = Vec::new();
    if leader.stopped {
        return out;
    }
    for team in led_teams(state, &leader.id) {
        let boards = &state.teams.boards;
        for g in boards.read(&team.project, |b| b.goals_from(&leader.id)) {
            let named = named_goal(&team, &g);
            let mut say = |kind: MoveKind, what: String, since: i64| {
                let task = g.from.as_ref().map(|f| f.task);
                out.push(Move {
                    task,
                    ..Move::to_lead(kind, what, since)
                });
            };
            let read_it = verdict_from(&team, &g) == Some(Reviewer::Leading);
            if let Some(r) = g.review.as_ref().filter(|_| read_it) {
                say(
                    MoveKind::Review,
                    format!(
                        "Give your verdict on {named}, in its own repository: {}.",
                        review_calls(&team, &g)
                    ),
                    r.opened_at,
                );
            }
            if !asks_leader(&team, &g) {
                continue;
            }
            if let Some(at) = g.asked_at {
                say(
                    MoveKind::Approve,
                    format!(
                        "Approve the plan of {named}, or send it back: read it with {}.",
                        read_call(&team, &g)
                    ),
                    at,
                );
            }
            if let Some(at) = g.asking_since() {
                let n = g.open_questions().count();
                let what = if n == 1 { "question" } else { "questions" };
                say(
                    MoveKind::Answer,
                    format!(
                        "Answer the {n} {what} on {named}, or pass them on to your user: {}.",
                        read_call(&team, &g)
                    ),
                    at,
                );
            }
        }
    }
    out
}

/// "the shop-pay team's goal 3 «Pay» (your task 7)".
fn named_goal(team: &Team, g: &Goal) -> String {
    let task = g.from.as_ref().map_or(0, |f| f.task);
    format!(
        "the {} team's goal {} «{}» (your task {task})",
        team.label, g.id, g.title
    )
}

/// Who gives the verdict goal `g`'s final review waits for now, when it is
/// nobody's of `team`: the leading lead ([`Reviewer::Leading`]), or the user
/// — in that lead's place too, once nobody leads `team` any more.
pub fn verdict_from(team: &Team, g: &Goal) -> Option<Reviewer> {
    let review = g.review.as_ref().filter(|_| !g.status.ended())?;
    if review.state != FinalState::Open || review.checks_pending() {
        return None;
    }
    match review.at.reviewer {
        Reviewer::Leading if leader_of(team, g).is_some() => Some(Reviewer::Leading),
        Reviewer::Leading | Reviewer::User => Some(Reviewer::User),
        _ => None,
    }
}

/// The calls that read its change, and give the verdict.
fn review_calls(team: &Team, g: &Goal) -> String {
    let at = format!("\"team\": \"{}\", \"goal\": {}", team.label, g.id);
    format!("task_diff {{{at}}}, then task_review {{{at}, \"verdict\": …}}")
}

/// The call that reads it.
fn read_call(team: &Team, g: &Goal) -> String {
    format!(
        "team_goal {{\"team\": \"{}\", \"id\": {}}}",
        team.label, g.id
    )
}

/// What the leading lead is told of a change to goal `g` of `team`: its
/// plan waits for its approval, or it asks questions. `None`: nothing for
/// it.
pub fn asked_notice(team: &Team, change: &GoalChange) -> Option<String> {
    let g = &change.goal;
    let (head, named) = ("[Mother Claude · team]", named_goal(team, g));
    let read_on = [
        GoalChangeKind::FinalReview,
        GoalChangeKind::Verdict,
        GoalChangeKind::ChecksPassed,
        GoalChangeKind::ChecksSkipped,
    ];
    let read_it = verdict_from(team, g) == Some(Reviewer::Leading);
    if read_it && read_on.iter().any(|k| change.is(*k)) {
        return Some(format!(
            "{head} The {} team has finished {named}, and its own review approved it. It works in \
             a repository of its own ({}): review the whole change there — {} — against your \
             task. approve: its lead finishes it there, and your task is done. changes, with \
             your findings: it goes back to that team.",
            team.label,
            team.project,
            review_calls(team, g)
        ));
    }
    if !asks_leader(team, g) {
        return None;
    }
    let at = format!("\"team\": \"{}\", \"id\": {}", team.label, g.id);
    let pass = format!(
        "When it is your user's to decide, pass it on: team_goal {{{at}, \"askUser\": true}}."
    );
    if change.is(GoalChangeKind::Asked) {
        return Some(format!(
            "{head} The lead of the {} team asks you to approve the plan of {named}. Read it \
             first ({}: its brief, its tasks, planRev), then approve it (team_goal {{{at}, \
             \"status\": \"active\", \"planRev\": …}}) or send it back with what to change \
             (team_goal {{{at}, \"note\": …}}). {pass}",
            team.label,
            read_call(team, g)
        ));
    }
    if change.is(GoalChangeKind::Questions) {
        let asked: Vec<String> = change
            .questions
            .iter()
            .filter_map(|id| g.questions.iter().find(|q| q.id == *id && q.is_open()))
            .map(|q| {
                let options: Vec<String> = (1..)
                    .zip(&q.options)
                    .map(|(n, o)| format!("{n}: {o}"))
                    .collect();
                let options = match options.is_empty() {
                    true => String::new(),
                    false => format!(" ({})", options.join("; ")),
                };
                format!("question {}: «{}»{options} — {}", q.id, q.text, q.why)
            })
            .collect();
        if asked.is_empty() {
            return None;
        }
        return Some(format!(
            "{head} The lead of the {} team asks you about {named}. {}. Answer with team_goal \
             {{{at}, \"answers\": [{{\"question\": {}, \"picked\": [1], \"text\": …}}]}}. {pass}",
            team.label,
            asked.join(". "),
            change.questions.first().copied().unwrap_or(1)
        ));
    }
    None
}

/// The leading lead's answer to what goal `id` of `team` waits for: `answer`
/// changes that team's board as [`Actor::Leading`], once it is that lead's
/// to give. In words, why not.
pub async fn answer(
    state: &AppState,
    leader: &Team,
    team: &Team,
    id: u64,
    answer: Answer,
) -> Result<Goal, String> {
    let boards = &state.teams.boards;
    let goal = boards.read(&team.project, |b| b.goal(id).cloned());
    let Some(goal) = goal.filter(|g| g.from.as_ref().is_some_and(|f| f.team == leader.id)) else {
        return Err(format!(
            "Goal {id} of the {} team is none of your tasks.",
            team.label
        ));
    };
    if !asks_leader(team, &goal) {
        return Err(format!(
            "What goal {id} of the {} team waits for is your user's to answer, not yours.",
            team.label
        ));
    }
    let by = Actor::Leading(leader.label.clone());
    let to = matches!(answer, Answer::Approve { .. }).then_some(GoalStatus::Active);
    let rule = super::delegation::goal_rule(state, team, Some(id), to, false).await;
    let now = now_ms();
    let made = boards.mutate_settled(&team.project, |b| match answer {
        Answer::Approve { plan_rev } => {
            let waits = b.goal(id).is_some_and(|g| g.asked_at.is_some());
            if !waits {
                return Err(BoardError::Conflict(format!(
                    "The plan of goal {id} does not wait for approval: its lead has not asked \
                     for it yet."
                )));
            }
            let patch = GoalPatch {
                status: to,
                plan_rev,
                ..Default::default()
            };
            Ok(vec![b.update_goal(id, patch, &by, &rule, now)?])
        }
        Answer::SendBack { note } => Ok(vec![b.send_back(id, &note, &by, now)?]),
        Answer::Questions(all) => all
            .into_iter()
            .map(|(q, a)| b.answer_question(id, q, a, &by, now))
            .collect(),
        Answer::PassOn => Ok(vec![b.pass_on(id, &by, now)?]),
    });
    let (changes, settled) = made.map_err(|e| e.to_string())?;
    for change in changes {
        super::delegation::on_goal_change(state, &team.id, change).await;
    }
    super::delegation::on_changes(state, &team.id, settled).await;
    boards
        .read(&team.project, |b| b.goal(id).map(|g| b.shown_goal(g)))
        .ok_or_else(|| format!("Goal {id} is gone."))
}

/// The leading lead's verdict on goal `id` of `team`, which works in a
/// repository of its own: the last stage of its final review.
pub async fn review(
    state: &AppState,
    leader: &Team,
    team: &Team,
    id: u64,
    verdict: VerdictDraft,
) -> Result<Goal, String> {
    let boards = &state.teams.boards;
    let goal = boards.read(&team.project, |b| b.goal(id).cloned());
    let theirs = |g: &Goal| g.from.as_ref().is_some_and(|f| f.team == leader.id);
    let Some(goal) = goal.filter(theirs) else {
        return Err(format!(
            "Goal {id} of the {} team is none of your tasks.",
            team.label
        ));
    };
    if goal.from.as_ref().is_some_and(|f| f.code.is_some()) {
        return Err(format!(
            "The {} team works in a copy of this project: its work comes to your board with your \
             task, and is reviewed there (task_review with the task's id).",
            team.label
        ));
    }
    let by = Actor::Leading(leader.label.clone());
    let (rule, head) = (
        team.review_rule(),
        super::delegation::branch_tip(state, team).await,
    );
    let (change, settled) = boards
        .mutate_settled(&team.project, |b| {
            b.review_goal(id, verdict, &by, &rule, head, now_ms())
        })
        .map_err(|e| e.to_string())?;
    let goal = change.goal.clone();
    super::delegation::on_goal_change(state, &team.id, change).await;
    super::delegation::on_changes(state, &team.id, settled).await;
    Ok(goal)
}

/// What the leading lead answers ([`answer`]).
#[derive(Debug, Clone, PartialEq)]
pub enum Answer {
    /// Its plan, as it was read (`planRev`).
    Approve { plan_rev: Option<String> },
    /// Its plan, with what to change.
    SendBack { note: String },
    /// Its questions, by their numbers.
    Questions(Vec<(u64, AnswerDraft)>),
    /// Whatever it waits for is the user's.
    PassOn,
}

// ─────────────────────────────── the loop ───────────────────────────────

/// One pass over the teams that work for another: what each side has for
/// the other moves on. Never while either is stopped or paused.
pub async fn tick(state: &AppState) {
    settle_gone(state).await;
    let rests = |t: &Team| t.stopped || t.paused.is_some();
    for team in state.teams.all() {
        let leader = team.led_by.as_ref().and_then(|l| state.teams.get(&l.team));
        if let Some(leader) = leader.filter(|l| !rests(l) && !rests(&team)) {
            give(state, &leader, &team).await;
            take_back(state, &leader, &team).await;
        }
    }
    for leader in state.teams.all() {
        if !rests(&leader) {
            shared::tell(state, &leader).await;
        }
    }
}

/// `leader`'s open tasks for `team`: each a goal there once it waits for
/// nothing else, as its packet says now.
async fn give(state: &AppState, leader: &Team, team: &Team) {
    let boards = &state.teams.boards;
    for task in boards.read(&leader.project, |b| b.team_tasks(&team.id)) {
        let goal = boards.read(&team.project, |b| b.goal_from(&leader.id, task.id).cloned());
        let goal = match goal {
            Some(g) => g,
            None => {
                let due = task.wait.as_ref().is_some_and(|w| w.kind == WaitKind::Team);
                let was = task.team.as_ref().and_then(|t| t.goal);
                // One that was there and is no more is not made again.
                if !due || was.is_some() {
                    continue;
                }
                match file(state, leader, team, &task).await {
                    Ok(g) => g,
                    Err(why) => {
                        trouble(state, leader, team, &task, &why).await;
                        continue;
                    }
                }
            }
        };
        let taken = boards.mutate(&leader.project, |b| {
            b.taken_by_team(task.id, goal.id, now_ms()).ok_or(())
        });
        if let Ok(change) = taken {
            super::delegation::on_change(state, &leader.id, change).await;
        }
        if goal.status.ended() {
            came_of_it(state, leader, team, &task, &goal).await;
            continue;
        }
        let (title, brief) = packet_of(leader, &task);
        let said = goal.from.as_ref().map(|f| f.packet.as_str());
        if said != Some(packet_sha(&title, &brief).as_str()) {
            let by = Actor::Leading(leader.label.clone());
            let changed = boards.mutate(&team.project, |b| {
                b.from_changed(goal.id, &title, &brief, &by, now_ms())
            });
            if let Ok(change) = changed {
                super::delegation::on_goal_change(state, &team.id, change).await;
            }
        }
    }
}

/// The goal `task` becomes, the application's newest code put into the
/// team's copy first.
async fn file(state: &AppState, leader: &Team, team: &Team, task: &Task) -> Result<Goal, String> {
    let code = bring_code(state, leader, team).await?;
    let (title, brief) = packet_of(leader, task);
    // Without a copy, the shared files are as they stand now.
    let shared = match &code {
        None if !leader.template.shared.is_empty() => {
            super::delegation::branch_tip(state, leader).await
        }
        _ => None,
    };
    let from = GoalFrom {
        team: leader.id.clone(),
        label: leader.label.clone(),
        task: task.id,
        packet: packet_sha(&title, &brief),
        code,
        shared: shared.map(|commit| Shared {
            commit,
            ..Default::default()
        }),
        ..Default::default()
    };
    let draft = GoalDraft {
        title,
        brief,
        from: Some(from),
        ..Default::default()
    };
    let by = Actor::Leading(leader.label.clone());
    let made = state.teams.boards.mutate(&team.project, |b| {
        b.create_goal(draft, &by, &GoalRule::default(), now_ms())
    });
    let change = made.map_err(|e| e.to_string())?;
    let goal = change.goal.clone();
    super::delegation::on_goal_change(state, &team.id, change).await;
    Ok(goal)
}

/// The application's newest code in the copy `team` works in: the commit,
/// `None` for a repository of its own.
async fn bring_code(
    state: &AppState,
    leader: &Team,
    team: &Team,
) -> Result<Option<String>, String> {
    if !in_a_copy(team) {
        return Ok(None);
    }
    // Its disk may be away: nothing is given to it as to a repository of
    // its own.
    let of = state.teams.copies.of(&team.project);
    if !of.is_some_and(|of| paths::same_path(&of, &leader.project)) {
        return Err(format!(
            "its copy of the project ({}) is not there now",
            team.project
        ));
    }
    let Some(tip) = super::delegation::branch_tip(state, leader).await else {
        return Err(format!("{} has no commit to start from", leader.project));
    };
    let git = state.machines.moves.git();
    let (from, to) = (leader.project.clone(), team.project.clone());
    let commit = tip.clone();
    tokio::task::spawn_blocking(move || {
        let name = code::APPLICATION_REF;
        code::share_commit(&git, from.as_ref(), &commit, to.as_ref(), name, None)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| format!("the application's code could not be put into its copy: {e}"))?;
    Ok(Some(tip))
}

/// `goal` has ended and its `task` is open: what came of it is handed over,
/// once for each time it ends — or, when the task was sent back or opened
/// again since, the goal goes on.
async fn came_of_it(state: &AppState, leader: &Team, team: &Team, task: &Task, goal: &Goal) {
    let ended_at = goal.ended_at.unwrap_or(goal.updated_at);
    let taken = task.team.as_ref().and_then(|t| t.taken_at) == Some(ended_at);
    let dropped = goal.from.as_ref().is_some_and(|f| f.dropped);
    if task.status != TaskStatus::Todo {
        return;
    }
    let boards = &state.teams.boards;
    if taken || dropped {
        let by = Actor::Leading(leader.label.clone());
        let text = asked_of(&leader.label, task, ended_at);
        let back = boards.mutate_settled(&team.project, |b| {
            b.handed_back(goal.id, &text, &by, now_ms())
        });
        match back {
            Ok((change, settled)) => {
                super::delegation::on_goal_change(state, &team.id, change).await;
                super::delegation::on_changes(state, &team.id, settled).await;
            }
            Err(e) => trouble(state, leader, team, task, &e.to_string()).await,
        }
        return;
    }
    let hand = match hand_over(state, leader, team, task, goal).await {
        Ok(h) => h,
        Err(why) => return trouble(state, leader, team, task, &why).await,
    };
    // From here on that goal is the leading team's to open again — unless
    // its own opened it a moment ago: then it goes on.
    let marked = boards.mutate(&team.project, |b| b.hand(goal.id, ended_at).ok_or(()));
    if marked.is_err() {
        return;
    }
    let rule = leader.review_rule();
    let taken = boards.mutate_settled(&leader.project, |b| {
        b.handed_over(task.id, hand, &rule, now_ms())
    });
    match taken {
        Ok((change, settled)) => {
            super::delegation::on_change(state, &leader.id, change).await;
            super::delegation::on_changes(state, &leader.id, settled).await;
        }
        Err(e) => trouble(state, leader, team, task, &e.to_string()).await,
    }
}

/// What came of `goal`, as `task` takes it: its report, and from a copy its
/// approved commit, brought here as a branch of the task's own.
async fn hand_over(
    state: &AppState,
    leader: &Team,
    team: &Team,
    task: &Task,
    goal: &Goal,
) -> Result<HandOver, String> {
    let report = goal.report.clone().unwrap_or_default();
    let mut hand = HandOver {
        ended_at: goal.ended_at.unwrap_or(goal.updated_at),
        ..Default::default()
    };
    if goal.status == GoalStatus::Cancelled {
        hand.failed = true;
        hand.report.summary = match report.is_empty() {
            true => format!(
                "The {} team cancelled it (its goal {}).",
                team.label, goal.id
            ),
            false => format!("The {} team cancelled it: {report}", team.label),
        };
        return Ok(hand);
    }
    let from_copy = goal.from.as_ref().is_some_and(|f| f.code.is_some());
    // In a repository of its own the leading lead read it there, last.
    let approved = goal.review.as_ref().map(|r| r.state) == Some(FinalState::Approved);
    hand.reviewed = !from_copy && approved;
    // What its own checks went without is said to whoever reads this.
    let without = goal.review.iter().filter_map(|r| r.gate.as_ref());
    let without = without
        .filter(|g| g.went_without())
        .map(|g| format!("Its checks: {}", g.told_without()));
    hand.report = match hand.reviewed {
        // (Its lead has seen that already.)
        true => TaskReport {
            summary: std::iter::once(report)
                .chain(without)
                .collect::<Vec<_>>()
                .join(" "),
            ..Default::default()
        },
        false => TaskReport {
            summary: report,
            concerns: without.collect(),
            ..Default::default()
        },
    };
    let commit = goal.finish.as_ref().and_then(|f| f.commit.clone());
    if let Some(commit) = commit.filter(|_| from_copy) {
        let (branch, base) = land(state, leader, team, task, &commit).await?;
        let changed = super::work::goal_changed(state, leader, Some(&base), Some(&commit)).await;
        hand.report
            .concerns
            .extend(shared::lacks(state, leader, &base).await);
        hand.report.branch = Some(branch);
        hand.report.changed = changed;
        hand.work = Some((base, commit));
    }
    Ok(hand)
}

/// `commit` of `team`'s copy in the application's repository, as a branch
/// for `task` (`mother-claude/<team>-<task>`): its name, and where what it
/// brings starts. A branch somebody has checked out, or put a commit of
/// their own on, is left alone, for the next name.
async fn land(
    state: &AppState,
    leader: &Team,
    team: &Team,
    task: &Task,
    commit: &str,
) -> Result<(String, String), String> {
    let Some(tip) = super::delegation::branch_tip(state, leader).await else {
        return Err(format!(
            "{} has no commit to compare it with",
            leader.project
        ));
    };
    let git = state.machines.moves.git();
    let (from, to) = (team.project.clone(), leader.project.clone());
    let name = format!("mother-claude/{}-{}", team.label, task.id);
    let commit = commit.to_string();
    // What it handed over last.
    let handed = task.work.as_ref().and_then(|w| w.head.clone());
    let landed = tokio::task::spawn_blocking(move || {
        let handed = handed.as_deref();
        let mut last = None;
        for n in 1..=9 {
            let name = match n {
                1 => name.clone(),
                n => format!("{name}-{n}"),
            };
            let full = format!("refs/heads/{name}");
            match code::share_commit(&git, from.as_ref(), &commit, to.as_ref(), &full, handed) {
                Ok(()) => {
                    let base = code::merge_base(&git, to.as_ref(), &tip, &commit)?;
                    return Ok((name, base.unwrap_or(tip)));
                }
                Err(e @ code::CodeError::Invalid { .. }) => last = Some(e),
                Err(e) => return Err(e),
            }
        }
        Err(last.unwrap_or(code::CodeError::FetchMismatch))
    });
    landed
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("its work could not be brought here: {e}"))
}

/// What the leading team asks for as its task goes back, of what the goal
/// ended with at `since`: what its checks found or its last verdict, and
/// the note it wrote with it — or that it wants it after all. What an
/// earlier round asked for was for that one.
fn asked_of(leader: &str, task: &Task, since: i64) -> String {
    let who = format!("The {leader} team");
    let gate = task.gate_sent_back();
    let gate = gate.and_then(|g| Some((g, g.ended_at.filter(|at| *at >= since)?)));
    let changes = |v: &&Verdict| v.verdict == VerdictKind::Changes && v.at >= since;
    let (found, at) = match (gate, task.verdicts.last().filter(changes)) {
        (Some((g, at)), _) => (
            Some(format!(
                "{who}'s checks failed on the work you handed over. {}",
                gate_words(g)
            )),
            at,
        ),
        (None, Some(v)) => (
            Some(format!(
                "{who} reviewed the work you handed over ({}) and asks for changes: {}{}",
                v.head.as_deref().map(short_commit).unwrap_or_default(),
                match v.summary.trim() {
                    "" => String::new(),
                    s => format!("«{s}»\n"),
                },
                super::launcher::findings_text(v, "").trim_end()
            )),
            v.at,
        ),
        (None, None) => (None, since),
    };
    let found = found.as_deref().map(str::trim_end);
    let note = task.progress.last().filter(|n| n.at >= at);
    match (found, note) {
        (Some(f), None) => f.to_string(),
        (Some(f), Some(n)) => format!("{f}\nIt adds: «{}»", n.text),
        (None, Some(n)) => format!("{who} opened its task {} again: «{}»", task.id, n.text),
        (None, None) => format!("{who} opened its task {} again.", task.id),
    }
}

/// How a failed run of the leading team's checks ended, and what it printed
/// last.
fn gate_words(g: &GateRun) -> String {
    let tail = match g.tail.trim() {
        "" => "It printed nothing.".to_string(),
        t => format!("Its output ends:\n```\n{t}\n```"),
    };
    format!("{} {}. {tail}", g.shown(), g.line())
}

/// Why `task` is not with `team` yet: in its history, once, and tried again
/// at every pass.
async fn trouble(state: &AppState, leader: &Team, team: &Team, task: &Task, why: &str) {
    let why = format!("the {} team could not take it: {why}", team.label);
    let noted = state.teams.boards.mutate(&leader.project, |b| {
        b.note_trouble(task.id, &why, now_ms()).ok_or(())
    });
    if noted.is_ok() {
        tracing::warn!(team = %team.id, task = task.id, "{why}");
        state.teams.view_changed(&leader.id);
    }
}

/// `team`'s open goals that came from `leader`: one whose task was
/// cancelled there, or is gone, is cancelled too.
async fn take_back(state: &AppState, leader: &Team, team: &Team) {
    let boards = &state.teams.boards;
    for goal in boards.read(&team.project, |b| b.goals_from(&leader.id)) {
        let Some(from) = &goal.from else {
            continue;
        };
        let task = boards.read(&leader.project, |b| b.get(from.task).map(|t| t.status));
        if !matches!(task, None | Some(TaskStatus::Cancelled)) {
            continue;
        }
        let by = Actor::Leading(leader.label.clone());
        let ended = boards.mutate_settled(&team.project, |b| b.drop_goal(goal.id, &by, now_ms()));
        if let Ok((change, settled)) = ended {
            super::delegation::on_goal_change(state, &team.id, change).await;
            super::delegation::on_changes(state, &team.id, settled).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::orchestration::board::{GateState, Note};

    #[test]
    fn what_is_asked_for_is_about_the_work_handed_over_last() {
        let note = |at: i64, text: &str| Note {
            at,
            text: text.into(),
            ..Default::default()
        };
        let changes = |at: i64, summary: &str| Verdict {
            at,
            verdict: VerdictKind::Changes,
            summary: summary.into(),
            head: Some("c".repeat(40)),
            ..Default::default()
        };
        let mut task = Task {
            id: 1,
            progress: vec![note(3, "Take the new contract.")],
            verdicts: vec![changes(12, "No refund.")],
            ..Default::default()
        };
        let asked = |t: &Task, since: i64| asked_of("shop", t, since);
        // It ended at 10, was read at 12 and goes back with that.
        assert_eq!(
            asked(&task, 10),
            "The shop team reviewed the work you handed over (cccccccccccc) and asks for \
             changes: «No refund.»"
        );
        // With more to say than its reviewer found.
        task.progress.push(note(14, "And invoices."));
        assert!(asked(&task, 10).ends_with("«No refund.»\nIt adds: «And invoices.»"));
        // The next round is about what that brought, whatever an earlier
        // one asked for.
        assert_eq!(asked(&task, 20), "The shop team opened its task 1 again.");
        task.progress.push(note(22, "Round the total."));
        assert_eq!(
            asked(&task, 20),
            "The shop team opened its task 1 again: «Round the total.»"
        );
        // Its checks.
        task.gate = Some(GateRun {
            state: GateState::Failed,
            cmd: "npm test".into(),
            exit: Some(1),
            ended_at: Some(24),
            tail: "1 failed".into(),
            ..Default::default()
        });
        assert_eq!(
            asked(&task, 20),
            "The shop team's checks failed on the work you handed over. `npm test` failed with \
             exit code 1. Its output ends:\n```\n1 failed\n```"
        );
        assert_eq!(asked(&task, 30), "The shop team opened its task 1 again.");
    }
}
