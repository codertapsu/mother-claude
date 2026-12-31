//! What a role session is told: its first message, a task's packet, a review's,
//! and the goals the lead hears of.

use std::collections::HashMap;

use super::*;
use crate::chatgpt::fallback::Part;
use crate::orchestration::board::{clock, works_on, Look};

/// What a packet says of a task that was set aside and is looked at again.
fn set_aside(task: &Task, l: &Look) -> String {
    let what = match l.note.as_str() {
        "" => String::new(),
        note => format!(", for «{}»", whole(note)),
    };
    let did = user_says(l).map_or_else(String::new, |says| format!(" Your user {says}."));
    format!(
        "\nIt was set aside until {}{what}.{did} See first how that stands now, then go on from \
         where the work is.{}\n",
        clock(l.until),
        theirs(task)
    )
}

/// What its user says of what they were to do elsewhere for it: that it is
/// done.
fn user_says(l: &Look) -> Option<String> {
    let line = whole(l.user_did.as_ref()?);
    Some(format!("says that this is done: «{line}»"))
}

/// What its user still has on their list for task `t`, for whoever holds it.
pub(super) fn theirs(t: &Task) -> String {
    let told = t.told_user.as_ref().map(|told| &told.line);
    told.map_or_else(String::new, |line| {
        format!(
            " Your user still has this on their list for it: «{}». It stays there while you set \
             the task aside again; once it is done, send forUser \"\" with your next task_update.",
            whole(line)
        )
    })
}

/// What the session that holds task `t` is told once it is to look at it
/// again ([`Task::look`]); `None` for one that was not set aside.
pub(crate) fn look_again(t: &Task) -> Option<String> {
    let l = t.look.as_ref()?;
    let title = t.title.split_whitespace().collect::<Vec<_>>().join(" ");
    let what = match l.note.as_str() {
        "" => String::new(),
        note => format!(", for «{}»", whole(note)),
    };
    let until = clock(l.until);
    let why = match (user_says(l), &l.by) {
        (Some(says), _) => format!("your user {says}. It was set aside until {until}"),
        (None, Some(by)) => {
            format!("{by} asks you to, before its time. It was set aside until {until}")
        }
        (None, None) => format!("it was set aside until {until}"),
    };
    Some(format!(
        "[Mother Claude · board] Look at task {id} «{title}» again: {why}{what}. See how that \
         stands now, and go on from where the work is. While it still waits, set it aside again \
         with task_update {{\"id\": {id}, \"later\": \"30m\", \"note\": \"what it waits for\"}}, \
         then go on with what else you have, or end your turn.{}",
        theirs(t),
        id = t.id
    ))
}

/// The other tasks session `session` can work on beside task `id`, named: it
/// took them while that one was set aside, or the other way round. What it goes
/// on with when there is nothing to do for that one. `None`: there is none.
pub(crate) fn works_on_too(board: &Board, session: &str, id: u64) -> Option<String> {
    let named = |t: &&Task| {
        let title: Vec<&str> = t.title.split_whitespace().collect();
        format!("task {} «{}»", t.id, title.join(" "))
    };
    let works = works_on(&board.tasks, session).into_iter();
    let others: Vec<String> = works.filter(|t| t.id != id).map(|t| named(&t)).collect();
    (!others.is_empty()).then(|| crate::orchestration::charter::and_list(others))
}

