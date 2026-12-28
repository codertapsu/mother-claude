//! Where a goal's time went, and what is still ahead of it (docs/TEAMS.md
//! "Where the time goes"): worked out from its tasks' histories at each
//! read, never stored.
//!
//! * [`Parts`]: what its tasks were in, each from its first hand-out to its
//!   end — worked on, changed after a review, checked, waiting for its
//!   reviewer, read, waiting for the lead or for the user, for its role to be
//!   free, or for something outside of the team. Tasks run side by side, so the parts add up to more than
//!   the time that passed.
//! * [`Row`]: the most of its tasks that build on one another, so that none
//!   of them starts before the one before it is merged. That row, not the
//!   number of tasks or roles, is what a goal cannot be faster than: a lead
//!   that writes one of [`ROW_LONG`] tasks hears so ([`row_note`]).

use std::collections::{BTreeMap, HashMap};

use serde::Serialize;

use super::board::{HistoryEntry, Task, TaskStatus};

/// A row of this many tasks is worth a word to the lead that plans it.
pub const ROW_LONG: usize = 5;
/// The tasks of a row that must be done before what is left is estimated.
const PACE_MIN: usize = 2;

/// What a task is in, while it is neither waiting for others nor ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Phase {
    /// Its role does it.
    Work,
    /// Its role does it again: a review or a check sent it back.
    Fixes,
    /// Mother Claude's checks run on it, or wait for their turn.
    Checks,
    /// It waits until its reviewer is free.
    ReviewWait,
    /// Its reviewer reads it.
    Review,
    /// It waits for the lead: its verdict, or an answer.
    Lead,
    /// It waits for the user: their verdict, or an answer.
    You,
    /// It could start: its role is busy, or waits for room.
    Queue,
    /// Its role set it aside until a time: it waits for something outside of
    /// the team.
    Aside,
}

/// The milliseconds tasks spent in each phase.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Parts {
    pub work_ms: i64,
    pub fixes_ms: i64,
    pub checks_ms: i64,
    pub review_wait_ms: i64,
    pub review_ms: i64,
    pub lead_ms: i64,
    pub you_ms: i64,
    pub queue_ms: i64,
    pub aside_ms: i64,
}

impl Parts {
    fn add(&mut self, phase: Phase, ms: i64) {
        *match phase {
            Phase::Work => &mut self.work_ms,
            Phase::Fixes => &mut self.fixes_ms,
            Phase::Checks => &mut self.checks_ms,
            Phase::ReviewWait => &mut self.review_wait_ms,
            Phase::Review => &mut self.review_ms,
            Phase::Lead => &mut self.lead_ms,
            Phase::You => &mut self.you_ms,
            Phase::Queue => &mut self.queue_ms,
            Phase::Aside => &mut self.aside_ms,
        } += ms;
    }

    /// Its roles at work.
    pub fn worked(&self) -> i64 {
        self.work_ms + self.fixes_ms
    }

    /// Its tasks waiting: for a check, a reviewer, a verdict, an answer,
    /// their role or something outside.
    pub fn waited(&self) -> i64 {
        self.total() - self.worked()
    }

    pub fn total(&self) -> i64 {
        self.work_ms
            + self.fixes_ms
            + self.checks_ms
            + self.review_wait_ms
            + self.review_ms
            + self.lead_ms
            + self.you_ms
            + self.queue_ms
            + self.aside_ms
    }
}

/// The longest row of tasks that build on one another.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    /// Their numbers, in the order they run.
    pub tasks: Vec<u64>,
    /// How many of them have not ended.
    pub left: usize,
    /// The role they are all for, when they are for one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    /// How long what is left takes at the pace of the ones done so far:
    /// an estimate, once [`PACE_MIN`] of them are.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub left_ms: Option<i64>,
}

/// Where the time of a goal's tasks went.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GoalTime {
    pub parts: Parts,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub row: Option<Row>,
}

