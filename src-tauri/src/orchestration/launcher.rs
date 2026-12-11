//! Role sessions (docs/TEAMS.md "How a team runs"): Mother Claude starts,
//! wakes and stops them — owned sessions only (the hard invariant); a
//! foreign session that took a role is never started or stopped here.
//!
//! A role session is a Path B owned session (`claude/control.rs`) launched
//! with the team's block of [`SpawnOptions`]: `-n <label>/<role>`, the
//! team's role definitions (`--agents <file>`, the file in the app data
//! dir), the role's charter (`--append-system-prompt`: the spike showed
//! `--agent` replaces Claude Code's whole system prompt), `--settings
//! {"crossSessionInbound":"accept"}` and nothing else, `--add-dir` for the
//! role's extra folders, `-w <role>` for a worktree role (Claude Code makes
//! and reuses `<project>/.claude/worktrees/<role>`), `--max-budget-usd` when
//! the account pays per token, the write tools disallowed for a read-only
//! role, the team tools allowed by exact name (`--allowedTools`, no
//! permission card per call) and the guard's `PreToolUse` callback in
//! `initialize`. The account
//! environment comes from the team's account exactly as for any owned
//! session. Model and effort come from [`router::choose`], admission from
//! [`capacity::admit`] (with every running role session, the lead's
//! included); a role that may not start yet waits with the reasons.
//!
//! The loop ([`tick`], every few seconds and on every board change) starts
//! the lead (autostart), a role with work and no session, hands the next
//! task to an idle role session, resumes a stopped one (`--resume`, a fork
//! when another process holds the transcript — the existing rule) and stops
//! a role that sat idle with nothing to do for the template's minutes. It
//! never stops a session mid-turn. A message of the team's thread that
//! waits for a role is work too: the loop hands it to a session that runs
//! and starts a role for one that wakes it (`delegation::wakes`).

use std::collections::HashSet;
use std::path::PathBuf;
use std::time::Duration;

use serde_json::{json, Value};

use super::board::{
    self, verdict_line, Board, GateRun, Goal, GoalStatus, Reviewer, Task, TaskStatus, Verdict,
    VerdictKind,
};
use super::capacity::{self, Admission, RunningWorker, StartRequest};
use super::router::{self, ModelChoice, TaskClass, TaskFacts};
use super::teams::{liveness, RoleSlot, Team, Waiting};
use super::templates::RoleDef;
use crate::claude::control::SpawnOptions;
use crate::claude::model::NoticeLevel;
use crate::claude::owned::{self, Caller, EFFORT_LEVELS};
use crate::server::ws;
use crate::state::AppState;

/// How often the loop runs without being nudged.
pub const TICK: Duration = Duration::from_secs(3);
/// A failed start is not tried again sooner.
const RETRY_AFTER_MS: i64 = 60_000;
/// A role whose session stopped as it started — Claude Code did not load
/// Mother Claude's plugin in it — is not started again sooner by Mother
/// Claude, here or on another computer: each try is a Claude Code start,
/// and what stopped it most likely still is so.
pub const PLUGIN_RETRY_MS: i64 = 30 * 60_000;
/// Why a role on this computer waits while Mother Claude's tools for Claude
/// Code are off (a role on another computer: that computer's `tools_off`).
pub const TOOLS_OFF: &str = "Claude Code tools are off: a role reaches its team's board through \
                             them. Turn them on in Settings › Claude Code tools.";
/// A role that waits this long for capacity is worth a push.
pub const WAIT_PUSH_AFTER_MS: i64 = 10 * 60_000;
/// The per-run settings of every role session, and nothing else.
pub const ROLE_SETTINGS: &str = r#"{"crossSessionInbound":"accept"}"#;
/// What a read-only role may not use.
pub const READ_ONLY_DISALLOWED: [&str; 4] = ["Edit", "Write", "MultiEdit", "NotebookEdit"];
fn now_ms() -> i64 {
    crate::claude::registry::now_ms()
}

// ─────────────────────────────── what a session is told ───────────────────────────────

pub use super::charter::{charter, charter_for};