/// The first message of a role session started (or woken) for a task:
/// what to do, the goal on `board` it is for, the results of the tasks it
/// builds on, and how to report. It says it is the approved plan for the
/// task — which also keeps a planning skill a user installed from sending
/// the worker back to plan it again.
pub fn packet(task: &Task, board: &Board) -> String {
    let look = task.look.as_ref();
    let set_aside = look.map(|l| set_aside(task, l)).unwrap_or_default();
    if let Some(work) = task.review_of.and_then(|id| board.get(id)) {
        return format!("{}{set_aside}", review_packet(task, work));
    }
    if let Some(goal) = task.review_of_goal.and_then(|g| board.goal(g)) {
        return format!("{}{set_aside}", final_review_packet(task, goal, board));
    }
    let mut out = format!(
        "[Mother Claude · assignment] Task {}: {}\n{set_aside}",
        task.id, task.title
    );
    if let Some(first) = first_words(task) {
        out.push_str(&format!("\n{first}\n"));
    }
    if !task.goal.is_empty() {
        out.push_str(&format!("\nGoal: {}\n", task.goal));
    }
    if !task.acceptance.is_empty() {
        // Numbered: its finisher answers each by its number.
        out.push_str("\nAcceptance criteria:\n");
        for (n, a) in task.acceptance.iter().enumerate() {
            out.push_str(&format!("{}. {a}\n", n + 1));
        }
    }
    if !task.files.is_empty() {
        out.push_str(&format!("\nFiles: {}\n", task.files.join(", ")));
    }
    if !task.deliverables.is_empty() {
        out.push_str(&deliverables_text(task));
    }
    if !task.constraints.is_empty() {
        out.push_str("\nConstraints:\n");
        for c in &task.constraints {
            out.push_str(&format!("- {c}\n"));
        }
    }
    // What it is for, and what it builds on: what the board knows of them
    // now, in short (task_get has the rest) — but to one who is to come to it
    // knowing nothing else.
    if task.packet_only {
        out.push_str(PACKET_ONLY);
    }
    let told = !task.packet_only;
    if let Some(g) = task.goal_id.filter(|_| told).and_then(|id| board.goal(id)) {
        let plan = g
            .plan_ref
            .as_deref()
            .map(|p| format!(" (its plan: {p})"))
            .unwrap_or_default();
        out.push_str(&format!(
            "\nPart of goal {} on the board: {}{plan}.\n",
            g.id, g.title
        ));
        let brief = quoted(&g.brief, PACKET_BRIEF_MAX, task.id);
        if !brief.is_empty() {
            out.push_str(&format!("{brief}\n"));
        }
    }
    let builds_on: Vec<&Task> = task
        .depends_on
        .iter()
        .filter(|_| told)
        .filter_map(|id| board.get(*id))
        .collect();
    if !builds_on.is_empty() {
        out.push_str("\nIt builds on:\n");
        for d in builds_on {
            let who = d.for_whom().unwrap_or_else(|| "no role".into());
            out.push_str(&format!(
                "- Task {}, {} ({who}, {})",
                d.id,
                d.title,
                d.status.as_str()
            ));
            if let Some(r) = &d.result {
                let summary = quoted(&r.summary, PACKET_RESULT_MAX, d.id);
                if !summary.is_empty() {
                    out.push_str(&format!(": {summary}"));
                }
                if let Some(b) = r.branch.as_deref().filter(|b| !b.trim().is_empty()) {
                    out.push_str(&format!(" Branch: {b}."));
                }
            }
            out.push('\n');
        }
    }
    if let Some(note) = task.progress.last() {
        out.push_str(&format!("\nLast note ({}): {}\n", note.by, note.text));
    }
    // Sent back from its review — by a reviewer, or by the gate since —
    // what to fix, and, past its role's rounds, that this session takes it
    // over.
    if let Some(g) = task.gate_sent_back() {
        out.push_str(&gate_failed(g, task.remote.is_some()));
    } else if let Some(v) = task
        .verdicts
        .last()
        .filter(|v| v.verdict == VerdictKind::Changes && !task.status.ended())
    {
        out.push_str(&sent_back(v, task.id));
    }
    if let Some(r) = task.review.as_ref().filter(|r| r.fresh) {
        out.push_str(&format!(
            "\nYou take this task over: your role's work on it was sent back from review {}, so \
             it goes on in a new session — this one — and you own it now. What was done is in \
             your checkout (task_diff {{\"id\": {}}} shows all of it; task_get has every \
             verdict): keep what is right, redo what is not.\n",
            board::times(r.round),
            task.id
        ));
    }
    out.push_str(&format!(
        "\nThis packet is the approved plan for this task. Priority P{}{}. It is claimed for \
         you: report with task_update {{\"id\": {}}} and finish with task_done {{\"id\": {}, \
         \"summary\": …}}.",
        task.priority,
        task.class
            .as_deref()
            .map(|c| format!(", class {c}"))
            .unwrap_or_default(),
        task.id,
        task.id
    ));
    out
}

/// How the packet of a task opens when its role's worktree is not at the
/// code the task starts from ([`board::Start`]): the commands that bring it
/// there, each to be run by itself, and what becomes of what it holds.
/// `None`: it holds that code.
pub fn first_words(task: &Task) -> Option<String> {
    let start = task.start.as_ref()?;
    let commit = board::short_commit(&start.tip);
    let so_far = task.work.as_ref().and_then(|w| w.head.as_deref()) == Some(start.tip.as_str());
    let (verb, what) = match (task.is_review(), so_far) {
        (true, _) => ("set", format!("to the commit you review ({commit})")),
        (false, true) => ("bring", format!("to this task's work so far ({commit})")),
        (false, false) => ("bring", format!("to the team's newest code ({commit})")),
    };
    // Its copy on another computer: Mother Claude set it itself.
    if start.set {
        let is = what.strip_prefix("to ").unwrap_or(&what);
        return Some(format!(
            "Your worktree is at {is}: Mother Claude set it there for this task, so a file you \
             read before may have changed since."
        ));
    }
    if start.busy {
        return Some(format!(
            "First, end the merge or rebase that is under way in your worktree (finish it, or \
             abort it), then {verb} the worktree {what}: git merge --no-edit {}, each git \
             command its own Bash call.",
            start.tip
        ));
    }
    let run = match start.commands.as_slice() {
        [] => return None,
        [_] => "run this, by itself, as its own Bash call",
        _ => "run these in order, each by itself, as its own Bash call",
    };
    let mut out = format!(
        "First, {verb} your worktree {what}. Before you read or change anything, {run} — exactly \
         as written:\n"
    );
    for c in &start.commands {
        out.push_str(&format!("    {c}\n"));
    }
    let has = |what: &str| {
        let does =
            |c: &String| crate::machines::code::verb_of(c).is_some_and(|v| v.starts_with(what));
        start.commands.iter().any(does)
    };
    let mut notes = Vec::new();
    if has("branch") {
        let loose = match has("commit") {
            true => ", what nobody had committed too",
            false => "",
        };
        notes.push(format!(
            "What it holds of other work is kept on that branch{loose}: it is not part of this \
             task."
        ));
    }
    if has("cherry-pick") {
        notes.push(
            "The last one makes your own commits of this task there again. A conflict is yours to \
             resolve: keep what this task means, git add it, then git cherry-pick --continue."
                .to_string(),
        );
    } else if has("merge --no-edit") {
        notes.push(
            "Your finished work that is not merged yet stays in it. A conflict is yours to \
             resolve: keep what both sides mean, and commit the merge."
                .to_string(),
        );
    }
    match notes.is_empty() {
        true => out.truncate(out.trim_end().len()),
        false => out.push_str(&notes.join(" ")),
    }
    Some(out)
}

