//! Goals: what a change to one takes, what it tells whom, and the goals the
//! lead hears of.

use std::collections::HashMap;

use super::*;

/// What a change to goal `goal` (none: a new one) takes on `team`, `to`
/// the status it asks for: who approves its plan, and the tip of the
/// team's branch a goal whose work starts records — read only when one may:
/// an approval (active), a close (done: the goals after it), a change of
/// what it comes after (`ordered`); whether a final review stands before
/// the lead closes it, its finish step — and, for done in a team that
/// merges, whether the target holds its work (docs/TEAMS.md "Finishing a
/// goal").
pub async fn goal_rule(
    state: &AppState,
    team: &Team,
    goal: Option<u64>,
    to: Option<GoalStatus>,
    ordered: bool,
) -> GoalRule {
    use super::super::templates::FinishStep;
    let t = &team.template;
    let review = team.review_rule();
    let about = goal.and_then(|g| {
        let boards = &state.teams.boards;
        boards.read(&team.project, |b| {
            let goal = b.goal(g)?;
            Some((goal.clone(), !b.final_stages(goal, &review).is_empty()))
        })
    });
    // (Of a new one nobody knows yet what its work will be.)
    let (about, final_review) =
        about.unwrap_or_else(|| (Goal::default(), !review.final_stages().is_empty()));
    let mut rule = GoalRule {
        // (A goal the leading team gave is never its lead's own to approve.)
        by_user: t.plans_by_user() || about.from.is_some(),
        base: None,
        final_review,
        finish: super::super::links::finish_of(team, &about),
        branch: t.team_branch().map(str::to_string),
        target: t.finish_target().map(str::to_string),
        merged: None,
        pushed: None,
    };
    if ordered || matches!(to, Some(GoalStatus::Active | GoalStatus::Done)) {
        rule.base = branch_tip(state, team).await;
    }
    if let (Some(GoalStatus::Done), Some(g)) = (to, goal) {
        match rule.finish {
            FinishStep::Merge => rule.merged = merge_check(state, team, g).await,
            FinishStep::Pr => rule.pushed = push_check(state, team, g).await,
            FinishStep::Keep | FinishStep::HandOver => {}
        }
    }
    rule
}

/// What the lead does once goal `g`'s final review approved it: its
/// team's finish step (`integration.finish`), then close the goal with its
/// report (docs/TEAMS.md "Finishing a goal").
pub fn finish_words(team: &Team, g: &Goal) -> String {
    use super::super::templates::FinishStep;
    let id = g.id;
    let t = &team.template;
    let branch = t.team_branch().unwrap_or("the team's branch");
    let target = t.finish_target().unwrap_or("its target");
    let close = format!("team_goal {{\"id\": {id}, \"status\": \"done\", \"report\": …");
    let commit = g
        .review
        .as_ref()
        .filter(|r| r.state == FinalState::Approved)
        .and_then(|r| r.head.as_deref())
        .map(|h| format!(" (at {}, the commit its review approved)", short_commit(h)))
        .unwrap_or_default();
    match super::super::links::finish_of(team, g) {
        FinishStep::HandOver => format!(
            "Close it with its report — what came of it, for the {} team: {close}}}. Mother \
             Claude hands its work{commit} over to that team, which reviews it and merges it; \
             should it ask for changes, the goal opens again.",
            g.from.as_ref().map_or("leading", |f| f.label.as_str())
        ),
        FinishStep::Keep => format!(
            "Close it with its report — what came of it: {close}}}. Its work stays where it is."
        ),
        FinishStep::Merge => format!(
            "Merge {branch}{commit} into {target} in the team's home folder — git merge, each \
             git command its own Bash call — then close it with its report: {close}}}. Mother \
             Claude checks that {target} holds it."
        ),
        FinishStep::Pr => format!(
            "Push {branch}{commit} and open a pull request against {target} — git push, then \
             gh pr create, each its own Bash call — then close it with its report and the pull \
             request's address: {close}, \"pullRequest\": \"https://…\"}}. Mother Claude \
             reads where your push left {branch}."
        ),
    }
}

