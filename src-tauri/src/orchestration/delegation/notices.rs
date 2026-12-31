//! What a change on the board tells the lead, the session that holds the task
//! and a proposal's author.

use super::super::board::Task;
use super::*;

/// What the lead (and the session that holds the task) is told about a
/// change: `(to the lead, to the holder)`.
pub fn notices(change: &Change) -> (Option<String>, Option<String>) {
    let t = &change.task;
    let role = t.for_whom().unwrap_or_else(|| "no role".into());
    let by_lead = matches!(
        change.actor,
        super::super::board::Actor::Session { lead: true, .. }
    );
    let by_user = matches!(change.actor, super::super::board::Actor::User(_));
    // (Another team's work, handed over, is a worker's to this lead.)
    let by_worker = matches!(
        change.actor,
        super::super::board::Actor::Session { lead: false, .. }
            | super::super::board::Actor::Led(_)
    );
    let who = change.actor.label();
    let head = format!("[Mother Claude · board] Task {} ({role})", t.id);
    let summary = t
        .result
        .as_ref()
        .map_or_else(|| of_task(""), |r| of_task(&r.summary));
    // Who did not get it through its review, and what else the lead may do.
    let (tried, instead) = match &t.team {
        Some(team) => (team.named(), "cancel it"),
        None => (
            "its role's session and new sessions".to_string(),
            "cancel it, split it or give it to another role",
        ),
    };
    let mut to_lead = None;
    let mut to_holder = None;
    if change.is(ChangeKind::Created) && by_user {
        to_lead = Some(format!(
            "[Mother Claude · board] The user added task {} for {role}: {} (P{}).",
            t.id, t.title, t.priority
        ));
    }
    // A worker's proposal: the lead accepts or declines it.
    if change.is(ChangeKind::Created) && by_worker {
        let from = t
            .parent
            .map(|p| format!(", from task {p}"))
            .unwrap_or_default();
        to_lead = Some(format!(
            "[Mother Claude · board] {who} proposes task {id} for {role}: {} (P{}){from}. Accept \
             it with task_update {{\"id\": {id}, \"blocked\": \"\"}}, changing first what it \
             needs, or decline it with task_update {{\"id\": {id}, \"status\": \"cancelled\", \
             \"note\": \"why\"}}.",
            t.title,
            t.priority,
            id = t.id
        ));
    }
    let proposer = t.proposed_by.as_deref().unwrap_or("a worker");
    if change.is(ChangeKind::Accepted) && by_user {
        to_lead = Some(format!(
            "{head}, which {proposer} proposed, was accepted by {who}."
        ));
    }
    if change.is(ChangeKind::Declined) && by_user {
        to_lead = Some(format!(
            "{head}, which {proposer} proposed, was declined by {who}."
        ));
    }
    // A finished task whose gate Mother Claude runs is news once the gate
    // let it through (or did not run).
    if change.is(ChangeKind::Review)
        && !change.is(ChangeKind::Reviewed)
        && !change.is(ChangeKind::GateFailed)
        && !t.gate_pending()
    {
        let mut extra = Vec::new();
        let mut concerns = String::new();
        if let Some(r) = &t.result {
            if let Some(b) = &r.branch {
                extra.push(format!("branch {b}"));
            }
            // What it changed: Mother Claude's own read where there is
            // one, else the files its role said.
            match &r.changed {
                Some(c) => {
                    extra.push(format!(
                        "{} changed by Mother Claude's read",
                        c.files_words()
                    ));
                    match c.outside_total {
                        0 => {}
                        1 => extra.push("1 of them outside the files its packet names".into()),
                        n => extra.push(format!("{n} of them outside the files its packet names")),
                    }
                    if c.beside {
                        extra.push("another role in that folder may have changed some".into());
                    }
                    if let Some(words) = c.meanwhile_words() {
                        extra.push(format!("some of it may be {words}"));
                    }
                }
                None if !r.changed_files.is_empty() => {
                    extra.push(format!("{} files changed", r.changed_files.len()));
                }
                None => {}
            }
            // The files it names to deliver: Mother Claude's own check.
            let n = r.delivered.len();
            if n > 0 {
                let there = r
                    .delivered
                    .iter()
                    .filter(|d| d.state == DeliveredState::Ok)
                    .count();
                extra.push(match (there, n) {
                    (t, n) if t == n => format!(
                        "{n} {} delivered by Mother Claude's check",
                        if n == 1 { "file" } else { "files" }
                    ),
                    (t, n) => {
                        format!("{t} of the {n} files it delivers there by Mother Claude's check")
                    }
                });
            }
            // What it ran is its claim: task_get shows each command.
            match r.evidence.iter().filter(|e| !e.verified).count() {
                0 => {}
                1 => extra.push("1 command run as evidence".into()),
                n => extra.push(format!("{n} commands run as evidence")),
            }
            // And so are its answers: task_get shows each one.
            if !r.acceptance.is_empty() {
                let n = t.acceptance.len().max(r.acceptance.len());
                let passed = r
                    .acceptance
                    .iter()
                    .filter(|a| a.status == AcceptanceStatus::Passed)
                    .count();
                extra.push(format!(
                    "{passed} of {n} acceptance criteria passed by its account"
                ));
            }
            if !r.concerns.is_empty() {
                let list: Vec<String> = r.concerns.iter().map(|c| of_task(c)).collect();
                concerns = format!(" With concerns: {}.", list.join("; "));
            }
        }
        if let Some(g) = t.gate.as_ref().filter(|g| !g.state.pending()) {
            extra.push(match g.state {
                GateState::Passed => "the gate passed: Mother Claude ran it".into(),
                _ => format!("Mother Claude's gate {}", g.line()),
            });
        }
        let extra = if extra.is_empty() {
            String::new()
        } else {
            format!(" ({})", extra.join(", "))
        };
        let id = t.id;
        to_lead = Some(match t.stage() {
            None => format!(
                "{head} is ready for review{extra}: {summary}.{concerns} Review it, then \
                 task_update {{\"id\": {id}, \"status\": \"done\"}} — or send it back with \
                 status \"todo\" and a note."
            ),
            Some(st) if st.reviewer == Reviewer::Lead => format!(
                "{head} is ready for your review{extra}: {summary}.{concerns} {}",
                your_review(t, st)
            ),
            Some(st) if st.reviewer == Reviewer::User => format!(
                "{head} is finished{extra}: {summary}.{concerns} It waits for your user's \
                 review (stage {}); you hear when it is done.",
                st.stage
            ),
            Some(st) => format!(
                "{head} is finished{extra}: {summary}.{concerns} It is reviewed first (stage \
                 {}); you hear when it needs you or is done.",
                stage_line(st)
            ),
        });
    }
    if change.is(ChangeKind::Done) && by_worker {
        to_lead = Some(format!("{head} is done: {summary}."));
    }
    if change.is(ChangeKind::Done) && by_user && !by_lead {
        to_lead = Some(format!("{head} was accepted by {who}."));
    }
    if change.is(ChangeKind::Failed) && by_worker {
        to_lead = Some(format!("{head} failed: {summary}."));
    }
    // Mother Claude's gate on a worker's finished task: done once it
    // passed, or back to its role (or the lead's ruling) when it failed.
    if change.is(ChangeKind::GatePassed) && change.is(ChangeKind::Done) {
        to_lead = Some(format!(
            "{head} is done: {summary}. Mother Claude ran the gate on it: it passed."
        ));
    }
    if let Some(g) = t
        .gate
        .as_ref()
        .filter(|_| change.is(ChangeKind::GateFailed))
    {
        let failed = format!("{head}: Mother Claude's gate ({}) {}.", g.shown(), g.line());
        let round = t.review.as_ref().map_or(0, |r| r.round);
        to_lead = Some(if change.is(ChangeKind::RulingDue) {
            format!(
                "{failed} Its review is in round {round}: {tried} did not get it through, so it \
                 waits for your ruling. Give your verdict with one — task_review {{\"id\": {id}, \
                 \"verdict\": \"approve\" or \"changes\", \"ruling\": {{\"decided\": …, \"why\": …, \
                 \"costIfWrong\": …}}}} — to accept it as it is or send it back with what to do; \
                 or {instead} (task_update).",
                id = t.id
            )
        } else if change.is(ChangeKind::Fresh) {
            format!(
                "{failed} That was round {round}: Mother Claude hands it to a new session of \
                 {role} with the output."
            )
        } else if change.is(ChangeKind::Reopened) {
            format!("{failed} Mother Claude hands it back to {role} with the output.")
        } else {
            // Without review stages, the rounds' last failure in a row.
            let stays = match g.failed_before.saturating_add(1) {
                1 => "It stays in review for you".to_string(),
                n => format!(
                    "It failed {} in a row, so it stays in review for you",
                    times(n)
                ),
            };
            format!(
                "{failed} {stays}: send it back with what to change — task_update {{\"id\": \
                 {id}, \"status\": \"todo\", \"note\": …}}, with \"escalate\": true for a \
                 stronger model — accept it as it is (status \"done\") or cancel it.",
                id = t.id
            )
        });
    }
    // A verdict: the stage the work passed, its end, or a send-back.
    if let Some(v) = t
        .verdicts
        .last()
        .filter(|_| change.is(ChangeKind::Reviewed))
    {
        let said = match v.summary.as_str() {
            "" => String::new(),
            s => format!(": {}", of_task(s)),
        };
        let at = match v.stage.as_str() {
            "" => String::new(),
            s => format!(" at stage {s}"),
        };
        to_lead = Some(if change.is(ChangeKind::Done) {
            format!("{head} was approved{at} by {who}{said}. It is done: {summary}.")
        } else if change.is(ChangeKind::RulingDue) {
            format!(
                "{head}: {who} gave {}{said}. Its review is in round {}: {tried} did not get it \
                 through, so it waits for your ruling. Give your verdict with one — task_review \
                 {{\"id\": {id}, \"verdict\": \"approve\" or \"changes\", \"ruling\": \
                 {{\"decided\": …, \"why\": …, \"costIfWrong\": …}}}} — to accept it as it is or \
                 send it back with what to do; or {instead} (task_update).",
                verdict_line(v),
                v.round,
                id = t.id
            )
        } else if change.is(ChangeKind::Reopened) && change.is(ChangeKind::Fresh) {
            format!(
                "{head} was sent back by {who} — {}{said}. That was round {}: Mother Claude hands \
                 it to a new session of {role} with the findings.",
                verdict_line(v),
                v.round
            )
        } else if change.is(ChangeKind::Reopened) {
            format!(
                "{head} was sent back by {who} — {}{said}. Mother Claude hands it back to {role} \
                 with the findings.",
                verdict_line(v)
            )
        } else {
            let passed = format!("{head} passed stage {} ({who}){said}.", v.stage);
            match t.stage() {
                Some(st) if st.reviewer == Reviewer::Lead => {
                    format!("{passed} {}", your_review(t, st))
                }
                Some(st) if st.reviewer == Reviewer::User => format!(
                    "{passed} It waits for your user's review now (stage {}); you hear when it \
                     is done.",
                    st.stage
                ),
                Some(st) => format!(
                    "{passed} Now at stage {}; you hear when it needs you or is done.",
                    stage_line(st)
                ),
                None => passed,
            }
        });
    }
    if change.is(ChangeKind::Blocked) && by_worker {
        let question = of_task(t.blocked.as_deref().unwrap_or_default());
        let need = t.wait.as_ref().filter(|w| w.kind == WaitKind::Need);
        let what = match need {
            Some(w) => format!("needs {}", need_words(w.need.as_deref())),
            None => "is blocked".to_string(),
        };
        to_lead = Some(match need {
            // Access only the user gives: asked at once.
            Some(w) if w.ask_user => format!(
                "{head} {what}: {question}. Mother Claude asked your user, who answers it on \
                 the board; you hear the answer."
            ),
            _ => format!(
                "{head} {what}: {question}. Answer with task_update (blocked: \"\" and a note) \
                 or team_send — or, when only your user can answer, pass it on with task_update \
                 {{\"id\": {}, \"askUser\": true}}.",
                t.id
            ),
        });
    }
    // Its role stopped twice without a result (Mother Claude asked once):
    // the lead decides what happens to it.
    if change.is(ChangeKind::NoResult) {
        let id = t.id;
        let what = if t.is_review() {
            "a verdict"
        } else {
            "a result"
        };
        to_lead = Some(format!(
            "{head} {}: its session stopped twice without {what} or saying what it needs; \
             Mother Claude asked for it once in between. Decide what happens to it: answer it \
             with task_update {{\"id\": {id}, \"blocked\": \"\", \"note\": \"what to do\"}} \
             (it reaches the session), give it to another role, cancel it — or, when only your \
             user can decide, pass it on with task_update {{\"id\": {id}, \"askUser\": true}}.",
            of_task(&t.title)
        ));
    }
    // What it needed, answered by the user (the lead passed it on).
    if change.is(ChangeKind::Answered) && by_user {
        let answer = t
            .progress
            .last()
            .filter(|_| change.is(ChangeKind::Note))
            .map(|n| format!(": {}", of_task(&n.text)))
            .unwrap_or_default();
        to_lead = Some(format!("{head}: {who} answered what it needed{answer}."));
    }
    // A task it depends on ended without being done: told once.
    if let Some(w) = t.wait.as_ref().filter(|_| change.is(ChangeKind::Stuck)) {
        let n = w.ended.len();
        to_lead = Some(format!(
            "{head} cannot start: {}, which it depends on, ended without being done. Reopen {} \
             (task_update status todo), or change what task {} depends on (task_update \
             dependsOn).",
            super::super::board::tasks_named(&w.ended),
            super::super::board::it_them(n),
            t.id
        ));
    }
    if (change.is(ChangeKind::Cancelled)
        || change.is(ChangeKind::Reprioritised)
        || change.is(ChangeKind::Reassigned)
        || change.is(ChangeKind::Edited))
        && by_user
        && to_lead.is_none()
    {
        let what = if change.is(ChangeKind::Cancelled) {
            "was cancelled".to_string()
        } else if change.is(ChangeKind::Reassigned) {
            format!("was given to {role}")
        } else if change.is(ChangeKind::Reprioritised) {
            format!("is now P{}", t.priority)
        } else {
            "was changed".to_string()
        };
        to_lead = Some(format!("{head} {what} by {who}."));
    }
    // The session that held it.
    let by_holder = match &change.actor {
        super::super::board::Actor::Session { session, .. } => {
            change.held_by.as_deref() == Some(session)
        }
        _ => false,
    };
    if change.held_by.is_some() && !by_worker && !by_holder {
        if change.is(ChangeKind::Aside) {
            to_holder = Some(format!(
                "[Mother Claude · board] Task {}: {who} set it aside. {} Mother Claude hands it \
                 back to you then.",
                t.id,
                t.blocked.as_deref().unwrap_or_default()
            ));
        } else if change.is(ChangeKind::LooksAgain) && !change.is(ChangeKind::Reassigned) {
            let note = t.progress.last().filter(|_| change.is(ChangeKind::Note));
            let note = note.map(|n| format!(" {who} says: {}.", of_task(&n.text)));
            to_holder = super::super::launcher::look_again(t)
                .map(|text| format!("{text}{}", note.unwrap_or_default()));
        } else if change.is(ChangeKind::Cancelled) {
            to_holder = Some(format!(
                "[Mother Claude · board] Task {} was cancelled by {who}: stop working on it.",
                t.id
            ));
        } else if change.is(ChangeKind::Reassigned) {
            to_holder = Some(format!(
                "[Mother Claude · board] Task {} was given to the {role} role: stop working on \
                 it.",
                t.id
            ));
        } else if change.is(ChangeKind::AskedUser) {
            to_holder = Some(format!(
                "[Mother Claude · board] Task {}: what it needs went to your user, who answers \
                 it on the board. Wait for the answer.",
                t.id
            ));
        } else if change.is(ChangeKind::Unblocked) || change.is(ChangeKind::Note) {
            let note = t
                .progress
                .last()
                .filter(|_| change.is(ChangeKind::Note))
                .map(|n| format!(" {who} says: {}.", of_task(&n.text)))
                .unwrap_or_default();
            let unblocked = if change.is(ChangeKind::Unblocked) {
                " is no longer blocked."
            } else {
                ":"
            };
            to_holder = Some(format!(
                "[Mother Claude · board] Task {}{unblocked}{note}",
                t.id
            ));
        }
    }
    // A ruling: the lead hears the user's, the holder anybody's.
    if let Some(line) = ruling_of(change.is(ChangeKind::Ruled), &t.history) {
        let said = format!("{who} ruled: {}.", of_task(line));
        if by_user {
            to_lead = Some(match to_lead.take() {
                Some(n) => format!("{n} {said}"),
                None => format!("{head}: {said}"),
            });
        }
        if change.held_by.is_some() && !by_worker {
            to_holder = Some(match to_holder.take() {
                Some(n) => format!("{n} {said}"),
                None => format!("[Mother Claude · board] Task {}: {said}", t.id),
            });
        }
    }
    // A review task is Mother Claude's: the lead hears of the verdict on
    // its task (or its goal), never of the review task's own start or end.
    if t.is_review() && (change.ended() || change.is(ChangeKind::Created)) {
        to_lead = None;
    }
    // The lead never hears about what it did itself.
    if by_lead {
        to_lead = None;
    }
    (to_lead, to_holder)
}