/// The first message of a session started (or woken) for a review task:
/// the work it reviews, the verdicts given on it before, and how to answer
/// (docs/TEAMS.md "Review stages").
pub(super) fn review_packet(task: &Task, work: &Task) -> String {
    let w = work.id;
    let mut out = format!(
        "[Mother Claude · review] Task {}: {}\n",
        task.id, task.title
    );
    if let Some(first) = first_words(task) {
        out.push_str(&format!("\n{first}\n"));
    }
    if !task.goal.is_empty() {
        out.push_str(&format!("\n{}\n", task.goal));
    }
    let who = work.for_whom().unwrap_or_else(|| "no role".into());
    out.push_str(&format!("\nThe work: task {w}, {} ({who}).", work.title));
    if let Some(r) = &work.result {
        let summary = quoted(&r.summary, PACKET_RESULT_MAX, w);
        if !summary.is_empty() {
            out.push_str(&format!(" Its report: {summary}."));
        }
        if !r.concerns.is_empty() {
            let list: Vec<String> = r
                .concerns
                .iter()
                .map(|c| quoted(c, board::ITEM_MAX, w))
                .collect();
            out.push_str(&format!(" With concerns: {}.", list.join("; ")));
        }
        match r.evidence.iter().filter(|e| !e.verified).count() {
            0 => {}
            1 => out.push_str(" It ran 1 command as evidence (task_get shows it): its claim."),
            n => out.push_str(&format!(
                " It ran {n} commands as evidence (task_get shows them): its claim."
            )),
        }
        if let Some(answers) = answers_line(work, r) {
            out.push_str(&answers);
        }
        if let Some(changed) = changed_line(work, r) {
            out.push_str(&changed);
        }
        if let Some(d) = delivered_line(&r.delivered) {
            out.push_str(&format!(" {d}"));
        }
        if let Some(b) = r.branch.as_deref().filter(|b| !b.trim().is_empty()) {
            out.push_str(&format!(" Branch: {b}."));
        }
    }
    // Its role's worktree goes on to other work meanwhile.
    let at = super::super::work::at_its_commit(work);
    out.push_str(&format!(
        "\n\nDo not trust the report: read the packet it was given (task_get {{\"id\": {w}}}) \
         and what changed (task_diff {{\"id\": {w}}}), then check the code itself{at} — first \
         whether it does what its packet asks, then whether it is right.\n"
    ));
    if let Some((last, earlier)) = work.verdicts.split_last() {
        out.push_str("\nVerdicts on it so far:\n");
        for v in earlier {
            out.push_str(&format!("- {}\n", verdict_head(v, PACKET_RESULT_MAX, w)));
        }
        let head = verdict_head(last, PACKET_VERDICT_MAX, w);
        out.push_str(&format!("- {head}\n{}", verdict_body(last)));
        if last.head.is_some() {
            out.push_str(&format!(
                "What changed since that verdict: task_diff {{\"id\": {w}, \"from\": \
                 \"lastReview\"}}.\n"
            ));
        }
    }
    out.push_str(&format!(
        "\nGive your verdict with task_review {{\"id\": {w}, \"verdict\": \"approve\" or \
         \"changes\", \"spec\": \"ok\", \"missing\" or \"extra\", \"summary\": …, \
         \"findings\": [{{\"severity\": \"critical\", \"important\" or \"minor\", \"file\": …, \
         \"line\": …, \"text\": …}}], \"cannotVerify\": […]}}. Approve only when it does what \
         its packet asks and nothing critical is left; changes needs a critical or important \
         finding, or a spec that is not ok. Your verdict ends this review: no task_done. \
         Priority P{}, class review.",
        task.priority
    ));
    out
}

/// The first message of a session started (or woken) for a goal's final
/// review: the goal and its plan, the tasks that did its work, the
/// verdicts given before, and how to answer (docs/TEAMS.md "Finishing a
/// goal").
pub(super) fn final_review_packet(task: &Task, goal: &Goal, board: &Board) -> String {
    let g = goal.id;
    let mut out = format!(
        "[Mother Claude · final review] Task {}: {}\n",
        task.id, task.title
    );
    if let Some(first) = first_words(task) {
        out.push_str(&format!("\n{first}\n"));
    }
    if !task.goal.is_empty() {
        out.push_str(&format!("\n{}\n", task.goal));
    }
    let plan = goal
        .plan_ref
        .as_deref()
        .map(|p| format!(" Its plan: {p}."))
        .unwrap_or_default();
    out.push_str(&format!("\nGoal {g}: {}.{plan}\n", goal.title));
    // What the whole change is judged by: in its own lines.
    let brief = match goal.brief.trim() {
        b if b.chars().count() > PACKET_JUDGED_MAX => quoted(b, PACKET_JUDGED_MAX, task.id),
        "" => String::new(),
        b => format!("«{b}»"),
    };
    if !brief.is_empty() {
        out.push_str(&format!("{brief}\n"));
    }
    let work: Vec<&Task> = board
        .tasks
        .iter()
        .filter(|t| t.goal_id == Some(g) && !t.is_review())
        .collect();
    if !work.is_empty() {
        out.push_str("\nIts tasks:\n");
        for t in work.iter().take(PACKET_GOAL_TASKS) {
            let who = t.for_whom().unwrap_or_else(|| "no role".into());
            out.push_str(&format!(
                "- Task {}, {} ({who}, {})",
                t.id,
                t.title,
                t.status.as_str()
            ));
            if let Some(r) = &t.result {
                let summary = quoted(&r.summary, PACKET_RESULT_MAX, t.id);
                if !summary.is_empty() {
                    out.push_str(&format!(": {summary}"));
                }
            }
            out.push('\n');
        }
        if work.len() > PACKET_GOAL_TASKS {
            out.push_str(&format!(
                "… and {} more (task_list {{\"goal\": {g}}}).\n",
                work.len() - PACKET_GOAL_TASKS
            ));
        }
    }
    out.push_str(&format!(
        "\nDo not trust the reports: read the goal's whole change (task_diff {{\"goal\": {g}}}: \
         from where its work started to where the team's branch is now) and check the code \
         itself — first whether it does what the goal's brief and plan ask, then whether it is \
         right as a whole: how its parts fit together, and what each task's own review could \
         not see.\n"
    ));
    if let Some((last, earlier)) = goal.review.as_ref().and_then(|r| r.verdicts.split_last()) {
        out.push_str("\nVerdicts in its final review so far:\n");
        for v in earlier {
            let head = verdict_head(v, PACKET_RESULT_MAX, task.id);
            out.push_str(&format!("- {head}\n"));
        }
        let head = verdict_head(last, PACKET_VERDICT_MAX, task.id);
        out.push_str(&format!("- {head}\n{}", verdict_body(last)));
    }
    out.push_str(&format!(
        "\nGive your verdict with task_review {{\"goal\": {g}, \"verdict\": \"approve\" or \
         \"changes\", \"spec\": \"ok\", \"missing\" or \"extra\", \"summary\": …, \
         \"findings\": [{{\"severity\": \"critical\", \"important\" or \"minor\", \"file\": …, \
         \"line\": …, \"text\": …}}], \"cannotVerify\": […]}}. Approve only when the goal is \
         done as its brief says and nothing critical is left; changes needs a critical or \
         important finding, or a spec that is not ok — the lead then writes the fix tasks. Your \
         verdict ends this review: no task_done. Priority P{}, class review.",
        task.priority
    ));
    out
}

