//! Whose move it is (docs/TEAMS.md "Whose move it is"): for every open goal
//! and task of a team, who acts next — the lead, a role, a team that works
//! for this one, the user or Mother Claude — what that is, and since when.
//!
//! It is computed from the board's and the team's own states each time it
//! is read, and never stored, as what needs you is ([`super::needs`]); a
//! stopped team has none. `team_status` gives the caller its own
//! (`yourMoves`): a lead back from a restart or a compaction reads them
//! instead of the whole board.

use serde::Serialize;

use super::board::{
    goals_named, Board, FinalState, Goal, GoalStatus, ReviewState, Reviewer, Task, TaskStatus,
    WaitKind,
};
use super::teams::Team;

/// Who makes a move.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Who {
    Lead,
    /// A role other than the lead: [`Move::role`].
    Role,
    /// A team that works for this one: [`Move::team`], its id.
    Team,
    User,
    MotherClaude,
}

/// What a move is, in a word: a page says it in its own language, while
/// [`Move::what`] is the sentence a session reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum MoveKind {
    /// Plan a goal: write its tasks, then set it active.
    Plan,
    /// Approve a goal's plan, or send it back.
    Approve,
    /// Answer what the lead asks about a goal, or what a task needs.
    Answer,
    /// Write the tasks a goal needs, or close it.
    Tasks,
    /// Write the fix tasks a review or a check asked for, or rule that none
    /// is needed.
    Fix,
    /// Do a task, or a goal another team gave.
    Work,
    /// Hand a task to its role or its team.
    HandOut,
    /// Run the checks on work that is done.
    Checks,
    /// Give a verdict; Mother Claude's: open the review.
    Review,
    /// Merge a finished task's work.
    Merge,
    /// Take the finish step of an approved goal, then close it.
    Finish,
    /// Accept a proposed task, or decline it.
    Proposal,
    /// Clear what holds a task, or what a goal comes after.
    Unblock,
    /// Hand a task that was set aside back to its role, at its time; the
    /// user's: do what it waits for elsewhere.
    Later,
}

/// One thing a team waits for, and whose it is.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Move {
    pub who: Who,
    #[serde(skip)]
    pub kind: MoveKind,
    /// The role whose move it is (`who: role`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    /// The team whose move it is (`who: team`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub team: Option<String>,
    /// What the move is, in a sentence to whoever makes it.
    pub what: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub goal: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub task: Option<u64>,
    /// Since when it waits (epoch ms).
    pub since: i64,
}

impl Move {
    fn new(who: Who, kind: MoveKind, what: String, since: i64) -> Self {
        Self {
            who,
            kind,
            role: None,
            team: None,
            what,
            goal: None,
            task: None,
            since,
        }
    }

    /// The lead's.
    pub fn to_lead(kind: MoveKind, what: String, since: i64) -> Self {
        Self::new(Who::Lead, kind, what, since)
    }

    /// Whoever answers for goal `g`: the lead of the team that leads
    /// ([`super::links::asks_leader`]), or the user.
    fn to_approver(team: &Team, g: &Goal, kind: MoveKind, what: String, since: i64) -> Self {
        let leading = super::links::asks_leader(team, g);
        let who = if leading { Who::Team } else { Who::User };
        let mut m = Self::new(who, kind, what, since);
        m.team = g.from.as_ref().filter(|_| leading).map(|f| f.team.clone());
        m
    }

    fn goal(mut self, g: u64) -> Self {
        self.goal = Some(g);
        self
    }

    fn task(mut self, t: &Task) -> Self {
        self.task = Some(t.id);
        self.goal = t.goal_id;
        self
    }

    /// What tells it from every other move while it waits: its goal, its
    /// task and what it asks for (a reminder goes once a move).
    pub fn key(&self) -> String {
        format!(
            "{}/{}/{}",
            self.goal.unwrap_or(0),
            self.task.unwrap_or(0),
            self.what
        )
    }

    /// Whether it is `role`'s to make (the lead's when `lead`).
    pub fn is_for(&self, role: &str, lead: bool) -> bool {
        match self.who {
            Who::Lead => lead,
            Who::Role => self.role.as_deref() == Some(role),
            _ => false,
        }
    }
}

/// A title as a move quotes it.
fn titled(title: &str) -> String {
    format!(
        "«{}»",
        title.split_whitespace().collect::<Vec<_>>().join(" ")
    )
}