/// What the one who gave a verdict in goal `g`'s final review is told
/// comes next (`task_review {goal}`'s answer): the lead, what is its to do.
pub fn final_next(team: &Team, g: &Goal, lead: bool) -> String {
    let id = g.id;
    let Some(r) = &g.review else {
        return String::new();
    };
    let next = match r.state {
        FinalState::Approved if lead => format!(
            "Goal {id}'s final review approved it. {}",
            finish_words(team, g)
        ),
        FinalState::Approved => {
            format!("Goal {id}'s final review approved it: its finish step is the lead's.")
        }
        FinalState::Changes if lead => format!(
            "Write the fix tasks goal {id} needs (task_create with goalId {id}); its final review \
             reads the change again at stage {} once they have ended.",
            r.at.stage
        ),
        FinalState::Changes => format!(
            "The lead writes the fix tasks goal {id} needs; its final review reads the change \
             again at stage {} once they have ended.",
            r.at.stage
        ),
        FinalState::Open if r.at.needs_ruling => format!(
            "Goal {id} waits for the lead's ruling: its final review asked for changes again \
             (round {}).",
            r.at.round
        ),
        FinalState::Open => format!(
            "Goal {id}'s final review goes on to stage {}.",
            stage_line(&r.at)
        ),
    };
    match lead {
        true => next,
        false => format!("{next} Wait for Mother Claude's next message."),
    }
}

/// Where goal `g`'s final review stands, for a lead that hears of the goal
/// whole (its conversation is new, or had not heard of it).
pub fn final_line(team: &Team, g: &Goal) -> Option<String> {
    let r = g
        .review
        .as_ref()
        .filter(|_| g.status == GoalStatus::Active)?;
    let id = g.id;
    let st = &r.at;
    Some(match r.state {
        FinalState::Approved => format!("Its final review approved it. {}", finish_words(team, g)),
        FinalState::Changes if r.checks_failed() => format!(
            "The checks on its whole change failed ({}): the fix tasks are yours to write \
             (team_goal {{\"id\": {id}}} has the output); then the checks run again, and its \
             final review at stage {}.",
            r.gate.as_ref().map(|x| x.line()).unwrap_or_default(),
            st.stage
        ),
        FinalState::Changes => format!(
            "Its final review asked for changes at stage {}: the fix tasks are yours to write \
             (team_goal {{\"id\": {id}}} has its findings).",
            st.stage
        ),
        FinalState::Open if r.checks_pending() => format!(
            "Mother Claude runs {} on its whole change: its final review opens at stage {} once \
             they pass.",
            r.gate.as_ref().map(|x| x.named()).unwrap_or_default(),
            stage_line(st)
        ),
        FinalState::Open if st.needs_ruling => format!(
            "Its final review asked for changes again and waits for your ruling: task_review \
             {{\"goal\": {id}, \"verdict\": …, \"ruling\": …}}."
        ),
        FinalState::Open if st.reviewer == Reviewer::Lead => format!(
            "Its final review waits for your verdict at stage {}: read task_diff {{\"goal\": \
             {id}}}, then give it with task_review {{\"goal\": {id}, …}}.",
            st.stage
        ),
        FinalState::Open => format!("It is in its final review, at stage {}.", stage_line(st)),
    })
}