/// A verdict in one line: what it says, who gave it, in which round; its
/// summary up to `max` characters (task_get of task `id` has it whole).
pub(super) fn verdict_head(v: &Verdict, max: usize, id: u64) -> String {
    let round = match v.round {
        0 | 1 => String::new(),
        r => format!(", round {r}"),
    };
    let said = match quoted(&v.summary, max, id) {
        s if s.is_empty() => s,
        s => format!(": {s}"),
    };
    format!("{}, by {}{round}{said}", verdict_line(v), v.by)
}

/// What a worker's packet says of the verdict that sent its task `id` back:
/// who, where, what it found, and what to do.
pub(super) fn sent_back(v: &Verdict, id: u64) -> String {
    let at = match v.stage.as_str() {
        "" => String::new(),
        s => format!(" (stage {s})"),
    };
    let said = match quoted(&v.summary, PACKET_VERDICT_MAX, id) {
        s if s.is_empty() => ".".to_string(),
        s => format!(": {s}."),
    };
    let spec = match v.spec {
        board::Spec::Ok => "",
        board::Spec::Missing => " Something its packet asks is missing.",
        board::Spec::Extra => " It does more than its packet asks.",
    };
    format!(
        "\nSent back from review by {}{at}{said}{spec}\n{}Fix what it found (a minor finding at \
         your judgement), commit, run what covers the change, and finish again with task_done: \
         its review goes on from that stage.\n",
        v.by,
        verdict_body(v)
    )
}

/// What a worker's packet says of the gate run that sent its task back:
/// what ran where, how it ended, the end of its output, and what to do.
/// `elsewhere`: its role works on another computer than the team's.
pub(super) fn gate_failed(g: &GateRun, elsewhere: bool) -> String {
    let place = match g.failing().filter(|s| s.machine.is_some()) {
        Some(s) => format!("on {}", s.machine_name),
        None if elsewhere => "on the team's computer".to_string(),
        None => "in your worktree".to_string(),
    };
    let at = g
        .commit
        .as_deref()
        .map(|c| format!(" at commit {}", &c[..12.min(c.len())]))
        .unwrap_or_default();
    let tail = match g.tail.trim() {
        "" => "It printed nothing.".to_string(),
        t => format!("Its output ends:\n```\n{t}\n```"),
    };
    format!(
        "\nSent back by the gate: Mother Claude ran `{}` {place}{at}, and it {}. \
         {tail}\nFix what fails, commit, and finish again with task_done: Mother Claude runs the \
         gate again before anything else.\n",
        g.shown_cmd(),
        g.line()
    )
}

/// A verdict's findings, one a line, and what it could not check; past
/// [`PACKET_FINDINGS_MAX`] the rest are counted (task_get has them all).
pub(crate) fn verdict_body(v: &Verdict) -> String {
    findings_text(v, " (task_get has every finding)")
}

/// [`verdict_body`], saying where the rest are (`rest`).
pub(crate) fn findings_text(v: &Verdict, rest: &str) -> String {
    findings_up_to(v, PACKET_FINDINGS_MAX, rest)
}

/// [`verdict_body`], all of it: for a reader that no tool tells the rest.
pub(crate) fn every_finding(v: &Verdict) -> String {
    findings_up_to(v, usize::MAX, "")
}

fn findings_up_to(v: &Verdict, max: usize, rest: &str) -> String {
    let mut out = String::new();
    let mut chars = 0;
    let mut left = v.findings.len();
    for (i, f) in v.findings.iter().enumerate() {
        let severity = match f.severity {
            board::Severity::Critical => "critical",
            board::Severity::Important => "important",
            board::Severity::Minor => "minor",
        };
        let at = match (&f.file, f.line) {
            (Some(file), Some(line)) => format!(" {file}:{line} —"),
            (Some(file), None) => format!(" {file} —"),
            _ => String::new(),
        };
        let line = format!("{}. [{severity}]{at} {}\n", i + 1, f.text);
        chars += line.chars().count();
        if chars > max {
            break;
        }
        out.push_str(&line);
        left -= 1;
    }
    if left > 0 {
        out.push_str(&format!("… and {left} more{rest}.\n"));
    }
    if !v.cannot_verify.is_empty() {
        out.push_str(&format!(
            "It could not check: {}.\n",
            v.cannot_verify.join("; ")
        ));
    }
    out
}