/// The time of `tasks` (a goal's, no review task) as of `now`, and each
/// role's; `reviews`: the board's review tasks.
pub fn of(tasks: &[&Task], reviews: &[&Task], now: i64) -> (GoalTime, BTreeMap<String, Parts>) {
    let mut time = GoalTime::default();
    let mut roles: BTreeMap<String, Parts> = BTreeMap::new();
    for t in tasks {
        for (phase, ms) in spent(t, reviews, now) {
            time.parts.add(phase, ms);
            if let Some(r) = &t.role {
                roles.entry(r.clone()).or_default().add(phase, ms);
            }
        }
    }
    time.row = row(tasks, now);
    (time, roles)
}

/// The spans of `task`, from its history: what it was in, and how long.
fn spent(task: &Task, reviews: &[&Task], now: i64) -> Vec<(Phase, i64)> {
    // When its reviewers took it up, whichever round.
    let mut read: Vec<i64> = reviews
        .iter()
        .filter(|r| r.review_of == Some(task.id))
        .filter_map(|r| r.started_at)
        .collect();
    read.sort_unstable();
    let mut out = Vec::new();
    let mut span = |phase: Phase, from: i64, to: i64| {
        // A review counts as one from when its reviewer took it up.
        let begun = read.iter().find(|at| (from..to).contains(*at));
        match (phase, begun) {
            (Phase::ReviewWait, Some(at)) => {
                out.push((Phase::ReviewWait, at - from));
                out.push((Phase::Review, to - at));
            }
            _ => out.push((phase, to - from)),
        }
    };
    let mut at = Walk::default();
    let mut since = 0;
    for h in &task.history {
        let was = at.phase;
        at.step(h);
        // (Another stage is another reviewer to wait for.)
        if at.phase != was || h.action == "stage" {
            if let Some(p) = was.filter(|_| h.at > since) {
                span(p, since, h.at);
            }
            since = h.at;
        }
    }
    if let Some(p) = at.phase.filter(|_| now > since) {
        span(p, since, now);
    }
    out
}

/// Where a walk through a task's history stands.
#[derive(Default)]
struct Walk {
    phase: Option<Phase>,
    /// Who has it in review once its checks passed.
    reviewer: Option<Phase>,
    /// It came back from a review or a check.
    again: bool,
    /// Nobody holds it, though it waits for its time all the same.
    loose: bool,
}

impl Walk {
    fn step(&mut self, h: &HistoryEntry) {
        let detail = h.detail.as_deref().unwrap_or_default();
        let held = if self.again {
            Phase::Fixes
        } else {
            Phase::Work
        };
        match h.action.as_str() {
            "assigned" | "claimed" | "taken over" => {
                self.loose = false;
                self.phase = Some(held);
            }
            // (Set aside, it waits for its time, whoever holds it.)
            "released" if self.phase == Some(Phase::Aside) => self.loose = true,
            "ready" | "released" => self.phase = Some(Phase::Queue),
            "waits" => self.phase = None,
            "status" => self.moved(detail, held),
            "stage" if self.reviewer.is_some() => {
                let whose = by_whom(detail);
                self.reviewer = Some(whose);
                if self.phase != Some(Phase::Checks) {
                    self.phase = Some(whose);
                }
            }
            // Its run waits or goes on, until a line says how it ended.
            "gate" if self.reviewer.is_some() => {
                self.phase = match ENDS.iter().any(|w| detail.contains(w)) {
                    true => self.reviewer,
                    false => Some(Phase::Checks),
                };
            }
            // Its holder cannot go on without an answer.
            "blocked" if self.working() || self.phase == Some(Phase::Aside) => {
                self.phase = Some(Phase::Lead);
            }
            "asked" if detail == "the user" && self.phase == Some(Phase::Lead) => {
                self.phase = Some(Phase::You);
            }
            "unblocked" if matches!(self.phase, Some(Phase::Lead | Phase::You)) => {
                self.phase = Some(self.reviewer.unwrap_or(held));
            }
            "set aside" if self.working() => self.phase = Some(Phase::Aside),
            "looks again" if self.phase == Some(Phase::Aside) => {
                self.phase = Some(if self.loose { Phase::Queue } else { held });
            }
            _ => {}
        }
    }

    fn working(&self) -> bool {
        matches!(self.phase, Some(Phase::Work | Phase::Fixes))
    }