/// The first message of a role session started (or woken) for a task:
/// what to do, the goal on `board` it is for, the results of the tasks it
/// builds on, and how to report. It says it is the approved plan for the
/// task — which also keeps a planning skill a user installed from sending
/// the worker back to plan it again.
pub fn packet(task: &Task, board: &Board) -> String {
    if let Some(work) = task.review_of.and_then(|id| board.get(id)) {
        return review_packet(task, work);
    }
    if let Some(goal) = task.review_of_goal.and_then(|g| board.goal(g)) {
        return final_review_packet(task, goal, board);
    }
    let mut out = format!(
        "[Mother Claude · assignment] Task {}: {}\n",
        task.id, task.title
    );
    if !task.goal.is_empty() {
        out.push_str(&format!("\nGoal: {}\n", task.goal));
    }
    if !task.acceptance.is_empty() {
        out.push_str("\nAcceptance criteria:\n");
        for a in &task.acceptance {
            out.push_str(&format!("- {a}\n"));
        }
    }
    if !task.files.is_empty() {
        out.push_str(&format!("\nFiles: {}\n", task.files.join(", ")));
    }
    if !task.constraints.is_empty() {
        out.push_str("\nConstraints:\n");
        for c in &task.constraints {
            out.push_str(&format!("- {c}\n"));
        }
    }
    // What it is for, and what it builds on: what the board knows of them
    // now, in short (task_get has the rest).
    if let Some(g) = task.goal_id.and_then(|id| board.goal(id)) {
        let plan = g
            .plan_ref
            .as_deref()
            .map(|p| format!(" (its plan: {p})"))
            .unwrap_or_default();
        out.push_str(&format!(
            "\nPart of goal {} on the board: {}{plan}.\n",
            g.id, g.title
        ));
        let brief = excerpt(&g.brief, PACKET_BRIEF_MAX);
        if !brief.is_empty() {
            out.push_str(&format!("«{brief}»\n"));
        }
    }
    let builds_on: Vec<&Task> = task
        .depends_on
        .iter()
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
                let summary = excerpt(&r.summary, PACKET_RESULT_MAX);
                if !summary.is_empty() {
                    out.push_str(&format!(": «{summary}»"));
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
        out.push_str(&gate_failed(g));
    } else if let Some(v) = task
        .verdicts
        .last()
        .filter(|v| v.verdict == VerdictKind::Changes && !task.status.ended())
    {
        out.push_str(&sent_back(v));
    }
    if let Some(r) = task.review.as_ref().filter(|r| r.fresh) {
        out.push_str(&format!(
            "\nYou take this task over: your role's work on it was sent back from review {}, so \
             it goes on in a new session — this one, on a stronger model — and you own it now. \
             What was done is in your checkout (task_diff {{\"id\": {}}} shows all of it; \
             task_get has every verdict): keep what is right, redo what is not.\n",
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

/// The first message of a session started (or woken) for a review task:
/// the work it reviews, the verdicts given on it before, and how to answer
/// (docs/TEAMS.md "Review stages").
fn review_packet(task: &Task, work: &Task) -> String {
    let w = work.id;
    let mut out = format!(
        "[Mother Claude · review] Task {}: {}\n",
        task.id, task.title
    );
    if !task.goal.is_empty() {
        out.push_str(&format!("\n{}\n", task.goal));
    }
    let who = work.for_whom().unwrap_or_else(|| "no role".into());
    out.push_str(&format!("\nThe work: task {w}, {} ({who}).", work.title));
    if let Some(r) = &work.result {
        let summary = excerpt(&r.summary, PACKET_RESULT_MAX);
        if !summary.is_empty() {
            out.push_str(&format!(" Its report: «{summary}»."));
        }
        if !r.concerns.is_empty() {
            let list: Vec<String> = r
                .concerns
                .iter()
                .map(|c| format!("«{}»", excerpt(c, PACKET_RESULT_MAX)))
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
        if let Some(b) = r.branch.as_deref().filter(|b| !b.trim().is_empty()) {
            out.push_str(&format!(" Branch: {b}."));
        }
    }
    out.push_str(&format!(
        "\n\nDo not trust the report: read the packet it was given (task_get {{\"id\": {w}}}) \
         and what changed (task_diff {{\"id\": {w}}}), then check the code itself — first \
         whether it does what its packet asks, then whether it is right.\n"
    ));
    if let Some((last, earlier)) = work.verdicts.split_last() {
        out.push_str("\nVerdicts on it so far:\n");
        for v in earlier {
            out.push_str(&format!("- {}\n", verdict_head(v)));
        }
        out.push_str(&format!("- {}\n{}", verdict_head(last), verdict_body(last)));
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
fn final_review_packet(task: &Task, goal: &Goal, board: &Board) -> String {
    let g = goal.id;
    let mut out = format!(
        "[Mother Claude · final review] Task {}: {}\n",
        task.id, task.title
    );
    if !task.goal.is_empty() {
        out.push_str(&format!("\n{}\n", task.goal));
    }
    let plan = goal
        .plan_ref
        .as_deref()
        .map(|p| format!(" Its plan: {p}."))
        .unwrap_or_default();
    out.push_str(&format!("\nGoal {g}: {}.{plan}\n", goal.title));
    let brief = excerpt(&goal.brief, PACKET_BRIEF_MAX);
    if !brief.is_empty() {
        out.push_str(&format!("«{brief}»\n"));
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
                let summary = excerpt(&r.summary, PACKET_RESULT_MAX);
                if !summary.is_empty() {
                    out.push_str(&format!(": «{summary}»"));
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
            out.push_str(&format!("- {}\n", verdict_head(v)));
        }
        out.push_str(&format!("- {}\n{}", verdict_head(last), verdict_body(last)));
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

/// A verdict in one line: what it says, who gave it, in which round.
fn verdict_head(v: &Verdict) -> String {
    let round = match v.round {
        0 | 1 => String::new(),
        r => format!(", round {r}"),
    };
    let said = match excerpt(&v.summary, PACKET_RESULT_MAX) {
        s if s.is_empty() => String::new(),
        s => format!(": «{s}»"),
    };
    format!("{}, by {}{round}{said}", verdict_line(v), v.by)
}

/// What a worker's packet says of the verdict that sent its task back:
/// who, where, what it found, and what to do.
fn sent_back(v: &Verdict) -> String {
    let at = match v.stage.as_str() {
        "" => String::new(),
        s => format!(" (stage {s})"),
    };
    let said = match excerpt(&v.summary, PACKET_RESULT_MAX) {
        s if s.is_empty() => ".".to_string(),
        s => format!(": «{s}»."),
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
fn gate_failed(g: &GateRun) -> String {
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
        "\nSent back by the gate: Mother Claude ran `{}` in your worktree{at}, and it {}. \
         {tail}\nFix what fails, commit, and finish again with task_done: Mother Claude runs the \
         gate again before anything else.\n",
        g.cmd,
        g.line()
    )
}

/// A verdict's findings, one a line, and what it could not check; past
/// [`PACKET_FINDINGS_MAX`] the rest are counted (task_get has them all).
pub(super) fn verdict_body(v: &Verdict) -> String {
    let mut out = String::new();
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
        if out.len() + line.len() > PACKET_FINDINGS_MAX {
            break;
        }
        out.push_str(&line);
        left -= 1;
    }
    if left > 0 {
        out.push_str(&format!(
            "… and {left} more (task_get has every finding).\n"
        ));
    }
    if !v.cannot_verify.is_empty() {
        out.push_str(&format!(
            "It could not check: {}.\n",
            v.cannot_verify.join("; ")
        ));
    }
    out
}

/// How much of a verdict's findings a packet gives.
const PACKET_FINDINGS_MAX: usize = 8_000;

/// How much of a goal's brief a packet quotes (task_get and task_list
/// have it whole).
const PACKET_BRIEF_MAX: usize = 600;
/// How many of a goal's tasks its final review's packet lists.
const PACKET_GOAL_TASKS: usize = 30;
/// How much of each result a task builds on a packet quotes.
const PACKET_RESULT_MAX: usize = 400;

/// `text` on one line, at most `max` characters ("…" where it is cut).
fn excerpt(text: &str, max: usize) -> String {
    let one = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() <= max {
        return one;
    }
    let cut: String = one.chars().take(max).collect();
    format!("{}…", cut.trim_end())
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
const GOALS_TEXT_BYTES: usize = 40_000;

/// What the lead is told of `goals` (open ones it has not heard of, oldest
/// first): each with its brief, then what to do with them. `None` without
/// any.
pub fn goals_text(team: &Team, goals: &[Goal], told: Told) -> Option<String> {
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
        // Where its final review stands, when it is in one.
        let block = match super::delegation::final_line(team, g) {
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
    blocks.push(goals_how(goals, team.template.plans_by_user()));
    Some(blocks.join("\n\n"))
}

/// What the lead does with the goals it is told of (`by_user`: the user
/// approves the team's plans).
fn goals_how(goals: &[Goal], by_user: bool) -> String {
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
    let approve = |id: &str| match by_user {
        true => format!(
            "Its tasks wait until your user approves its plan: ask for that once the packets are \
             written (team_goal {{\"id\": {id}, \"status\": \"active\"}}), and your user \
             approves it or sends it back with a note"
        ),
        false => format!(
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
            match by_user {
                true =>
                    "once its packets are written, ask your user to approve it (team_goal \
                         {\"id\": …, \"status\": \"active\"}), who approves it or sends it \
                         back with a note",
                false =>
                    "once its packets are written, set the goal active (team_goal {\"id\": \
                          …, \"status\": \"active\"})",
            },
            done("…")
        ),
    }
}

/// The team's role definitions, as `--agents` takes them: each role usable
/// as a subagent of any role session.
pub fn agents_json(team: &Team) -> Value {
    let mut out = serde_json::Map::new();
    for role in &team.template.roles {
        let mut def = serde_json::Map::new();
        let description = if role.description.trim().is_empty() {
            role.title.clone()
        } else {
            role.description.clone()
        };
        def.insert("description".into(), json!(description));
        let prompt = if role.charter.trim().is_empty() {
            format!("You are the {} role of this team.", role.title)
        } else {
            role.charter.clone()
        };
        def.insert("prompt".into(), json!(prompt));
        if let Some(m) = &role.model {
            def.insert("model".into(), json!(m));
        }
        if let Some(e) = &role.effort {
            def.insert("effort".into(), json!(e));
        }
        if !role.tools.is_empty() {
            def.insert("tools".into(), json!(role.tools));
        } else if role.read_only {
            def.insert("disallowedTools".into(), json!(READ_ONLY_DISALLOWED));
        }
        out.insert(role.id.clone(), Value::Object(def));
    }
    Value::Object(out)
}

/// Write the agents file of a team (`<app data dir>/teams/<team>/agents.json`,
/// 0600); `None` without a data dir.
fn write_agents_file(state: &AppState, team: &Team) -> Option<PathBuf> {
    let dir = state.teams.data_dir()?.join("teams").join(&team.id);
    let path = dir.join("agents.json");
    match crate::persist::write_json_private(&path, &agents_json(team)) {
        Ok(()) => Some(path),
        Err(e) => {
            tracing::warn!(team = %team.id, error = %e, "could not write the role definitions");
            None
        }
    }
}

/// Who the team's launches run as.
pub(super) fn caller_of(team: &Team) -> Caller {
    Caller {
        may_dangerous: team.starter.may_dangerous,
        desktop: team.starter.desktop,
    }
}

/// A role's model and effort for a task (or none: the lead's own).
pub fn choose(
    state: &AppState,
    team: &Team,
    role: &RoleDef,
    task: Option<&Task>,
) -> router::Decision {
    let class = task
        .and_then(|t| t.class.as_deref())
        .and_then(|c| serde_json::from_value::<TaskClass>(json!(c)).ok())
        .or(role.lead.then_some(TaskClass::Plan));
    let facts = TaskFacts {
        project: team.project_of(&role.id),
        role: Some(role.id.clone()),
        class,
        role_default: role
            .model
            .as_deref()
            .map(|m| ModelChoice::new(m, role.effort.as_deref())),
        user_override: task.and_then(|t| t.model_override.clone()),
        escalation: task.map(|t| escalation_of(state, team, t)).unwrap_or(0),
        priority: task
            .map(|t| t.priority)
            .unwrap_or(if role.lead { 0 } else { 2 }),
        account: Some(team.account_of(&role.id).to_string()),
    };
    let mut d = router::choose(state, &facts);
    // Whatever the policy says, only a valid model and effort reach argv.
    match owned::validate_model(&d.choice.model) {
        Ok(m) => d.choice.model = m,
        Err(_) => {
            d.choice = ModelChoice::new(role.model.as_deref().unwrap_or("sonnet"), None);
            d.reason = format!("{} (the router's model was not usable)", d.reason);
        }
    }
    if d.choice
        .effort
        .as_deref()
        .is_some_and(|e| !EFFORT_LEVELS.contains(&e))
    {
        d.choice.effort = None;
    }
    d
}

/// The escalation a task's next round runs at: its own or the steps its
/// failed gates earned, whichever is higher — one step more for a new
/// session of its role after repeated send-backs ([`Task::wants_fresh`]),
/// so that session runs on a stronger model than the role's conversation
/// would.
fn escalation_of(state: &AppState, team: &Team, task: &Task) -> u8 {
    let mut earned = task.escalations.max(router::escalation_for(
        state,
        &super::delegation::outcome_id(&team.project, task.id),
    ));
    // A goal's final review reads the whole change: one step up from a
    // task's review (docs/TEAMS.md "Finishing a goal").
    if task.review_of_goal.is_some() {
        earned = earned.max(FINAL_REVIEW_STEP);
    }
    match task.wants_fresh() {
        true => earned.saturating_add(1).min(super::outcomes::LEVEL_MAX),
        false => earned,
    }
}

/// The escalation a goal's final review runs at, at least: the policy's
/// next step above a task's review (opus at xhigh by default).
const FINAL_REVIEW_STEP: u8 = 1;

/// A new session of a role took `task` after it was sent back past the
/// role's rounds: the board keeps the escalation it runs at as the task's
/// own, and nothing waits for a new session any more.
pub(crate) async fn fresh_started(state: &AppState, team: &Team, task: &Task, session: &str) {
    let step = escalation_of(state, team, task);
    let changed = state.teams.boards.mutate(&team.project, |b| {
        Ok::<_, super::board::BoardError>(b.took_fresh(task.id, session, Some(step), now_ms()))
    });
    if let Ok(Some(c)) = changed {
        super::delegation::on_change(state, &team.id, c).await;
    }
}

/// What a role session is launched with, whichever computer runs it: the
/// team's computer for its own roles ([`role_options`]), another one for a
/// role whose template names it (`machines::work::roles::host`).
#[derive(Debug, Clone, Default)]
pub struct RoleLaunch {
    /// `-n`: `<project>/<role>`.
    pub name: String,
    /// `--append-system-prompt`.
    pub charter: String,
    pub mode: String,
    pub read_only: bool,
    /// `--add-dir`, absolute.
    pub add_dirs: Vec<String>,
    pub account: String,
    /// It may run without permission prompts (who started the team may).
    pub may_dangerous: bool,
}

/// The [`SpawnOptions`] of a role session from what it is launched with
/// (everything but the account's environment and the fallback model, which
/// the caller adds): its name, charter, `{"crossSessionInbound":"accept"}`
/// and nothing else, the team tools by exact name, the guard's callback.
#[allow(clippy::too_many_arguments)]
pub fn launch_options(
    l: &RoleLaunch,
    choice: &ModelChoice,
    cwd: String,
    resume: Option<(String, bool)>,
    session_id: Option<String>,
    worktree: Option<String>,
    agents_file: Option<PathBuf>,
    prompt: String,
    budget: Option<f64>,
) -> SpawnOptions {
    let (resume, fork) = match resume {
        Some((id, fork)) => (Some(id), fork),
        None => (None, false),
    };
    SpawnOptions {
        cwd,
        prompt,
        model: Some(choice.model.clone()),
        effort: choice.effort.clone(),
        permission_mode: Some(l.mode.clone()),
        resume,
        fork,
        session_id,
        allow_bypass: l.may_dangerous,
        caller_may_dangerous: l.may_dangerous,
        account: Some(l.account.clone()),
        name: Some(l.name.clone()),
        agents_file,
        append_system_prompt: Some(l.charter.clone()),
        settings_json: Some(ROLE_SETTINGS.to_string()),
        add_dirs: l.add_dirs.clone(),
        worktree,
        max_budget_usd: budget,
        disallowed_tools: if l.read_only {
            READ_ONLY_DISALLOWED.iter().map(|s| s.to_string()).collect()
        } else {
            Vec::new()
        },
        // The board without a permission card per call: Mother Claude
        // decides who may do what on each one.
        allowed_tools: super::mcp::allowed_tools(),
        guard_hooks: true,
        // Those tools come with Mother Claude's plugin: a session that
        // comes up without it is stopped.
        team_tools: true,
        quiet: true,
        ..Default::default()
    }
}

/// The [`SpawnOptions`] of a role session (everything but the account's
/// environment, which the caller adds).
#[allow(clippy::too_many_arguments)]
pub fn role_options(
    team: &Team,
    role: &RoleDef,
    choice: &ModelChoice,
    cwd: String,
    resume: Option<(String, bool)>,
    session_id: Option<String>,
    worktree: Option<String>,
    agents_file: Option<PathBuf>,
    prompt: String,
    budget: Option<f64>,
) -> SpawnOptions {
    let folder = team.project_of(&role.id);
    let launch = RoleLaunch {
        name: team.session_name(&role.id),
        charter: charter(team, role),
        mode: role.mode().to_string(),
        read_only: role.read_only,
        // Its own extra folders, then the team's other folders it may use.
        add_dirs: role
            .add_dirs
            .iter()
            .map(|d| {
                std::path::Path::new(&folder)
                    .join(d)
                    .to_string_lossy()
                    .into_owned()
            })
            .chain(team.added_folders(role))
            .collect(),
        account: team.account_of(&role.id).to_string(),
        may_dangerous: team.starter.may_dangerous,
    };
    launch_options(
        &launch,
        choice,
        cwd,
        resume,
        session_id,
        worktree,
        agents_file,
        prompt,
        budget,
    )
}

/// Why a role session could not start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartError {
    /// The team is stopped, the role unknown, a session runs already.
    Refused(String),
    /// Capacity said not now (the role waits; reasons in its runtime).
    Waiting(Vec<String>),
    /// The launch itself failed.
    Failed(String),
}

impl std::fmt::Display for StartError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Refused(m) | Self::Failed(m) => f.write_str(m),
            Self::Waiting(r) => write!(f, "waiting for capacity: {}", r.join("; ")),
        }
    }
}

/// The role sessions that run on this computer now, across every team (what
/// `capacity::admit` weighs): its teams' roles here, and the roles it runs
/// for other computers' teams. A role of a team here that runs on another
/// computer counts there, never here.
pub async fn running_workers(state: &AppState) -> Vec<RunningWorker> {
    let mut out = Vec::new();
    for team in state.teams.all() {
        for role in &team.template.roles {
            let slot = team.slot(&role.id);
            let Some(sid) = slot.session_id.clone() else {
                continue;
            };
            if slot.remote.is_some() || !liveness(state, &slot).await.0 {
                continue;
            }
            let model = state
                .control
                .state(&sid)
                .and_then(|l| l.model)
                .or_else(|| slot.model.as_ref().map(|m| m.model.clone()))
                .or_else(|| role.model.clone())
                .unwrap_or_default();
            out.push(RunningWorker {
                session_id: sid,
                project: team.project_of(&role.id),
                role: role.id.clone(),
                model,
                lead: role.lead,
                for_machine: None,
            });
        }
    }
    out.extend(crate::machines::work::roles::running(state));
    out
}

/// What `capacity::admit` is asked before a role's session starts on this
/// computer, for `task` when it starts for one.
pub(super) fn request(
    team: &Team,
    role: &RoleDef,
    decision: &router::Decision,
    task: Option<&Task>,
) -> StartRequest {
    StartRequest {
        project: team.project_of(&role.id),
        role: role.id.clone(),
        model: decision.choice.model.clone(),
        priority: task
            .map(|t| t.priority)
            .unwrap_or(if role.lead { 0 } else { 2 }),
        account: Some(team.account_of(&role.id).to_string()),
        lead: role.lead,
    }
}

/// Start (or resume) a role's session now, for `task` when given: admitted
/// by `capacity::admit` against `running`, else the role waits.
pub async fn start_role(
    state: &AppState,
    team_id: &str,
    role_id: &str,
    task_id: Option<u64>,
    running: &[RunningWorker],
) -> Result<String, StartError> {
    let team = state
        .teams
        .get(team_id)
        .ok_or_else(|| StartError::Refused("No such team.".into()))?;
    if team.stopped {
        return Err(StartError::Refused("The team is stopped.".into()));
    }
    let role = team
        .role(role_id)
        .cloned()
        .ok_or_else(|| StartError::Refused(format!("No role {role_id:?} in this team.")))?;
    if let Some(why) = team.no_folder(&role) {
        return Err(StartError::Refused(why));
    }
    let slot = team.slot(role_id);
    if liveness(state, &slot).await.0 {
        return Err(StartError::Refused(format!(
            "The {} role's session runs already.",
            role.title
        )));
    }
    let rt = state.teams.runtime(team_id, role_id);
    if rt.starting {
        return Err(StartError::Refused(format!(
            "The {} role is starting.",
            role.title
        )));
    }
    let task = task_id.and_then(|id| {
        state
            .teams
            .boards
            .read(&team.project, |b| b.get(id).cloned())
    });
    let decision = choose(state, &team, &role, task.as_ref());
    if team.runs_elsewhere(&role) {
        // That computer admits it itself (with every role session it runs).
        return start_remote(state, team, role, slot, task, decision).await;
    }
    let req = request(&team, &role, &decision, task.as_ref());
    let now = now_ms();
    // Without Mother Claude's tools it could not reach the board: it waits
    // for them as for room.
    let wait = if !state.mcp.enabled() {
        Some(vec![TOOLS_OFF.to_string()])
    } else if let Admission::Wait { reasons } = capacity::admit(state, &req, running) {
        Some(reasons)
    } else {
        None
    };
    if let Some(reasons) = wait {
        state.teams.with_runtime(team_id, role_id, |r| {
            let since = r.waiting.as_ref().map(|w| w.since).unwrap_or(now);
            let pushed = r.waiting.as_ref().is_some_and(|w| w.pushed);
            r.waiting = Some(Waiting {
                reasons: reasons.clone(),
                since,
                pushed,
            });
        });
        return Err(StartError::Waiting(reasons));
    }
    // Claimed under the lock: two callers never both launch it, and none
    // launches it as it was before an edit.
    claim(state, &team, &role)?;
    state
        .teams
        .with_runtime(team_id, role_id, |r| r.waiting = None);
    let st = state.clone();
    let (team_id, role_id) = (team_id.to_string(), role_id.to_string());
    to_the_end(async move {
        let out = launch(&st, &team, &role, &slot, task.as_ref(), &decision, false).await;
        let repeated = st.teams.with_runtime(&team_id, &role_id, |r| {
            r.starting = false;
            r.idle_since = None;
            match &out {
                Ok(_) => {
                    r.last_error = None;
                    r.retry_after = None;
                    r.pending_notices.clear();
                    false
                }
                Err(e) => {
                    let text = e.to_string();
                    let repeated = r.last_error.as_deref() == Some(text.as_str());
                    r.last_error = Some(text);
                    r.retry_after = Some(now_ms() + RETRY_AFTER_MS);
                    repeated
                }
            }
        });
        if let Err(e) = &out {
            ws::publish_notice(
                &st,
                NoticeLevel::Error,
                format!(
                    "The {} role of {} could not start: {e}",
                    role.title, team.label
                ),
                None,
            );
            // The phone hears of it once, not at each try.
            if !repeated {
                super::delegation::push_failed(&st, &team, &role.id, &e.to_string());
            }
        }
        super::delegation::publish_team(&st, &team_id).await;
        out
    })
    .await
    .unwrap_or_else(|| Err(StartError::Failed("Mother Claude is shutting down.".into())))
}

/// Start (or resume) a role that runs on another computer — its template
/// names one, or its own folder is on one — there
/// (`machines::work::roles::lead::start`): that computer's own admission
/// decides, and a role it makes wait waits here with its reasons ("on
/// DESKTOP-PC: …"); a refusal (offline, no Run permission, …) is the
/// role's last error, tried again a minute later.
async fn start_remote(
    state: &AppState,
    team: Team,
    role: RoleDef,
    slot: RoleSlot,
    task: Option<Task>,
    decision: router::Decision,
) -> Result<String, StartError> {
    let (team_id, role_id) = (team.id.clone(), role.id.clone());
    claim(state, &team, &role)?;
    let st = state.clone();
    to_the_end(async move {
        let out = crate::machines::work::roles::lead::start(
            &st,
            &team,
            &role,
            &slot,
            task.as_ref(),
            &decision,
        )
        .await;
        let now = now_ms();
        let repeated = st.teams.with_runtime(&team_id, &role_id, |r| {
            r.starting = false;
            r.idle_since = None;
            match &out {
                Ok(_) => {
                    r.last_error = None;
                    r.retry_after = None;
                    r.waiting = None;
                    r.pending_notices.clear();
                    false
                }
                Err(StartError::Waiting(reasons)) => {
                    let since = r.waiting.as_ref().map(|w| w.since).unwrap_or(now);
                    let pushed = r.waiting.as_ref().is_some_and(|w| w.pushed);
                    r.waiting = Some(Waiting {
                        reasons: reasons.clone(),
                        since,
                        pushed,
                    });
                    false
                }
                Err(e) => {
                    let text = e.to_string();
                    let repeated = r.last_error.as_deref() == Some(text.as_str());
                    r.waiting = None;
                    r.last_error = Some(text);
                    r.retry_after = Some(now + RETRY_AFTER_MS);
                    repeated
                }
            }
        });
        if let Err(e @ (StartError::Failed(_) | StartError::Refused(_))) = &out {
            if !repeated {
                ws::publish_notice(
                    &st,
                    NoticeLevel::Error,
                    format!(
                        "The {} role of {} could not start on another computer: {e}",
                        role.title, team.label
                    ),
                    None,
                );
                super::delegation::push_failed(&st, &team, &role.id, &e.to_string());
            }
        }
        super::delegation::publish_team(&st, &team_id).await;
        out
    })
    .await
    .unwrap_or_else(|| Err(StartError::Failed("Mother Claude is shutting down.".into())))
}

/// Claim a role's start for `team` as the caller read it
/// ([`super::teams::Teams::claim_start`]): refused while it starts already,
/// or when its roles or settings changed since (the next pass starts it as
/// it is now).
fn claim(state: &AppState, team: &Team, role: &RoleDef) -> Result<(), StartError> {
    use super::teams::StartClaim;
    match state.teams.claim_start(team, &role.id) {
        StartClaim::Claimed => Ok(()),
        StartClaim::Starting => Err(StartError::Refused(format!(
            "The {} role is starting.",
            role.title
        ))),
        StartClaim::Changed => Err(StartError::Refused(format!(
            "The team changed while the {} role was about to start: it starts as it is now.",
            role.title
        ))),
    }
}

/// Run `work` to its end even when its caller goes away. An HTTP client
/// that disconnects, or an MCP call cancelled at its ceiling, drops the
/// handler's future; a launch or a stop cut short there would leave a role
/// "starting" for good, a session nobody bound, or a stopped team's
/// sessions running. `None` only when the runtime shuts down under it.
pub async fn to_the_end<T: Send + 'static>(
    work: impl std::future::Future<Output = T> + Send + 'static,
) -> Option<T> {
    tokio::spawn(work).await.ok()
}

/// Launch a role session: the account's environment, the trust and mode
/// rules every owned launch follows, the task claimed for it first. `slot`
/// says which conversation it resumes: the role's last one, when it is
/// found — or, `taken`, the one of a session that takes the role now
/// (`take::owned`). That one is always resumed, in place: the take saw it
/// on disk before it stopped the session (the index may not know a young
/// conversation yet), stopped its process itself, and a new conversation —
/// or a fork — would not be that session. And it holds the role only once
/// Claude Code took its first message ([`owned::took_first_message`]):
/// until then the launch has failed, with the role bound to it — the
/// caller puts the slot back.
pub(super) async fn launch(
    state: &AppState,
    team: &Team,
    role: &RoleDef,
    slot: &RoleSlot,
    task: Option<&Task>,
    decision: &router::Decision,
    taken: bool,
) -> Result<String, StartError> {
    let fail = |e: crate::server::error::ApiError| StartError::Failed(e.message);
    // Its own account's, else the team's.
    let account = team.account_of(&role.id).to_string();
    let account_env = state
        .accounts
        .env(&account)
        .map_err(|e| StartError::Failed(e.to_string()))?;
    let home = state
        .accounts
        .home(&account)
        .unwrap_or_else(|| state.home.clone());
    let caller = caller_of(team);
    owned::launch_mode(Some(role.mode()), caller).map_err(fail)?;
    // Resume its last session when that is an owned one with a transcript,
    // under the same account: in place, or as a fork when another process
    // holds it. Under another account it starts a new conversation.
    let previous = slot
        .session_id
        .clone()
        .filter(|_| !slot.foreign)
        .filter(|id| owned::is_uuid(id));
    let same_account = slot.account.as_deref().unwrap_or(&team.account) == account;
    // Sent back past its role's rounds: a new session of the role takes it
    // (docs/TEAMS.md "Review stages"), in the same folder or worktree.
    let fresh = !taken && task.is_some_and(Task::wants_fresh);
    let resumable = match &previous {
        Some(_) if taken => true,
        Some(_) if fresh => false,
        Some(id) => same_account && state.transcript_path(id).await.is_some_and(|p| p.is_file()),
        None => false,
    };
    if taken && !resumable {
        return Err(StartError::Refused(
            "The session that takes the role is not one Mother Claude can resume.".into(),
        ));
    }
    // The folder it works in: its own, on this computer.
    let folder = match team.folder_of(role) {
        Some(f) if f.machine.is_none() => f.path,
        Some(_) => {
            return Err(StartError::Refused(format!(
                "The {} role's folder is on another computer.",
                role.title
            )))
        }
        None => {
            return Err(StartError::Refused(format!(
                "The {} role has no folder in this team ({}).",
                role.title,
                role.folder_slot().unwrap_or_default()
            )))
        }
    };
    let worktree_dir = super::teams::worktree_dir(&folder, &role.id);
    let worktree_exists = role.worktree && std::path::Path::new(&worktree_dir).is_dir();
    let (cwd, resume, session_id, worktree) = if resumable {
        let id = previous.clone().unwrap_or_default();
        let fork = !taken && owned::live_elsewhere(state, &id).await;
        let cwd = if worktree_exists {
            worktree_dir.clone()
        } else {
            folder.clone()
        };
        let new_id = fork.then(|| uuid::Uuid::new_v4().to_string());
        (cwd, Some((id, fork)), new_id, None)
    } else if worktree_exists {
        // Claude Code made it before: run in it.
        (
            worktree_dir.clone(),
            None,
            Some(uuid::Uuid::new_v4().to_string()),
            None,
        )
    } else {
        (
            folder.clone(),
            None,
            Some(uuid::Uuid::new_v4().to_string()),
            role.worktree.then(|| role.id.clone()),
        )
    };
    let cwd = owned::launch_cwd(&home, &cwd, caller).map_err(fail)?;
    // The id it will run under: a fresh or forked one is ours up front.
    let id = session_id
        .clone()
        .or_else(|| resume.as_ref().map(|(id, _)| id.clone()))
        .unwrap_or_default();
    let now = now_ms();
    // Where its work starts, read before its session can change anything.
    let start = match task {
        Some(t) if t.status == TaskStatus::Todo && !t.is_review() => {
            super::work::start_of(state, team, role).await
        }
        _ => None,
    };
    // The task is its before it starts, so its first task_get sees it.
    let assigned = claim_for(state, team, role, task, &id, decision, start);
    let Opening {
        text: prompt,
        carried,
        goals_told,
    } = opening(state, team, role, &id, task, resume.is_some(), None);
    let budget = session_budget(state, team, role);
    let mut opts = role_options(
        team,
        role,
        &decision.choice,
        cwd,
        resume,
        session_id,
        worktree,
        write_agents_file(state, team),
        prompt,
        budget,
    );
    opts.account_env = account_env;
    opts.fallback_model = fallback_models(state, &decision.choice);
    let started_task = assigned.as_ref().map(|c| c.task.id);
    match state.control.spawn(state, opts).await {
        Ok(new_id) => {
            state.teams.bind(&team.id, &role.id, &new_id, false, now);
            // Started is not running: a Claude Code that ends before it
            // takes this message (a resume it refuses, a crash at startup)
            // read nothing of it. The thread's messages in it wait again
            // (`carried`, dropped here), and nothing below is recorded.
            if taken {
                let took = owned::took_first_message(state, &new_id, owned::FIRST_MESSAGE_WAIT);
                if took.await.is_err() {
                    if assigned.is_some() {
                        give_back(state, team, &id, "its session did not start");
                    }
                    return Err(StartError::Failed(format!(
                        "Claude Code ended before the session started as the {} role.",
                        role.title
                    )));
                }
            }
            // Its first message carried what waited for it in the thread.
            for m in carried.reached() {
                super::delegation::publish_message(state, &team.id, &m);
            }
            if let Some(tid) = started_task {
                task_started(state, team, role, &new_id, tid);
            }
            let worktree_path = role.worktree.then(|| worktree_dir.clone());
            let choice = decision.choice.clone();
            let reason = decision.reason.clone();
            state.teams.update(&team.id, |t| {
                if let Some(s) = t.roles.get_mut(&role.id) {
                    s.model = Some(choice);
                    s.model_reason = Some(reason);
                    s.account = Some(account);
                    s.wanted = false;
                    if worktree_path.is_some() {
                        s.worktree_path = worktree_path;
                    }
                    // A new conversation has today's charter; a resumed one
                    // was just told what changed, or the whole of it.
                    s.charter_rev = Some(super::charter::CHARTER_REV);
                    s.charter_changed = false;
                    // And the lead heard of the goals.
                    if let Some(ids) = &goals_told {
                        s.told_goals(ids, true);
                    }
                }
            });
            if let Some(change) = assigned {
                super::delegation::on_change(state, &team.id, change).await;
            }
            if let Some(t) = task.filter(|_| fresh) {
                fresh_started(state, team, t, &new_id).await;
            }
            ws::publish_notice(
                state,
                NoticeLevel::Info,
                format!(
                    "Started the {} role of {} ({}{})",
                    role.title,
                    team.label,
                    decision.choice.model,
                    decision
                        .choice
                        .effort
                        .as_deref()
                        .map(|e| format!(" @ {e}"))
                        .unwrap_or_default()
                ),
                Some(&new_id),
            );
            Ok(new_id)
        }
        Err(e) => {
            // Give the task back.
            if assigned.is_some() {
                give_back(state, team, &id, "its session did not start");
            }
            Err(StartError::Failed(owned::spawn_error(e).message))
        }
    }
}

/// The task a role session starts for, claimed for session `id` of `role`
/// before it starts (so its first `task_get` sees it): a todo task assigned
/// to it (`Some`: the change, for the notices), or one its previous session
/// held moved to it (a fork, a new session on another computer) while that
/// one still holds it. `task` is a copy read before the start: what changed
/// since (the task given to another role or session, back on the board or
/// ended) leaves it where it is, and the session starts without it.
/// `start`: where the task's work starts, read before
/// ([`super::work::start_of`]; kept in its first round only).
pub(crate) fn claim_for(
    state: &AppState,
    team: &Team,
    role: &RoleDef,
    task: Option<&Task>,
    id: &str,
    decision: &router::Decision,
    start: Option<(String, bool)>,
) -> Option<super::board::Change> {
    let now = now_ms();
    match task {
        Some(t) if t.status == TaskStatus::Todo => {
            let tid = t.id;
            let me = role.role_ref();
            let choice = decision.choice.clone();
            let reason = decision.reason.clone();
            state
                .teams
                .boards
                .mutate(&team.project, |b| {
                    let mut c = b.assign(tid, id, &me, now)?;
                    b.set_model(tid, choice, &reason, now);
                    if let Some((base, shared)) = start {
                        if let Some(t) = b.start_work(tid, id, Some(base), shared) {
                            c.task = t;
                        }
                    }
                    Ok::<_, super::board::BoardError>(c)
                })
                .ok()
        }
        Some(t) if t.status.held() && t.claimed_by.as_deref() != Some(id) => {
            // Held by its previous session: the new one holds it, unless
            // that one no longer does.
            let tid = t.id;
            let from = t.claimed_by.clone().unwrap_or_default();
            if let Err(e) = state
                .teams
                .boards
                .mutate(&team.project, |b| b.rehold(tid, &from, id, now))
            {
                tracing::info!(
                    task = tid,
                    error = %e,
                    "a role's new session did not take its task over"
                );
            }
            None
        }
        _ => None,
    }
}

/// A role session's first message, and what it carries of the team's
/// thread.
pub(crate) struct Opening<'a> {
    pub text: String,
    /// The messages that waited for the role and are in `text`: they
    /// reached it once its session took the message
    /// ([`super::thread::Claim::reached`]); dropped, they wait again.
    pub carried: super::thread::Claim<'a>,
    /// The lead's: every goal its conversation has heard of once it took
    /// the message (`RoleSlot::goals_told`).
    pub goals_told: Option<Vec<u64>>,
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
        .unwrap_or(super::charter::FIRST_CHARTER_REV);
    let update = resumed
        .then(|| match since {
            super::charter::NO_CHARTER_REV => super::charter::update_for(team, role, since, place),
            _ if slot.charter_changed => Some(super::charter::changed(team, role, place)),
            _ => super::charter::update_for(team, role, since, place),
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
    .filter(|b| !b.is_empty());
    let (messages, carried) = super::delegation::waiting_for_opening(state, team, role);
    let text = update
        .into_iter()
        .chain(body)
        .chain(messages)
        .collect::<Vec<_>>()
        .join("\n\n");
    Opening {
        text,
        carried,
        goals_told,
    }
}

/// What the lead's first message tells of the goals, and every goal its
/// conversation will have heard of once it took it. A resumed conversation
/// heard of the ones its slot names; a new one, or that of a session that
/// takes the role, of none.
fn lead_goals(
    state: &AppState,
    team: &Team,
    role: &RoleDef,
    resumed: bool,
) -> (Option<String>, Vec<u64>) {
    let slot = team.slot(&role.id);
    let taken = slot.charter_rev == Some(super::charter::NO_CHARTER_REV);
    let fresh = !resumed || taken;
    let known = if fresh { Vec::new() } else { slot.goals_told };
    let goals = super::delegation::untold_goals(state, team, &known);
    let told = if !fresh {
        Told::Since
    } else if slot.started_at.is_none() && !taken {
        Told::TeamStart
    } else {
        Told::NewConversation
    };
    let text = goals_text(team, &goals, told);
    let mut all = known;
    all.extend(goals.iter().map(|g| g.id));
    (text, all)
}

fn opening_body(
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
            b.get(t.id)
                .filter(|x| x.status.held() && x.claimed_by.as_deref() == Some(session))
                .map(|x| packet(x, b))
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
    notices
        .into_iter()
        .chain(Some(body).filter(|b| !b.is_empty()))
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// The tasks a session that did not start held go back to the board.
pub(crate) fn give_back(state: &AppState, team: &Team, session: &str, why: &str) {
    let _ = state.teams.boards.mutate(&team.project, |b| {
        Ok::<_, super::board::BoardError>(b.release(session, why, now_ms()))
    });
}

/// A role's last error once Mother Claude stopped its session as it
/// started, for `why` ([`crate::claude::control::StoppedAtStart`]).
pub fn plugin_missing(why: &str) -> String {
    format!(
        "Its session stopped as it started: {why}. Mother Claude tries again in {} min, or when \
         you start the role.",
        PLUGIN_RETRY_MS / 60_000
    )
}

/// How long a stop waits for a role's start, or a session's take of it,
/// to end: the session it stops is then the one that start left.
const STARTING_WAIT: Duration = Duration::from_secs(90);

/// Stop a role's owned session (between turns or not: the user asked). A
/// foreign session is never stopped: it is released from the role instead.
/// A start or a take under way ends first, so the session it brings up is
/// the one stopped, never left running behind the stop. It runs to its end
/// when the caller goes away ([`to_the_end`]).
pub async fn stop_role(state: &AppState, team_id: &str, role_id: &str, why: &str) {
    let st = state.clone();
    let (team_id, role_id, why) = (team_id.to_string(), role_id.to_string(), why.to_string());
    to_the_end(async move {
        let deadline = std::time::Instant::now() + STARTING_WAIT;
        while st.teams.runtime(&team_id, &role_id).starting && std::time::Instant::now() < deadline
        {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        stop_role_now(&st, &team_id, &role_id, &why).await
    })
    .await;
}

async fn stop_role_now(state: &AppState, team_id: &str, role_id: &str, why: &str) {
    let Some(team) = state.teams.get(team_id) else {
        return;
    };
    let slot = team.slot(role_id);
    let Some(sid) = slot.session_id.clone() else {
        return;
    };
    if slot.foreign {
        release_role(state, team_id, role_id).await;
        return;
    }
    if slot.remote.is_some() {
        // It runs on another computer: stopped there.
        crate::machines::work::roles::lead::stop(state, &team, role_id, why).await;
    } else if state.control.controls(&sid) {
        let _ = owned::kill(state, &sid).await;
        crate::pending::withdraw_session(state, &sid, why).await;
    }
    let now = now_ms();
    state.teams.update(team_id, |t| {
        if let Some(s) = t.roles.get_mut(role_id) {
            s.stopped_at = Some(now);
            s.wanted = false;
        }
    });
    state.teams.with_runtime(team_id, role_id, |r| {
        r.idle_since = None;
        r.waiting = None;
    });
    super::delegation::publish_team(state, team_id).await;
}

/// A foreign session gives a role back: its tasks return to the board.
pub async fn release_role(state: &AppState, team_id: &str, role_id: &str) {
    let Some(team) = state.teams.get(team_id) else {
        return;
    };
    let Some(sid) = team.slot(role_id).session_id else {
        return;
    };
    let changes = state
        .teams
        .boards
        .mutate(&team.project, |b| {
            Ok::<_, super::board::BoardError>(b.release(
                &sid,
                "its session left the role",
                now_ms(),
            ))
        })
        .unwrap_or_default();
    state.teams.update(team_id, |t| {
        if let Some(s) = t.roles.get_mut(role_id) {
            if let Some(old) = s.session_id.take() {
                s.previous.push(old);
            }
            s.foreign = false;
            s.stopped_at = Some(now_ms());
        }
    });
    for c in changes {
        super::delegation::on_change(state, team_id, c).await;
    }
    super::delegation::publish_team(state, team_id).await;
}

/// Hand a role's next task to its idle session: claimed for it, the packet
/// sent as a message.
/// The `--max-budget-usd` of a role session, when its account pays per token
/// (the scheduler decides, with your billing overrides): the role's own
/// budget in its template, else the scheduler's cap for role sessions ($5
/// unless you changed or switched it off on the Capacity page).
pub fn session_budget(state: &AppState, team: &Team, role: &RoleDef) -> Option<f64> {
    let project = team.project_of(&role.id);
    if !super::budget::pays_per_token(state, Some(team.account_of(&role.id)), &project) {
        return None;
    }
    role.budget_usd
        .or_else(|| super::budget::session_cap_usd(state, &project, &role.id))
}

/// The routing policy's fallbacks for `choice`, without the chosen model
/// itself: Claude Code refuses to start when a fallback is its main model.
pub fn fallback_models(state: &AppState, choice: &ModelChoice) -> Option<String> {
    let list = router::fallback_for(state, choice)?;
    let kept: Vec<&str> = list
        .split(',')
        .map(str::trim)
        .filter(|m| !m.is_empty() && !m.eq_ignore_ascii_case(choice.model.trim()))
        .collect();
    (!kept.is_empty()).then(|| kept.join(","))
}

/// A task was handed to a role session: the scheduler then watches its
/// budget while it runs (`metrics::task_started`, the outcome's task id).
fn task_started(state: &AppState, team: &Team, role: &RoleDef, session: &str, task: u64) {
    super::metrics::task_started(
        state,
        &super::delegation::outcome_id(&team.project, task),
        &team.project_of(&role.id),
        Some(&role.id),
        session,
    );
}

async fn dispatch(state: &AppState, team: &Team, role: &RoleDef, session: &str, task: &Task) {
    let decision = choose(state, team, role, Some(task));
    let now = now_ms();
    let sid = session.to_string();
    let tid = task.id;
    let me = role.role_ref();
    let choice = decision.choice.clone();
    let reason = decision.reason.clone();
    // Where its work starts, read before the packet reaches the session (a
    // review makes none).
    let start = match task.is_review() {
        false => super::work::start_of(state, team, role).await,
        true => None,
    };
    let Ok((change, text)) = state.teams.boards.mutate(&team.project, |b| {
        let mut c = b.assign(tid, &sid, &me, now)?;
        b.set_model(tid, choice, &reason, now);
        if let Some((base, shared)) = start {
            if let Some(t) = b.start_work(tid, &sid, Some(base), shared) {
                c.task = t;
            }
        }
        // Sent back past its rounds to a role whose session Mother Claude
        // does not start (the loop stops any other first): it goes on.
        if let Some(f) = b.took_fresh(tid, &sid, None, now) {
            c.task = f.task;
        }
        let text = packet(&c.task, b);
        Ok::<_, super::board::BoardError>((c, text))
    }) else {
        return;
    };
    super::delegation::on_change(state, &team.id, change).await;
    if super::delegation::deliver(state, team, &role.id, &text).await {
        task_started(state, team, role, session, tid);
    } else {
        // Nobody took it: back on the board.
        let _ = state.teams.boards.mutate(&team.project, |b| {
            Ok::<_, super::board::BoardError>(b.release(
                &sid,
                "its session could not take it",
                now_ms(),
            ))
        });
    }
}

/// How long a review waits for the work of a role on another computer that
/// is still on its way here before it opens on what is here.
const LANDING_GRACE_MS: i64 = 10 * 60_000;

/// What `role` takes next in a pass of the loop, of `tasks`: a task to do
/// for it or its kind that it may take, that waits for nothing and that no
/// other role took in this pass, the most urgent first. While a task of its
/// own is in review (`in_review`) it takes only reviews, while the gate
/// runs in its worktree (`gating`) nothing. On a computer whose team tools
/// do not review yet (`no_reviews`) a review comes after every other task,
/// and never to its running session (`alive`): its start waits instead,
/// for that computer's update.
fn next_task<'a>(
    tasks: &'a [Task],
    role: &RoleDef,
    in_review: bool,
    gating: bool,
    no_reviews: bool,
    alive: bool,
    handed: &HashSet<u64>,
) -> Option<&'a Task> {
    let me = role.role_ref();
    tasks
        .iter()
        .filter(|t| {
            t.status == TaskStatus::Todo
                && t.is_for(&me)
                && board::may_take(tasks, t, &role.id)
                && (!in_review || t.is_review())
                && !gating
                && !t.waits()
                && !handed.contains(&t.id)
                && !(no_reviews && alive && t.is_review())
        })
        .min_by_key(|t| (no_reviews && t.is_review(), t.priority, t.id))
}

/// Whether `task` waits for a review task to be opened: in review at a
/// stage a role or a kind gives, none open for it, and its work here to
/// read (or waited for long enough).
fn review_due(task: &Task, now: i64) -> bool {
    let at_stage = task.stage().is_some_and(|s| {
        matches!(s.reviewer, Reviewer::Role | Reviewer::Kind) && s.child.is_none()
    });
    let on_its_way = task
        .remote
        .as_ref()
        .is_some_and(|r| r.pending && !r.in_place && now - r.at < LANDING_GRACE_MS);
    at_stage && !on_its_way && !task.gate_pending()
}

/// The idle-stop rule (docs/TEAMS.md "How a team runs", 5): a session that
/// sat idle with nothing to do since `since` (epoch ms) is stopped once
/// `minutes` went by (0: never). The loop applies it to role sessions; the
/// sessions of tasks another computer handed this one follow it too
/// (`machines::work::tasks::stop_idle`).
pub fn idle_stop_due(since: i64, now: i64, minutes: u32) -> bool {
    minutes > 0 && now - since >= i64::from(minutes) * 60_000
}

/// One pass of the loop over every team, then the sessions this computer
/// runs for others: tasks they handed it, and team roles whose lead went
/// quiet (the same idle-stop rule).
pub async fn tick(state: &AppState) {
    let now = now_ms();
    // What the roles on other computers are doing (in the background: the
    // loop reads what was last heard).
    crate::machines::work::roles::lead::refresh_all(state);
    // The routines due now file their tasks, which this pass hands out.
    super::routines::tick(state, now).await;
    let mut running = running_workers(state).await;
    for team in state.teams.all() {
        brief_to_goal(state, &team).await;
        // Every task's wait as the board says now (a change elsewhere, or a
        // board an older version wrote).
        let settled = state.teams.boards.settle(&team.project);
        super::delegation::on_changes(state, &team.id, settled).await;
        if team.stopped {
            continue;
        }
        tick_team(state, &team, now, &mut running).await;
    }
    crate::machines::work::tasks::stop_idle(state, now).await;
    crate::machines::work::roles::host::stop_unattended(state, now).await;
    // The gate Mother Claude runs: the next one starts, a cut one waits
    // again (docs/TEAMS.md "The gate").
    super::gate::pump(state).await;
    // The teams whose board changed: their view, once for every change.
    for id in state.teams.views_to_send() {
        super::delegation::publish_team(state, &id).await;
    }
}

/// The brief of a team started before goals becomes a goal of its board,
/// active (its work began without one), once: the lead hears of it as of
/// any goal, and no longer with every start.
async fn brief_to_goal(state: &AppState, team: &Team) {
    if team.brief_goal.is_some() {
        return;
    }
    let Some(brief) = team
        .brief
        .as_deref()
        .map(str::trim)
        .filter(|b| !b.is_empty())
    else {
        return;
    };
    let draft = super::board::GoalDraft {
        title: super::board::title_of(brief),
        brief: brief.to_string(),
        plan_ref: None,
        status: Some(GoalStatus::Active),
    };
    let made = state.teams.boards.mutate(&team.project, |b| {
        b.create_goal(
            draft,
            &super::board::Actor::System,
            &super::board::GoalRule::default(),
            now_ms(),
        )
    });
    let change = match made {
        Ok(c) => c,
        Err(e) => {
            tracing::warn!(team = %team.id, "the team's brief did not become a goal: {e}");
            return;
        }
    };
    let id = change.goal.id;
    state.teams.update(&team.id, |t| t.brief_goal = Some(id));
    super::delegation::on_goal_change(state, &team.id, change).await;
}

/// What a role would start for, and how urgent it is.
struct Want {
    role: String,
    task: Option<u64>,
    priority: u8,
    lead: bool,
}

async fn tick_team(state: &AppState, team: &Team, now: i64, running: &mut Vec<RunningWorker>) {
    // Paused (docs/TEAMS.md "Pausing a team"): nothing of it starts, is
    // handed out, stops as idle or is written to; what the board itself
    // does (a review, a final review opened) goes on.
    let paused = team.paused.as_ref();
    // What waits in the thread for a session that takes messages now.
    if paused.is_none() {
        super::delegation::flush_waiting(state, team).await;
    }
    let mut tasks: Vec<Task> = state.teams.boards.read(&team.project, |b| b.tasks.clone());
    // A task in review at a stage a role or a kind gives gets its review
    // task here, so one lost to a restart or a cancel comes back.
    let due: Vec<u64> = tasks
        .iter()
        .filter(|t| review_due(t, now))
        .map(|t| t.id)
        .collect();
    if !due.is_empty() {
        let rule = team.review_rule();
        let opened = state
            .teams
            .boards
            .mutate(&team.project, |b| {
                Ok::<_, board::BoardError>(
                    due.iter()
                        .flat_map(|id| b.open_review(*id, &rule, now))
                        .collect::<Vec<_>>(),
                )
            })
            .unwrap_or_default();
        if !opened.is_empty() {
            super::delegation::on_changes(state, &team.id, opened).await;
            tasks = state.teams.boards.read(&team.project, |b| b.tasks.clone());
        }
    }
    // A goal whose work has ended gets its final review here — a round, or
    // its stage's review task again — so one lost to a restart comes back
    // (docs/TEAMS.md "Finishing a goal").
    let rule = team.review_rule();
    let goals = state
        .teams
        .boards
        .read(&team.project, |b| b.final_reviews_due(&rule));
    if !goals.is_empty() {
        for g in goals {
            // The change it reads ends where the team's branch is now.
            let head = super::delegation::branch_tip(state, team).await;
            let opened = state.teams.boards.mutate(&team.project, |b| {
                Ok::<_, board::BoardError>(b.open_final_review(g, &rule, head, now_ms()))
            });
            if let Ok(Some(change)) = opened {
                super::delegation::on_goal_change(state, &team.id, change).await;
            }
        }
        tasks = state.teams.boards.read(&team.project, |b| b.tasks.clone());
    }
    let open = tasks.iter().any(|t| !t.status.ended());
    let mut wants: Vec<Want> = Vec::new();
    let mut changed = false;
    let mut live = Vec::new();
    for role in &team.template.roles {
        live.push((role, liveness(state, &team.slot(&role.id)).await));
    }
    let workers_up = live.iter().filter(|(r, (up, _))| !r.lead && *up).count();
    // A role on a computer whose team tools do not review yet: its session
    // there is handed no review, and it takes one only while stopped — its
    // start then waits, with that computer's update as the reason
    // (`roles::lead::start`).
    let reviews_open = tasks
        .iter()
        .any(|t| t.is_review() && t.status == TaskStatus::Todo);
    let no_review: HashSet<String> = if reviews_open {
        team.template
            .roles
            .iter()
            .filter(|r| !r.lead && team.runs_elsewhere(r))
            .filter(|r| {
                crate::machines::work::roles::lead::review_waits(state, team, r, &team.slot(&r.id))
                    .is_some()
            })
            .map(|r| r.id.clone())
            .collect()
    } else {
        HashSet::new()
    };
    // A session that runs with nothing to do first: of the roles of one
    // kind, the one that sits idle takes a task before a stopped one starts
    // for it, and one that cannot review comes after the others.
    live.sort_by_key(|(r, (up, busy))| (!(*up && !*busy), no_review.contains(&r.id)));
    // The tasks handed out (or wanted for a start) in this pass: a task for
    // a kind goes to one role of it.
    let mut handed: HashSet<u64> = HashSet::new();
    for (role, (alive, busy)) in live {
        if team.folder_of(role).is_none() {
            // Its folder was left out: it never starts.
            continue;
        }
        let slot = team.slot(&role.id);
        let rt = state.teams.runtime(&team.id, &role.id);
        let sid = slot.session_id.clone();
        // Goals the lead's conversation has not heard of.
        let untold =
            role.lead && !super::delegation::untold_goals(state, team, &slot.goals_told).is_empty();
        let held = sid.as_deref().and_then(|s| {
            tasks
                .iter()
                .filter(|t| t.status.held() && t.claimed_by.as_deref() == Some(s))
                .min_by_key(|t| (t.priority, t.id))
                .cloned()
        });
        // While its task is in review it takes only reviews: its next
        // commits would blur that task's diff. While Mother Claude's gate
        // runs in its worktree it takes nothing, and is not stopped as
        // idle: the gate's failure comes back to it.
        let in_review = tasks
            .iter()
            .any(|t| t.stage().is_some() && t.role.as_deref() == Some(role.id.as_str()));
        let gating = tasks
            .iter()
            .any(|t| t.gate_pending() && t.role.as_deref() == Some(role.id.as_str()));
        let next = next_task(
            &tasks,
            role,
            in_review,
            gating,
            no_review.contains(&role.id),
            alive,
            &handed,
        )
        .cloned();
        if !alive {
            if sid.is_some() && slot.stopped_at.is_none() && !rt.starting {
                // Its session ended (by itself, or a crash): stopped.
                state.teams.update(&team.id, |t| {
                    if let Some(s) = t.roles.get_mut(&role.id) {
                        s.stopped_at = Some(now);
                    }
                });
                changed = true;
                // Mother Claude stopped it as it started, as its team tools
                // did not load: started again only after a while, or by
                // someone.
                if let Some(stop) = sid
                    .as_deref()
                    .and_then(|s| state.control.stopped_at_start(s))
                {
                    let why = plugin_missing(&stop.why);
                    state.teams.with_runtime(&team.id, &role.id, |r| {
                        r.last_error = Some(why.clone());
                        r.retry_after = Some(stop.at + PLUGIN_RETRY_MS);
                    });
                    super::delegation::push_failed(state, team, &role.id, &why);
                    // Nobody works on what it held meanwhile.
                    let held_by = sid.as_deref().unwrap_or_default();
                    let released = state
                        .teams
                        .boards
                        .mutate(&team.project, |b| {
                            Ok::<_, board::BoardError>(b.release(
                                held_by,
                                "its session stopped as it started, without Mother Claude's \
                                 plugin",
                                now,
                            ))
                        })
                        .unwrap_or_default();
                    super::delegation::on_changes(state, &team.id, released).await;
                    continue;
                }
            }
            if paused.is_some() {
                // Nothing starts: nothing waits for room either.
                if rt.waiting.is_some() {
                    state
                        .teams
                        .with_runtime(&team.id, &role.id, |r| r.waiting = None);
                    changed = true;
                }
                continue;
            }
            if rt.starting || rt.retry_after.is_some_and(|r| r > now) {
                continue;
            }
            if slot.foreign && sid.is_some() {
                // A foreign session's role: Mother Claude never starts it.
                // Once it has ended, work for the role starts an owned one.
                if state
                    .find_session(sid.as_deref().unwrap_or_default())
                    .await
                    .is_some_and(|s| s.live)
                {
                    continue;
                }
            }
            // A message that waits for it and starts its session.
            let woken = super::delegation::wanted_for_messages(state, team, role);
            if role.lead {
                let wanted = slot.session_id.is_none() && role.autostart
                    || !rt.pending_notices.is_empty()
                    || slot.wanted
                    || woken
                    || untold
                    || (slot.session_id.is_none() && open);
                if wanted {
                    wants.push(Want {
                        role: role.id.clone(),
                        task: None,
                        priority: 0,
                        lead: true,
                    });
                }
            } else if let Some(t) = held.as_ref().or(next.as_ref()) {
                handed.insert(t.id);
                wants.push(Want {
                    role: role.id.clone(),
                    task: Some(t.id),
                    priority: t.priority,
                    lead: false,
                });
            } else if slot.wanted || woken || (slot.session_id.is_none() && role.autostart) {
                wants.push(Want {
                    role: role.id.clone(),
                    task: None,
                    priority: 3,
                    lead: false,
                });
            } else if rt.waiting.is_some() {
                state
                    .teams
                    .with_runtime(&team.id, &role.id, |r| r.waiting = None);
                changed = true;
            }
            continue;
        }
        // Up, and being given to a session that runs already (`take`):
        // left alone until that is over, as the role may be as it was again.
        if rt.starting {
            continue;
        }
        if let Some(p) = paused {
            // Held as its team is: handed nothing, never stopped as idle. A
            // session that came up after the pause (a start under way then)
            // is held too.
            if rt.idle_since.is_some() {
                state
                    .teams
                    .with_runtime(&team.id, &role.id, |r| r.idle_since = None);
            }
            let held = p
                .roles
                .get(&role.id)
                .is_some_and(|r| sid.as_deref() == Some(r.session.as_str()));
            if !held && super::pause::hold(state, &team.id, &role.id).await {
                changed = true;
            }
            continue;
        }
        if untold {
            // Queued behind a turn that runs, as a notice is.
            super::delegation::tell_goals(state, &team.id, Told::Since).await;
        }
        // Up: hand it the next task when it sits idle with nothing.
        if busy {
            if rt.idle_since.is_some() {
                state
                    .teams
                    .with_runtime(&team.id, &role.id, |r| r.idle_since = None);
            }
            continue;
        }
        if !role.lead && held.is_none() {
            if let (Some(t), Some(s)) = (next.as_ref(), sid.as_deref()) {
                handed.insert(t.id);
                if t.wants_fresh() && !slot.foreign {
                    // Sent back past its role's rounds: a new session takes
                    // it, so this one stops (the next pass starts that one,
                    // once it is down).
                    if slot.stopped_at.is_none() {
                        stop_role(
                            state,
                            &team.id,
                            &role.id,
                            "a new session of the role takes its task",
                        )
                        .await;
                        ws::publish_notice(
                            state,
                            NoticeLevel::Info,
                            format!(
                                "Task {} of {} was sent back {}: a new session of the {} role \
                                 takes it, on a stronger model",
                                t.id,
                                team.label,
                                board::times(t.review.as_ref().map_or(0, |r| r.round)),
                                role.title
                            ),
                            Some(s),
                        );
                        running.retain(|w| w.session_id != s);
                    }
                } else {
                    dispatch(state, team, role, s, t).await;
                }
                changed = true;
                continue;
            }
        }
        // Idle with nothing to do: stopped after the template's minutes.
        let nothing = if role.lead {
            !open && workers_up == 0
        } else {
            held.is_none() && next.is_none() && !gating
        };
        if !nothing || slot.wanted || slot.foreign {
            if rt.idle_since.is_some() {
                state
                    .teams
                    .with_runtime(&team.id, &role.id, |r| r.idle_since = None);
            }
            continue;
        }
        let since = match rt.idle_since {
            Some(s) => s,
            None => {
                state
                    .teams
                    .with_runtime(&team.id, &role.id, |r| r.idle_since = Some(now));
                now
            }
        };
        let minutes = team.template.idle_stop_minutes();
        if idle_stop_due(since, now, minutes) {
            stop_role(
                state,
                &team.id,
                &role.id,
                "the role was idle with nothing to do",
            )
            .await;
            ws::publish_notice(
                state,
                NoticeLevel::Info,
                format!(
                    "Stopped the {} role of {}: idle for {minutes} min with nothing to do",
                    role.title, team.label
                ),
                sid.as_deref(),
            );
            running.retain(|w| Some(w.session_id.as_str()) != sid.as_deref());
            changed = true;
        }
    }
    // The lead first, then by priority.
    wants.sort_by_key(|w| (!w.lead, w.priority));
    for w in wants {
        match start_role(state, &team.id, &w.role, w.task, running).await {
            Ok(sid) => {
                let role = team.role(&w.role);
                // A role that runs on another computer counts there.
                if role.is_some_and(|r| !team.runs_elsewhere(r)) {
                    running.push(RunningWorker {
                        session_id: sid,
                        project: team.project_of(&w.role),
                        role: w.role.clone(),
                        model: role.and_then(|r| r.model.clone()).unwrap_or_default(),
                        lead: w.lead,
                        for_machine: None,
                    });
                }
            }
            Err(StartError::Waiting(_)) => {
                let rt = state.teams.runtime(&team.id, &w.role);
                if let Some(wait) = rt
                    .waiting
                    .filter(|x| !x.pushed && now - x.since >= WAIT_PUSH_AFTER_MS)
                {
                    state.teams.with_runtime(&team.id, &w.role, |r| {
                        if let Some(x) = r.waiting.as_mut() {
                            x.pushed = true;
                        }
                    });
                    super::delegation::push_waiting(state, team, &w.role, &wait.reasons);
                }
                changed = true;
            }
            Err(e) => {
                tracing::debug!(team = %team.id, role = %w.role, error = %e, "role not started");
            }
        }
    }
    if changed {
        super::delegation::publish_team(state, &team.id).await;
    }
}

/// Run the loop: every [`TICK`] and whenever something nudges it. Called
/// once from `server::serve`; later calls do nothing.
pub fn start(state: &AppState) {
    use std::sync::atomic::Ordering;
    if state.teams.started.swap(true, Ordering::SeqCst) {
        return;
    }
    if tokio::runtime::Handle::try_current().is_err() {
        return;
    }
    let weak = std::sync::Arc::downgrade(state);
    let wake = state.teams.wake.clone();
    tokio::spawn(async move {
        loop {
            let Some(state) = weak.upgrade() else {
                break;
            };
            tick(&state).await;
            drop(state);
            let _ = tokio::time::timeout(TICK, wake.notified()).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::orchestration::teams::{label_of, Starter};
    use std::collections::BTreeMap;

    fn team() -> Team {
        let template = super::super::templates::builtins().remove(0);
        Team {
            id: "tm_0123456789ab".into(),
            project: "/w/app".into(),
            label: label_of("/w/app"),
            template_id: template.id.clone(),
            template,
            account: "default".into(),
            overrides: BTreeMap::new(),
            folders: BTreeMap::new(),
            created_at: 1,
            stopped: false,
            starter: Starter {
                desktop: true,
                may_dangerous: false,
                label: "desktop".into(),
            },
            roles: BTreeMap::new(),
            brief: Some("Add a login page.".into()),
            brief_goal: None,
            gate_sha256: None,
            role_requests: Vec::new(),
            paused: None,
            routines: Vec::new(),
            extra: BTreeMap::new(),
        }
    }

    fn task() -> Task {
        Task {
            id: 12,
            title: "Login form".into(),
            goal: "A form that signs the user in".into(),
            acceptance: vec!["Shows errors".into()],
            files: vec!["src/app/login.ts".into()],
            constraints: vec!["No new dependencies".into()],
            priority: 1,
            class: Some("implement".into()),
            ..Default::default()
        }
    }

    fn test_state() -> AppState {
        crate::state::Inner::new(
            crate::claude::ClaudeHome::with_base(std::env::temp_dir().join("mc-launcher-no-home")),
            crate::state::ServerConfig {
                host: "127.0.0.1".into(),
                port: 0,
            },
            crate::server::auth::Auth::ephemeral(),
        )
    }

    #[test]
    fn a_role_that_starts_without_prompts_takes_nothing_from_a_sender_without_the_right() {
        use super::super::delegation::wanted_for_messages;
        use super::super::thread::{Message, USER};
        let st = test_state();
        let mut t = team();
        let at = t
            .template
            .roles
            .iter()
            .position(|r| r.id == "backend")
            .unwrap();
        let asking = t.template.roles[at].clone();
        t.template.roles[at].permission_mode = Some("bypassPermissions".into());
        let unprompted = t.template.roles[at].clone();
        let post = |text: &str, restricted: bool| {
            drop(st.teams.threads.post(
                &t.id,
                Message {
                    at: 1,
                    from: USER.into(),
                    to: "backend".into(),
                    text: text.into(),
                    waiting: vec!["backend".into()],
                    restricted,
                    ..Default::default()
                },
            ));
        };
        let told = |text: &str| {
            format!("[Mother Claude · message] From your user, in the team's thread:\n\n{text}")
        };
        // What a phone without the dangerous right wrote starts no session
        // that would run it unasked…
        post("From a phone.", true);
        assert!(!wanted_for_messages(&st, &t, &unprompted));
        assert!(wanted_for_messages(&st, &t, &asking));
        // …and is not in the first message of one the desktop's word starts.
        post("From the desk.", false);
        assert!(wanted_for_messages(&st, &t, &unprompted));
        let first = opening(&st, &t, &unprompted, "s-be", None, false, None);
        assert_eq!(first.text, told("From the desk."));
        assert_eq!(first.carried.reached().len(), 1);
        let left = st.teams.threads.messages(&t.id);
        assert!(left[0].waits_for("backend") && !left[1].waits_for("backend"));
        // The same role asking for approvals gets it with its next start.
        let first = opening(&st, &t, &asking, "s-be", None, false, None);
        assert_eq!(first.text, told("From a phone."));
        // Not started after all: it waits again.
        drop(first);
        assert_eq!(st.teams.threads.waiting_roles(&t.id), ["backend"]);
    }

    #[test]
    fn a_role_session_starts_with_the_task_it_really_holds() {
        use super::super::board::{Actor, BoardError, TaskDraft, TaskPatch};
        let st = test_state();
        let mut t = team();
        // Its conversation knows today's charter: nothing is said before
        // the task.
        t.roles.insert(
            "frontend".into(),
            RoleSlot {
                charter_rev: Some(super::super::charter::CHARTER_REV),
                ..Default::default()
            },
        );
        let fe = t.role("frontend").cloned().unwrap();
        let roles = t.roster();
        let decision = router::Decision {
            choice: ModelChoice::new("sonnet", None),
            reason: "test".into(),
        };
        let board = |f: &mut dyn FnMut(&mut super::super::board::Board)| {
            st.teams
                .boards
                .mutate(&t.project, |b| {
                    f(b);
                    Ok::<_, BoardError>(())
                })
                .unwrap()
        };
        let task = |id: u64| {
            st.teams
                .boards
                .read(&t.project, |b| b.get(id).cloned())
                .unwrap()
        };
        let write = |title: &str| {
            let mut id = 0;
            board(&mut |b| {
                id = b
                    .create(
                        TaskDraft {
                            title: title.into(),
                            goal: "Do it".into(),
                            role: Some("frontend".into()),
                            ..Default::default()
                        },
                        &Actor::System,
                        &roles,
                        1,
                    )
                    .unwrap()
                    .task
                    .id;
            });
            id
        };
        let first = |session: &str, copy: &Task| {
            opening(&st, &t, &fe, session, Some(copy), true, None).text
        };
        let on_board = |id: u64| {
            st.teams
                .boards
                .read(&t.project, |b| b.get(id).map(|x| packet(x, b)))
                .unwrap()
        };

        // A resumed conversation handed a new task: its packet, which it
        // never worked on.
        let new = write("Login form");
        let copy = task(new);
        assert!(claim_for(&st, &t, &fe, Some(&copy), "s-fe", &decision, None).is_some());
        assert_eq!(first("s-fe", &copy), on_board(new));

        // Its fork goes on with the task its last session held.
        let held = write("Logout");
        board(&mut |b| {
            b.assign(held, "s-fe", &fe.role_ref(), 2).unwrap();
        });
        let copy = task(held);
        assert!(claim_for(&st, &t, &fe, Some(&copy), "s-fork", &decision, None).is_none());
        assert_eq!(task(held).claimed_by.as_deref(), Some("s-fork"));
        assert_eq!(
            first("s-fork", &copy),
            format!(
                "[Mother Claude · resumed] You were working on this.\n\n{}",
                on_board(held)
            )
        );

        // Read before the lead gave it to another role, whose session took
        // it: it stays there, and the session starts without it.
        let moved = write("Sign-up");
        board(&mut |b| {
            b.assign(moved, "s-old", &fe.role_ref(), 3).unwrap();
        });
        let copy = task(moved);
        board(&mut |b| {
            b.update(
                moved,
                TaskPatch {
                    role: Some("backend".into()),
                    ..Default::default()
                },
                &Actor::User("desktop".into()),
                &roles,
                4,
            )
            .unwrap();
            let be = t.role("backend").unwrap().role_ref();
            b.assign(moved, "s-be", &be, 5).unwrap();
        });
        assert!(claim_for(&st, &t, &fe, Some(&copy), "s-new", &decision, None).is_none());
        assert_eq!(task(moved).claimed_by.as_deref(), Some("s-be"));
        assert_eq!(first("s-new", &copy), "");

        // Read while it was to do, cancelled before the claim: nothing.
        let gone = write("Reset link");
        let copy = task(gone);
        board(&mut |b| {
            b.update(
                gone,
                TaskPatch {
                    status: Some(TaskStatus::Cancelled),
                    ..Default::default()
                },
                &Actor::User("desktop".into()),
                &roles,
                6,
            )
            .unwrap();
        });
        assert!(claim_for(&st, &t, &fe, Some(&copy), "s-new", &decision, None).is_none());
        assert_eq!(first("s-new", &copy), "");
    }

    #[test]
    fn a_role_sessions_budget_and_fallback_come_from_the_scheduler() {
        use super::super::limits::Billing;
        let st = test_state();
        let t = team();
        let mut frontend = t.role("frontend").unwrap().clone();
        frontend.budget_usd = None;
        // A plan account: no cap.
        let mut limits = st.scheduler.limits();
        limits.billing.insert(t.account.clone(), Billing::Plan);
        st.scheduler.set_limits(limits.clone());
        assert_eq!(session_budget(&st, &t, &frontend), None);
        // Per token: the scheduler's cap for role sessions…
        limits.billing.insert(t.account.clone(), Billing::PerToken);
        st.scheduler.set_limits(limits.clone());
        assert_eq!(
            session_budget(&st, &t, &frontend),
            Some(super::super::limits::DEFAULT_SESSION_USD)
        );
        // …or the role's own, from its template, which wins.
        let mut own = frontend.clone();
        own.budget_usd = Some(2.5);
        assert_eq!(session_budget(&st, &t, &own), Some(2.5));
        // Switched off on the Capacity page: only a template's own budget.
        limits.budgets.session_usd = None;
        st.scheduler.set_limits(limits);
        assert_eq!(session_budget(&st, &t, &frontend), None);
        assert_eq!(session_budget(&st, &t, &own), Some(2.5));
        // The routing policy's fallback for the family goes to the argv.
        let choice = ModelChoice::new("opus", Some("high"));
        let mut opts = role_options(
            &t,
            &frontend,
            &choice,
            "/w/app".into(),
            None,
            Some("11111111-2222-3333-4444-555555555555".into()),
            None,
            None,
            String::new(),
            None,
        );
        opts.fallback_model = router::fallback_for(&st, &choice);
        let a = crate::claude::control::headless_args(
            "11111111-2222-3333-4444-555555555555",
            &opts,
            "default",
        );
        let pos = a.iter().position(|x| x == "--fallback-model").unwrap();
        assert_eq!(a[pos + 1], "sonnet");
        assert!(!a.iter().any(|x| x == "--max-budget-usd"));
        // Sonnet has no fallback in the default policy: no flag.
        let sonnet = ModelChoice::new("sonnet", None);
        assert_eq!(router::fallback_for(&st, &sonnet), None);
        // The chosen model never falls back to itself (Claude Code refuses).
        let mut policy = st.scheduler.policy();
        policy
            .fallbacks
            .insert("opus".into(), "claude-opus-5-5,sonnet".into());
        st.scheduler.set_policy(Some(policy));
        let exact = ModelChoice::new("claude-opus-5-5", Some("high"));
        assert_eq!(fallback_models(&st, &exact).as_deref(), Some("sonnet"));
        assert_eq!(
            fallback_models(&st, &choice).as_deref(),
            Some("claude-opus-5-5,sonnet")
        );
    }

    #[test]
    fn a_task_climbs_the_ladder_with_the_gates_it_failed() {
        use super::super::board::{Actor, Board, Outcome, TaskDraft, TaskPatch, TaskReport};
        let st = test_state();
        let t = team();
        let frontend = t.role("frontend").unwrap().clone();
        let me = frontend.role_ref();
        let lead = Actor::Session {
            session: "s-lead".into(),
            role: "lead".into(),
            lead: true,
        };
        let worker = Actor::Session {
            session: "s-fe".into(),
            role: "frontend".into(),
            lead: false,
        };
        // A task of no class: no class's level ever moves, so only its own
        // failed gates can raise it.
        let mut b = Board::new(&t.project);
        b.create(
            TaskDraft {
                title: "Login".into(),
                role: Some("frontend".into()),
                ..Default::default()
            },
            &lead,
            &t.roster(),
            1,
        )
        .unwrap();
        let base = choose(&st, &t, &frontend, b.get(1));
        assert_eq!(base.reason, "the role's default");
        // A round sent back from review, recorded as the board's change
        // handler records it: a failed gate.
        let send_back = |b: &mut Board, at: i64| {
            b.assign(1, "s-fe", &me, at).unwrap();
            b.finish(
                1,
                TaskReport {
                    summary: "Done".into(),
                    ..Default::default()
                },
                Outcome::Done,
                true,
                &worker,
                at + 1,
            )
            .unwrap();
            let c = b
                .update(
                    1,
                    TaskPatch {
                        status: Some(TaskStatus::Todo),
                        ..Default::default()
                    },
                    &lead,
                    &t.roster(),
                    at + 2,
                )
                .unwrap();
            super::super::delegation::record(&st, &t, &c);
        };
        send_back(&mut b, 10);
        // One failed gate is no step yet (the policy's gatesPerStep is 2).
        assert_eq!(choose(&st, &t, &frontend, b.get(1)).choice, base.choice);
        send_back(&mut b, 20);
        let up = choose(&st, &t, &frontend, b.get(1));
        assert_ne!(up.choice, base.choice);
        assert!(
            up.reason.starts_with("escalated 1 step from"),
            "{}",
            up.reason
        );
        // Its own escalations count as well: the higher of the two, never
        // their sum.
        let mut task = b.get(1).unwrap().clone();
        task.escalations = 1;
        assert_eq!(choose(&st, &t, &frontend, Some(&task)).choice, up.choice);
        task.escalations = 2;
        let two = choose(&st, &t, &frontend, Some(&task));
        assert!(
            two.reason.starts_with("escalated 2 steps from"),
            "{}",
            two.reason
        );
        // Another task of the team earned nothing.
        task.id = 2;
        task.escalations = 0;
        assert_eq!(choose(&st, &t, &frontend, Some(&task)).choice, base.choice);
    }

    #[test]
    fn a_role_runs_under_its_own_account_else_the_teams() {
        use super::super::limits::Billing;
        use super::super::teams::RoleOverride;
        let st = test_state();
        let tmp = tempfile::tempdir().unwrap();
        let work = st
            .accounts
            .add_directory("Work", &tmp.path().join("work"), None)
            .unwrap();
        let mut t = team();
        t.overrides.insert(
            "frontend".into(),
            RoleOverride {
                account: Some(work.id.clone()),
                ..Default::default()
            },
        );
        let frontend = t.role("frontend").unwrap().clone();
        let backend = t.role("backend").unwrap().clone();
        // Admitted, launched and budgeted as its account.
        let decision = router::Decision {
            choice: ModelChoice::new("sonnet", None),
            reason: String::new(),
        };
        let asked = |role: &RoleDef| request(&t, role, &decision, None).account;
        assert_eq!(asked(&frontend), Some(work.id.clone()));
        assert_eq!(asked(&backend).as_deref(), Some("default"));
        let opts = |role: &RoleDef| {
            role_options(
                &t,
                role,
                &decision.choice,
                "/w/app".into(),
                None,
                Some("11111111-2222-3333-4444-555555555555".into()),
                None,
                None,
                String::new(),
                None,
            )
            .account
        };
        assert_eq!(opts(&frontend), Some(work.id.clone()));
        assert_eq!(opts(&backend).as_deref(), Some("default"));
        let mut limits = st.scheduler.limits();
        limits.billing.insert("default".into(), Billing::Plan);
        limits.billing.insert(work.id.clone(), Billing::PerToken);
        st.scheduler.set_limits(limits);
        assert!(session_budget(&st, &t, &frontend).is_some());
        assert_eq!(session_budget(&st, &t, &backend), None);
    }

    #[test]
    fn a_role_session_gets_its_name_definitions_charter_settings_and_worktree() {
        let t = team();
        let frontend = t.role("frontend").unwrap().clone();
        let opts = role_options(
            &t,
            &frontend,
            &ModelChoice::new("sonnet", Some("medium")),
            "/w/app".into(),
            None,
            Some("11111111-2222-3333-4444-555555555555".into()),
            Some("frontend".into()),
            Some(PathBuf::from("/data/teams/tm/agents.json")),
            packet(&task(), &Board::new("/w/app")),
            Some(5.0),
        );
        let a = crate::claude::control::headless_args(
            "11111111-2222-3333-4444-555555555555",
            &opts,
            "acceptEdits",
        );
        let s = a.join(" ");
        assert!(s.contains("--permission-mode acceptEdits"));
        assert!(s.contains("--model sonnet --effort medium"));
        let pos = |flag: &str| a.iter().position(|x| x == flag).unwrap();
        assert_eq!(a[pos("-n") + 1], "app/frontend");
        assert_eq!(a[pos("--agents") + 1], "/data/teams/tm/agents.json");
        assert_eq!(a[pos("--settings") + 1], ROLE_SETTINGS);
        assert_eq!(a[pos("-w") + 1], "frontend");
        assert_eq!(a[pos("--max-budget-usd") + 1], "5.00");
        assert!(a[pos("--append-system-prompt") + 1].starts_with("# Team role: Frontend"));
        assert!(
            !s.contains("--agent "),
            "--agent replaces the system prompt: never used"
        );
        assert!(!s.contains("--disallowed-tools"));
        assert!(!s.contains("--allow-dangerously-skip-permissions"));
        // The team tools by exact name, one comma-joined value.
        let allowed = &a[pos("--allowedTools") + 1];
        assert!(allowed.starts_with("mcp__plugin_mother-claude_mc__task_create,"));
        assert_eq!(allowed.split(',').count(), 16);
        assert!(!allowed
            .split(',')
            .any(|t| t == "mcp__plugin_mother-claude_mc"));
        assert!(opts.guard_hooks);
        assert!(opts.team_tools, "stopped if its plugin does not load");
        // The packet goes over stdin, never argv.
        assert!(!s.contains("Login form"));
        // A read-only role cannot use the write tools; no worktree, no
        // budget on a plan account.
        let scout = t.role("scout").unwrap().clone();
        let opts = role_options(
            &t,
            &scout,
            &ModelChoice::new("haiku", Some("low")),
            "/w/app".into(),
            Some(("old".into(), true)),
            Some("new".into()),
            None,
            None,
            String::new(),
            None,
        );
        let a = crate::claude::control::headless_args("new", &opts, "plan").join(" ");
        assert!(a.contains("--disallowed-tools Edit,Write,MultiEdit,NotebookEdit"));
        assert!(a.contains("--resume old --fork-session --session-id new"));
        assert!(!a.contains(" -w "));
        assert!(!a.contains("--max-budget-usd"));
        assert!(!a.contains("--agents"));
    }

    #[test]
    fn charters_tell_each_role_how_the_team_works() {
        let t = team();
        let lead = charter(&t, t.role("lead").unwrap());
        assert!(lead.contains("You lead:"));
        assert!(lead.contains("task_create"));
        assert!(lead.contains("Frontend (\"frontend\")"));
        assert!(lead.contains("team_send (to: its id, or \"all\" for every role)"));
        // Its tasks go to the reviewer, then to the lead, who runs the gate
        // and merges.
        assert!(lead.contains(
            "\"reviewer\" by \"reviewer\" (class implement, test, fix, other), then \"lead\" by \
             you"
        ));
        assert!(lead.contains(
            "Once a task is done, run the gate (`npm test`) on it and merge it into main."
        ));
        assert!(lead.contains("[Mother Claude · board]"));
        let fe = charter(&t, t.role("frontend").unwrap());
        assert!(fe.contains("Lead (\"lead\", the lead)"));
        assert!(fe.contains("team_send (to: its id, or \"lead\")"));
        assert!(fe.contains("Their sessions are named \"app/<id>\"."));
        assert!(fe.contains("You may change only src/app/**"));
        // Joined with the system's separator.
        assert!(fe.replace('\\', "/").contains(".claude/worktrees/frontend"));
        assert!(fe.contains("branch worktree-frontend"));
        assert!(fe.contains("already claimed for you"));
        // Its task_create proposes; the lead's writes the packets.
        assert!(fe.contains("you propose with task_create, never do on the side"));
        assert!(!fe.contains("You lead:"));
        let scout = charter(&t, t.role("scout").unwrap());
        assert!(scout.contains("You change no files"));
        // The template's flow: the whole of it to the lead, each worker's
        // own steps to the worker.
        assert!(lead.contains(
            "- How work usually moves on: scout → frontend (what the code already does); scout → \
             backend (what the code already does).\n"
        ));
        assert!(scout.contains(
            "- Your finished work usually goes on to Frontend \"app/frontend\" (what the code \
             already does), Backend & API \"app/backend\" (what the code already does)"
        ));
        assert!(!scout.contains("Your work usually builds on"));
        assert!(fe.contains("- Your work usually builds on what Scout \"app/scout\" finished."));
        assert!(!fe.contains("goes on to"));
        let mut no_flow = t.clone();
        no_flow.template.flow.clear();
        let quiet_lead = charter(&no_flow, no_flow.role("lead").unwrap());
        assert!(!quiet_lead.contains("moves on"));
        let p = packet(&task(), &Board::new("/w/app"));
        assert!(p.starts_with("[Mother Claude · assignment] Task 12: Login form"));
        assert!(p.contains("- Shows errors"));
        assert!(p.contains(
            "This packet is the approved plan for this task. Priority P1, class implement"
        ));
        assert!(lead_opening(None, &[]).is_none());
        assert_eq!(
            lead_opening(None, &["[Mother Claude · board] x".into()]).as_deref(),
            Some("[Mother Claude · board] x")
        );
        assert_eq!(
            lead_opening(Some("goals".into()), &["notice".into()]).as_deref(),
            Some("goals\n\nnotice")
        );
    }

    fn goal(id: u64, title: &str, brief: &str, status: GoalStatus, by: &str) -> Goal {
        Goal {
            id,
            title: title.into(),
            brief: brief.into(),
            status,
            plan_ref: None,
            report: None,
            asked_at: None,
            base: None,
            created_by: by.into(),
            created_at: 1,
            updated_at: 1,
            ended_at: None,
            history: Vec::new(),
            review: None,
            finish: None,
            extra: BTreeMap::new(),
        }
    }

    #[test]
    fn the_lead_hears_of_each_goal_whole_and_what_to_do_with_it() {
        let mut t = team();
        // A team whose lead goes ahead (the built-ins ask the user).
        t.template.approvals.plan = super::super::templates::Approver::Lead;
        t.brief = Some("Add a login page.\n\nWith a reset link.".into());
        t.brief_goal = Some(1);
        let brief = goal(
            1,
            "Add a login page.",
            "Add a login page.\n\nWith a reset link.",
            GoalStatus::Planning,
            "user (desktop)",
        );
        assert!(goals_text(&t, &[], Told::TeamStart).is_none());
        // At the team's start: the brief whole, then what to do with it.
        assert_eq!(
            goals_text(&t, std::slice::from_ref(&brief), Told::TeamStart).unwrap(),
            "[Mother Claude · team started] The user's brief for this team, goal 1 on the \
             board:\n\nAdd a login page.\n\nWith a reset link.\n\nPlan the work, write its \
             task packets with task_create (each with goalId 1), and follow them on the board. \
             Its tasks wait until the goal is active: set it active once the packets are written \
             (team_goal {\"id\": 1, \"status\": \"active\"}); once its tasks are done, close it \
             with what came of it (team_goal {\"id\": 1, \"status\": \"done\", \"report\": \
             \"…\"})."
        );
        // A team whose plans the user approves: the lead asks for it.
        let mut asks = t.clone();
        asks.template.approvals.plan = super::super::templates::Approver::User;
        assert!(
            goals_text(&asks, std::slice::from_ref(&brief), Told::TeamStart)
                .unwrap()
                .ends_with(
                    "and follow them on the board. Its tasks wait until your user approves its \
                     plan: ask for that once the packets are written (team_goal {\"id\": 1, \
                     \"status\": \"active\"}), and your user approves it or sends it back with \
                     a note; once its tasks are done, close it with what came of it (team_goal \
                     {\"id\": 1, \"status\": \"done\", \"report\": \"…\"})."
                )
        );
        // One the user added while it ran: its brief only when it says more
        // than its title.
        let added = goal(
            2,
            "Dark mode",
            "Dark mode",
            GoalStatus::Active,
            "user (Pixel)",
        );
        let text = goals_text(&t, std::slice::from_ref(&added), Told::Since).unwrap();
        assert!(text.starts_with(
            "[Mother Claude · goal] The user added goal 2 to the board: Dark mode\n\nWrite the \
             task packets it still needs with task_create (each with goalId 2)"
        ));
        // Every open goal, to a conversation new to the team.
        let own = goal(
            3,
            "Speed up the build",
            "Under a minute.",
            GoalStatus::Planning,
            "lead (lead)",
        );
        let all = [brief.clone(), added, own.clone()];
        let text = goals_text(&t, &all, Told::NewConversation).unwrap();
        assert!(text.starts_with(
            "[Mother Claude · goals] This conversation is new to the team: the board has its \
             work so far (task_list), and these are the goals it works toward.\n\n"
        ));
        assert!(text.contains(
            "\n\nGoal 1 (planning), the user's brief for this team: Add a login page.\n\nAdd a \
             login page.\n\nWith a reset link.\n\n"
        ));
        assert!(text.contains("\n\nGoal 2 (active): Dark mode\n\nGoal 3 (planning): Speed up"));
        assert!(text.ends_with(
            "A goal's tasks wait for its plan: once its packets are written, set the goal active \
             (team_goal {\"id\": …, \"status\": \"active\"}); for each goal, once its tasks are \
             done, close it with what came of it (team_goal {\"id\": …, \"status\": \"done\", \
             \"report\": \"…\"})."
        ));
        // While it runs: one nobody told it of is not the user's own.
        assert!(goals_text(&t, &[own], Told::Since).unwrap().starts_with(
            "[Mother Claude · goal] Goal 3 is on the board (planning): Speed up the build\n\n\
             Under a minute."
        ));
        // The brief of a team from before goals, once it is one.
        assert!(goals_text(&t, &[brief], Told::Since).unwrap().starts_with(
            "[Mother Claude · goal] The user's brief for this team is goal 1 on the board \
             (planning): Add a login page.\n\nAdd a login page.\n\nWith a reset link.\n\n"
        ));
        // Past the budget, goals are named: the first always goes whole.
        let long = "x".repeat(GOALS_TEXT_BYTES);
        let big: Vec<Goal> = (4..7)
            .map(|i| {
                goal(
                    i,
                    &format!("Big {i}"),
                    &long,
                    GoalStatus::Active,
                    "user (desk)",
                )
            })
            .collect();
        let text = goals_text(&t, &big, Told::Since).unwrap();
        assert_eq!(text.matches(&long).count(), 1);
        assert!(text.contains(
            "Also on the board, too long to give here (team_goal {\"id\": …} reads one): goal 5 \
             (active): Big 5; goal 6 (active): Big 6."
        ));
        assert!(text.ends_with(
            "for each goal, once its tasks are done, close it with what came of it (team_goal \
             {\"id\": …, \"status\": \"done\", \"report\": \"…\"})."
        ));
    }

    #[test]
    fn a_review_packet_gives_the_work_and_its_verdicts_and_a_sent_back_one_the_findings() {
        use super::super::board::{
            Actor, Evidence, FindingDraft, Outcome, ReviewRule, TaskDraft, TaskReport, VerdictDraft,
        };
        let t = team();
        let roles = t.roster();
        let lead = Actor::Session {
            session: "s-lead".into(),
            role: "lead".into(),
            lead: true,
        };
        let rule = ReviewRule {
            reviews: true,
            stages: vec![super::super::templates::Stage {
                id: "check".into(),
                by: "scout".into(),
                focus: "error handling".into(),
                ..Default::default()
            }],
            roles: roles.clone(),
            lead: Some("lead".into()),
            ..Default::default()
        };
        let mut b = Board::new(&t.project);
        b.create(
            TaskDraft {
                title: "The API".into(),
                goal: "POST /login".into(),
                role: Some("backend".into()),
                ..Default::default()
            },
            &lead,
            &roles,
            1,
        )
        .unwrap();
        let be = t.role("backend").unwrap().role_ref();
        b.assign(1, "s-be", &be, 2).unwrap();
        let backend = Actor::Session {
            session: "s-be".into(),
            role: "backend".into(),
            lead: false,
        };
        let report = || TaskReport {
            summary: "The API is in".into(),
            concerns: vec!["No rate limit yet".into()],
            evidence: vec![Evidence {
                cmd: "cargo test".into(),
                exit: Some(0),
                ..Default::default()
            }],
            ..Default::default()
        };
        b.finish_with(1, report(), Outcome::Done, &rule, &backend, 3)
            .unwrap();
        let child = b.open_review(1, &rule, 4)[0].task.id;
        assert_eq!(
            packet(b.get(child).unwrap(), &b),
            "[Mother Claude · review] Task 2: Review task 1: The API\n\nReview the work of task \
             1 (backend) at stage check: does it do what its packet asks, and is it right? It \
             looks at: error handling. Give your verdict with task_review.\n\nThe work: task 1, \
             The API (backend). Its report: «The API is in». With concerns: «No rate limit \
             yet». It ran 1 command as evidence (task_get shows it): its claim.\n\nDo not trust \
             the report: read the packet it was given (task_get {\"id\": 1}) and what changed \
             (task_diff {\"id\": 1}), then check the code itself — first whether it does what \
             its packet asks, then whether it is right.\n\nGive your verdict with task_review \
             {\"id\": 1, \"verdict\": \"approve\" or \"changes\", \"spec\": \"ok\", \"missing\" \
             or \"extra\", \"summary\": …, \"findings\": [{\"severity\": \"critical\", \
             \"important\" or \"minor\", \"file\": …, \"line\": …, \"text\": …}], \
             \"cannotVerify\": […]}. Approve only when it does what its packet asks and nothing \
             critical is left; changes needs a critical or important finding, or a spec that is \
             not ok. Your verdict ends this review: no task_done. Priority P2, class review."
        );
        // Sent back: its next packet carries what was found.
        let scout = Actor::Session {
            session: "s-scout".into(),
            role: "scout".into(),
            lead: false,
        };
        b.claim(child, &scout, &roles, 5).unwrap();
        let found = VerdictDraft {
            verdict: "changes".into(),
            spec: Some("missing".into()),
            summary: "Needs a limit".into(),
            findings: vec![
                FindingDraft {
                    severity: "important".into(),
                    file: Some("src/login.rs".into()),
                    line: Some(40),
                    text: "No rate limit on POST /login".into(),
                },
                FindingDraft {
                    severity: "minor".into(),
                    text: "A typo in the log line".into(),
                    ..Default::default()
                },
            ],
            cannot_verify: vec!["The load test".into()],
            ..Default::default()
        };
        b.review(child, found, &scout, &rule, 6).unwrap();
        let p = packet(b.get(1).unwrap(), &b);
        assert!(
            p.contains(
                "\nSent back from review by scout (stage check): «Needs a limit». Something its \
                 packet asks is missing.\n1. [important] src/login.rs:40 — No rate limit on POST \
                 /login\n2. [minor] A typo in the log line\nIt could not check: The load test.\n\
                 Fix what it found (a minor finding at your judgement), commit, run what covers \
                 the change, and finish again with task_done: its review goes on from that \
                 stage.\n\nThis packet is the approved plan for this task."
            ),
            "{p}"
        );
        // Sent back past its role's rounds, a new session hears that it
        // takes the task over.
        let mut over = b.get(1).unwrap().clone();
        if let Some(r) = over.review.as_mut() {
            (r.fresh, r.round) = (true, 3);
        }
        let p = packet(&over, &b);
        assert!(
            p.contains(
                "its review goes on from that stage.\n\nYou take this task over: your role's \
                 work on it was sent back from review 3 times, so it goes on in a new session — \
                 this one, on a stronger model — and you own it now. What was done is in your \
                 checkout (task_diff {\"id\": 1} shows all of it; task_get has every verdict): \
                 keep what is right, redo what is not.\n\nThis packet is the approved plan"
            ),
            "{p}"
        );
        assert!(!packet(b.get(1).unwrap(), &b).contains("You take this task over"));
        // The next review reads what was said before.
        b.assign(1, "s-be", &be, 7).unwrap();
        b.finish_with(1, report(), Outcome::Done, &rule, &backend, 8)
            .unwrap();
        let again = b.open_review(1, &rule, 9)[0].task.id;
        let p = packet(b.get(again).unwrap(), &b);
        assert!(
            p.contains("at stage check, round 2: does it do what"),
            "{p}"
        );
        assert!(
            p.contains(
                "\n\nVerdicts on it so far:\n- changes at stage check (2 findings, 1 important); \
                 something it asks is missing, by scout: «Needs a limit»\n1. [important] \
                 src/login.rs:40 — No rate limit on POST /login\n"
            ),
            "{p}"
        );
        // Done, it no longer says it was sent back.
        let mut done = b.get(1).unwrap().clone();
        done.status = TaskStatus::Done;
        assert!(!packet(&done, &b).contains("Sent back"));
    }

    #[test]
    fn a_packet_says_what_the_gate_printed_when_it_sent_the_task_back() {
        use super::super::board::{
            Actor, FindingDraft, GateEnd, GateRule, GateState, Outcome, ReviewRule, TaskDraft,
            TaskReport, VerdictDraft,
        };
        let t = team();
        let roles = t.roster();
        let lead = Actor::Session {
            session: "s-lead".into(),
            role: "lead".into(),
            lead: true,
        };
        let rule = ReviewRule {
            reviews: true,
            stages: vec![super::super::templates::Stage {
                id: "check".into(),
                by: "scout".into(),
                ..Default::default()
            }],
            roles: roles.clone(),
            lead: Some("lead".into()),
            gate: Some(GateRule {
                cmd: "npm test".into(),
                roles: vec!["backend".into()],
            }),
            ..Default::default()
        };
        let mut b = Board::new(&t.project);
        let draft = TaskDraft {
            title: "The API".into(),
            goal: "POST /login".into(),
            role: Some("backend".into()),
            ..Default::default()
        };
        b.create(draft, &lead, &roles, 1).unwrap();
        let be = t.role("backend").unwrap().role_ref();
        let backend = Actor::Session {
            session: "s-be".into(),
            role: "backend".into(),
            lead: false,
        };
        let report = || TaskReport {
            summary: "The API is in".into(),
            ..Default::default()
        };
        b.assign(1, "s-be", &be, 2).unwrap();
        b.finish_with(1, report(), Outcome::Done, &rule, &backend, 3)
            .unwrap();
        let oid = "89abcdef0123456789abcdef0123456789abcdef";
        b.gate_started(1, 1, Some(oid.into()), 4).unwrap();
        let end = GateEnd {
            state: GateState::Failed,
            exit: Some(1),
            tail: "FAIL login.test.ts\n  x rejects a bad password".into(),
            note: None,
        };
        b.gate_ended(1, 1, end, &rule, 5).unwrap();
        let p = packet(b.get(1).unwrap(), &b);
        assert!(
            p.contains(
                "\nSent back by the gate: Mother Claude ran `npm test` in your worktree at commit \
                 89abcdef0123, and it failed with exit code 1. Its output ends:\n```\nFAIL \
                 login.test.ts\n  x rejects a bad password\n```\nFix what fails, commit, and \
                 finish again with task_done: Mother Claude runs the gate again before anything \
                 else.\n\nThis packet is the approved plan for this task."
            ),
            "{p}"
        );
        assert!(!p.contains("Sent back from review"), "{p}");
        let mut quiet = b.get(1).unwrap().clone();
        if let Some(g) = quiet.gate.as_mut() {
            (g.tail, g.commit) = (String::new(), None);
        }
        assert!(
            packet(&quiet, &b).contains(
                "in your worktree, and it failed with exit code 1. It printed nothing.\nFix"
            ),
            "{}",
            packet(&quiet, &b)
        );
        // The next run passes: its review says so, and counts no claim.
        b.assign(1, "s-be", &be, 6).unwrap();
        b.finish_with(1, report(), Outcome::Done, &rule, &backend, 7)
            .unwrap();
        b.gate_started(1, 2, None, 8).unwrap();
        let passed = GateEnd {
            state: GateState::Passed,
            exit: Some(0),
            ..Default::default()
        };
        b.gate_ended(1, 2, passed, &rule, 9).unwrap();
        let child = b.open_review(1, &rule, 10)[0].task.id;
        let rp = packet(b.get(child).unwrap(), &b);
        assert!(
            rp.contains(
                "Mother Claude ran the gate on it (`npm test`): it passed. Give your verdict with \
                 task_review."
            ),
            "{rp}"
        );
        assert!(!rp.contains("as evidence"), "{rp}");
        // Sent back by its reviewer: the packet says the verdict.
        let scout = Actor::Session {
            session: "s-scout".into(),
            role: "scout".into(),
            lead: false,
        };
        b.claim(child, &scout, &roles, 11).unwrap();
        let found = VerdictDraft {
            verdict: "changes".into(),
            summary: "Needs a limit".into(),
            findings: vec![FindingDraft {
                severity: "important".into(),
                text: "No rate limit".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        b.review(child, found, &scout, &rule, 12).unwrap();
        let p = packet(b.get(1).unwrap(), &b);
        assert!(
            p.contains("\nSent back from review by scout (stage check): «Needs a limit»."),
            "{p}"
        );
        assert!(!p.contains("Sent back by the gate"), "{p}");
    }

    #[test]
    fn a_packet_carries_its_goal_and_what_it_builds_on() {
        use super::super::board::{Actor, GoalDraft, Outcome, TaskDraft, TaskPatch, TaskReport};
        let t = team();
        let roles = t.roster();
        let lead = Actor::Session {
            session: "s-lead".into(),
            role: "lead".into(),
            lead: true,
        };
        let mut b = Board::new(&t.project);
        let brief = format!(
            "Users sign in with email and password. {}",
            "More. ".repeat(200)
        );
        b.create_goal(
            GoalDraft {
                title: "The login page".into(),
                brief,
                plan_ref: Some("docs/plans/login.md".into()),
                status: Some(GoalStatus::Active),
            },
            &lead,
            &super::super::board::GoalRule::default(),
            1,
        )
        .unwrap();
        let draft = |title: &str, role: &str, on: Vec<u64>| TaskDraft {
            title: title.into(),
            goal: format!("{title}, done."),
            role: Some(role.into()),
            goal_id: Some(1),
            depends_on: on,
            ..Default::default()
        };
        b.create(draft("The API", "backend", vec![]), &lead, &roles, 3)
            .unwrap();
        b.assign(1, "s-be", &t.role("backend").unwrap().role_ref(), 4)
            .unwrap();
        let backend = Actor::Session {
            session: "s-be".into(),
            role: "backend".into(),
            lead: false,
        };
        b.finish(
            1,
            TaskReport {
                summary: format!("The API is in: POST /login. {}", "Detail. ".repeat(100)),
                branch: Some("worktree-backend".into()),
                ..Default::default()
            },
            Outcome::Done,
            true,
            &backend,
            5,
        )
        .unwrap();
        b.update(
            1,
            TaskPatch {
                status: Some(TaskStatus::Done),
                ..Default::default()
            },
            &lead,
            &roles,
            6,
        )
        .unwrap();
        b.create(draft("The form", "frontend", vec![1]), &lead, &roles, 7)
            .unwrap();
        let p = packet(b.get(2).unwrap(), &b);
        assert!(
            p.starts_with(
                "[Mother Claude · assignment] Task 2: The form\n\nGoal: The form, done.\n"
            ),
            "{p}"
        );
        // The goal it is for, its brief in short.
        assert!(
            p.contains(
                "\nPart of goal 1 on the board: The login page (its plan: docs/plans/login.md).\n\
                 «Users sign in with email and password. More. More."
            ),
            "{p}"
        );
        let quoted = p.split('«').nth(1).unwrap().split('»').next().unwrap();
        assert!(quoted.ends_with('…') && quoted.chars().count() <= PACKET_BRIEF_MAX + 1);
        // What it builds on, each result in short with its branch.
        assert!(
            p.contains("\nIt builds on:\n- Task 1, The API (backend, done): «The API is in: POST /login. Detail."),
            "{p}"
        );
        assert!(p.contains("…» Branch: worktree-backend.\n"), "{p}");
        assert!(
            p.ends_with(
                "\nThis packet is the approved plan for this task. Priority P2. It is claimed for \
                 you: report with task_update {\"id\": 2} and finish with task_done {\"id\": 2, \
                 \"summary\": …}."
            ),
            "{p}"
        );
        // A task of no goal that builds on nothing says neither.
        b.create(
            TaskDraft {
                title: "Alone".into(),
                role: Some("frontend".into()),
                ..Default::default()
            },
            &lead,
            &roles,
            8,
        )
        .unwrap();
        let alone = packet(b.get(3).unwrap(), &b);
        assert!(
            !alone.contains("Part of goal") && !alone.contains("builds on"),
            "{alone}"
        );
    }

    #[test]
    fn a_role_that_cannot_review_where_it_runs_takes_a_review_last_and_only_to_wait() {
        let t = team();
        let fe = t.role("frontend").cloned().unwrap();
        let work = Task {
            id: 1,
            role: Some("frontend".into()),
            priority: 2,
            ..Default::default()
        };
        let review = Task {
            id: 2,
            role: Some("frontend".into()),
            priority: 1,
            class: Some("review".into()),
            review_of: Some(9),
            ..Default::default()
        };
        let both = [work, review.clone()];
        let only = [review];
        let none = HashSet::new();
        let next = |tasks: &[Task], no_reviews: bool, alive: bool, handed: &HashSet<u64>| {
            next_task(tasks, &fe, false, false, no_reviews, alive, handed).map(|t| t.id)
        };
        // A role that reviews takes the most urgent first: the review.
        assert_eq!(next(&both, false, true, &none), Some(2));
        // One on a computer whose team tools do not review yet: every
        // other task first, …
        assert_eq!(next(&both, true, false, &none), Some(1));
        assert_eq!(next(&both, true, true, &none), Some(1));
        // … then the review, only while stopped: its start waits for that
        // computer's update, and its running session is never handed it.
        assert_eq!(next(&only, true, false, &none), Some(2));
        assert_eq!(next(&only, true, true, &none), None);
        // Another role took it in this pass.
        assert_eq!(next(&only, false, true, &HashSet::from([2])), None);
        // While a task of its own is in review it takes only reviews; while
        // the gate runs in its worktree, nothing.
        assert_eq!(
            next_task(&both, &fe, true, false, false, true, &none).map(|t| t.id),
            Some(2)
        );
        assert_eq!(
            next_task(&both, &fe, false, true, false, true, &none).map(|t| t.id),
            None
        );
    }

    #[test]
    fn the_idle_stop_rule_waits_the_minutes_and_zero_never_stops() {
        let minute = 60_000;
        assert!(!idle_stop_due(0, 29 * minute, 30));
        assert!(idle_stop_due(0, 30 * minute, 30));
        assert!(idle_stop_due(5, 5 + 31 * minute, 30));
        assert!(!idle_stop_due(0, 1_000 * minute, 0), "0: never");
    }

    #[test]
    fn agent_definitions_carry_each_role() {
        let t = team();
        let a = agents_json(&t);
        assert_eq!(a["frontend"]["model"], "sonnet");
        assert_eq!(a["frontend"]["effort"], "medium");
        assert!(a["frontend"]["prompt"]
            .as_str()
            .unwrap()
            .contains("user interface"));
        assert_eq!(a["scout"]["disallowedTools"][0], "Edit");
        assert!(
            a["lead"].get("permissionMode").is_none(),
            "subagents inherit the mode"
        );
        assert_eq!(a.as_object().unwrap().len(), 5);
    }

    #[test]
    fn a_goals_final_review_reads_the_whole_change_one_step_up_the_ladder() {
        use super::super::board::{
            Actor, FindingDraft, GoalDraft, GoalRule, Outcome, ReviewRule, TaskDraft, TaskReport,
            VerdictDraft,
        };
        let st = test_state();
        let t = team();
        let roles = t.roster();
        let lead = Actor::Session {
            session: "s-lead".into(),
            role: "lead".into(),
            lead: true,
        };
        let backend = Actor::Session {
            session: "s-be".into(),
            role: "backend".into(),
            lead: false,
        };
        let scout = Actor::Session {
            session: "s-scout".into(),
            role: "scout".into(),
            lead: false,
        };
        let rule = ReviewRule {
            reviews: true,
            stages: vec![super::super::templates::Stage {
                id: "check".into(),
                by: "scout".into(),
                focus: "error handling".into(),
                classes: vec!["implement".into()],
                ..Default::default()
            }],
            roles: roles.clone(),
            lead: Some("lead".into()),
            ..Default::default()
        };
        let mut b = Board::new(&t.project);
        let goal = GoalDraft {
            title: "Login".into(),
            brief: "Sign in and out.".into(),
            plan_ref: Some("docs/plans/login.md".into()),
            status: Some(GoalStatus::Active),
        };
        b.create_goal(goal, &lead, &GoalRule::default(), 1).unwrap();
        let be = t.role("backend").unwrap().role_ref();
        let work = |b: &mut Board, title: &str, at: i64| {
            let id = b
                .create(
                    TaskDraft {
                        title: title.into(),
                        role: Some("backend".into()),
                        goal_id: Some(1),
                        ..Default::default()
                    },
                    &lead,
                    &roles,
                    at,
                )
                .unwrap()
                .task
                .id;
            b.assign(id, "s-be", &be, at).unwrap();
            let report = TaskReport {
                summary: format!("{title}: in"),
                ..Default::default()
            };
            b.finish(id, report, Outcome::Done, false, &backend, at + 1)
                .unwrap();
        };
        work(&mut b, "The API", 2);
        let child = b.open_final_review(1, &rule, None, 4).unwrap().tasks[0]
            .task
            .id;
        let task = b.get(child).unwrap().clone();
        assert_eq!(
            packet(&task, &b),
            "[Mother Claude · final review] Task 2: Final review of goal 1: Login\n\nReview the \
             whole change of goal 1 at stage check: does it do what the goal's brief asks, and is \
             it right as a whole? It looks at: error handling. Give your verdict with task_review \
             {\"goal\": 1}.\n\nGoal 1: Login. Its plan: docs/plans/login.md.\n«Sign in and \
             out.»\n\nIts tasks:\n- Task 1, The API (backend, done): «The API: in»\n\nDo not \
             trust the reports: read the goal's whole change (task_diff {\"goal\": 1}: from where \
             its work started to where the team's branch is now) and check the code itself — \
             first whether it does what the goal's brief and plan ask, then whether it is right \
             as a whole: how its parts fit together, and what each task's own review could not \
             see.\n\nGive your verdict with task_review {\"goal\": 1, \"verdict\": \"approve\" or \
             \"changes\", \"spec\": \"ok\", \"missing\" or \"extra\", \"summary\": …, \
             \"findings\": [{\"severity\": \"critical\", \"important\" or \"minor\", \"file\": …, \
             \"line\": …, \"text\": …}], \"cannotVerify\": […]}. Approve only when the goal is \
             done as its brief says and nothing critical is left; changes needs a critical or \
             important finding, or a spec that is not ok — the lead then writes the fix tasks. \
             Your verdict ends this review: no task_done. Priority P2, class review."
        );
        // One step above a task's review on the policy's ladder.
        let scout_role = t.role("scout").unwrap().clone();
        let of_a_task = Task {
            review_of: Some(1),
            review_of_goal: None,
            ..task.clone()
        };
        let a_task = choose(&st, &t, &scout_role, Some(&of_a_task));
        assert_eq!(a_task.reason, "the policy for review tasks");
        let whole = choose(&st, &t, &scout_role, Some(&task));
        assert_ne!(whole.choice, a_task.choice);
        assert!(
            whole.reason.starts_with("escalated 1 step from"),
            "{}",
            whole.reason
        );
        // Its next round's packet gives the verdicts before.
        b.claim(child, &scout, &roles, 5).unwrap();
        let changes = VerdictDraft {
            verdict: "changes".into(),
            summary: "Half done".into(),
            findings: vec![FindingDraft {
                severity: "important".into(),
                file: Some("src/login.rs".into()),
                line: Some(9),
                text: "No sign-out".into(),
            }],
            ..Default::default()
        };
        b.review_goal(1, changes, &scout, &rule, None, 6).unwrap();
        work(&mut b, "Sign-out", 7);
        let again = b.open_final_review(1, &rule, None, 9).unwrap().tasks[0]
            .task
            .clone();
        let p = packet(&again, &b);
        assert!(p.contains("at stage check, round 2:"), "{p}");
        assert!(
            p.contains("- Task 3, Sign-out (backend, done): «Sign-out: in»\n"),
            "{p}"
        );
        assert!(
            p.contains(
                "\nVerdicts in its final review so far:\n- changes at stage check (1 finding, 1 \
                 important), by scout: «Half done»\n1. [important] src/login.rs:9 — No \
                 sign-out\n"
            ),
            "{p}"
        );
        assert!(!p.contains("review task"), "reviews are not its tasks: {p}");
    }
}