/// The files a task's packet names to deliver, and how Mother Claude
/// checks them at its `task_done`.
pub(super) fn deliverables_text(task: &Task) -> String {
    let mut out = String::from(
        "\nFiles to deliver (paths in your checkout: your worktree, else your folder):\n",
    );
    for d in &task.deliverables {
        out.push_str(&format!("- {d}\n"));
    }
    out.push_str(
        "At task_done Mother Claude checks that each one is there, not empty and changed by this \
         task (in a worktree of your own, committed): outcome \"done\" is refused while one is \
         not, and its reviewer reads them as you leave them.\n",
    );
    out
}

/// How a finished task's holder answered its acceptance criteria, for its
/// reviewer: how many passed, and each one that did not with its note.
/// `None` when it gave no answers (it finished before they were asked).
pub(super) fn answers_line(work: &Task, r: &TaskReport) -> Option<String> {
    if r.acceptance.is_empty() {
        return None;
    }
    let n = work.acceptance.len().max(r.acceptance.len());
    let passed = r
        .acceptance
        .iter()
        .filter(|a| a.status == AcceptanceStatus::Passed)
        .count();
    let mut out = format!(
        " It answered {passed} of its {n} acceptance criteria as passed (task_get shows each \
         answer): its claim."
    );
    let unmet: Vec<String> = r
        .acceptance
        .iter()
        .filter(|a| a.status != AcceptanceStatus::Passed)
        .map(|a| {
            let what = format!("criterion {} {}", a.item, a.status.verb());
            match excerpt(&a.note, PACKET_ANSWER_MAX) {
                note if note.is_empty() => what,
                note => format!("{what} «{note}»"),
            }
        })
        .collect();
    if !unmet.is_empty() {
        out.push_str(&format!(" By its account {}.", unmet.join("; ")));
    }
    Some(out)
}

/// What Mother Claude read a finished task's work changed, for its
/// reviewer: its files and lines, and the ones outside the files its
/// packet names — a fact to weigh, never a refusal. `None` when nothing
/// was read.
pub(super) fn changed_line(work: &Task, r: &TaskReport) -> Option<String> {
    let c = r.changed.as_ref()?;
    let loose = match work.work.as_ref().is_some_and(|w| w.dirty) {
        true => " (what its role left uncommitted is not in it)",
        false => "",
    };
    if c.files == 0 {
        return Some(format!(
            " Mother Claude read its change: no file changed since its work started{loose}."
        ));
    }
    let mut out = format!(" Mother Claude read its change: {}{loose}.", c.counts());
    if c.beside {
        out.push_str(" Another role in that folder may have changed some of it.");
    }
    if let Some(words) = c.meanwhile_words() {
        out.push_str(&format!(" Some of it may be {words}."));
    }
    if c.outside_total > 0 {
        let shown: Vec<String> = c
            .outside
            .iter()
            .take(PACKET_OUTSIDE)
            .map(|p| excerpt(p, PACKET_NAME_MAX))
            .collect();
        let more = match (c.outside_total as usize).saturating_sub(shown.len()) {
            0 => String::new(),
            n => format!(" and {n} more"),
        };
        let (they, it) = match c.outside_total {
            1 => ("1 of them is".to_string(), "it"),
            n => (format!("{n} of them are"), "they"),
        };
        out.push_str(&format!(
            " {they} outside the files its packet names: {}{more} — check why {it} changed.",
            shown.join(", ")
        ));
    }
    Some(out)
}

/// What a packet says instead of its goal and of what it builds on, when its
/// role is to know neither ([`Task::packet_only`]).
const PACKET_ONLY: &str = "\nYou get this packet and nothing else, on purpose: come to what it \
                           names without knowing more. Read neither its goal nor other tasks \
                           before you have given your answer.\n";

/// The files outside its packet's a review packet names (task_get has
/// more).
pub(super) const PACKET_OUTSIDE: usize = 5;

/// How much of a file's name a packet gives.
pub(super) const PACKET_NAME_MAX: usize = 120;

/// How much of each answer's note a review packet quotes.
pub(super) const PACKET_ANSWER_MAX: usize = 200;

/// How much of a verdict's findings a packet gives, in characters.
pub(super) const PACKET_FINDINGS_MAX: usize = 20_000;

/// How much of the summary of the verdict its reader acts on a packet gives:
/// all of it.
pub(super) const PACKET_VERDICT_MAX: usize = board::SUMMARY_MAX;

/// How much of a goal's brief a task's packet quotes (task_get has it
/// whole).
pub(super) const PACKET_BRIEF_MAX: usize = 600;

/// How much of it the packet of its final review quotes, which judges the
/// whole change by it.
pub(super) const PACKET_JUDGED_MAX: usize = 8_000;

/// How many of a goal's tasks its final review's packet lists.
pub(super) const PACKET_GOAL_TASKS: usize = 30;

/// How much of each result a task builds on, and of an earlier verdict, a
/// packet quotes.
pub(super) const PACKET_RESULT_MAX: usize = 400;

/// `text` on one line, at most `max` characters ("…" where it is cut).
pub(super) fn excerpt(text: &str, max: usize) -> String {
    board::one_line(text, max).0
}

/// `text` on one line, all of it.
pub(super) fn whole(text: &str) -> String {
    excerpt(text, usize::MAX)
}

/// `text` quoted on one line: whole up to `max` characters, else its
/// beginning and that task_get of task `id` has the whole. Nothing for
/// nothing.
fn quoted(text: &str, max: usize, id: u64) -> String {
    match board::one_line(text, max) {
        (said, _) if said.is_empty() => said,
        (said, false) => format!("«{said}»"),
        (said, true) => format!("«{said}» (task_get {{\"id\": {id}}} has the whole)"),
    }
}