    /// A `status` line: `claimed → review (with concerns)`.
    fn moved(&mut self, detail: &str, held: Phase) {
        let Some((from, to)) = detail.split_once('→') else {
            return;
        };
        let to = to.trim().split(' ').next().unwrap_or_default();
        let review = to == TaskStatus::Review.as_str();
        self.reviewer = review.then_some(Phase::Lead);
        self.phase = if review {
            Some(Phase::Lead)
        } else if to == TaskStatus::Todo.as_str() {
            self.again |= from.trim() == TaskStatus::Review.as_str();
            Some(Phase::Queue)
        } else if to == TaskStatus::InProgress.as_str() {
            self.phase.or(Some(held))
        } else {
            None
        };
    }
}

/// How the last line of a run of the checks says that it is over
/// (`board::GateRun::line`).
const ENDS: [&str; 6] = [
    " passed",
    " failed",
    " did not finish",
    " went on ",
    " was cancelled",
    " could not run",
];

/// Whose move a review stage is, from its line in the history
/// (`board::stage_line`): `reviewer, by the reviewer role (round 2)`.
fn by_whom(line: &str) -> Phase {
    let who = line.split_once(", by ").map_or(line, |(_, w)| w);
    if who.starts_with("the user") {
        Phase::You
    } else if who.starts_with("the lead") || line.contains("a ruling by the lead") {
        Phase::Lead
    } else {
        Phase::ReviewWait
    }
}

/// The most of `tasks` that build on one another, the cancelled ones left
/// out: of several the one with the most left. `None`: no task.
pub fn row(tasks: &[&Task], now: i64) -> Option<Row> {
    let mut path = longest(tasks, None)?;
    path.sort_by_key(|t| t.started_at.unwrap_or(i64::MAX));
    // In the order they build on one another, whatever their times say.
    let ids = in_order(&path);
    let by_id: HashMap<u64, &Task> = path.iter().map(|t| (t.id, *t)).collect();
    let on: Vec<&Task> = ids.iter().filter_map(|id| by_id.get(id).copied()).collect();
    let left = on.iter().filter(|t| !t.status.ended()).count();
    let role = on[0]
        .role
        .clone()
        .filter(|r| on.iter().all(|t| t.role.as_ref() == Some(r)));
    // The pace: from a task's first hand-out to its end.
    let took: Vec<i64> = on
        .iter()
        .filter(|t| t.status == TaskStatus::Done)
        .filter_map(|t| Some(t.ended_at? - t.started_at?))
        .filter(|ms| *ms > 0)
        .collect();
    let left_ms = (left > 0 && took.len() >= PACE_MIN).then(|| {
        let each = took.iter().sum::<i64>() / took.len() as i64;
        let of = |t: &&Task| match t.started_at {
            Some(at) => (each - (now - at)).max(0),
            None => each,
        };
        on.iter().filter(|t| !t.status.ended()).map(of).sum()
    });
    Some(Row {
        tasks: ids,
        left,
        role,
        left_ms,
    })
}

/// The longest path through what `tasks` depend on — that ends with `last`,
/// when one is named.
fn longest<'a>(tasks: &[&'a Task], last: Option<u64>) -> Option<Vec<&'a Task>> {
    let on: BTreeMap<u64, &Task> = tasks
        .iter()
        .filter(|t| t.status != TaskStatus::Cancelled)
        .map(|t| (t.id, *t))
        .collect();
    // (tasks, how many of them have not ended) of the best path to each.
    let mut best: HashMap<u64, (usize, usize, Option<u64>)> = HashMap::new();
    for id in on.keys() {
        reach(*id, &on, &mut best, 0);
    }
    let end = match last {
        Some(id) => id,
        None => *on
            .keys()
            .max_by_key(|id| (best[*id].0, best[*id].1, std::cmp::Reverse(**id)))?,
    };
    let mut path = vec![*on.get(&end)?];
    while let Some(before) = path.last().and_then(|t| best.get(&t.id)?.2) {
        path.push(on[&before]);
        if path.len() > on.len() {
            break;
        }
    }
    path.reverse();
    Some(path)
}