/// What ends a notice of `change` for the session that held the task: what it
/// goes on with (`others`: the tasks it can work on besides), or that it has
/// nothing to do now.
pub(super) fn goes_on(change: &Change, others: Option<&str>) -> String {
    let over = [
        ChangeKind::Aside,
        ChangeKind::Cancelled,
        ChangeKind::Reassigned,
    ];
    let over = over.iter().any(|k| change.is(*k));
    match others {
        Some(others) if over => format!(" Go on with {others}."),
        Some(others) => format!(" You work on {others} too."),
        None if change.is(ChangeKind::Aside) => " End your turn now.".into(),
        None => String::new(),
    }
}

/// The lead's part at a stage it reviews: what to read, how to answer.
fn your_review(t: &Task, st: &ReviewState) -> String {
    let round = match st.round {
        0 | 1 => String::new(),
        r => format!(" (round {r})"),
    };
    let back = match &t.team {
        Some(team) => team.named(),
        None => "its role".into(),
    };
    let at = match super::super::work::at_its_commit(t) {
        at if at.is_empty() => at,
        at => format!(" and the code{at}"),
    };
    format!(
        "It is at stage {}{round}, yours: read what changed (task_diff {{\"id\": {id}}}){at}, \
         then give your verdict with task_review {{\"id\": {id}, \"verdict\": \"approve\"}} — \
         or \"changes\", with findings, and it goes back to {back}.",
        st.stage,
        id = t.id
    )
}