/// What the lead hears of a step in a goal's final review, and whether it
/// starts the lead's session for it (docs/TEAMS.md "Finishing a goal"): a
/// step that asks something of the lead does — its verdict, the fix tasks,
/// a ruling, the finish step; one that goes on elsewhere reaches it only
/// while it runs. None for the lead's own verdicts (its answer says what
/// comes next) and for a stage's review task opened again.
pub fn final_notice(team: &Team, change: &GoalChange) -> Option<(String, bool)> {
    use super::super::board::Actor;
    if matches!(change.actor, Actor::Session { lead: true, .. }) {
        return None;
    }
    let g = &change.goal;
    let r = g.review.as_ref()?;
    let id = g.id;
    let head = format!("[Mother Claude · board] Goal {id} ({})", g.title);
    let who = change.actor.label();
    let st = &r.at;
    let yours = format!(
        "Its final review is yours now, at stage {}: read the whole change (task_diff \
         {{\"goal\": {id}}}) against the goal's brief, then give your verdict with task_review \
         {{\"goal\": {id}, \"verdict\": \"approve\"}} — or \"changes\", with findings, and you \
         write the fix tasks.",
        stage_line(st)
    );
    let verdict = r
        .verdicts
        .last()
        .filter(|_| change.is(GoalChangeKind::Verdict));
    let (text, wakes) = if change.is(GoalChangeKind::ChecksFailed) {
        (checks_failed(&head, id, r)?, true)
    } else if let Some(v) = verdict {
        let said = match v.summary.as_str() {
            "" => String::new(),
            s => format!(": {}", of_goal(s)),
        };
        let gave = format!("{head}: {who} gave {}{said}.", verdict_line(v));
        if change.is(GoalChangeKind::Approved) {
            (
                format!(
                    "{gave} Its final review approved it. {}",
                    finish_words(team, g)
                ),
                true,
            )
        } else if change.is(GoalChangeKind::RulingDue) {
            (
                format!(
                    "{gave} Its final review asked for changes again (round {}), so it waits for \
                     your ruling: give your verdict with one — task_review {{\"goal\": {id}, \
                     \"verdict\": \"approve\" (it is right as it is) or \"changes\" (you write \
                     the fix tasks), \"ruling\": {{\"decided\": …, \"why\": …, \"costIfWrong\": \
                     …}}}}. team_goal {{\"id\": {id}}} has every finding.",
                    st.round
                ),
                true,
            )
        } else if change.is(GoalChangeKind::FixesAsked) {
            (
                format!(
                    "{gave}\n{}Write the fix tasks it needs (task_create with goalId {id}, each \
                     for the role that should do it); its final review reads the change again \
                     at stage {} once they have ended. Or, when none is needed, rule so: \
                     task_review {{\"goal\": {id}, \"verdict\": \"approve\", \"ruling\": \
                     {{\"decided\": …, \"why\": …, \"costIfWrong\": …}}}}.",
                    super::super::launcher::findings_text(
                        v,
                        " (team_goal with its id has every finding)",
                    ),
                    st.stage
                ),
                true,
            )
        } else {
            // On to its next stage.
            match st.reviewer {
                Reviewer::Lead => (format!("{gave} {yours}"), true),
                Reviewer::User | Reviewer::Leading => (
                    format!(
                        "{gave} It waits for {}'s verdict now (stage {}); you hear when they \
                         give it.",
                        verdict_of(st.reviewer),
                        st.stage
                    ),
                    false,
                ),
                _ => (
                    format!(
                        "{gave} Now at stage {}; you hear when it needs you.",
                        stage_line(st)
                    ),
                    false,
                ),
            }
        }
    } else if change.is(GoalChangeKind::FinalReview) && r.checks_pending() {
        let ended = match r.verdicts.is_empty() && r.at.round <= 1 {
            true => "its tasks have ended",
            false => "its work has ended again",
        };
        (
            format!(
                "{head}: {ended}: Mother Claude runs {} on its whole change, and its final review \
                 opens at stage {} once they pass; you hear when it needs you.",
                r.gate.as_ref().map(|x| x.named()).unwrap_or_default(),
                stage_line(st)
            ),
            false,
        )
    } else if change.is(GoalChangeKind::FinalReview)
        || change.is(GoalChangeKind::ChecksPassed)
        || change.is(GoalChangeKind::ChecksSkipped)
    {
        let opened = match r.gate.as_ref() {
            Some(x) if change.is(GoalChangeKind::ChecksPassed) => format!(
                "the checks passed on its whole change ({}): its final review opened",
                x.commands_words()
            ),
            Some(x) if x.went_without() => format!(
                "the checks on its whole change: {}. Say so in the goal's report. Its final \
                 review opened",
                x.told_without()
            ),
            Some(x) if change.is(GoalChangeKind::ChecksSkipped) => format!(
                "Mother Claude's run of {} on its whole change {}: its final review opened \
                 without them",
                x.named(),
                x.line()
            ),
            _ => match r.verdicts.is_empty() {
                true => "its tasks have ended: its final review opened".to_string(),
                false => "its work has ended again: its final review reads the change once more"
                    .to_string(),
            },
        };
        match st.reviewer {
            Reviewer::Lead => (format!("{head}: {opened}. {yours}"), true),
            Reviewer::User | Reviewer::Leading => (
                format!(
                    "{head}: {opened}, at stage {}: it waits for {}'s verdict; you hear when \
                     they give it.",
                    st.stage,
                    verdict_of(st.reviewer)
                ),
                false,
            ),
            _ => (
                format!(
                    "{head}: {opened}, at stage {}; you hear when it needs you.",
                    stage_line(st)
                ),
                false,
            ),
        }
    } else {
        return None;
    };
    let made = r
        .gate
        .as_ref()
        .filter(|_| change.is(GoalChangeKind::ChecksPassed))
        .map(|x| g.made_words(x.run))
        .unwrap_or_default();
    let text = format!("{text}{made}");
    let text = match ruling_of(change.is(GoalChangeKind::Ruled), &g.history) {
        Some(line) => format!("{text} {who} ruled: {}.", of_goal(line)),
        None => text,
    };
    Some((text, wakes))
}

