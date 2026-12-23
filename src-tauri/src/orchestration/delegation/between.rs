//! What the leads of one application write to each other (docs/TEAMS.md
//! "The leads of an application"): the lead of the team that leads and those
//! of the teams that work for it, in any direction, and nobody else.
//!
//! A message waits in the thread of the team it is for, as any message for
//! its lead does — so it reaches a session, or its next start, by the same
//! paths and under the same rules — and stays in the writer's own thread
//! too, where nothing waits for it.

use super::*;
use crate::orchestration::application::teams_of;
use crate::orchestration::links::TeamName;

/// The word every lead goes by, whatever its role is called.
const LEAD: &str = "lead";

/// The lead of another team of `team`'s application that `to` names
/// (`"shop-pay/lead"`): its team. `None`: `to` names nobody of another team.
pub fn addressed(state: &AppState, team: &Team, to: &str) -> Result<Option<Team>, SendError> {
    let Some((name, role)) = to.trim().rsplit_once('/') else {
        return Ok(None);
    };
    let (name, role) = (name.trim(), role.trim());
    if name.eq_ignore_ascii_case(&team.label) {
        return Ok(None);
    }
    let mut others = teams_of(state, team);
    others.retain(|t| t.id != team.id);
    let named = |t: &&Team| t.id == name || t.label.eq_ignore_ascii_case(name);
    let Some(other) = others.iter().find(named) else {
        let labels: Vec<&str> = others.iter().map(|t| t.label.as_str()).collect();
        return Err(SendError::Invalid(match labels.is_empty() {
            true => format!("No team {name:?} works with this one."),
            false => format!(
                "No team {name:?} works with this one (teams: {}).",
                labels.join(", ")
            ),
        }));
    };
    let is_lead = other
        .lead()
        .is_some_and(|l| l.id.eq_ignore_ascii_case(role));
    if !is_lead && !role.eq_ignore_ascii_case(LEAD) {
        return Err(SendError::Denied(format!(
            "Only the leads of an application write to each other: write to its lead (to: \
             \"{}/{LEAD}\"), who tells its roles.",
            other.label
        )));
    }
    Ok(Some(other.clone()))
}

/// Whom `team` is to the team whose lead wrote `m`, as the one who reads it
/// is told.
pub(super) fn relation(team: &Team, from: &TeamName) -> String {
    match &team.led_by {
        Some(l) if l.team == from.team => "which leads this one".into(),
        Some(l) => format!("which works for the {} team as this one does", l.label),
        None => "which works for this one".into(),
    }
}

/// The lead of `team` (its role `sender`) writes to the lead of `other`, a
/// team of the same application. `task`: the task of this team that is that
/// one's, when it is about one. `may_dangerous`: as [`message`] has it.
pub async fn to_a_lead(
    state: &AppState,
    team: &Team,
    sender: &str,
    other: &Team,
    text: &str,
    task: Option<u64>,
    may_dangerous: bool,
) -> Result<Sent, SendError> {
    if team.stopped {
        return Err(SendError::Stopped);
    }
    if team.lead().is_none_or(|l| l.id != sender) {
        return Err(SendError::Denied(
            "Writing to another team is the lead's: write to yours (to: \"lead\").".into(),
        ));
    }
    let label = &other.label;
    if other.stopped {
        return Err(SendError::Denied(format!(
            "The {label} team is stopped: nobody reads it until your user lets that team go on."
        )));
    }
    let text = message_text(text)?;
    let Some(lead) = other.lead() else {
        return Err(SendError::Invalid(format!("The {label} team has no lead.")));
    };
    // The two boards share no numbers: that team reads which of its goals.
    let goal = match task {
        None => None,
        Some(id) => Some(goal_of(state, team, other, id)?),
    };
    let ungated = runs_unprompted(state, other, lead).await;
    if ungated && !may_dangerous {
        return Err(SendError::Dangerous(format!(
            "The lead of the {label} team runs without permission prompts, and this team was not \
             started with the right to write to such a session: put it on the work instead \
             (task_update on the task it has, or a question on the goal)."
        )));
    }
    let now = now_ms();
    state
        .teams
        .threads
        .allow(&team.id, sender, now)
        .map_err(SendError::TooMany)?;
    let named = team.session_name(sender);
    let to = other.session_name(&lead.id);
    let (theirs, claims) = state.teams.threads.post(
        &other.id,
        Message {
            at: now,
            from: named,
            from_team: Some(TeamName::of(team)),
            to: lead.id.clone(),
            goal,
            text: text.clone(),
            waiting: vec![lead.id.clone()],
            restricted: !may_dangerous,
            ..Default::default()
        },
    );
    let (ours, _) = state.teams.threads.post(
        &team.id,
        Message {
            at: now,
            from: sender.to_string(),
            to: to.clone(),
            to_team: Some(TeamName::of(other)),
            task,
            text,
            ..Default::default()
        },
    );
    publish_message(state, &team.id, &ours);
    let (theirs, delivered, waiting) = hand(state, other, theirs, claims, may_dangerous).await;
    publish_message(state, &other.id, &theirs);
    if !waiting.is_empty() {
        state.teams.nudge();
    }
    Ok(Sent {
        message: ours,
        delivered: delivered.iter().map(|_| to.clone()).collect(),
        waiting: waiting
            .into_iter()
            .map(|w| Later {
                role: to.clone(),
                ..w
            })
            .collect(),
        skipped: Vec::new(),
        ungated: ungated.then(|| to.clone()).into_iter().collect(),
    })
}

/// The goal of `other` that task `id` of `team` is.
fn goal_of(state: &AppState, team: &Team, other: &Team, id: u64) -> Result<u64, SendError> {
    let label = &other.label;
    if team.led_by.is_some() {
        return Err(SendError::Invalid(format!(
            "`task` is a task of this team's own board, which the {label} team does not read: \
             leave it out, and say in the message what it is about."
        )));
    }
    let boards = &state.teams.boards;
    let known = boards.read(&team.project, |b| b.get(id).map(|t| t.team.clone()));
    let is_theirs = |t: &crate::orchestration::board::ForTeam| t.id == other.id;
    match known {
        None => Err(SendError::Invalid(format!(
            "No task {id} on this team's board (task_list shows them)."
        ))),
        Some(t) => match t.filter(is_theirs) {
            None => Err(SendError::Invalid(format!(
                "Task {id} is not the {label} team's: leave `task` out, and say in the message \
                 what it is about."
            ))),
            Some(t) => t.goal.ok_or_else(|| {
                SendError::Invalid(format!(
                    "Task {id} is not with the {label} team yet: leave `task` out, and say in the \
                     message what it is about."
                ))
            }),
        },
    }
}