/// The lead's first message: the goals its conversation has not heard of
/// ([`goals_text`]) and what happened while it was not running; `None`
/// when there is neither (it starts quietly).
pub fn lead_opening(goals: Option<String>, notices: &[String]) -> Option<String> {
    let parts: Vec<String> = goals.into_iter().chain(notices.iter().cloned()).collect();
    (!parts.is_empty()).then(|| parts.join("\n\n"))
}

/// When the lead hears of goals.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Told {
    /// In the first message of the team's first conversation: the brief
    /// the team was started with.
    TeamStart,
    /// In the first message of a conversation new to the team (a new one,
    /// or a session that took the role): every open goal.
    NewConversation,
    /// While it runs: the goals added since it last heard.
    Since,
}

/// What a goals message carries in full: past it, goals are named by
/// title (the first one always goes whole: the user's brief).
pub(super) const GOALS_TEXT_BYTES: usize = 40_000;

/// What the lead is told of `goals` (open ones it has not heard of, oldest
/// first): each with its brief and, while it waits for goals before it,
/// its place in the order (`order`, by goal: `Board::order_line`), then
/// what to do with them. `None` without any.
pub fn goals_text(
    team: &Team,
    goals: &[Goal],
    order: &HashMap<u64, String>,
    told: Told,
) -> Option<String> {
    if goals.is_empty() {
        return None;
    }
    let mut blocks: Vec<String> = Vec::new();
    if told == Told::NewConversation {
        blocks.push(
            "[Mother Claude · goals] This conversation is new to the team: the board has its \
             work so far (task_list), and these are the goals it works toward."
                .to_string(),
        );
    }
    let mut used = 0;
    let mut by_title: Vec<&Goal> = Vec::new();
    for g in goals {
        let brief_goal = team.brief_goal == Some(g.id);
        let status = g.status.as_str();
        let (id, title) = (g.id, &g.title);
        let head = match (told, brief_goal) {
            (Told::TeamStart, true) => format!(
                "[Mother Claude · team started] The user's brief for this team, goal {id} on \
                 the board:"
            ),
            (Told::NewConversation, true) => {
                format!("Goal {id} ({status}), the user's brief for this team: {title}")
            }
            (Told::NewConversation, false) => format!("Goal {id} ({status}): {title}"),
            (_, true) => format!(
                "[Mother Claude · goal] The user's brief for this team is goal {id} on the \
                 board ({status}): {title}"
            ),
            (_, false) if g.by_user() => {
                format!("[Mother Claude · goal] The user added goal {id} to the board: {title}")
            }
            (_, false) => {
                format!("[Mother Claude · goal] Goal {id} is on the board ({status}): {title}")
            }
        };
        // The brief whole at the team's start (the head has no title
        // then), else when it says more than the title.
        let brief = g.brief.trim();
        let body = if told == Told::TeamStart && brief_goal {
            Some(if brief.is_empty() {
                title.as_str()
            } else {
                brief
            })
        } else {
            Some(brief).filter(|b| !b.is_empty() && *b != title.as_str())
        };
        let block = match body {
            Some(b) => format!("{head}\n\n{b}"),
            None => head,
        };
        // What it comes after, while it waits for them.
        let block = match order.get(&g.id) {
            Some(line) => format!("{block}\n\n{line}"),
            None => block,
        };
        // What it starts from, when it is the task of the team that leads.
        let block = match super::super::links::first_words(team, g) {
            Some(line) => format!("{block}\n\n{line}"),
            None => block,
        };
        // What the team it is for asked for last.
        let block = match g.asked_changes() {
            Some(a) => format!(
                "{block}\n\n{}",
                super::super::links::asked_words(g, &a.text)
            ),
            None => block,
        };
        // Where its final review stands, when it is in one.
        let block = match super::super::delegation::final_line(team, g) {
            Some(line) => format!("{block}\n\n{line}"),
            None => block,
        };
        if used > 0 && used + block.len() > GOALS_TEXT_BYTES {
            by_title.push(g);
            continue;
        }
        used += block.len();
        blocks.push(block);
    }
    if !by_title.is_empty() {
        let named: Vec<String> = by_title
            .iter()
            .map(|g| format!("goal {} ({}): {}", g.id, g.status.as_str(), g.title))
            .collect();
        blocks.push(format!(
            "Also on the board, too long to give here (team_goal {{\"id\": …}} reads one): {}.",
            named.join("; ")
        ));
    }
    // Who approves the plans still to be made.
    let mut who: Vec<String> = goals
        .iter()
        .filter(|g| g.status == GoalStatus::Planning)
        .filter_map(|g| super::super::links::approver(team, g))
        .collect();
    who.sort();
    who.dedup();
    let who = (!who.is_empty()).then(|| who.join(" or "));
    blocks.push(goals_how(goals, who.as_deref()));
    Some(blocks.join("\n\n"))
}