/// Whose verdict a final review waits for outside this team.
fn verdict_of(who: Reviewer) -> &'static str {
    match who {
        Reviewer::Leading => "the lead of the team it is for",
        _ => "your user",
    }
}

/// What the lead hears when the checks on a goal's whole change failed
/// (`r`: its review, that run ended): what ran where, how it ended, the end
/// of its output, and what to do.
fn checks_failed(head: &str, id: u64, r: &super::super::board::GoalReview) -> Option<String> {
    let run = r.gate.as_ref()?;
    let at = run.on_words();
    let tail = match run.tail.trim() {
        "" => "It printed nothing.".to_string(),
        t => format!("Its output ends:\n```\n{t}\n```"),
    };
    Some(format!(
        "{head}: Mother Claude ran {} on its whole change{at}, and {} {}. {tail}\nWrite the \
         fix tasks it needs (task_create with goalId {}, each for the role that should do it); \
         once they have ended, the checks run again, then its final review at stage {}.",
        run.named(),
        run.shown(),
        run.line(),
        id,
        r.at.stage
    ))
}

/// Whether the branch a goal's work is merged into (`integration.target`)
/// holds goal `g`'s work here: the commit its final review approved, else
/// the tip of the team's branch now. None when either could not be read.
pub(super) async fn merge_check(state: &AppState, team: &Team, g: u64) -> Option<MergeCheck> {
    use crate::machines::code;
    let target = format!("refs/heads/{}", team.template.finish_target()?);
    let approved = state.teams.boards.read(&team.project, |b| {
        b.goal(g)
            .and_then(|x| x.review.as_ref())
            .filter(|r| r.state == FinalState::Approved)
            .and_then(|r| r.head.clone())
    });
    let commit = match approved {
        Some(c) => c,
        None => branch_tip(state, team).await?,
    };
    let git = state.machines.moves.git();
    let repo = std::path::PathBuf::from(&team.project);
    tokio::task::spawn_blocking(move || {
        let tip = code::tip_of(&git, &repo, &target).ok()?;
        let holds = match &tip {
            Some(t) => code::contains(&git, &repo, &commit, t).ok()?,
            None => false,
        };
        Some(MergeCheck {
            commit,
            target_tip: tip,
            holds,
        })
    })
    .await
    .ok()
    .flatten()
}