/// Every move `team` waits for on `board`, oldest first: what its goals and
/// its tasks wait for, and from whom.
pub fn of(team: &Team, board: &Board) -> Vec<Move> {
    if team.stopped {
        return Vec::new();
    }
    let lead = team
        .template
        .roles
        .iter()
        .find(|r| r.lead)
        .map(|r| r.id.as_str());
    let rule = team.review_rule();
    let due = board.final_reviews_due(&rule);
    let mut out = Vec::new();
    for g in board.goals.iter().filter(|g| !g.status.ended()) {
        let final_review = !board.final_stages(g, &rule).is_empty();
        out.extend(goal_move(team, board, g, final_review, due.contains(&g.id)));
        // It comes after a goal that was cancelled: its work cannot start
        // until the lead decides.
        let gone = board.cancelled_after(g);
        if !gone.is_empty() {
            let since = gone
                .iter()
                .filter_map(|a| board.goal(*a).and_then(|x| x.ended_at))
                .max()
                .unwrap_or(g.updated_at);
            let (which, them) = match gone.len() {
                1 => ("was", "it"),
                _ => ("were", "them"),
            };
            out.push(
                Move::new(
                    Who::Lead,
                    MoveKind::Unblock,
                    format!(
                        "Goal {} {} comes after {}, which {which} cancelled: open {them} again, or \
                         change what it comes after (team_goal {{\"id\": {}, \"after\": […]}}).",
                        g.id,
                        titled(&g.title),
                        goals_named(&gone),
                        g.id
                    ),
                    since,
                )
                .goal(g.id),
            );
        }
        // The questions the lead asked on it: the user's to answer.
        if let Some(since) = g.asking_since() {
            let n = g.open_questions().count();
            let what = match n {
                1 => "the lead's question".to_string(),
                n => format!("the lead's {n} questions"),
            };
            let what = format!("Answer {what} on goal {} {}.", g.id, titled(&g.title));
            out.push(Move::to_approver(team, g, MoveKind::Answer, what, since).goal(g.id));
        }
    }
    for t in &board.tasks {
        match t.status.ended() {
            false => out.extend(task_move(t, lead)),
            true => out.extend(merge_move(team, board, t)),
        }
    }
    out.sort_by_key(|m| m.since);
    out
}

/// [`of`], and what the lead does for the teams that work for its own
/// ([`super::links::moves_of`]): oldest first.
pub fn all(state: &crate::state::AppState, team: &Team) -> Vec<Move> {
    let led = super::links::led_now(state, team);
    let mut out = state.teams.boards.read(&team.project, |b| of(&led, b));
    out.extend(super::links::moves_of(state, team));
    out.sort_by_key(|m| m.since);
    out
}

/// The lead's merge of finished task `t`'s work, while it waits for one
/// and something still needs it: its goal is open (or it has none), or
/// another task builds on it.
fn merge_move(team: &Team, board: &Board, t: &Task) -> Option<Move> {
    let words = super::merged::words(team, board, t)?;
    let over = t
        .goal_id
        .and_then(|g| board.goal(g))
        .is_some_and(|g| g.status.ended());
    if over && board.waiting_for_merge(t.id).is_empty() {
        return None;
    }
    let what = format!("Task {} {} is done. {words}", t.id, titled(&t.title));
    let since = t.merge.as_ref().map_or(t.updated_at, |m| m.at);
    Some(Move::new(Who::Lead, MoveKind::Merge, what, since).task(t))
}