/// Fill `best` for `id` and all it depends on. The board refuses a circle;
/// `deep` keeps a file that has one from going round for ever.
fn reach(
    id: u64,
    on: &BTreeMap<u64, &Task>,
    best: &mut HashMap<u64, (usize, usize, Option<u64>)>,
    deep: usize,
) -> (usize, usize) {
    if let Some((n, left, _)) = best.get(&id) {
        return (*n, *left);
    }
    let Some(t) = on.get(&id).filter(|_| deep <= on.len()) else {
        return (0, 0);
    };
    let before = t
        .depends_on
        .iter()
        .filter(|d| on.contains_key(d))
        .map(|d| (reach(*d, on, best, deep + 1), *d))
        .max_by_key(|(b, d)| (*b, std::cmp::Reverse(*d)));
    let own = usize::from(!t.status.ended());
    let ((n, left), via) = match before {
        Some((b, d)) => (b, Some(d)),
        None => ((0, 0), None),
    };
    best.insert(id, (n + 1, left + own, via));
    (n + 1, left + own)
}

/// The numbers of a path's tasks, each after the one it builds on.
fn in_order(path: &[&Task]) -> Vec<u64> {
    let mut left: Vec<&Task> = path.to_vec();
    let mut out: Vec<u64> = Vec::new();
    while !left.is_empty() {
        let free = left
            .iter()
            .position(|t| !t.depends_on.iter().any(|d| left.iter().any(|x| x.id == *d)))
            .unwrap_or(0);
        out.push(left.remove(free).id);
    }
    out
}