/// Where the team's branch (`integration.branch`) was last pushed, as its
/// home repository knows it (`code::pushed_tip`: never over the network),
/// and the commit that should be there: goal `g`'s approved one, else the
/// branch's tip now. None when either could not be read.
pub(super) async fn push_check(state: &AppState, team: &Team, g: u64) -> Option<PushCheck> {
    use crate::machines::code;
    let branch = format!("refs/heads/{}", team.template.team_branch()?);
    let approved = state.teams.boards.read(&team.project, |b| {
        b.goal(g)
            .and_then(|x| x.review.as_ref())
            .filter(|r| r.state == FinalState::Approved)
            .and_then(|r| r.head.clone())
    });
    let commit = match approved {
        Some(c) => c,
        None => branch_tip(state, team).await?,
    };
    let git = state.machines.moves.git();
    let repo = std::path::PathBuf::from(&team.project);
    tokio::task::spawn_blocking(move || {
        let (tracking, tip) = code::pushed_tip(&git, &repo, &branch).ok()?;
        Some(PushCheck {
            commit,
            tracking,
            tip,
        })
    })
    .await
    .ok()
    .flatten()
}

/// The tip of the branch the team integrates into (`integration.branch`) in
/// its home folder, else the commit that folder is at; none outside a git
/// repository.
pub async fn branch_tip(state: &AppState, team: &Team) -> Option<String> {
    use crate::machines::code;
    let git = state.machines.moves.git();
    let repo = std::path::PathBuf::from(&team.project);
    let branch = team
        .template
        .team_branch()
        .map(|b| format!("refs/heads/{b}"));
    tokio::task::spawn_blocking(move || {
        branch
            .and_then(|b| code::tip_of(&git, &repo, &b).ok().flatten())
            .or_else(|| code::head_of(&git, &repo).ok().flatten())
    })
    .await
    .ok()
    .flatten()
}

/// The team's newest code in one of its folders here: in the home folder
/// the tip of its branch ([`branch_tip`]), in another repository the commit
/// that folder is at, which the lead merges into there.
pub async fn newest_in(state: &AppState, team: &Team, folder: &str) -> Option<String> {
    if crate::claude::paths::same_path(folder, &team.project) {
        return branch_tip(state, team).await;
    }
    let git = state.machines.moves.git();
    let repo = std::path::PathBuf::from(folder);
    tokio::task::spawn_blocking(move || crate::machines::code::head_of(&git, &repo))
        .await
        .ok()?
        .ok()?
}