/// What goal `g` waits for itself, beyond its tasks' moves: its plan, its
/// final review, its finish.
fn goal_move(team: &Team, board: &Board, g: &Goal, final_review: bool, due: bool) -> Option<Move> {
    let id = g.id;
    let title = titled(&g.title);
    if g.status == GoalStatus::Planning {
        return Some(
            match g.asked_at {
                Some(at) => Move::to_approver(
                    team,
                    g,
                    MoveKind::Approve,
                    format!("Approve the plan of goal {id} {title}, or send it back."),
                    at,
                ),
                // It waits for the user's answers to the lead's questions:
                // theirs is the move ([`of`]).
                None if g.asking_since().is_some() => return None,
                None => {
                    let approval = match super::links::approver(team, g) {
                        Some(who) => format!(" to ask {who} to approve its plan"),
                        None => String::new(),
                    };
                    Move::new(
                        Who::Lead,
                        MoveKind::Plan,
                        format!(
                            "Plan goal {id} {title}: write its tasks (task_create), then set it \
                         active{approval}."
                        ),
                        g.updated_at,
                    )
                }
            }
            .goal(id),
        );
    }
    // Active: while a task of its work is open or waits to be merged, the
    // moves are its tasks'.
    let work = board
        .tasks
        .iter()
        .filter(|t| t.goal_id == Some(id) && !t.is_review());
    let (mut any, mut done, mut ended) = (false, false, g.updated_at);
    for t in work {
        if !t.status.ended() || t.unmerged().is_some() {
            return None;
        }
        any = true;
        done |= t.status == TaskStatus::Done;
        ended = ended.max(t.ended_at.unwrap_or(t.updated_at));
    }
    if !any {
        return Some(
            Move::new(
                Who::Lead,
                MoveKind::Tasks,
                format!(
                    "Goal {id} {title} has no tasks: write them (task_create), or close it with \
                     its report."
                ),
                g.updated_at,
            )
            .goal(id),
        );
    }
    if !done {
        return Some(
            Move::new(
                Who::Lead,
                MoveKind::Tasks,
                format!(
                    "None of goal {id} {title}'s tasks is done: write the tasks it still needs, \
                     or close it with its report."
                ),
                ended,
            )
            .goal(id),
        );
    }
    // The team it is for asked for changes, and nothing was done since.
    if let Some(asked) = g.asked_changes().filter(|a| ended <= a.at) {
        let from = g.from.as_ref().map_or("leading", |f| f.label.as_str());
        return Some(
            Move::new(
                Who::Lead,
                MoveKind::Fix,
                format!(
                    "The {from} team asked for changes on goal {id} {title}: write the fix tasks \
                     it needs (task_create with goalId {id}), or close it again with a ruling \
                     that says why none is needed."
                ),
                asked.at,
            )
            .goal(id),
        );
    }
    if due {
        return Some(
            Move::new(
                Who::MotherClaude,
                MoveKind::Review,
                format!("Open goal {id} {title}'s final review."),
                ended,
            )
            .goal(id),
        );
    }
    let finish = super::delegation::finish_words(team, g);
    let Some(r) = g.review.as_ref().filter(|_| final_review) else {
        return Some(
            Move::new(
                Who::Lead,
                MoveKind::Finish,
                format!("Goal {id} {title}'s work has ended. {finish}"),
                ended,
            )
            .goal(id),
        );
    };
    let m = match r.state {
        FinalState::Approved => Move::new(
            Who::Lead,
            MoveKind::Finish,
            format!("Goal {id} {title} is approved. {finish}"),
            r.approved_at.unwrap_or(r.opened_at),
        ),
        FinalState::Changes if r.checks_failed() => Move::new(
            Who::Lead,
            MoveKind::Fix,
            format!(
                "The checks failed on goal {id} {title}'s whole change: write the fix tasks \
                 (task_create); the checks run again once they have ended."
            ),
            r.gate
                .as_ref()
                .and_then(|x| x.ended_at)
                .unwrap_or(r.opened_at),
        ),
        FinalState::Changes => Move::new(
            Who::Lead,
            MoveKind::Fix,
            format!(
                "Goal {id} {title}'s final review asked for changes: write the fix tasks \
                 (task_create), or rule that none is needed (task_review {{\"goal\": {id}}}, \
                 approve with a ruling)."
            ),
            r.verdicts.last().map_or(r.opened_at, |v| v.at),
        ),
        FinalState::Open if r.checks_pending() => Move::new(
            Who::MotherClaude,
            MoveKind::Checks,
            format!(
                "Mother Claude runs {} on goal {id} {title}'s whole change; its final review \
                 opens once they pass.",
                r.gate.as_ref().map(|x| x.named()).unwrap_or_default()
            ),
            r.opened_at,
        ),
        FinalState::Open => match r.at.reviewer {
            Reviewer::User => Move::new(
                Who::User,
                MoveKind::Review,
                format!("Give your final verdict on goal {id} {title}'s whole change."),
                r.opened_at,
            ),
            Reviewer::Lead => Move::new(
                Who::Lead,
                MoveKind::Review,
                format!(
                    "Give your verdict on goal {id} {title}'s whole change at the {} stage \
                     (task_diff {{\"goal\": {id}}}, then task_review {{\"goal\": {id}}}){}.",
                    r.at.stage,
                    ruling(&r.at)
                ),
                r.opened_at,
            ),
            // The lead's of the team it is for.
            Reviewer::Leading => {
                let what = format!("Give the verdict on goal {id} {title}'s whole change.");
                match super::links::leader_of(team, g) {
                    Some(l) => Move {
                        team: Some(l.team.clone()),
                        ..Move::new(Who::Team, MoveKind::Review, what, r.opened_at)
                    },
                    // (Nobody leads this team any more.)
                    None => Move::new(Who::User, MoveKind::Review, what, r.opened_at),
                }
            }
            // A role's or a kind's: its review task's move.
            Reviewer::Role | Reviewer::Kind => return None,
        },
    };
    Some(m.goal(id))
}

/// ", with a ruling" when the stage waits for one.
fn ruling(at: &ReviewState) -> &'static str {
    if at.needs_ruling {
        ", with a ruling"
    } else {
        ""
    }
}