/// What the lead does with the goals it is told of (`who`: who approves
/// their plans; none: the lead itself).
pub(super) fn goals_how(goals: &[Goal], who: Option<&str>) -> String {
    let planning: Vec<u64> = goals
        .iter()
        .filter(|g| g.status == GoalStatus::Planning)
        .map(|g| g.id)
        .collect();
    let done = |id: &str| {
        format!(
            "once its tasks are done, close it with what came of it (team_goal {{\"id\": {id}, \
             \"status\": \"done\", \"report\": \"…\"}})"
        )
    };
    // Who lets a planning goal's tasks start.
    let approve = |id: &str| match who {
        Some(who) => format!(
            "Its tasks wait until {who} approves its plan: ask for that once the packets are \
             written (team_goal {{\"id\": {id}, \"status\": \"active\"}}), and {who} \
             approves it or sends it back with a note"
        ),
        None => format!(
            "Its tasks wait until the goal is active: set it active once the packets are written \
             (team_goal {{\"id\": {id}, \"status\": \"active\"}})"
        ),
    };
    match (goals, planning.as_slice()) {
        ([_], [id]) => format!(
            "Plan the work, write its task packets with task_create (each with goalId {id}), \
             and follow them on the board. {}; {}.",
            approve(&id.to_string()),
            done(&id.to_string())
        ),
        ([g], []) => format!(
            "Write the task packets it still needs with task_create (each with goalId {}), and \
             follow them on the board; {}.",
            g.id,
            done(&g.id.to_string())
        ),
        (_, []) => format!(
            "Write the task packets they still need with task_create (each with its goal's \
             goalId), and follow them on the board; for each goal, {}.",
            done("…")
        ),
        _ => format!(
            "Plan the work of each goal that is planning, write its task packets with \
             task_create (each with its goal's goalId), and follow them on the board. A goal's \
             tasks wait for its plan: {}; for each goal, {}.",
            match who {
                Some(who) => format!(
                    "once its packets are written, ask {who} to approve it (team_goal \
                         {{\"id\": …, \"status\": \"active\"}}), who approves it or sends it \
                         back with a note"
                ),
                None => "once its packets are written, set the goal active (team_goal {\"id\": \
                          …, \"status\": \"active\"})"
                    .to_string(),
            },
            done("…")
        ),
    }
}

/// A role session's first message, and what it carries of the team's
/// thread.
pub(crate) struct Opening<'a> {
    pub text: String,
    /// The messages that waited for the role and are in `text`: they
    /// reached it once its session took the message
    /// ([`super::thread::Claim::reached`]); dropped, they wait again.
    pub carried: super::super::thread::Claim<'a>,
    /// The lead's: every goal its conversation has heard of once it took
    /// the message (`RoleSlot::goals_told`).
    pub goals_told: Option<Vec<u64>>,
    /// What of `text` was written to the role: the notices and the messages that
    /// waited for it. Whoever has the role next hears that, should ChatGPT never
    /// answer it; its task it is handed anew ([`super::super::stand_in`]).
    pub written: Vec<Part>,
}

/// A role session's first message: the goals the lead has not heard of
/// and the notices that waited for it, or the packet of the task it starts
/// for once `session` holds it (a claim that failed gives it none) — "you
/// were working on this" when its conversation goes on with a task it held
/// — then the messages of the team's thread that waited for it. A resumed
/// conversation keeps the charter it started with: what changed in how the
/// team works since then comes first, once
/// ([`super::charter::update_for`]) — or, when its role or the team was
/// changed while it ran, its whole charter as it is now
/// ([`super::charter::changed`]). `place`: where it runs, when that is
/// another computer.
pub(crate) fn opening<'a>(
    state: &'a AppState,
    team: &Team,
    role: &RoleDef,
    session: &str,
    task: Option<&Task>,
    resumed: bool,
    place: Option<&crate::machines::work::roles::lead::Place>,
) -> Opening<'a> {
    let slot = team.slot(&role.id);
    let since = slot
        .charter_rev
        .unwrap_or(super::super::charter::FIRST_CHARTER_REV);
    let update = resumed
        .then(|| match since {
            super::super::charter::NO_CHARTER_REV => {
                super::super::charter::update_for(team, role, since, place)
            }
            _ if slot.charter_changed => Some(super::super::charter::changed(team, role, place)),
            _ => super::super::charter::update_for(team, role, since, place),
        })
        .flatten();
    let lead = role.lead.then(|| lead_goals(state, team, role, resumed));
    let (goals, goals_told) = match lead {
        Some((text, told)) => (text, Some(told)),
        None => (None, None),
    };
    let body = Some(opening_body(
        state, team, role, session, task, resumed, goals,
    ))
    .filter(|b| !b.is_empty())
    // A lead that rested, back with nothing new to hear of: the move of its
    // own that started it again.
    .or_else(|| (slot.rests && resumed).then(|| waits_for_lead(state, team, role))?);
    let (messages, carried) = super::super::delegation::waiting_for_opening(state, team, role);
    let notices = state.teams.runtime(&team.id, &role.id).pending_notices;
    let own = notices.into_iter().map(Part::from);
    let theirs = messages.iter().zip(carried.messages());
    let theirs = theirs.map(|(text, m)| Part {
        text: text.clone(),
        restricted: m.restricted,
    });
    // (Never what somebody wrote who may not write to one without prompts.)
    let free = !role.is_chatgpt() && owned::is_dangerous_mode(Some(role.mode()));
    let owed = slot.owed.iter().filter(|p| !(free && p.restricted));
    let owed: Vec<Part> = owed.cloned().collect();
    let owes = super::super::stand_in::owed_words(&owed);
    let written = owed.into_iter().chain(own).chain(theirs).collect();
    let back = super::super::stand_in::heard_back(state, team, &slot);
    let text = back
        .into_iter()
        .chain(owes)
        .chain(update)
        .chain(body)
        .chain(messages)
        .collect::<Vec<_>>()
        .join("\n\n");
    Opening {
        text,
        carried,
        goals_told,
        written,
    }
}

/// The lead's own moves that wait, as a reminder names them; `None` without
/// any.
fn waits_for_lead(state: &AppState, team: &Team, role: &RoleDef) -> Option<String> {
    let moves = super::quiet::own_moves(state, team, role);
    (!moves.is_empty()).then(|| lead_reminder(&moves.iter().collect::<Vec<_>>()))
}