/// What the lead is told when someone else changed a goal; `None` for its
/// own changes and for a new goal (the goal itself reaches it whole,
/// [`tell_goals`]). `order`: what the change says of the order of goals
/// (`Board::order_words`), said last.
pub fn goal_notice(change: &GoalChange, order: Option<&str>) -> Option<String> {
    use super::super::board::Actor;
    if matches!(
        change.actor,
        Actor::Session { lead: true, .. } | Actor::System
    ) || change.is(GoalChangeKind::Created)
    {
        return None;
    }
    let g = &change.goal;
    let who = change.actor.label();
    let head = format!("[Mother Claude · board] Goal {} ({})", g.id, g.title);
    if change.is(GoalChangeKind::Answered) {
        return Some(answered_notice(&head, &who, change));
    }
    if let Some(asked) = g
        .asked_changes()
        .filter(|_| change.is(GoalChangeKind::HandedBack))
    {
        return Some(format!(
            "{head} is open again. {}",
            super::super::links::asked_words(g, &asked.text)
        ));
    }
    if change.is(GoalChangeKind::SentBack) {
        let note = g
            .history
            .iter()
            .rev()
            .find(|h| h.action == "sent back")
            .and_then(|h| h.detail.as_deref())
            .map(of_goal)
            .unwrap_or_default();
        return Some(format!(
            "{head}: {who} sent its plan back: {note}. Change the plan as asked (its tasks with \
             task_update and task_create, its plan's file), then ask again: team_goal {{\"id\": \
             {}, \"status\": \"active\"}}.",
            g.id
        ));
    }
    let status = change.is(GoalChangeKind::Status).then(|| match g.status {
        _ if change.before.ended() => {
            format!("was opened again by {who}: it is {} now", g.status.as_str())
        }
        // It comes after goals not done: the order says when they start.
        GoalStatus::Active if change.before == GoalStatus::Planning && order.is_some() => {
            format!("had its plan approved by {who}")
        }
        GoalStatus::Active if change.before == GoalStatus::Planning => {
            format!("had its plan approved by {who}: its tasks start as capacity allows")
        }
        GoalStatus::Active => format!("was set active by {who}"),
        GoalStatus::Planning => format!("was put back to planning by {who}"),
        GoalStatus::Done => format!("was closed as done by {who}"),
        GoalStatus::Cancelled if change.tasks.is_empty() => format!("was cancelled by {who}"),
        GoalStatus::Cancelled => {
            let ids: Vec<String> = change.tasks.iter().map(|c| c.task.id.to_string()).collect();
            format!(
                "was cancelled by {who}, with its open tasks ({})",
                ids.join(", ")
            )
        }
    });
    let parts: Vec<&str> = [
        (GoalChangeKind::Edited, "what it says"),
        (GoalChangeKind::Ordered, "what it comes after"),
        (GoalChangeKind::Reported, "its report"),
    ]
    .into_iter()
    .filter(|(k, _)| change.is(*k))
    .map(|(_, part)| part)
    .collect();
    let changed = match parts.as_slice() {
        [] => None,
        [one] => Some(one.to_string()),
        [first @ .., last] => Some(format!("{} and {last}", first.join(", "))),
    };
    let read = format!("team_goal {{\"id\": {}}} reads it", g.id);
    let text = match (status, changed) {
        (Some(s), None) => Some(format!("{head} {s}.")),
        (Some(s), Some(c)) => Some(format!("{head} {s}, who changed {c} too: {read}.")),
        (None, Some(c)) => Some(format!("{head}: {who} changed {c}; {read}.")),
        (None, None) => None,
    };
    let text = match (
        text,
        ruling_of(change.is(GoalChangeKind::Ruled), &g.history),
    ) {
        (Some(t), Some(r)) => Some(format!("{t} {who} ruled: {}.", of_goal(r))),
        (None, Some(r)) => Some(format!("{head}: {who} ruled: {}.", of_goal(r))),
        (t, None) => t,
    };
    match (text, order) {
        (Some(t), Some(o)) => Some(format!("{t} {o}")),
        (t, _) => t,
    }
}

/// What the lead hears when the user answered a question it asked on a
/// goal: the question, the answer (the user's words opened up as a
/// message's are) and how many still wait.
fn answered_notice(head: &str, who: &str, change: &GoalChange) -> String {
    let g = &change.goal;
    let answers: Vec<String> = change
        .questions
        .iter()
        .filter_map(|id| g.questions.iter().find(|q| q.id == *id))
        .filter_map(|q| {
            let words = q.answer_words()?;
            Some(format!(
                "question {} ({}): {}",
                q.id,
                of_goal(&unmarked(&q.text)),
                super::super::board::one_line(&unmarked(&words), QUOTE_MAX).0
            ))
        })
        .collect();
    let left = match g.open_questions().count() {
        0 => "No question of yours waits on it now.".to_string(),
        1 => "1 question of yours still waits on it.".to_string(),
        n => format!("{n} questions of yours still wait on it."),
    };
    format!(
        "{head}: {who} answered {}. {left} team_goal {{\"id\": {}}} reads every question and \
         answer.",
        answers.join("; "),
        g.id
    )
}