/// What a lead hears that wrote task `id`, once it ends a row of
/// [`ROW_LONG`] tasks or more of its goal: that none of them runs beside
/// another, and what could shorten that. `None`: a short one.
pub fn row_note(tasks: &[Task], id: u64) -> Option<String> {
    let goal = tasks.iter().find(|t| t.id == id)?.goal_id;
    // (What is done holds nobody up any more.)
    let of: Vec<&Task> = tasks
        .iter()
        .filter(|t| t.goal_id == goal && !t.is_review() && !t.status.ended())
        .collect();
    let path = longest(&of, Some(id))?;
    let n = path.len();
    if n < ROW_LONG {
        return None;
    }
    let ids: Vec<String> = path.iter().map(|t| t.id.to_string()).collect();
    let role = path[0].role.as_deref();
    let whose = role
        .filter(|r| path.iter().all(|t| t.role.as_deref() == Some(r)))
        .map(|r| format!(", all for {r}"))
        .unwrap_or_default();
    Some(format!(
        "With task {id}, {n} tasks run one after the other{whose} ({}): each waits until the one \
         before it is reviewed and merged, however many roles the team has. Does it truly build \
         on the one before, or only touch the same part? Tasks that agree on an interface can run \
         side by side, another role can take some of them, and what can wait can be a later goal.",
        ids.join(" → ")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIN: i64 = 60_000;

    fn line(at: i64, action: &str, detail: &str) -> HistoryEntry {
        HistoryEntry {
            at: at * MIN,
            by: "x".into(),
            action: action.into(),
            detail: (!detail.is_empty()).then(|| detail.to_string()),
        }
    }

    fn task(id: u64, role: &str, after: &[u64], lines: &[(i64, &str, &str)]) -> Task {
        Task {
            id,
            role: Some(role.into()),
            goal_id: Some(1),
            depends_on: after.to_vec(),
            history: lines.iter().map(|(at, a, d)| line(*at, a, d)).collect(),
            ..Default::default()
        }
    }

    fn done(mut t: Task, from: i64, to: i64) -> Task {
        t.status = TaskStatus::Done;
        t.started_at = Some(from * MIN);
        t.ended_at = Some(to * MIN);
        t
    }

    fn minutes(p: &Parts) -> [i64; 8] {
        [
            p.work_ms,
            p.fixes_ms,
            p.checks_ms,
            p.review_wait_ms,
            p.review_ms,
            p.lead_ms,
            p.you_ms,
            p.queue_ms,
        ]
        .map(|ms| ms / MIN)
    }

    /// What waited for something outside is told apart from the wait for an
    /// answer, the work after it, and its role's.
    #[test]
    fn a_task_set_aside_waits_for_nobody_here() {
        let spent = |lines: &[(i64, &str, &str)]| {
            let (time, _) = of(&[&task(1, "tv", &[], lines)], &[], 100 * MIN);
            (minutes(&time.parts), time.parts.aside_ms / MIN)
        };
        let began = [(0, "assigned", "s"), (10, "set aside", "Set aside until …")];
        let with = |more: &[(i64, &'static str, &'static str)]| [&began[..], more].concat();
        // Work, then set aside, then work again.
        let (m, aside) = spent(&with(&[(40, "looks again", "")]));
        assert_eq!((m[0], aside), (10 + 60, 30));
        // A question in between: the lead's to answer, then work.
        let asked = [(30, "blocked", "Again?"), (50, "unblocked", "")];
        let (m, aside) = spent(&with(&asked));
        assert_eq!((m[0], m[5], aside), (10 + 50, 20, 20));
        // Its session gone, it waits for its time all the same; then for a
        // role that takes it.
        let gone = [
            (20, "released", "its session ended"),
            (40, "looks again", ""),
            (45, "assigned", "s2"),
        ];
        let (m, aside) = spent(&with(&gone));
        assert_eq!((m[0], m[7], aside), (10 + 55, 5, 30));
    }

    #[test]
    fn a_tasks_hours_are_told_apart_by_what_it_was_in() {
        let t = task(
            9,
            "tv",
            &[6],
            &[
                (0, "created", "for tv"),
                (0, "waits", "Waits for task 6 to be done."),
                (10, "ready", ""),
                (15, "assigned", "14d096cb"),
                (15, "model", "sonnet @ xhigh"),
                (20, "status", "claimed → in_progress"),
                (70, "status", "in_progress → review (with concerns)"),
                (70, "stage", "reviewer, by the reviewer role"),
                (
                    130,
                    "verdict",
                    "changes at stage reviewer (1 finding, 1 important)",
                ),
                (130, "status", "review → todo"),
                (130, "assigned", "14d096cb"),
                (160, "status", "claimed → review"),
                (160, "stage", "reviewer, by the reviewer role (round 2)"),
                (190, "stage", "lead, by the lead (round 2)"),
                (195, "stage", "you, by the user (round 2)"),
                (215, "status", "review → done"),
                (220, "merged", "found at 89f94182f030"),
            ],
        );
        let review = |id: u64, at: i64| Task {
            id,
            review_of: Some(9),
            started_at: Some(at * MIN),
            ..Default::default()
        };
        let (r1, r2, other) = (review(10, 80), review(11, 160), review(12, 100));
        let other = Task {
            review_of: Some(3),
            ..other
        };
        let (time, roles) = of(&[&t], &[&r1, &r2, &other], 999 * MIN);
        // work, fixes, checks, wait, review, lead, you, queue
        assert_eq!(minutes(&time.parts), [55, 30, 0, 10, 80, 5, 20, 5]);
        assert_eq!(roles["tv"], time.parts);
        assert_eq!(time.parts.worked() / MIN, 85);
        assert_eq!(time.parts.waited() / MIN, 120);
    }

    #[test]
    fn checks_answers_and_an_open_end_count_too() {
        let t = task(
            2,
            "dev",
            &[],
            &[
                (0, "assigned", "aaaa"),
                (10, "blocked", "Which port?"),
                (10, "needs", "decision"),
                (12, "asked", "the user"),
                (32, "unblocked", ""),
                (40, "status", "claimed → review"),
                (40, "stage", "check, by any implementer"),
                (40, "gate", "run 1 waits for its turn"),
                (45, "gate", "run 1 started"),
                (55, "gate", "run 1 passed"),
                (75, "gate", "run 2 waits for its turn"),
                (80, "gate", "run 2 failed with exit code 1"),
                (80, "status", "review → todo"),
                (81, "claimed", ""),
            ],
        );
        let (time, _) = of(&[&t], &[], 100 * MIN);
        assert_eq!(minutes(&time.parts), [18, 19, 20, 20, 0, 2, 20, 1]);
        // A team without stages: its lead reads it.
        let plain = task(
            3,
            "dev",
            &[],
            &[
                (0, "claimed", ""),
                (5, "status", "claimed → review"),
                (9, "status", "review → done"),
            ],
        );
        let (time, _) = of(&[&plain], &[], 100 * MIN);
        assert_eq!(minutes(&time.parts), [5, 0, 0, 0, 0, 4, 0, 0]);
    }

    /// Two stages, a reviewer each: every one is waited for by itself.
    #[test]
    fn each_stages_reviewer_is_waited_for_on_its_own() {
        let t = task(
            4,
            "dev",
            &[],
            &[
                (0, "assigned", "aaaa"),
                (10, "status", "claimed → review"),
                (10, "stage", "check, by any implementer"),
                (40, "stage", "final, by the reviewer role"),
                (90, "status", "review → done"),
            ],
        );
        let read = |id: u64, at: i64| Task {
            id,
            review_of: Some(4),
            started_at: Some(at * MIN),
            ..Default::default()
        };
        let (check, last) = (read(5, 15), read(6, 60));
        let (time, _) = of(&[&t], &[&check, &last], 99 * MIN);
        assert_eq!(minutes(&time.parts), [10, 0, 0, 25, 55, 0, 0, 0]);
    }

    #[test]
    fn the_longest_row_is_what_builds_on_one_another() {
        let mut all = [
            done(task(1, "tv", &[], &[]), 0, 60),
            done(task(2, "tv", &[1], &[]), 60, 180),
            task(3, "tv", &[2], &[]),
            task(4, "tv", &[3], &[]),
            done(task(5, "phone", &[1], &[]), 60, 70),
            task(6, "phone", &[5], &[]),
            task(7, "phone", &[], &[]),
        ];
        all[2].started_at = Some(180 * MIN);
        let of: Vec<&Task> = all.iter().collect();
        let r = row(&of, 210 * MIN).unwrap();
        assert_eq!(r.tasks, [1, 2, 3, 4]);
        assert_eq!((r.left, r.role.as_deref()), (2, Some("tv")));
        // 90 minutes each so far: 60 left of the one under way, 90 for the next.
        assert_eq!(r.left_ms, Some(150 * MIN));
        // A cancelled one holds nobody up any more.
        all[2].status = TaskStatus::Cancelled;
        let of: Vec<&Task> = all.iter().collect();
        let r = row(&of, 210 * MIN).unwrap();
        assert_eq!(r.tasks, [1, 5, 6]);
        assert_eq!(r.role, None, "of two roles");
        assert_eq!(row(&[], 0), None);
        // A file that goes round in a circle ends all the same.
        let round = [task(1, "a", &[2], &[]), task(2, "a", &[1], &[])];
        assert!(row(&round.iter().collect::<Vec<_>>(), 0).is_some());
    }

    #[test]
    fn a_lead_hears_of_a_long_row_as_it_writes_it() {
        let mut all: Vec<Task> = (1..=6)
            .map(|id| task(id, "tv", if id == 1 { &[] } else { &[0] }, &[]))
            .collect();
        for t in all.iter_mut().skip(1) {
            t.depends_on = vec![t.id - 1];
        }
        assert_eq!(row_note(&all, 4), None, "four are no long row");
        let note = row_note(&all, 5).unwrap();
        assert!(
            note.starts_with(
                "With task 5, 5 tasks run one after the other, all for tv (1 → 2 → 3 → 4 → 5): \
                 each waits"
            ),
            "{note}"
        );
        // What is done holds nobody up any more.
        let mut later = all.clone();
        later[0].status = TaskStatus::Done;
        assert_eq!(row_note(&later, 5), None);
        assert!(row_note(&later, 6).unwrap().contains("(2 → 3 → 4 → 5 → 6)"));
        // One beside them is in no row, one of another goal is not counted.
        all.push(task(7, "phone", &[], &[]));
        assert_eq!(row_note(&all, 7), None);
        let mut elsewhere = task(8, "tv", &[6], &[]);
        elsewhere.goal_id = Some(2);
        all.push(elsewhere);
        assert_eq!(row_note(&all, 8), None);
        assert_eq!(row_note(&all, 99), None);
    }
}