/// Whether the lead hears of `change` only while its session runs: a step
/// of a review Mother Claude takes on by itself (to a stage a role, a kind
/// or the user reviews; a verdict that sends the work back), which asks
/// nothing of the lead and so never starts it.
pub fn lead_may_sleep(change: &Change) -> bool {
    if change.is(ChangeKind::Done)
        || change.is(ChangeKind::Ruled)
        || change.is(ChangeKind::RulingDue)
    {
        return false;
    }
    let sent_back = (change.is(ChangeKind::Reviewed) || change.is(ChangeKind::GateFailed))
        && change.is(ChangeKind::Reopened);
    let elsewhere = change.is(ChangeKind::Review)
        && change
            .task
            .stage()
            .is_some_and(|s| s.reviewer != Reviewer::Lead);
    sent_back || elsewhere
}

/// The ruling a change recorded, as its history's last `ruling` line says
/// it (quoted for a notice).
pub(super) fn ruling_of(
    ruled: bool,
    history: &[super::super::board::HistoryEntry],
) -> Option<&str> {
    if !ruled {
        return None;
    }
    history
        .iter()
        .rev()
        .find(|h| h.action == "ruling")
        .and_then(|h| h.detail.as_deref())
}

/// What the role that proposed a task hears when the lead or the user
/// decides on it: `(that role, the text)`.
pub fn proposer_notice(change: &Change) -> Option<(String, String)> {
    let t = &change.task;
    let role = t.proposed_by.clone()?;
    let who = change.actor.label();
    let text = if change.is(ChangeKind::Accepted) {
        format!(
            "[Mother Claude · board] Task {} that you proposed ({}) was accepted by {who}.",
            t.id, t.title
        )
    } else if change.is(ChangeKind::Declined) {
        let why = t
            .progress
            .last()
            .filter(|_| change.is(ChangeKind::Note))
            .map(|n| format!(": {}", of_task(&n.text)))
            .unwrap_or_default();
        format!(
            "[Mother Claude · board] Task {} that you proposed ({}) was declined by {who}{why}.",
            t.id, t.title
        )
    } else {
        return None;
    };
    Some((role, text))
}