/// Everything a goal's change sets off: the dashboard gets the goal (and
/// what it did to tasks, whose holders are told), and the lead hears what
/// someone else did to it.
pub async fn on_goal_change(state: &AppState, team_id: &str, change: GoalChange) {
    let Some(team) = state.teams.get(team_id) else {
        return;
    };
    // (While the team it works for is stopped, the user answers.)
    let team = super::super::links::led_now(state, &team).into_owned();
    publish_goal(state, team_id, &change.goal);
    // What it says of the order of goals, and the goals after it, which its
    // close may have let start (their base read).
    let (order, after) = state.teams.boards.read(&team.project, |b| {
        let after: Vec<Goal> = match change.is(GoalChangeKind::Status) {
            true => b.comes_after(change.goal.id).into_iter().cloned().collect(),
            false => Vec::new(),
        };
        (b.order_words(&change), after)
    });
    for g in &after {
        publish_goal(state, team_id, g);
    }
    state.teams.view_changed(team_id);
    // What it waits for: the leading lead's to answer, or the user's.
    let leader = team.led_by.as_ref().and_then(|l| state.teams.get(&l.team));
    let asked = super::super::links::asked_notice(&team, &change);
    if let (Some(text), Some(leader)) = (&asked, &leader) {
        if let Some(lead) = leader.lead() {
            Box::pin(deliver(state, leader, &lead.id, text)).await;
        }
        state.teams.view_changed(&leader.id);
    }
    let passed = change.is(GoalChangeKind::PassedOn);
    let to_user = asked.is_none();
    if to_user && (change.is(GoalChangeKind::Asked) || passed && change.goal.asked_at.is_some()) {
        // The user approves this plan: the phone and the desktop hear that
        // it waits.
        let g = &change.goal;
        crate::server::push::on_team_event(
            state,
            team_id,
            crate::server::push::PushKind::GoalPlan,
            &format!("Goal {}", g.id),
            &g.title,
        );
        crate::server::ws::publish_notice(
            state,
            crate::claude::model::NoticeLevel::Info,
            format!(
                "The lead of {} asks you to approve the plan of goal {}: {}",
                team.label, g.id, g.title
            ),
            None,
        );
    }
    // The lead asks the user about it: the phone and the desktop hear.
    if to_user && (change.is(GoalChangeKind::Questions) || passed) {
        let g = &change.goal;
        let asked: Vec<&Question> = match passed {
            true => g.open_questions().collect(),
            false => change
                .questions
                .iter()
                .filter_map(|id| g.questions.iter().find(|q| q.id == *id && q.is_open()))
                .collect(),
        };
        if let Some(first) = asked.first() {
            let more = match asked.len() - 1 {
                0 => String::new(),
                n => format!(" (and {n} more)"),
            };
            let text = format!("{}{more}", line_of(&first.text));
            crate::server::push::on_team_event(
                state,
                team_id,
                crate::server::push::PushKind::GoalQuestion,
                &format!("Goal {}", g.id),
                &text,
            );
            crate::server::ws::publish_notice(
                state,
                crate::claude::model::NoticeLevel::Info,
                format!(
                    "The lead of {} asks you about goal {} ({}): {text}",
                    team.label, g.id, g.title
                ),
                None,
            );
        }
    }
    // The lead closed it with suggestions for the team: the desktop hears,
    // and the user reads them on the goal.
    if change.is(GoalChangeKind::Suggested) {
        let g = &change.goal;
        let n = g.open_suggestions().count();
        crate::server::ws::publish_notice(
            state,
            crate::claude::model::NoticeLevel::Info,
            format!(
                "The lead of {} closed goal {} ({}) with {n} {} for the team: read {} on the \
                 goal, and apply what you agree with.",
                team.label,
                g.id,
                g.title,
                if n == 1 { "suggestion" } else { "suggestions" },
                super::super::board::it_them(n)
            ),
            None,
        );
    }
    // Its final review waits for the user: the phone and the desktop hear.
    let for_user = (change.is(GoalChangeKind::FinalReview)
        || change.is(GoalChangeKind::ChecksPassed)
        || change.is(GoalChangeKind::ChecksSkipped))
        && super::super::links::verdict_from(&team, &change.goal) == Some(Reviewer::User);
    if for_user {
        let g = &change.goal;
        crate::server::push::on_team_event(
            state,
            team_id,
            crate::server::push::PushKind::GoalReview,
            &format!("Goal {}", g.id),
            &g.title,
        );
        crate::server::ws::publish_notice(
            state,
            crate::claude::model::NoticeLevel::Info,
            format!(
                "Goal {} of {} waits for your final review: {}",
                g.id, team.label, g.title
            ),
            None,
        );
    }
    // The lead hears of a change only to a goal it heard of: one it has not
    // reaches it whole, as it is by then.
    let lead = team
        .lead()
        .filter(|l| team.slot(&l.id).goals_told.contains(&change.goal.id));
    // A step of its final review: some ask the lead (and start it), the
    // others reach it only while it runs.
    let final_step = [
        GoalChangeKind::FinalReview,
        GoalChangeKind::Verdict,
        GoalChangeKind::ChecksPassed,
        GoalChangeKind::ChecksFailed,
        GoalChangeKind::ChecksSkipped,
    ]
    .into_iter()
    .any(|k| change.is(k));
    let (notice, wakes) = match final_step {
        true => lead
            .and_then(|_| final_notice(&team, &change))
            .map_or((None, false), |(text, wakes)| (Some(text), wakes)),
        false => (
            lead.and_then(|_| goal_notice(&change, order.as_deref())),
            true,
        ),
    };
    // The tasks it cancelled: their holders are told, and the lead unless
    // the goal's notice names them.
    let named = notice.is_some();
    for c in change.tasks {
        on_change_with(state, team_id, c, !named).await;
    }
    if let (Some(text), Some(lead)) = (notice, lead) {
        if wakes {
            deliver(state, &team, &lead.id, &text).await;
        } else {
            deliver_live(state, &team, &lead.id, &text, Carry::Own).await;
        }
    }
    // A new goal waits for the lead: the loop tells it, or starts it.
    state.teams.nudge();
}