/// What the lead's first message tells of the goals, and every goal its
/// conversation will have heard of once it took it. A resumed conversation
/// heard of the ones its slot names; a new one, or that of a session that
/// takes the role, of none.
pub(super) fn lead_goals(
    state: &AppState,
    team: &Team,
    role: &RoleDef,
    resumed: bool,
) -> (Option<String>, Vec<u64>) {
    let slot = team.slot(&role.id);
    let taken = slot.charter_rev == Some(super::super::charter::NO_CHARTER_REV);
    let fresh = !resumed || taken;
    let known = if fresh { Vec::new() } else { slot.goals_told };
    let goals = super::super::delegation::untold_goals(state, team, &known);
    let told = if !fresh {
        Told::Since
    } else if slot.started_at.is_none() && !taken {
        Told::TeamStart
    } else {
        Told::NewConversation
    };
    let order = super::super::delegation::order_lines(state, team, &goals);
    let text = goals_text(team, &goals, &order, told);
    let mut all = known;
    all.extend(goals.iter().map(|g| g.id));
    (text, all)
}

pub(super) fn opening_body(
    state: &AppState,
    team: &Team,
    role: &RoleDef,
    session: &str,
    task: Option<&Task>,
    resumed: bool,
    goals: Option<String>,
) -> String {
    let notices = state.teams.runtime(&team.id, &role.id).pending_notices;
    if role.lead {
        return lead_opening(goals, &notices).unwrap_or_default();
    }
    // The task as the board has it now, when this session holds it: `task`
    // was read before the start, and the claim fails when the task went to
    // another role or session, back on the board or to its end meanwhile.
    let current = task.and_then(|t| {
        state.teams.boards.read(&team.project, |b| {
            let its = |x: &&Task| x.status.held() && x.claimed_by.as_deref() == Some(session);
            let x = b.get(t.id).filter(its)?;
            Some(match works_on_too(b, session, t.id) {
                None => packet(x, b),
                Some(others) => {
                    let packet = packet(x, b);
                    format!("{packet}\nYou work on {others} too.\n")
                }
            })
        })
    });
    // What waited for it (its team was paused) comes first.
    let body = match current {
        // Its conversation goes on with the task it held. One handed to it
        // now is new to it, resumed or not.
        Some(c) if resumed && task.is_some_and(|t| t.status.held()) => {
            format!("[Mother Claude · resumed] You were working on this.\n\n{c}")
        }
        Some(c) => c,
        None => String::new(),
    };
    // Claude has the role for now: a new session hears whose it is.
    let for_now = team.slot(&role.id).stand_in.filter(|_| !resumed);
    let next = !team.own_checkout(role);
    let for_now = for_now.map(|was| crate::orchestration::stand_in::opening(role, &was, next));
    for_now
        .into_iter()
        .chain(notices)
        .chain(Some(body).filter(|b| !b.is_empty()))
        .collect::<Vec<_>>()
        .join("\n\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::orchestration::board::{Start, Work};

    const TIP: &str = "0123456789abcdef0123456789abcdef01234567";

    fn starting(commands: &[&str]) -> Task {
        Task {
            id: 8,
            start: Some(Start {
                tip: TIP.into(),
                commands: commands.iter().map(|c| c.to_string()).collect(),
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    #[test]
    fn a_packet_opens_with_what_brings_its_worktree_to_its_code() {
        // At it already, or nothing to bring: nothing to say.
        assert_eq!(first_words(&starting(&[])), None);
        assert_eq!(first_words(&Task::default()), None);
        let merge = format!("git merge --no-edit {TIP}");
        let on_top = starting(&[&merge]);
        assert_eq!(
            first_words(&on_top).unwrap(),
            format!(
                "First, bring your worktree to the team's newest code (0123456789ab). Before you \
                 read or change anything, run this, by itself, as its own Bash call — exactly as \
                 written:\n    {merge}\nYour finished work that is not merged yet stays in it. A \
                 conflict is yours to resolve: keep what both sides mean, and commit the merge."
            )
        );
        // A task that goes on, in a worktree that left its work.
        let mut back = starting(&["git merge --ff-only 01"]);
        back.work = Some(Work {
            head: Some(TIP.into()),
            ..Default::default()
        });
        assert!(first_words(&back)
            .unwrap()
            .starts_with("First, bring your worktree to this task's work so far (0123456789ab)."));
        // Other work, some of it not committed.
        let aside = ["git add --update", "git commit -m x", "git branch kept"];
        assert!(first_words(&starting(&aside[2..]))
            .unwrap()
            .ends_with("is kept on that branch: it is not part of this task."));
        assert!(first_words(&starting(&aside)).unwrap().ends_with(
            "\n    git branch kept\nWhat it holds of other work is kept on that branch, what \
             nobody had committed too: it is not part of this task."
        ));
        // Its own commits are to leave other work: its session started again
        // before it ran that.
        let moves = [
            "git branch kept",
            "git reset --hard 01",
            "git cherry-pick 02 03",
        ];
        let said = first_words(&starting(&moves)).unwrap();
        assert!(
            said.contains("not part of this task. The last one makes your own commits of this")
                && said.ends_with("then git cherry-pick --continue."),
            "{said}"
        );
        // A merge under way there comes first, and no command is exact.
        let mut busy = starting(&[]);
        busy.start.as_mut().unwrap().busy = true;
        assert_eq!(
            first_words(&busy).unwrap(),
            format!(
                "First, end the merge or rebase that is under way in your worktree (finish it, or \
                 abort it), then bring the worktree to the team's newest code (0123456789ab): git \
                 merge --no-edit {TIP}, each git command its own Bash call."
            )
        );
    }
}