/// What open task `t` waits for, and from whom. `lead`: the lead's role.
fn task_move(t: &Task, lead: Option<&str>) -> Option<Move> {
    let id = t.id;
    let title = titled(&t.title);
    let role_or_lead = |role: Option<&String>, kind: MoveKind, what: String, since: i64| {
        let is_lead = role.is_some_and(|r| Some(r.as_str()) == lead);
        let who = if is_lead { Who::Lead } else { Who::Role };
        let mut m = Move::new(who, kind, what, since);
        if !is_lead {
            m.role = role.cloned();
        }
        m.task(t)
    };
    // What it waits for comes first, whoever holds it: a proposal's
    // acceptance and an answer are the lead's (or the user's); its goal's
    // plan and the tasks it depends on, their own moves.
    if let Some(w) = t.wait.as_ref() {
        let m = match w.kind {
            WaitKind::Proposal => Move::new(
                Who::Lead,
                MoveKind::Proposal,
                format!(
                    "Accept task {id} {title}, which {} proposes, or decline it (task_update).",
                    t.proposed_by
                        .as_deref()
                        .map(|r| format!("the {r} role"))
                        .unwrap_or_else(|| "a role".into())
                ),
                t.updated_at,
            ),
            WaitKind::Need => {
                let what = match w.need.as_deref() {
                    Some(super::board::ACCESS) => "access",
                    Some("context") => "context",
                    _ => "a decision",
                };
                let question = t
                    .blocked
                    .as_deref()
                    .map(|q| format!(": {}", titled(q)))
                    .unwrap_or_default();
                let who = if w.ask_user { Who::User } else { Who::Lead };
                Move::new(
                    who,
                    MoveKind::Answer,
                    format!("Task {id} {title} needs {what}{question}."),
                    t.updated_at,
                )
            }
            WaitKind::Later if w.for_user.is_some() => {
                let line = w.for_user.as_deref().unwrap_or_default();
                Move::new(
                    Who::User,
                    MoveKind::Later,
                    format!(
                        "Task {id} {title} waits for something you do elsewhere: {}.",
                        titled(line)
                    ),
                    t.told_user.as_ref().map_or(t.updated_at, |told| told.at),
                )
            }
            WaitKind::Later => {
                let what = w.text();
                let role = t.role.as_deref().unwrap_or("its");
                Move::new(
                    Who::MotherClaude,
                    MoveKind::Later,
                    format!("Hand task {id} {title} back to the {role} role at its time. {what}"),
                    t.updated_at,
                )
            }
            WaitKind::Team => {
                let team = t.team.clone().unwrap_or_default();
                let what = match team.goal {
                    Some(g) => format!(
                        "Task {id} {title} is with the {} team: its goal {g}.",
                        team.label
                    ),
                    None => format!("Hand task {id} {title} to the {} team.", team.label),
                };
                let (who, kind) = match team.goal {
                    Some(_) => (Who::Team, MoveKind::Work),
                    None => (Who::MotherClaude, MoveKind::HandOut),
                };
                let mut m = Move::new(who, kind, what, t.updated_at);
                m.team = (who == Who::Team).then_some(team.id);
                m
            }
            _ => return None,
        };
        return Some(m.task(t));
    }
    // Blocked by hand, without a wait (an older build): the lead's to clear.
    if let Some(b) = t.blocked.as_deref() {
        return Some(
            Move::new(
                Who::Lead,
                MoveKind::Unblock,
                format!("Task {id} {title} is blocked: {}.", titled(b)),
                t.updated_at,
            )
            .task(t),
        );
    }
    match t.status {
        TaskStatus::Claimed | TaskStatus::InProgress => {
            let what = match (t.review_of, t.review_of_goal) {
                (Some(w), _) => format!(
                    "Give your verdict on task {w}'s work (task_diff {{\"id\": {w}}}, then \
                     task_review {{\"id\": {w}}})."
                ),
                (None, Some(g)) => format!(
                    "Give your verdict on goal {g}'s whole change (task_diff {{\"goal\": {g}}}, \
                     then task_review {{\"goal\": {g}}})."
                ),
                (None, None) => format!(
                    "Finish task {id} {title} with task_done, or say what you need with \
                     task_update."
                ),
            };
            let kind = match t.is_review() {
                true => MoveKind::Review,
                false => MoveKind::Work,
            };
            Some(role_or_lead(
                t.role.as_ref(),
                kind,
                what,
                t.round_started_at.unwrap_or(t.updated_at),
            ))
        }
        TaskStatus::Review => {
            if t.gate_pending() {
                return Some(
                    Move::new(
                        Who::MotherClaude,
                        MoveKind::Checks,
                        format!("Run the gate on task {id} {title}."),
                        t.updated_at,
                    )
                    .task(t),
                );
            }
            let Some(s) = t.stage() else {
                // A team that reviews without stages: the lead.
                return Some(
                    Move::new(
                        Who::Lead,
                        MoveKind::Review,
                        format!(
                            "Review task {id} {title}'s work: accept it or send it back \
                             (task_review {{\"id\": {id}}})."
                        ),
                        t.updated_at,
                    )
                    .task(t),
                );
            };
            let m = match s.reviewer {
                Reviewer::User => Move::new(
                    Who::User,
                    MoveKind::Review,
                    format!(
                        "Give your verdict on task {id} {title}'s work at the {} stage.",
                        s.stage
                    ),
                    t.updated_at,
                ),
                Reviewer::Lead => Move::new(
                    Who::Lead,
                    MoveKind::Review,
                    format!(
                        "Give your verdict on task {id} {title}'s work at the {} stage \
                         (task_diff, then task_review {{\"id\": {id}}}){}.",
                        s.stage,
                        ruling(s)
                    ),
                    t.updated_at,
                ),
                // A role's or a kind's stage: its review task's move, or
                // Mother Claude's while it has none.
                Reviewer::Role | Reviewer::Kind if s.child.is_none() => Move::new(
                    Who::MotherClaude,
                    MoveKind::Review,
                    format!("Open task {id} {title}'s review at the {} stage.", s.stage),
                    t.updated_at,
                ),
                Reviewer::Role | Reviewer::Kind | Reviewer::Leading => return None,
            };
            Some(m.task(t))
        }
        TaskStatus::Todo => Some(
            Move::new(
                Who::MotherClaude,
                MoveKind::HandOut,
                format!(
                    "Hand task {id} {title} to {}.",
                    match (&t.role, &t.kind) {
                        (Some(r), _) => format!("the {r} role"),
                        (None, Some(k)) => format!("a role of the {k} kind"),
                        (None, None) => "a role".into(),
                    }
                ),
                t.updated_at,
            )
            .task(t),
        ),
        TaskStatus::Done | TaskStatus::Failed | TaskStatus::Cancelled => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::orchestration::board::{Asked, GoalFrom, GoalReview, Verdict, VerdictKind, Wait};
    use crate::orchestration::links::LedBy;
    use crate::orchestration::teams::{self, Team};
    use crate::orchestration::templates::Approver;
    use crate::orchestration::templates::{self, Stage};

    /// A team of the first built-in template (a lead, `lead`, and workers)
    /// that reviews nothing, its plans the lead's to approve.
    fn team() -> Team {
        let mut template = templates::builtins().remove(0);
        template.approvals = Default::default();
        template.review = None;
        template.integration.review = Some(false);
        template.integration.finish = None;
        Team {
            id: teams::new_team_id(),
            project: "/w/shop".into(),
            label: "shop".into(),
            template_id: template.id.clone(),
            template,
            account: "default".into(),
            overrides: Default::default(),
            folders: Default::default(),
            created_at: 0,
            stopped: false,
            starter: Default::default(),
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
        }
    }

    /// The team with a final review: the lead's stage, then the user's.
    fn reviewed() -> Team {
        let mut t = team();
        t.template.integration.review = Some(true);
        t.template.review = Some(templates::Review {
            stages: vec![Stage {
                id: "lead".into(),
                by: "lead".into(),
                ..Default::default()
            }],
            ..Default::default()
        });
        t.template.approvals.finish = Approver::User;
        t
    }

    fn lead_id(t: &Team) -> String {
        t.template.roles.iter().find(|r| r.lead).unwrap().id.clone()
    }

    fn task(id: u64, status: TaskStatus) -> Task {
        Task {
            id,
            title: format!("Task {id}"),
            role: Some("frontend".into()),
            status,
            updated_at: 100 + id as i64,
            ..Default::default()
        }
    }

    fn goal(id: u64, status: GoalStatus) -> Goal {
        Goal {
            id,
            title: format!("Goal {id}"),
            status,
            updated_at: 10 + id as i64,
            ..Default::default()
        }
    }

    fn board(goals: Vec<Goal>, tasks: Vec<Task>) -> Board {
        Board {
            goals,
            tasks,
            ..Board::new("/w/shop")
        }
    }

    fn who(moves: &[Move]) -> Vec<(Who, Option<u64>, Option<u64>)> {
        moves.iter().map(|m| (m.who, m.goal, m.task)).collect()
    }

    #[test]
    fn a_goals_plan_is_the_leads_until_it_asks_and_then_the_users() {
        let mut t = team();
        let mut asked = goal(2, GoalStatus::Planning);
        asked.asked_at = Some(50);
        let b = board(vec![goal(1, GoalStatus::Planning), asked], vec![]);
        let moves = of(&t, &b);
        assert_eq!(
            who(&moves),
            vec![(Who::Lead, Some(1), None), (Who::User, Some(2), None)]
        );
        assert_eq!(
            moves[0].what,
            "Plan goal 1 «Goal 1»: write its tasks (task_create), then set it active."
        );
        assert_eq!(moves[0].since, 11);
        // When the user approves plans, setting it active asks them.
        t.template.approvals.plan = Approver::User;
        assert!(of(&t, &b)[0]
            .what
            .ends_with("to ask your user to approve its plan."));
        // A stopped team has no moves.
        t.stopped = true;
        assert!(of(&t, &b).is_empty());
    }

    #[test]
    fn the_leads_questions_on_a_goal_are_the_users_to_answer() {
        use crate::orchestration::board::Question;
        let t = team();
        let ask = |id: u64, at: i64| Question {
            id,
            text: "Which database?".into(),
            asked_at: at,
            ..Default::default()
        };
        // Planning: the goal waits for the answers, not for the lead.
        let mut planning = goal(1, GoalStatus::Planning);
        planning.questions = vec![ask(1, 30), ask(2, 20)];
        // Active: its tasks' moves go on beside them.
        let mut active = goal(2, GoalStatus::Active);
        active.questions = vec![ask(1, 40)];
        let mut held = task(5, TaskStatus::InProgress);
        held.goal_id = Some(2);
        held.claimed_by = Some("s-frontend".into());
        let b = board(vec![planning, active], vec![held]);
        let moves = of(&t, &b);
        assert_eq!(
            who(&moves),
            vec![
                (Who::User, Some(1), None),
                (Who::User, Some(2), None),
                (Who::Role, Some(2), Some(5)),
            ]
        );
        assert_eq!(
            moves[0].what,
            "Answer the lead's 2 questions on goal 1 «Goal 1»."
        );
        assert_eq!(moves[0].since, 20);
        assert_eq!(
            moves[1].what,
            "Answer the lead's question on goal 2 «Goal 2»."
        );
        // Answered or withdrawn, the plan is the lead's again.
        let mut b = b;
        b.goals[0].questions[0].answer = Some(Default::default());
        b.goals[0].questions[1].withdrawn_at = Some(50);
        assert_eq!(who(&of(&t, &b))[0], (Who::Lead, Some(1), None));
    }

    #[test]
    fn finished_work_that_waits_to_be_merged_is_the_leads_move() {
        use crate::orchestration::board::{Merge, MergeState};
        let mut t = reviewed();
        t.template.integration.branch = Some("main".into());
        let commit = "0123456789abcdef0123456789abcdef01234567";
        let done = |id: u64, at: i64| Task {
            goal_id: Some(1),
            ended_at: Some(at),
            merge: Some(Merge {
                state: MergeState::Waiting,
                commit: commit.into(),
                at,
                ..Default::default()
            }),
            ..task(id, TaskStatus::Done)
        };
        let mut waits = task(7, TaskStatus::Todo);
        waits.goal_id = Some(1);
        waits.wait = Some(Wait {
            kind: WaitKind::Merge,
            on: vec![5],
            ..Default::default()
        });
        let mut b = board(
            vec![goal(1, GoalStatus::Active)],
            vec![done(5, 40), waits.clone()],
        );
        let moves = of(&t, &b);
        assert_eq!(who(&moves), vec![(Who::Lead, Some(1), Some(5))]);
        assert_eq!(moves[0].since, 40);
        assert_eq!(
            moves[0].what,
            "Task 5 «Task 5» is done. Merge its work into main: git merge 0123456789ab, as its \
             own Bash call. What builds on it waits for that: task 7. Merged as another commit (a \
             squash, a rebase), or not to be merged at all: task_update {\"id\": 5, \"merged\": \
             true}."
        );
        // Its work all ended: the goal's review waits for the merge, and
        // is nobody's move yet.
        b.tasks.pop();
        let moves = of(&t, &b);
        assert_eq!(who(&moves), vec![(Who::Lead, Some(1), Some(5))]);
        assert!(!moves[0].what.contains("What builds on it"));
        b.tasks[0].merge.as_mut().unwrap().state = MergeState::Found;
        assert_eq!(who(&of(&t, &b)), vec![(Who::MotherClaude, Some(1), None)]);
        // A goal that is over needs no merge, unless another task still
        // builds on the work.
        b.goals[0].status = GoalStatus::Cancelled;
        b.tasks = vec![done(5, 40)];
        assert!(of(&t, &b).is_empty());
        b.goals.push(goal(2, GoalStatus::Active));
        waits.goal_id = Some(2);
        b.tasks.push(waits);
        assert_eq!(who(&of(&t, &b)), vec![(Who::Lead, Some(1), Some(5))]);
    }

    #[test]
    fn a_goal_after_a_cancelled_one_is_the_leads_to_decide() {
        let t = team();
        let mut gone = goal(1, GoalStatus::Cancelled);
        gone.ended_at = Some(60);
        let mut open = goal(2, GoalStatus::Active);
        open.after = vec![1];
        // Its task waits for goal 1: nobody's move but the lead's decision.
        let mut waits = task(5, TaskStatus::Todo);
        waits.goal_id = Some(2);
        waits.wait = Some(Wait {
            kind: WaitKind::After,
            on: vec![1],
            ended: vec![1],
            ..Default::default()
        });
        let b = board(vec![gone, open], vec![waits]);
        let moves = of(&t, &b);
        assert_eq!(who(&moves), vec![(Who::Lead, Some(2), None)]);
        assert_eq!(
            moves[0].what,
            "Goal 2 «Goal 2» comes after goal 1, which was cancelled: open it again, or change \
             what it comes after (team_goal {\"id\": 2, \"after\": […]})."
        );
        assert_eq!(moves[0].since, 60);
        // Waiting for an open goal is nobody's move.
        let mut b = b;
        b.goals[0].status = GoalStatus::Active;
        b.tasks[0].wait.as_mut().unwrap().ended.clear();
        assert!(of(&t, &b).iter().all(|m| m.goal != Some(2)));
    }

    #[test]
    fn a_task_held_is_its_roles_and_one_the_lead_holds_the_leads() {
        let t = team();
        let lead = lead_id(&t);
        let mut mine = task(1, TaskStatus::InProgress);
        mine.round_started_at = Some(70);
        let mut leads = task(2, TaskStatus::Claimed);
        leads.role = Some(lead.clone());
        let mut review = task(3, TaskStatus::Claimed);
        review.role = Some("backend".into());
        review.review_of = Some(1);
        let moves = of(&t, &board(vec![], vec![mine, leads, review]));
        assert_eq!(
            who(&moves),
            vec![
                (Who::Role, None, Some(1)),
                (Who::Lead, None, Some(2)),
                (Who::Role, None, Some(3))
            ]
        );
        assert_eq!(moves[0].role.as_deref(), Some("frontend"));
        assert_eq!(moves[0].since, 70, "since its round started");
        assert_eq!(
            moves[0].what,
            "Finish task 1 «Task 1» with task_done, or say what you need with task_update."
        );
        assert!(moves[0].is_for("frontend", false));
        assert!(!moves[0].is_for("backend", false));
        assert_eq!(moves[1].role, None);
        assert!(moves[1].is_for(&lead, true));
        assert!(moves[2]
            .what
            .starts_with("Give your verdict on task 1's work"));
        assert_eq!(moves[2].role.as_deref(), Some("backend"));
    }

    #[test]
    fn a_held_task_that_waits_for_an_answer_is_the_answerers() {
        let t = team();
        let mut needs = task(1, TaskStatus::InProgress);
        needs.blocked = Some("Which API?".into());
        needs.wait = Some(Wait {
            kind: WaitKind::Need,
            need: Some("context".into()),
            ..Default::default()
        });
        let mut blocked = task(2, TaskStatus::Claimed);
        blocked.blocked = Some("The API is down".into());
        let moves = of(&t, &board(vec![], vec![needs, blocked]));
        assert_eq!(
            who(&moves),
            vec![(Who::Lead, None, Some(1)), (Who::Lead, None, Some(2))],
            "not its holder's while it waits"
        );
        assert_eq!(
            moves[0].what,
            "Task 1 «Task 1» needs context: «Which API?»."
        );
        assert_eq!(
            moves[1].what,
            "Task 2 «Task 2» is blocked: «The API is down»."
        );
    }

    #[test]
    fn what_a_task_waits_for_says_whose_it_is() {
        let t = team();
        let mut proposal = task(1, TaskStatus::Todo);
        proposal.proposed_by = Some("backend".into());
        proposal.wait = Some(Wait {
            kind: WaitKind::Proposal,
            ..Default::default()
        });
        let mut for_lead = task(2, TaskStatus::Todo);
        for_lead.blocked = Some("Which API?".into());
        for_lead.wait = Some(Wait {
            kind: WaitKind::Need,
            need: Some("decision".into()),
            ..Default::default()
        });
        let mut for_user = for_lead.clone();
        for_user.id = 3;
        for_user.title = "Task 3".into();
        for_user.wait.as_mut().unwrap().ask_user = true;
        for_user.wait.as_mut().unwrap().need = Some(super::super::board::ACCESS.into());
        let mut on_deps = task(4, TaskStatus::Todo);
        on_deps.wait = Some(Wait {
            kind: WaitKind::Deps,
            on: vec![1],
            ..Default::default()
        });
        let ready = task(5, TaskStatus::Todo);
        let mut by_kind = task(6, TaskStatus::Todo);
        by_kind.role = None;
        by_kind.kind = Some("implementer".into());
        let moves = of(
            &t,
            &board(
                vec![],
                vec![proposal, for_lead, for_user, on_deps, ready, by_kind],
            ),
        );
        assert_eq!(
            who(&moves),
            vec![
                (Who::Lead, None, Some(1)),
                (Who::Lead, None, Some(2)),
                (Who::User, None, Some(3)),
                (Who::MotherClaude, None, Some(5)),
                (Who::MotherClaude, None, Some(6)),
            ],
            "what waits for other tasks has no move of its own"
        );
        assert_eq!(
            moves[0].what,
            "Accept task 1 «Task 1», which the backend role proposes, or decline it \
             (task_update)."
        );
        assert_eq!(
            moves[1].what,
            "Task 2 «Task 2» needs a decision: «Which API?»."
        );
        assert_eq!(moves[2].what, "Task 3 «Task 3» needs access: «Which API?».");
        assert_eq!(moves[3].what, "Hand task 5 «Task 5» to the frontend role.");
        assert_eq!(
            moves[4].what,
            "Hand task 6 «Task 6» to a role of the implementer kind."
        );
    }

    #[test]
    fn a_task_in_review_waits_for_its_stages_reviewer_or_the_gate() {
        let t = team();
        let stage = |reviewer: Reviewer, child: Option<u64>| ReviewState {
            stage: "check".into(),
            reviewer,
            round: 1,
            child,
            ..Default::default()
        };
        let in_review = |id: u64, s: Option<ReviewState>| Task {
            review: s,
            ..task(id, TaskStatus::Review)
        };
        let mut gated = in_review(6, Some(stage(Reviewer::Lead, None)));
        gated.gate = Some(super::super::board::GateRun::default());
        let mut ruling = in_review(7, Some(stage(Reviewer::Lead, None)));
        ruling.review.as_mut().unwrap().needs_ruling = true;
        let moves = of(
            &t,
            &board(
                vec![],
                vec![
                    in_review(1, None),
                    in_review(2, Some(stage(Reviewer::User, None))),
                    in_review(3, Some(stage(Reviewer::Lead, None))),
                    in_review(4, Some(stage(Reviewer::Role, None))),
                    in_review(5, Some(stage(Reviewer::Kind, Some(9)))),
                    gated,
                    ruling,
                ],
            ),
        );
        assert_eq!(
            who(&moves),
            vec![
                (Who::Lead, None, Some(1)),
                (Who::User, None, Some(2)),
                (Who::Lead, None, Some(3)),
                (Who::MotherClaude, None, Some(4)),
                (Who::MotherClaude, None, Some(6)),
                (Who::Lead, None, Some(7)),
            ],
            "a review task held is the move of task 5"
        );
        assert_eq!(
            moves[0].what,
            "Review task 1 «Task 1»'s work: accept it or send it back (task_review {\"id\": \
             1})."
        );
        assert_eq!(moves[4].what, "Run the gate on task 6 «Task 6».");
        assert!(moves[5].what.ends_with(", with a ruling."));
    }

    #[test]
    fn an_active_goal_moves_once_its_work_has_ended() {
        let t = team();
        let lead = lead_id(&t);
        let of_goal = |id: u64, g: u64, status: TaskStatus| Task {
            goal_id: Some(g),
            ended_at: status.ended().then_some(200 + id as i64),
            ..task(id, status)
        };
        let b = board(
            vec![
                goal(1, GoalStatus::Active),
                goal(2, GoalStatus::Active),
                goal(3, GoalStatus::Active),
                goal(4, GoalStatus::Active),
                goal(5, GoalStatus::Done),
            ],
            vec![
                of_goal(1, 1, TaskStatus::Done),
                of_goal(2, 1, TaskStatus::InProgress),
                of_goal(3, 2, TaskStatus::Done),
                of_goal(4, 2, TaskStatus::Cancelled),
                of_goal(5, 3, TaskStatus::Failed),
            ],
        );
        let moves = of(&t, &b);
        let goals: Vec<_> = moves.iter().filter(|m| m.task.is_none()).collect();
        assert_eq!(
            goals.iter().map(|m| (m.who, m.goal)).collect::<Vec<_>>(),
            vec![
                (Who::Lead, Some(4)),
                (Who::Lead, Some(2)),
                (Who::Lead, Some(3))
            ],
            "goal 1 still works; an ended goal has no move"
        );
        assert!(goals[0].what.contains("has no tasks"));
        assert!(goals[2].what.contains("None of goal 3"));
        assert!(goals[1]
            .what
            .starts_with("Goal 2 «Goal 2»'s work has ended. Close it"));
        assert_eq!(goals[1].since, 204, "since its last task ended");
        assert!(goals.iter().all(|m| m.is_for(&lead, true)));
        // A team that reviews its tasks reviews a goal's whole change at
        // the lead's stage: Mother Claude opens that review first.
        let mut t = t;
        t.template.integration.review = Some(true);
        let moves = of(&t, &b);
        let goal2 = moves.iter().find(|m| m.goal == Some(2) && m.task.is_none());
        assert_eq!(goal2.map(|m| m.who), Some(Who::MotherClaude));
    }

    #[test]
    fn a_goals_final_review_is_mother_claudes_to_open_then_its_stages() {
        let t = reviewed();
        let ended = Task {
            goal_id: Some(1),
            ended_at: Some(300),
            ..task(1, TaskStatus::Done)
        };
        // Its work has ended and no review is open: Mother Claude opens it.
        let mut b = board(vec![goal(1, GoalStatus::Active)], vec![ended]);
        assert_eq!(who(&of(&t, &b)), vec![(Who::MotherClaude, Some(1), None)]);
        // Open at the lead's stage, then the user's.
        let at = |reviewer: Reviewer| ReviewState {
            stage: "lead".into(),
            reviewer,
            round: 1,
            ..Default::default()
        };
        b.goals[0].review = Some(GoalReview {
            at: at(Reviewer::Lead),
            opened_at: 400,
            ..Default::default()
        });
        let moves = of(&t, &b);
        assert_eq!(who(&moves), vec![(Who::Lead, Some(1), None)]);
        assert_eq!(moves[0].since, 400);
        assert!(moves[0].what.contains("task_review {\"goal\": 1}"));
        b.goals[0].review.as_mut().unwrap().at = at(Reviewer::User);
        assert_eq!(who(&of(&t, &b)), vec![(Who::User, Some(1), None)]);
        // At the leading team's: that team's, while it leads this one.
        b.goals[0].review.as_mut().unwrap().at = at(Reviewer::Leading);
        b.goals[0].from = Some(GoalFrom {
            team: "tm_shop".into(),
            label: "shop".into(),
            ..Default::default()
        });
        assert_eq!(who(&of(&t, &b)), vec![(Who::User, Some(1), None)]);
        let mut led = reviewed();
        led.led_by = Some(LedBy {
            team: "tm_shop".into(),
            ..Default::default()
        });
        let moves = of(&led, &b);
        assert_eq!(who(&moves), vec![(Who::Team, Some(1), None)]);
        assert_eq!(moves[0].team.as_deref(), Some("tm_shop"));
        // It sent the work back after all of it was done: the lead's.
        let mut back = b.clone();
        back.goals[0].review = None;
        back.goals[0].from.as_mut().unwrap().asked = Some(Asked {
            at: 450,
            text: "No refund".into(),
        });
        let moves = of(&led, &back);
        assert_eq!(who(&moves), vec![(Who::Lead, Some(1), None)]);
        assert!(moves[0].what.starts_with("The shop team asked for changes"));
        // Its fixes ended: the review is Mother Claude's to open.
        back.tasks[0].ended_at = Some(460);
        assert_eq!(
            who(&of(&led, &back)),
            vec![(Who::MotherClaude, Some(1), None)]
        );
        b.goals[0].from = None;
        b.goals[0].review.as_mut().unwrap().at = at(Reviewer::User);
        // Changes asked: the lead writes the fixes.
        let r = b.goals[0].review.as_mut().unwrap();
        r.state = FinalState::Changes;
        r.verdicts.push(Verdict {
            verdict: VerdictKind::Changes,
            at: 500,
            ..Default::default()
        });
        let moves = of(&t, &b);
        assert_eq!(who(&moves), vec![(Who::Lead, Some(1), None)]);
        assert_eq!(moves[0].since, 500);
        assert!(moves[0].what.contains("asked for changes"));
        // Approved: the lead's finish step.
        let r = b.goals[0].review.as_mut().unwrap();
        r.state = FinalState::Approved;
        r.approved_at = Some(600);
        let moves = of(&t, &b);
        assert_eq!(who(&moves), vec![(Who::Lead, Some(1), None)]);
        assert!(moves[0]
            .what
            .starts_with("Goal 1 «Goal 1» is approved. Close it"));
        assert_eq!(moves[0].since, 600);
    }

    #[test]
    fn moves_are_oldest_first_and_serialise_without_empty_fields() {
        let t = team();
        let mut old = task(9, TaskStatus::Todo);
        old.updated_at = 1;
        let b = board(
            vec![goal(1, GoalStatus::Planning)],
            vec![task(2, TaskStatus::Todo), old],
        );
        let moves = of(&t, &b);
        assert_eq!(
            moves.iter().map(|m| m.since).collect::<Vec<_>>(),
            vec![1, 11, 102]
        );
        let v = serde_json::to_value(&moves[1]).unwrap();
        assert_eq!(
            v,
            serde_json::json!({
                "who": "lead",
                "what": "Plan goal 1 «Goal 1»: write its tasks (task_create), then set it active.",
                "goal": 1,
                "since": 11
            })
        );
        assert_eq!(
            serde_json::to_value(Who::MotherClaude).unwrap(),
            "motherClaude"
        );
    }
}