/// The open goals the lead's conversation has not heard of (`known`: what
/// it did hear of), oldest first.
pub fn untold_goals(state: &AppState, team: &Team, known: &[u64]) -> Vec<Goal> {
    state.teams.boards.read(&team.project, |b| {
        b.open_goals()
            .filter(|g| !known.contains(&g.id))
            .cloned()
            .collect()
    })
}

/// Where each of `goals` stands in the order of goals while it waits for
/// goals before it (`Board::order_line`), by goal.
pub fn order_lines(state: &AppState, team: &Team, goals: &[Goal]) -> HashMap<u64, String> {
    state.teams.boards.read(&team.project, |b| {
        goals
            .iter()
            .filter_map(|g| b.order_line(g).map(|line| (g.id, line)))
            .collect()
    })
}

/// Tell the running lead of the goals its conversation has not heard of
/// (one the user added since its start; `told`: how), unless it is starting
/// or a pause holds it: they wait for it then. The loop, every pass that
/// finds one, and a session started elsewhere that takes the role.
pub async fn tell_goals(state: &AppState, team_id: &str, told: super::super::launcher::Told) {
    // The team as it is now: a start that just told the lead is seen.
    let Some(team) = state.teams.get(team_id) else {
        return;
    };
    let Some(lead) = team.lead() else {
        return;
    };
    let goals = untold_goals(state, &team, &team.slot(&lead.id).goals_told);
    let order = order_lines(state, &team, &goals);
    let text = super::super::launcher::goals_text(&team, &goals, &order, told);
    let Some(text) = text else {
        return;
    };
    if reach(state, &team, lead, &text, Carry::Own).await.is_ok() {
        let ids: Vec<u64> = goals.iter().map(|g| g.id).collect();
        state.teams.update(&team.id, |t| {
            t.roles
                .entry(lead.id.clone())
                .or_default()
                .told_goals(&ids, false);
        });
    }
}
