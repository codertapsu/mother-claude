//! Goals: what a set of tasks is for, its plan, its final review and how it finishes.

use super::*;

/// Where a goal is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GoalStatus {
    /// Its tasks are written and under way.
    Active,
    /// Its tasks have ended, and its report says what came of it.
    Done,
    Cancelled,
    /// Being planned: the lead writes its tasks. (An unknown status read
    /// from a newer version's board reads as this.)
    #[default]
    #[serde(other)]
    Planning,
}

impl GoalStatus {
    pub fn ended(self) -> bool {
        matches!(self, Self::Done | Self::Cancelled)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Planning => "planning",
            Self::Active => "active",
            Self::Done => "done",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "planning" => Self::Planning,
            "active" => Self::Active,
            "done" => Self::Done,
            "cancelled" => Self::Cancelled,
            _ => return None,
        })
    }
}

/// What a goal's final review takes next ([`Board::open_final_review`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum FinalStep {
    /// A round at the stage `at` (its place in
    /// [`ReviewRule::final_stages`]), in `round`.
    Round { at: usize, round: u8 },
    /// Its stage's review task again: the last one ended without its
    /// verdict.
    Child,
}

/// The roles that did goal `goal`'s work: those of its tasks done, but
/// reviews — Mother Claude's own, and the checks a lead had written (class
/// `review`): who only read a goal's pieces may still read the whole.
pub(super) fn did_work(tasks: &[Task], goal: u64) -> Vec<&str> {
    let check = |t: &Task| t.is_review() || t.class.as_deref() == Some("review");
    let mut roles: Vec<&str> = tasks
        .iter()
        .filter(|t| t.goal_id == Some(goal) && !check(t) && t.status == TaskStatus::Done)
        .filter_map(|t| t.role.as_deref())
        .collect();
    roles.sort_unstable();
    roles.dedup();
    roles
}

/// A goal: what a set of tasks is for. The team's brief is its first; the
/// lead and the user set more.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Goal {
    pub id: u64,
    pub title: String,
    /// What it is for, and what done looks like.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub brief: String,
    pub status: GoalStatus,
    /// The goals it comes after: its tasks start once each of them is done
    /// ([`WaitKind::After`]), and its base is read then. Its plan may be
    /// written and approved meanwhile.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub after: Vec<u64>,
    /// Where its plan is written: a path in the repository, which Mother
    /// Claude shows and never reads.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub plan_ref: Option<String>,
    /// What came of it: a goal is done with one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub report: Option<String>,
    /// Since when its plan waits for the user's approval (the lead asked:
    /// the team's plans are the user's to approve).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asked_at: Option<i64>,
    /// Where its work starts: the tip of the team's branch when its plan was
    /// first approved — or, for a goal that comes after others, once they
    /// were all done, so their change never counts as its own (what a
    /// review of the whole goal compares with).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
    /// Its final review, once Mother Claude opened it (docs/TEAMS.md
    /// "Finishing a goal").
    #[serde(skip_serializing_if = "Option::is_none")]
    pub review: Option<GoalReview>,
    /// How it was closed as done: its finish step, as Mother Claude found
    /// it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub finish: Option<Finished>,
    /// What the lead asked the user about it, and their answers
    /// ([`Question`]): what was agreed.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub questions: Vec<Question>,
    /// What the lead would change in the team after it, given with its
    /// close ([`Suggestion`]): the user applies each, or not.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub suggestions: Vec<Suggestion>,
    /// What the checks on its whole change made and brought here, each
    /// check's newest ([`Package`]).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub packages: Vec<Package>,
    /// The task of the leading team it is ([`GoalFrom`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<GoalFrom>,
    /// The leading lead passed what it waits for — its plan's approval, its
    /// questions — on to the user: theirs to answer until nothing of it
    /// waits.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub for_user: bool,
    pub created_by: String,
    pub created_at: i64,
    pub updated_at: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<i64>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub history: Vec<HistoryEntry>,
    /// The revision of its plan while it is in planning ([`plan_rev`]), on
    /// the goals the screens are given ([`Board::shown_goal`]): computed
    /// at each read, never kept, and what an approval names (`planRev`).
    #[serde(skip_deserializing, skip_serializing_if = "Option::is_none")]
    pub plan_rev: Option<String>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl Goal {
    /// A user set it (the dashboard, a phone, a team's start), not a
    /// session or Mother Claude.
    pub fn by_user(&self) -> bool {
        self.created_by.starts_with("user (")
    }

    pub(super) fn log(&mut self, at: i64, by: &str, action: &str, detail: Option<String>) {
        log_to(&mut self.history, at, by, action, detail);
        self.updated_at = at;
    }
}

/// A goal's final review (docs/TEAMS.md "Finishing a goal"): opened by
/// Mother Claude once the goal's tasks have ended, one of them done, in the
/// stages its team reviews a goal in ([`ReviewRule::final_stages`]), on the
/// whole change — from where the goal's work started to the tip of the
/// team's branch.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GoalReview {
    /// The stage it is at, as a task's review keeps one: its reviewer, its
    /// round (1, and one more each time it opens again after the changes
    /// it asked for), its review task, a ruling due. Once it asked for
    /// changes it keeps the stage that asked; approved, its last.
    pub at: ReviewState,
    pub state: FinalState,
    /// Where the goal's work started ([`Goal::base`]), and the tip of the
    /// team's branch when this round opened — then where it was at the
    /// latest verdict, the commit that stage read: the change it reviews,
    /// and once approved, the commit the review approved.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub head: Option<String>,
    /// When this round opened: work of the goal that ends later opens
    /// another.
    pub opened_at: i64,
    /// When its last stage approved it: the finish step may begin.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub approved_at: Option<i64>,
    /// The verdicts it got, the last [`MAX_VERDICTS`].
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub verdicts: Vec<Verdict>,
    /// Mother Claude's run of the checks on the whole change for this
    /// round (docs/TEAMS.md "Checks"), its `commit` the one it ran at: the
    /// round's review task opens, and its verdicts are taken, once it has
    /// ended — a pass is the goal's verified evidence, a failure asks for
    /// changes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gate: Option<GateRun>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl GoalReview {
    /// Its checks on the whole change wait for their turn, or run: its
    /// round goes on once they have ended.
    pub fn checks_pending(&self) -> bool {
        self.gate.as_ref().is_some_and(|g| g.state.pending())
    }

    /// The changes it asks for are its checks': their run on the whole
    /// change failed, after its last verdict.
    pub fn checks_failed(&self) -> bool {
        self.state == FinalState::Changes
            && self.gate.as_ref().is_some_and(|g| {
                g.state.failed()
                    && g.ended_at.unwrap_or(0) >= self.verdicts.last().map_or(0, |v| v.at)
            })
    }
}

/// Where a goal's final review stands.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FinalState {
    /// A verdict asked for changes: the lead writes the fix tasks, and the
    /// review opens again at the stage that asked once they have ended.
    Changes,
    /// Every stage approved it: the lead does the finish step and closes
    /// the goal.
    Approved,
    /// It waits at its stage for a verdict. (A state a newer version
    /// writes reads as this: it asks rather than goes ahead.)
    #[default]
    #[serde(other)]
    Open,
}

impl FinalState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Changes => "changes",
            Self::Approved => "approved",
        }
    }
}

/// How a goal was closed as done: its finish step, as Mother Claude found
/// it (docs/TEAMS.md "Finishing a goal").
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Finished {
    pub step: FinishStep,
    /// Where its work ended: the commit its final review approved, else,
    /// where its finish step reads it or it is for another team, the tip of
    /// the team's branch when it closed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub commit: Option<String>,
    /// The branch its work was merged into, or its pull request opened
    /// against.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    /// A merge Mother Claude found: that branch's tip, which holds
    /// `commit`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_tip: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub merged: bool,
    /// Its pull request, as the lead gave it: Mother Claude does not check
    /// it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pull_request: Option<String>,
    /// With a pull request: whether the team's branch was pushed at
    /// `commit`, as the home repository knows it ([`PushCheck`], never
    /// asked over the network); none when it could not be read or that
    /// repository knows of no push.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pushed: Option<bool>,
    /// The remote-tracking branch read (`origin/team/login`), and its tip
    /// then (none: no such branch here).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pushed_ref: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pushed_tip: Option<String>,
    pub at: i64,
    pub by: String,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// What Mother Claude read for a goal of a team that merges when it is
/// closed ([`GoalRule::merged`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MergeCheck {
    /// The commit the target must hold: the one the goal's final review
    /// approved, else the tip of the team's branch.
    pub commit: String,
    /// The target branch's tip here; none when it does not exist.
    pub target_tip: Option<String>,
    /// The target holds `commit` (`code::contains`).
    pub holds: bool,
}

/// What Mother Claude read for a goal of a team that opens a pull request
/// when it is closed ([`GoalRule::pushed`]): where the team's branch was
/// last pushed, as the home repository knows it (`code::pushed_tip`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PushCheck {
    /// The commit that should be there: the one the goal's final review
    /// approved, else the tip of the team's branch.
    pub commit: String,
    /// The remote-tracking branch read (`origin/team/login`).
    pub tracking: String,
    /// Its tip here; none when there is no such branch.
    pub tip: Option<String>,
}

/// A goal in a list (`team_status`), its tasks counted.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GoalRow {
    pub id: u64,
    pub title: String,
    pub status: GoalStatus,
    /// Its plan waits for the user's approval since then.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asked_at: Option<i64>,
    /// Its tasks, reviews left out: all of them, the ones that have not
    /// ended, the done ones.
    pub tasks: usize,
    pub open: usize,
    pub done: usize,
    /// Where its final review stands, and the stage it waits at while it is
    /// open.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub review: Option<FinalState>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stage: Option<String>,
    /// Its questions that wait for the user's answer.
    #[serde(skip_serializing_if = "is_zero_usize")]
    pub questions: usize,
    /// The goals it comes after.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub after: Vec<u64>,
}

fn is_zero_usize(n: &usize) -> bool {
    *n == 0
}

/// The title of a goal made from a brief: its first line that says
/// something, cut short.
pub fn title_of(brief: &str) -> String {
    let line = brief
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or_default();
    clean(line, GOAL_TITLE_FROM_BRIEF)
}

/// Whether the board keeps `brief` whole, as somebody wrote it.
pub fn brief_fits(brief: &str) -> Result<(), BoardError> {
    fits("The brief", brief, BRIEF_MAX)
}

/// A plan's place as a goal keeps it: one line, at most [`PLAN_REF_MAX`]
/// characters; empty: none.
pub(super) fn plan_ref(raw: &str) -> Result<Option<String>, BoardError> {
    fits("The plan's place (planRef)", raw, PLAN_REF_MAX)?;
    let p = clean(raw, PLAN_REF_MAX);
    if p.contains(['\n', '\t']) {
        return Err(BoardError::Invalid(
            "planRef is where the plan is written in the repository: a path, on one line.".into(),
        ));
    }
    Ok((!p.is_empty()).then_some(p))
}

/// A pull request's address as a goal keeps it: an `https` address on one
/// line, at most [`PULL_REQUEST_MAX`] characters.
pub(super) fn pull_request_of(raw: &str) -> Result<String, BoardError> {
    let p = raw.trim();
    let ok = p.len() <= PULL_REQUEST_MAX
        && p.len() > "https://".len()
        && p.starts_with("https://")
        && !p.chars().any(|c| c.is_whitespace() || c.is_control());
    match ok {
        true => Ok(p.to_string()),
        false => Err(BoardError::Invalid(
            "pullRequest is the pull request's address: https://…, on one line.".into(),
        )),
    }
}

/// How goal `goal` closes (done): its finish step as `rule` found it.
pub(super) fn finished(
    goal: &Goal,
    rule: &GoalRule,
    pull_request: Option<String>,
    now: i64,
    by: &str,
) -> Finished {
    let approved = goal
        .review
        .as_ref()
        .filter(|r| r.state == FinalState::Approved)
        .and_then(|r| r.head.clone());
    let merged = rule
        .merged
        .as_ref()
        .filter(|m| m.holds && approved.as_ref().is_none_or(|a| *a == m.commit));
    let push = rule.pushed.as_ref().filter(|_| pull_request.is_some());
    let pushed = push.and_then(|p| {
        let tip = p.tip.as_deref()?;
        Some(tip == approved.as_deref().unwrap_or(&p.commit))
    });
    Finished {
        step: rule.finish,
        pushed,
        pushed_ref: push.map(|p| p.tracking.clone()),
        pushed_tip: push.and_then(|p| p.tip.clone()),
        commit: approved
            .or_else(|| rule.merged.as_ref().map(|m| m.commit.clone()))
            .or_else(|| push.map(|p| p.commit.clone()))
            .or_else(|| {
                // What the team it is for takes: from a copy, or as the
                // version the whole application is checked with.
                rule.base.clone().filter(|_| goal.from.is_some())
            }),
        target: rule
            .target
            .clone()
            .filter(|_| matches!(rule.finish, FinishStep::Merge | FinishStep::Pr)),
        target_tip: merged.and_then(|m| m.target_tip.clone()),
        merged: merged.is_some(),
        pull_request,
        at: now,
        by: by.to_string(),
        extra: BTreeMap::new(),
    }
}

/// How a goal's history says it closed.
pub(super) fn finish_line(f: &Finished) -> String {
    let target = f.target.as_deref().unwrap_or("its target");
    let at = f
        .commit
        .as_deref()
        .map(|c| format!(" at {}", short_commit(c)))
        .unwrap_or_default();
    match (f.step, f.merged, &f.pull_request) {
        (_, true, _) => format!("merged into {target}{at}, which Mother Claude checked"),
        (_, false, Some(p)) => format!(
            "pull request {p}, as named (Mother Claude does not check it){}",
            pushed_words(f)
        ),
        (FinishStep::Merge, false, None) => format!("closed without a merge into {target} found"),
        (FinishStep::Pr, false, None) => "closed without a pull request named".to_string(),
        (FinishStep::Keep, false, None) => format!("its work stays on the team's branch{at}"),
        (FinishStep::HandOver, false, None) => {
            format!("its work{at} goes to the team it is for, which reviews it")
        }
    }
}

/// Where a pull request's branch was found, as a goal's history says it:
/// "; origin/team/x is at aaaaaaaaaaaa here, the commit it closed at";
/// nothing when it was not read.
fn pushed_words(f: &Finished) -> String {
    let Some(r) = f.pushed_ref.as_deref() else {
        return String::new();
    };
    let at = f.commit.as_deref().map(short_commit).unwrap_or_default();
    match (f.pushed, f.pushed_tip.as_deref()) {
        (Some(true), _) => format!("; {r} is at {at} here, the commit it closed at"),
        (Some(false), Some(tip)) => format!(
            "; {r} is at {} here, not at {at}, the commit it closed at",
            short_commit(tip)
        ),
        _ => format!("; there is no {r} here: Mother Claude cannot tell whether {at} was pushed"),
    }
}

/// What happened to a goal (one operation can do several things).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum GoalChangeKind {
    Created,
    /// Its title, brief or plan changed.
    Edited,
    /// Its report changed.
    Reported,
    /// Its status changed ([`GoalChange::before`] → its status now):
    /// planning → active is its plan approved.
    Status,
    /// The lead asked for its plan's approval: from the user, or from the
    /// lead of the team that leads.
    Asked,
    /// The user sent its plan back, with what to change (its history's
    /// last line).
    SentBack,
    /// The lead or the user recorded a ruling on it (its history's last
    /// `ruling` line).
    Ruled,
    /// Its final review opened a round, or went on to its next stage
    /// ([`GoalReview::at`]).
    FinalReview,
    /// Its final review got a verdict (its last).
    Verdict,
    /// Its final review approved it: the finish step is the lead's.
    Approved,
    /// Its final review asked for changes: the lead writes the fix tasks.
    FixesAsked,
    /// Its final review asked for changes again: it waits for the lead's
    /// ruling.
    RulingDue,
    /// The lead asked the user questions on it ([`GoalChange::questions`]).
    Questions,
    /// The user answered one of its questions.
    Answered,
    /// The lead took questions back unanswered.
    Withdrawn,
    /// The lead's questions took back the approval its plan waited for: it
    /// is asked again once they are answered.
    Unasked,
    /// The leading lead passed what it waits for on to the user
    /// ([`Goal::for_user`]).
    PassedOn,
    /// The team it is for asked for changes, or wants it after all: it is
    /// open again ([`GoalFrom::asked`]).
    HandedBack,
    /// That team changed files the application's teams share
    /// ([`GoalFrom::shared`]).
    SharedChanged,
    /// What it comes after changed ([`Goal::after`]).
    Ordered,
    /// The checks on its whole change passed: its final review goes on.
    ChecksPassed,
    /// The checks on its whole change failed: its final review asks for
    /// changes, and the lead writes the fix tasks.
    ChecksFailed,
    /// The checks on its whole change were cancelled or could not run:
    /// its final review goes on without them.
    ChecksSkipped,
    /// The lead closed it with suggestions for its team
    /// ([`Goal::suggestions`]).
    Suggested,
    /// The user applied or dismissed one of its suggestions.
    SuggestionDecided,
}

/// What a goal's changes take on the board's team (`delegation::goal_rule`):
/// who approves its plan (its template's `approvals.plan`) and what an
/// approval records; whether a final review stands before the lead closes
/// it, and its finish step (docs/TEAMS.md "Finishing a goal").
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GoalRule {
    /// The user approves plans: the lead's `active` asks them.
    pub by_user: bool,
    /// The tip of the team's branch: a goal's base once its plan is
    /// approved.
    pub base: Option<String>,
    /// The team reviews a goal as a whole ([`ReviewRule::final_stages`]):
    /// the lead closes one only once its final review approved it.
    pub final_review: bool,
    /// What the lead does with its work then, the team's branch and the
    /// branch that takes the work (`integration.finish`, `branch`,
    /// `target`).
    pub finish: FinishStep,
    pub branch: Option<String>,
    pub target: Option<String>,
    /// For a merge, read when a goal is closed (done).
    pub merged: Option<MergeCheck>,
    /// For a pull request, read when a goal is closed (done).
    pub pushed: Option<PushCheck>,
}

/// A goal after an operation, and what the operation did.
#[derive(Debug, Clone, PartialEq)]
pub struct GoalChange {
    pub goal: Goal,
    pub kinds: Vec<GoalChangeKind>,
    pub actor: Actor,
    /// Its status before.
    pub before: GoalStatus,
    /// What it did to tasks: a cancelled goal's open tasks are cancelled.
    pub tasks: Vec<Change>,
    /// The questions it asked, answered or withdrew, by their numbers.
    pub questions: Vec<u64>,
}

impl GoalChange {
    pub fn is(&self, k: GoalChangeKind) -> bool {
        self.kinds.contains(&k)
    }
}

/// A new goal.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GoalDraft {
    pub title: String,
    pub brief: String,
    pub plan_ref: Option<String>,
    /// `planning` (the default) or `active`.
    pub status: Option<GoalStatus>,
    /// The goals it comes after ([`Goal::after`]).
    pub after: Vec<u64>,
    /// The task of a leading team it is: Mother Claude's to say.
    #[serde(skip)]
    pub from: Option<GoalFrom>,
}

/// A change to a goal. Absent fields are left alone; an empty `planRef` or
/// `report` takes it away.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GoalPatch {
    pub title: Option<String>,
    pub brief: Option<String>,
    pub status: Option<GoalStatus>,
    pub plan_ref: Option<String>,
    pub report: Option<String>,
    /// What the lead or the user decided about it ([`Decision`]).
    pub ruling: Option<Ruling>,
    /// The pull request its work went to, given when it is closed (done):
    /// an `https` address.
    pub pull_request: Option<String>,
    /// With an approval (status active, from planning): the revision of
    /// the plan its giver read ([`plan_rev`]), refused once that plan has
    /// changed (`plan_changed`). None: the plan as it is, as before.
    pub plan_rev: Option<String>,
    /// The goals it comes after, all of them ([`Goal::after`]): empty, none.
    pub after: Option<Vec<u64>>,
    /// With its close (status done), the lead's: what it would change in
    /// the team ([`Suggestion`]). Only the lead gives them.
    pub suggestions: Option<Vec<SuggestionDraft>>,
}

/// The revision of a goal's plan, which an approval names (`planRev`): a
/// hash of its brief, its plan's place and the packets of its tasks that
/// were not cancelled — what the one who approves it read. Computed at
/// each read, never kept.
pub fn plan_rev<'a>(goal: &Goal, work: impl Iterator<Item = &'a Task>) -> String {
    let tasks: Vec<Value> = work
        .filter(|t| t.status != TaskStatus::Cancelled)
        .map(|t| {
            let mut packet = serde_json::json!({
                "id": t.id,
                "title": t.title,
                "goal": t.goal,
                "role": t.role,
                "kind": t.kind,
                "class": t.class,
                "priority": t.priority,
                "acceptance": t.acceptance,
                "files": t.files,
                "constraints": t.constraints,
                "dependsOn": t.depends_on,
            });
            // Only when there are any: a plan without them keeps the
            // revision it had.
            if !t.deliverables.is_empty() {
                packet["deliverables"] = serde_json::json!(t.deliverables);
            }
            if let Some(team) = &t.team {
                packet["team"] = serde_json::json!(team.id);
            }
            packet
        })
        .collect();
    let plan = serde_json::json!({ "brief": goal.brief, "planRef": goal.plan_ref, "tasks": tasks });
    let hash = crate::claude::secrets::sha256_hex(plan.to_string().as_bytes());
    hash[..16].to_string()
}

impl Board {
    // ─────────────────────── a goal's final review ───────────────────────

    /// Goal `g`'s work: its tasks but reviews.
    pub(super) fn work_of(&self, g: u64) -> impl Iterator<Item = &Task> {
        self.tasks
            .iter()
            .filter(move |t| t.goal_id == Some(g) && !t.is_review())
    }

    /// The goal a final review task reviews.
    pub fn reviewed_goal(&self, id: u64) -> Option<u64> {
        self.get(id).and_then(|t| t.review_of_goal)
    }

    /// The revision of goal `g`'s plan ([`plan_rev`]).
    pub fn plan_rev(&self, g: u64) -> Option<String> {
        self.goal(g).map(|goal| plan_rev(goal, self.work_of(g)))
    }

    /// `goal` as the screens are given it: with its plan's revision while
    /// it is in planning ([`Goal::plan_rev`]).
    pub fn shown_goal(&self, goal: &Goal) -> Goal {
        let mut out = goal.clone();
        out.extra.remove("planRev");
        out.plan_rev =
            (goal.status == GoalStatus::Planning).then(|| plan_rev(goal, self.work_of(goal.id)));
        out
    }

    /// The stages `goal`'s final review goes through under `rule`, in order:
    /// the team's for it ([`ReviewRule::final_stages_for`]), without the ones
    /// for final reviews alone that are for other work than its done tasks
    /// were ([`super::super::templates::Stage::takes_goal`]). The one it
    /// stands at stays, whatever became of its tasks since.
    pub fn final_stages(
        &self,
        goal: &Goal,
        rule: &ReviewRule,
    ) -> Vec<super::super::templates::Stage> {
        let at = goal.review.as_ref().map(|r| r.at.stage.as_str());
        let done = || {
            let done = self.work_of(goal.id);
            let done = done.filter(|t| t.status == TaskStatus::Done);
            done.map(|t| t.class.as_deref())
        };
        let mut out = rule.final_stages_for(goal);
        out.retain(|s| Some(s.id.as_str()) == at || s.takes_goal(done()));
        out
    }

    /// What goal `g`'s final review takes next (docs/TEAMS.md "Finishing a
    /// goal"), if anything: nothing while the goal is not active, its team
    /// reviews no goal, a task of its work is open or waits to be merged,
    /// or none of them is done.
    pub(super) fn final_step(&self, g: u64, rule: &ReviewRule) -> Option<FinalStep> {
        let goal = self.goal(g).filter(|x| x.status == GoalStatus::Active)?;
        let stages = self.final_stages(goal, rule);
        if stages.is_empty() {
            return None;
        }
        let mut done = false;
        let mut last = 0;
        for t in self.work_of(g) {
            // Open, or done and not in the team's code yet: a review now
            // would read a change that lacks it.
            if !t.status.ended() || t.unmerged().is_some() {
                return None;
            }
            done |= t.status == TaskStatus::Done;
            last = last.max(t.ended_at.unwrap_or(t.updated_at));
        }
        if !done {
            return None;
        }
        let at = |id: &str| stages.iter().position(|s| s.id == id).unwrap_or(0);
        let Some(r) = &goal.review else {
            return Some(FinalStep::Round { at: 0, round: 1 });
        };
        let round = r.at.round.max(1);
        match r.state {
            // Work ended since this round opened: its stage reads the change
            // as it is now.
            FinalState::Open if last > r.opened_at => Some(FinalStep::Round {
                at: at(&r.at.stage),
                round,
            }),
            // Its checks on the whole change come first.
            FinalState::Open if r.checks_pending() => None,
            FinalState::Open => {
                let open =
                    r.at.child
                        .and_then(|c| self.get(c))
                        .is_some_and(|c| !c.status.ended());
                let by_role = matches!(r.at.reviewer, Reviewer::Role | Reviewer::Kind);
                (by_role && !open).then_some(FinalStep::Child)
            }
            // The fixes it asked for have ended: the stage that asked reads
            // them, a round on.
            FinalState::Changes => {
                let asked = r.verdicts.last().map_or(r.opened_at, |v| v.at);
                // Its checks' failure asked for them, when it did.
                let asked = r
                    .gate
                    .as_ref()
                    .filter(|g| g.state.failed())
                    .and_then(|g| g.ended_at)
                    .map_or(asked, |e| e.max(asked));
                (last > asked).then(|| FinalStep::Round {
                    at: at(&r.at.stage),
                    round: round.saturating_add(1),
                })
            }
            // Work ended after it was approved: every stage reads it again.
            FinalState::Approved => (last > r.approved_at.unwrap_or(r.opened_at))
                .then_some(FinalStep::Round { at: 0, round }),
        }
    }

    /// The goals whose final review has a step to take: the loop reads
    /// where the team's branch is for each, then takes it
    /// ([`Self::open_final_review`]).
    pub fn final_reviews_due(&self, rule: &ReviewRule) -> Vec<u64> {
        self.goals
            .iter()
            .filter(|g| g.status == GoalStatus::Active)
            .filter(|g| self.final_step(g.id, rule).is_some())
            .map(|g| g.id)
            .collect()
    }

    /// Mother Claude takes the next step of goal `g`'s final review, when it
    /// has one (docs/TEAMS.md "Finishing a goal"): a round opens — at the
    /// first stage, at the one whose changes were fixed, or at the one it
    /// was at when more of its work ended — on the change from the goal's
    /// base to `head` (the tip of the team's branch now), with a review
    /// task when a role or a kind reviews there; or the stage's review task
    /// opens again after one ended without its verdict. The change names
    /// the review task it opened.
    pub fn open_final_review(
        &mut self,
        g: u64,
        rule: &ReviewRule,
        head: Option<String>,
        now: i64,
    ) -> Option<GoalChange> {
        self.open_final_review_with(g, rule, head, None, now)
    }

    /// [`Self::open_final_review`], with what the whole change touched
    /// (`changed`: Mother Claude's read of the goal's base to `head`, for
    /// its checks that name files; `None`: not read). A round of a team
    /// whose checks run on the whole change (`GateRule::whole_steps`)
    /// queues their run first ([`GoalReview::gate`]), and its review task
    /// opens once the run has ended ([`Self::whole_ended`]).
    pub fn open_final_review_with(
        &mut self,
        g: u64,
        rule: &ReviewRule,
        head: Option<String>,
        changed: Option<&Changed>,
        now: i64,
    ) -> Option<GoalChange> {
        let step = self.final_step(g, rule)?;
        let goal = self.goal(g)?.clone();
        let stages = self.final_stages(&goal, rule);
        let mut review = goal.review.clone().unwrap_or_default();
        let mut kinds = Vec::new();
        if let FinalStep::Round { at, round } = step {
            let did = did_work(&self.tasks, g);
            review.at = rule.state_of(&stages[at], &did, round);
            review.state = FinalState::Open;
            review.base = goal.base.clone();
            review.head = head;
            review.opened_at = now;
            review.approved_at = None;
            // Its checks on the whole change run first.
            let steps = rule
                .gate
                .as_ref()
                .map(|r| r.whole_steps(changed))
                .unwrap_or_default();
            review.gate = (!steps.is_empty())
                .then(|| GateRun::queued(review.gate.as_ref(), steps, false, now));
            kinds.push(GoalChangeKind::FinalReview);
        }
        let mut tasks = Vec::new();
        if matches!(review.at.reviewer, Reviewer::Role | Reviewer::Kind) && !review.checks_pending()
        {
            let stage = stages.iter().find(|s| s.id == review.at.stage);
            let child = self.final_child(&goal, &review.at, stage, None, now);
            review.at.child = Some(child.id);
            tasks.push(Change {
                task: child,
                kinds: vec![ChangeKind::Created],
                actor: Actor::System,
                before: TaskStatus::Todo,
                held_by: None,
            });
        }
        let line = match review.gate.as_ref().filter(|_| review.checks_pending()) {
            Some(run) => format!(
                "{} — Mother Claude runs {} on the whole change first",
                stage_line(&review.at),
                run.named()
            ),
            None => stage_line(&review.at),
        };
        let goal = self.goal_mut(g).ok()?;
        if !kinds.is_empty() {
            goal.log(now, SYSTEM, "final review", Some(line));
        }
        goal.review = Some(review);
        goal.updated_at = now;
        let change = GoalChange {
            goal: goal.clone(),
            kinds,
            actor: Actor::System,
            before: GoalStatus::Active,
            tasks,
            questions: Vec::new(),
        };
        self.prune();
        Some(change)
    }

    /// The review task of goal `goal`'s final review at `st`: a task of
    /// class `review` for the stage's role or kind, in the goal and at its
    /// most urgent task's priority, saying what the stage looks at — and
    /// how the checks on the whole change went (`checks`: this round's
    /// run, ended).
    pub(super) fn final_child(
        &mut self,
        goal: &Goal,
        st: &ReviewState,
        stage: Option<&super::super::templates::Stage>,
        checks: Option<&GateRun>,
        now: i64,
    ) -> Task {
        let g = goal.id;
        let by = st.by.clone().unwrap_or_default();
        let round = match st.round {
            0 | 1 => String::new(),
            r => format!(", round {r}"),
        };
        let priority = self.work_of(g).map(|t| t.priority).min().unwrap_or(1);
        let id = self.next_id.max(1);
        let mut child = Task {
            id,
            title: clean(
                &format!("Final review of goal {g}: {}", goal.title),
                TITLE_MAX,
            ),
            goal: format!(
                "Review the whole change of goal {g} at stage {}{round}: does it do what the \
                 goal's brief asks, and is it right as a whole?{}{}{} Give your verdict with \
                 task_review {{\"goal\": {g}}}.",
                st.stage,
                looks_at(stage),
                checks.map(checks_words).unwrap_or_default(),
                checks.map(|x| goal.made_words(x.run)).unwrap_or_default()
            ),
            role: (st.reviewer == Reviewer::Role).then(|| by.clone()),
            kind: (st.reviewer == Reviewer::Kind).then(|| by.clone()),
            class: Some("review".into()),
            goal_id: Some(g),
            priority,
            status: TaskStatus::Todo,
            review_of_goal: Some(g),
            created_at: now,
            updated_at: now,
            created_by: SYSTEM.to_string(),
            ..Default::default()
        };
        child.log(
            now,
            SYSTEM,
            "created",
            Some(format!(
                "for {}, to review goal {g} at stage {}",
                child.for_whom().unwrap_or_default(),
                st.stage
            )),
        );
        let want = self.wait_facts().wanted(&child);
        set_wait(&mut child, want, now);
        self.next_id = id + 1;
        self.tasks.push(child.clone());
        child
    }

    /// A verdict on goal `g`'s whole change at the stage its final review
    /// waits at (docs/TEAMS.md "Finishing a goal"): from the session that
    /// holds the stage's review task, from the lead at the lead's stage or
    /// when a ruling is due, from the user at any stage. Approve: the next
    /// stage, or approved — the finish step is the lead's. Changes: the lead
    /// writes the fix tasks, and the review opens again at this stage once
    /// they have ended; past [`FINAL_FIX_ROUNDS`] a reviewer's changes wait
    /// here for the lead's ruling instead, and the lead's verdict then — or
    /// its own changes — carries one. Once changes were asked for, the lead
    /// may rule that none is needed — its approval, with a ruling — unless
    /// the user asked for them; the user may approve the change as it is.
    /// `head` is where the team's branch is as the verdict is given — what
    /// the stage read, since the goal's diff reads the branch as it is: the
    /// verdict keeps it, and so does the review, so the commit the review
    /// approved is the one its last stage read (none: the round's own).
    /// The change names the review task its holder closed.
    pub fn review_goal(
        &mut self,
        g: u64,
        draft: VerdictDraft,
        actor: &Actor,
        rule: &ReviewRule,
        head: Option<String>,
        now: i64,
    ) -> Result<GoalChange, BoardError> {
        let goal = self.goal(g).ok_or(BoardError::NoGoal(g))?;
        if goal.status != GoalStatus::Active {
            return Err(BoardError::Conflict(format!(
                "Goal {g} is {}: it has no final review to give a verdict in.",
                goal.status.as_str()
            )));
        }
        let Some(review) = goal.review.clone() else {
            return Err(BoardError::Conflict(format!(
                "Goal {g}'s final review has not opened: Mother Claude opens it once the goal's \
                 tasks have ended, one of them done."
            )));
        };
        if review.checks_pending() {
            return Err(BoardError::Conflict(checks_run(
                g,
                &review,
                matches!(actor, Actor::User(_)),
            )));
        }
        let busy: Vec<u64> = self
            .work_of(g)
            .filter(|t| !t.status.ended())
            .map(|t| t.id)
            .collect();
        if !busy.is_empty() {
            return Err(BoardError::Conflict(format!(
                "Goal {g} has work under way ({}): its final review goes on once it has ended.",
                tasks_named(&busy)
            )));
        }
        let lead = matches!(actor, Actor::Session { lead: true, .. });
        let user = matches!(actor, Actor::User(_));
        let leading = matches!(actor, Actor::Leading(_));
        let st = review.at.clone();
        // Who asked for changes may accept the change as it is after all;
        // the user always may, and only they once its checks failed.
        let asked = leading && st.reviewer == Reviewer::Leading;
        let may_accept = user || asked && !review.checks_failed();
        let child = st
            .child
            .and_then(|c| self.get(c))
            .filter(|c| !c.status.ended())
            .cloned();
        // Who may give it.
        let mut closes = None;
        match review.state {
            FinalState::Approved => {
                return Err(BoardError::Conflict(format!(
                    "Goal {g}'s final review approved it already: its finish step is the \
                     lead's, then team_goal {{\"id\": {g}, \"status\": \"done\", \"report\": …}}."
                )))
            }
            // A failing check is nobody's but the user's to overrule.
            FinalState::Changes if review.checks_failed() && !user => {
                let fix = match lead {
                    true => format!("write the fix tasks it needs (task_create with goalId {g})"),
                    false => "its lead writes the fix tasks it needs".to_string(),
                };
                return Err(BoardError::Denied(format!(
                    "The checks failed on goal {g}'s whole change: {fix}; once they have ended, \
                     the checks run again, then its final review at stage {}. Only your user can \
                     accept the change as it is.",
                    st.stage
                )));
            }
            FinalState::Changes if !lead && !may_accept => {
                return Err(BoardError::Denied(format!(
                    "Goal {g}'s final review asked for changes: the lead writes the fix tasks, and \
                     the review opens again at stage {} once they have ended.",
                    st.stage
                )))
            }
            // What the user, or the team it is for, asked for is not the
            // lead's to overrule.
            FinalState::Changes
                if lead && matches!(st.reviewer, Reviewer::User | Reviewer::Leading) =>
            {
                let who = match st.reviewer {
                    Reviewer::Leading => "The lead of the team it is for",
                    _ => "Your user",
                };
                return Err(BoardError::Denied(format!(
                    "{who} asked for changes in goal {g}'s final review: write the fix tasks \
                     it needs (task_create with goalId {g}); its review reads the change again at \
                     stage {} once they have ended.",
                    st.stage
                )));
            }
            FinalState::Changes if may_accept => {
                if draft.verdict.trim() != "approve" {
                    return Err(BoardError::Invalid(format!(
                        "Goal {g}'s final review asked for changes: the lead writes the fix tasks, \
                         and the review reads the change again at stage {} once they have ended. \
                         To accept the change as it is, approve it.",
                        st.stage
                    )));
                }
            }
            FinalState::Changes => {
                if draft.verdict.trim() != "approve" || draft.ruling.is_none() {
                    return Err(BoardError::Invalid(format!(
                        "Goal {g}'s final review asked for changes: write the fix tasks it needs \
                         (task_create with goalId {g}), and its review opens again once they have \
                         ended. Or rule that none is needed: task_review {{\"goal\": {g}, \
                         \"verdict\": \"approve\", \"ruling\": {{\"decided\": …, \"why\": …, \
                         \"costIfWrong\": …}}}}."
                    )));
                }
            }
            FinalState::Open => match st.reviewer {
                Reviewer::Role | Reviewer::Kind => {
                    let holds = child.as_ref().is_some_and(|c| {
                        c.status.held()
                            && actor.session().is_some()
                            && c.claimed_by.as_deref() == actor.session()
                    });
                    if holds {
                        closes = child;
                    } else if !user {
                        return Err(BoardError::Denied(match &child {
                            Some(c) if lead => format!(
                                "Goal {g}'s final review is at stage {} with {} (review task {}): \
                                 its verdict decides.",
                                st.stage,
                                st.who(),
                                c.id
                            ),
                            Some(c) => format!(
                                "Goal {g}'s final review at stage {} is task {}, which you do not \
                                 hold.",
                                st.stage, c.id
                            ),
                            None => format!(
                                "Goal {g}'s final review waits for its review task at stage {} \
                                 ({}): Mother Claude opens it.",
                                st.stage,
                                st.who()
                            ),
                        }));
                    }
                }
                Reviewer::Lead if !lead && !user => {
                    return Err(BoardError::Denied(match st.needs_ruling {
                        true => format!(
                            "Goal {g}'s final review waits for the lead's ruling at stage {}.",
                            st.stage
                        ),
                        false => format!(
                            "Goal {g}'s final review waits for the lead's verdict at stage {}.",
                            st.stage
                        ),
                    }))
                }
                Reviewer::Leading if !leading && !user => {
                    return Err(BoardError::Denied(format!(
                        "Goal {g}'s final review waits for the verdict of the lead of the team it \
                         is for (stage {}): Mother Claude asked them.",
                        st.stage
                    )))
                }
                Reviewer::User if !user => {
                    return Err(BoardError::Denied(format!(
                        "Goal {g}'s final review waits for your user's verdict at stage {}: they \
                         give it on the board.",
                        st.stage
                    )))
                }
                _ => {}
            },
        }
        // A verdict on the change its giver read: refused once the team's
        // branch has moved on from it.
        let now_at = head
            .as_deref()
            .filter(|h| is_oid(h))
            .or(review.head.as_deref());
        if let Some((read, now_at)) = moved_from(draft.head.as_deref(), now_at)? {
            let again = match (user, leading) {
                (true, _) => "Look at it again, then give your verdict.".to_string(),
                (_, true) => format!(
                    "Read it again (task_diff with its team and \"goal\": {g}) and give your \
                     verdict on it as it is, with that head."
                ),
                _ => format!(
                    "Read it again (task_diff {{\"goal\": {g}}}) and give your verdict on it as it \
                     is, with that head."
                ),
            };
            return Err(BoardError::Moved(format!(
                "Goal {g}'s change moved on since it was read: the verdict names {}, and the \
                 team's branch is at {} now. {again}",
                short_commit(&read),
                short_commit(now_at)
            )));
        }
        let (verdict, spec, findings, cannot_verify) = draft.checked()?;
        let ruling = match &draft.ruling {
            Some(r) => {
                may_rule(actor)?;
                Some(r.cleaned()?)
            }
            None => None,
        };
        // Changes asked for again: the work goes on only on the lead's
        // ruling.
        let past = rule.final_ruling_after(st.round.max(1));
        let ruling_due = st.needs_ruling || past && verdict == VerdictKind::Changes;
        if lead && ruling_due && ruling.is_none() {
            return Err(BoardError::Invalid(format!(
                "A ruling is due on goal {g}: its final review asked for changes again (round \
                 {}). Give your verdict with a ruling — what you decided, why, and what it costs \
                 if that is wrong (\"ruling\": {{\"decided\": …, \"why\": …, \"costIfWrong\": \
                 …}}).",
                st.round
            )));
        }
        let by_reviewer = closes.is_some();
        // Nothing is refused from here on.
        let by = actor.label();
        let stages = self.final_stages(goal, rule);
        let next = {
            let did = did_work(&self.tasks, g);
            stages
                .iter()
                .position(|s| s.id == st.stage)
                .and_then(|i| stages.get(i + 1))
                .map(|s| rule.state_of(s, &did, st.round))
        };
        // What this stage read: the branch as it is now (a commit can land
        // after the round opened, e.g. the lead committing a role's accepted
        // work from a shared checkout), else the round's own head.
        let read = head.filter(|h| is_oid(h)).or_else(|| review.head.clone());
        let v = Verdict {
            at: now,
            by: by.clone(),
            stage: st.stage.clone(),
            round: st.round,
            verdict,
            spec,
            summary: clean(&draft.summary, SUMMARY_MAX),
            findings,
            cannot_verify,
            head: read.clone(),
            extra: BTreeMap::new(),
        };
        let mut tasks = Vec::new();
        if let Some(c) = closes {
            let ct = self.get_mut(c.id)?;
            let before = ct.status;
            ct.status = TaskStatus::Done;
            ct.ended_at = Some(now);
            ct.blocked = None;
            ct.result = Some(TaskReport {
                summary: verdict_summary(&v),
                ..Default::default()
            });
            ct.log(
                now,
                &by,
                "status",
                Some(format!("{} → done", before.as_str())),
            );
            set_wait(ct, None, now);
            tasks.push(Change {
                task: ct.clone(),
                kinds: vec![ChangeKind::Done],
                actor: actor.clone(),
                before,
                held_by: c.claimed_by.clone(),
            });
        }
        let goal = self.goal_mut(g)?;
        goal.log(now, &by, "verdict", Some(verdict_line(&v)));
        let mut kinds = vec![GoalChangeKind::Verdict];
        let mut r = review;
        r.head = read;
        r.verdicts.push(v);
        if r.verdicts.len() > MAX_VERDICTS {
            let excess = r.verdicts.len() - MAX_VERDICTS;
            r.verdicts.drain(..excess);
        }
        let line = match (verdict, next) {
            (VerdictKind::Approve, Some(next)) => {
                r.at = next;
                r.state = FinalState::Open;
                kinds.push(GoalChangeKind::FinalReview);
                stage_line(&r.at)
            }
            (VerdictKind::Approve, None) => {
                r.state = FinalState::Approved;
                r.approved_at = Some(now);
                r.at.child = None;
                r.at.needs_ruling = false;
                kinds.push(GoalChangeKind::Approved);
                "approved: the finish step is the lead's".to_string()
            }
            (VerdictKind::Changes, _) if past && by_reviewer => {
                // Asked for again: it waits here for the lead's ruling.
                r.at.reviewer = Reviewer::Lead;
                r.at.by = None;
                r.at.child = None;
                r.at.needs_ruling = true;
                kinds.push(GoalChangeKind::RulingDue);
                stage_line(&r.at)
            }
            (VerdictKind::Changes, _) => {
                r.state = FinalState::Changes;
                r.at.child = None;
                r.at.needs_ruling = false;
                kinds.push(GoalChangeKind::FixesAsked);
                format!(
                    "changes asked for at stage {}: the lead writes the fix tasks",
                    r.at.stage
                )
            }
        };
        goal.log(now, SYSTEM, "final review", Some(line));
        goal.review = Some(r);
        let decision = ruling.map(|r| {
            goal.log(now, &by, "ruling", Some(r.line()));
            kinds.push(GoalChangeKind::Ruled);
            Decision::of(r, now, &by, None, Some(g))
        });
        let change = GoalChange {
            goal: goal.clone(),
            kinds,
            actor: actor.clone(),
            before: GoalStatus::Active,
            tasks,
            questions: Vec::new(),
        };
        if let Some(d) = decision {
            self.record(d);
        }
        Ok(change)
    }

    /// The final review tasks in line with their goals: an open one its
    /// goal no longer names — the goal is not active, its review went on
    /// or ended — or whose goal has work under way again is cancelled.
    pub(super) fn settle_final_reviews(&mut self, now: i64) -> Vec<Change> {
        let named: HashMap<u64, u64> = self
            .goals
            .iter()
            .filter(|g| g.status == GoalStatus::Active)
            .filter_map(|g| {
                let r = g.review.as_ref().filter(|r| r.state == FinalState::Open)?;
                Some((g.id, r.at.child?))
            })
            .collect();
        let busy: HashSet<u64> = self
            .tasks
            .iter()
            .filter(|t| !t.is_review() && !t.status.ended())
            .filter_map(|t| t.goal_id)
            .collect();
        let mut out = Vec::new();
        for task in &mut self.tasks {
            let Some(g) = task.review_of_goal.filter(|_| !task.status.ended()) else {
                continue;
            };
            let wanted = named.get(&g) == Some(&task.id);
            if wanted && !busy.contains(&g) {
                continue;
            }
            let why = match wanted {
                true => {
                    format!("work of goal {g} is under way again: its final review waits for it")
                }
                false => format!("goal {g} no longer waits for this review"),
            };
            let before = task.status;
            let held_by = task.claimed_by.take();
            task.status = TaskStatus::Cancelled;
            task.ended_at = Some(now);
            task.log(
                now,
                SYSTEM,
                "status",
                Some(format!("{} → cancelled ({why})", before.as_str())),
            );
            set_wait(task, None, now);
            out.push(Change {
                task: task.clone(),
                kinds: vec![ChangeKind::Cancelled],
                actor: Actor::System,
                before,
                held_by,
            });
        }
        out
    }

    /// Whether the lead may close goal `goal`, some of whose work is done,
    /// as done (docs/TEAMS.md "Finishing a goal"): its final review approved
    /// it, when its team reviews goals, and its finish step is done — the
    /// target holds the approved commit (a merge), or the pull request is
    /// named.
    pub(super) fn may_close(
        &self,
        goal: &Goal,
        rule: &GoalRule,
        pull_request: bool,
    ) -> Result<(), BoardError> {
        let id = goal.id;
        let loose: Vec<u64> = self
            .work_of(id)
            .filter(|t| t.unmerged().is_some())
            .map(|t| t.id)
            .collect();
        if !loose.is_empty() {
            return Err(BoardError::Conflict(format!(
                "The work of {} is not merged yet: merge it first (task_get names its commit), or \
                 say it was merged as another commit or needs no merge (task_update {{\"id\": {}, \
                 \"merged\": true}}).",
                tasks_named(&loose),
                loose[0]
            )));
        }
        if rule.final_review {
            let Some(r) = &goal.review else {
                return Err(BoardError::Conflict(format!(
                    "Goal {id}'s final review has not opened yet: Mother Claude opens it in a \
                     moment, now that its tasks have ended. You hear when it needs you."
                )));
            };
            match r.state {
                FinalState::Open => {
                    return Err(BoardError::Conflict(format!(
                        "Goal {id} is in its final review, at stage {}: it closes once that \
                         review approved it. You hear when it needs you.",
                        stage_line(&r.at)
                    )))
                }
                FinalState::Changes => {
                    return Err(BoardError::Conflict(format!(
                        "Goal {id}'s final review asked for changes: write the fix tasks it needs \
                         (task_create with goalId {id}), and its review opens again once they \
                         have ended — or rule that none is needed (task_review {{\"goal\": {id}, \
                         \"verdict\": \"approve\", \"ruling\": …}})."
                    )))
                }
                FinalState::Approved => {
                    let since = r.approved_at.unwrap_or(r.opened_at);
                    if self
                        .work_of(id)
                        .any(|t| t.ended_at.unwrap_or(t.updated_at) > since)
                    {
                        return Err(BoardError::Conflict(format!(
                            "Work of goal {id} ended after its final review approved it: the \
                             review opens again on it."
                        )));
                    }
                }
            }
        }
        let branch = rule.branch.as_deref().unwrap_or("the team's branch");
        let target = rule.target.as_deref().unwrap_or("its target");
        match rule.finish {
            FinishStep::Keep | FinishStep::HandOver => Ok(()),
            FinishStep::Pr if pull_request => Ok(()),
            FinishStep::Pr => Err(BoardError::Invalid(format!(
                "This team's work goes to a pull request: push {branch} and open one against \
                 {target} — git push, then gh pr create, each its own Bash call — then close the \
                 goal with its address (pullRequest)."
            ))),
            FinishStep::Merge => {
                let approved = goal
                    .review
                    .as_ref()
                    .filter(|r| r.state == FinalState::Approved)
                    .and_then(|r| r.head.as_deref());
                match &rule.merged {
                    Some(m) if m.holds && approved.is_none_or(|a| a == m.commit) => Ok(()),
                    Some(m) if m.holds => Err(BoardError::Conflict(format!(
                        "Goal {id}'s approved commit changed meanwhile: close it again."
                    ))),
                    Some(m) => Err(BoardError::Conflict(match &m.target_tip {
                        None => format!(
                            "There is no branch {target} here: merge {branch} into {target} — git \
                             merge, each git command its own Bash call — then close the goal \
                             again."
                        ),
                        Some(tip) => format!(
                            "{target} (at {}) does not hold the approved commit ({}) yet: merge \
                             {branch} into it — git merge, each git command its own Bash call — \
                             then close the goal again.",
                            short_commit(tip),
                            short_commit(&m.commit)
                        ),
                    })),
                    None => Err(BoardError::Conflict(format!(
                        "Mother Claude could not check that {target} holds goal {id}'s work in the \
                         team's home folder; your user can close the goal."
                    ))),
                }
            }
        }
    }

    pub fn goal(&self, id: u64) -> Option<&Goal> {
        self.goals.iter().find(|g| g.id == id)
    }

    pub(super) fn goal_mut(&mut self, id: u64) -> Result<&mut Goal, BoardError> {
        self.goals
            .iter_mut()
            .find(|g| g.id == id)
            .ok_or(BoardError::NoGoal(id))
    }

    /// The goals that have not ended, oldest first.
    pub fn open_goals(&self) -> impl Iterator<Item = &Goal> {
        self.goals.iter().filter(|g| !g.status.ended())
    }

    /// Goal `id` when a task may be for it: on this board and open.
    pub(super) fn open_goal(&self, id: u64) -> Result<&Goal, BoardError> {
        match self.goal(id) {
            Some(g) if g.status.ended() => Err(BoardError::Conflict(format!(
                "Goal {id} is {}: open it again first, or name another goal.",
                g.status.as_str()
            ))),
            Some(g) => Ok(g),
            None => {
                let open: Vec<String> = self.open_goals().map(|g| g.id.to_string()).collect();
                Err(BoardError::Invalid(if open.is_empty() {
                    format!("No goal {id} on this board, and no goal is open (team_goal sets one).")
                } else {
                    format!(
                        "No goal {id} on this board (open goals: {}).",
                        open.join(", ")
                    )
                }))
            }
        }
    }

    /// Every goal: the open ones oldest first, then the ended ones newest
    /// first.
    pub fn goals_in_order(&self) -> Vec<&Goal> {
        let mut goals: Vec<&Goal> = self.goals.iter().collect();
        goals.sort_by_key(|g| {
            let ended = g.status.ended();
            (ended, if ended { u64::MAX - g.id } else { g.id })
        });
        goals
    }

    /// [`Self::goals_in_order`], each with its tasks counted.
    pub fn goal_rows(&self) -> Vec<GoalRow> {
        self.goals_in_order()
            .into_iter()
            .map(|g| {
                let of = || self.work_of(g.id);
                let open = g.review.as_ref().filter(|r| r.state == FinalState::Open);
                GoalRow {
                    id: g.id,
                    title: g.title.clone(),
                    status: g.status,
                    asked_at: g.asked_at,
                    tasks: of().count(),
                    open: of().filter(|t| !t.status.ended()).count(),
                    done: of().filter(|t| t.status == TaskStatus::Done).count(),
                    review: g.review.as_ref().map(|r| r.state),
                    stage: open.map(|r| r.at.stage.clone()),
                    questions: g.open_questions().count(),
                    after: g.after.clone(),
                }
            })
            .collect()
    }

    /// Set a goal: the lead or the user (Mother Claude for a team's brief).
    /// It starts in planning unless the draft says active — and the lead's
    /// always does when the user approves the team's plans (`rule`): its
    /// plan is asked for once its tasks are written.
    pub fn create_goal(
        &mut self,
        draft: GoalDraft,
        actor: &Actor,
        rule: &GoalRule,
        now: i64,
    ) -> Result<GoalChange, BoardError> {
        if !actor.manages() && *actor != Actor::System {
            return Err(BoardError::Denied(
                "Only the lead (or the user) sets goals; write to the lead instead (team_send, \
                 to: \"lead\")."
                    .into(),
            ));
        }
        // Another team's task as it stands there, or a brief somebody wrote.
        let most = match draft.from.is_some() {
            true => usize::MAX,
            false => BRIEF_MAX,
        };
        if draft.from.is_none() && *actor != Actor::System {
            fits("The title", &draft.title, TITLE_MAX)?;
            brief_fits(&draft.brief)?;
        }
        let title = clean(&draft.title, TITLE_MAX);
        if title.is_empty() {
            return Err(BoardError::Invalid("A goal needs a title.".into()));
        }
        let lead = matches!(actor, Actor::Session { lead: true, .. });
        let status = match draft.status {
            None | Some(GoalStatus::Planning) => GoalStatus::Planning,
            Some(GoalStatus::Active) if lead && rule.by_user => GoalStatus::Planning,
            Some(GoalStatus::Active) => GoalStatus::Active,
            Some(_) => {
                return Err(BoardError::Invalid(
                    "A new goal is planning or active.".into(),
                ))
            }
        };
        let plan_ref = plan_ref(draft.plan_ref.as_deref().unwrap_or_default())?;
        if let Some(f) = &draft.from {
            if let Some(g) = self.goal_from(&f.team, f.task) {
                return Err(BoardError::Conflict(format!(
                    "Goal {} is that task already.",
                    g.id
                )));
            }
        }
        let after = self.check_after(None, &draft.after)?;
        // Its work starts at once only when what it comes after is done.
        let free = self.after_done(&after);
        self.room_for_a_goal()?;
        // Past every goal kept, should the counter have been lost.
        let id = self
            .goals
            .iter()
            .map(|g| g.id + 1)
            .fold(self.next_goal_id.max(1), u64::max);
        self.next_goal_id = id + 1;
        let by = actor.label();
        let mut goal = Goal {
            id,
            title,
            brief: clean(&draft.brief, most),
            status,
            plan_ref,
            base: (status == GoalStatus::Active && free)
                .then(|| rule.base.clone())
                .flatten(),
            after,
            from: draft.from,
            created_by: by.clone(),
            created_at: now,
            updated_at: now,
            ..Default::default()
        };
        goal.log(
            now,
            &by,
            "created",
            (status != GoalStatus::Planning).then(|| status.as_str().to_string()),
        );
        if !goal.after.is_empty() {
            let detail = after_detail(&goal.after);
            goal.log(now, &by, "comes after", Some(detail));
        }
        self.goals.push(goal.clone());
        self.prune_goals();
        Ok(GoalChange {
            goal,
            kinds: vec![GoalChangeKind::Created],
            actor: actor.clone(),
            before: GoalStatus::Planning,
            tasks: Vec::new(),
            questions: Vec::new(),
        })
    }

    /// Change a goal: the lead or the user (Mother Claude for a team's
    /// brief). Done needs a report and no task of the goal's work that has
    /// not ended — and from the lead, in a team that reviews goals, its
    /// final review's approval and its finish step done (`rule`,
    /// [`Self::may_close`]); how it closed is kept ([`Goal::finish`]).
    /// Cancelled cancels its open tasks; an ended goal opens again as
    /// planning or active. Planning → active approves its plan (its base is
    /// kept then, once what it comes after is done) — unless the user
    /// approves the team's plans (`rule`) and the lead set it: that asks the
    /// user, and an ended goal the lead opens again is planning. A goal
    /// closed as done lets the goals after it start: those that waited for
    /// nothing else keep `rule.base` as theirs. Everything is checked before
    /// anything changes.
    pub fn update_goal(
        &mut self,
        id: u64,
        patch: GoalPatch,
        actor: &Actor,
        rule: &GoalRule,
        now: i64,
    ) -> Result<GoalChange, BoardError> {
        if !actor.manages() && *actor != Actor::System {
            return Err(BoardError::Denied(
                "Only the lead (or the user) changes a goal; write to the lead instead \
                 (team_send, to: \"lead\")."
                    .into(),
            ));
        }
        let goal = self.goal(id).ok_or(BoardError::NoGoal(id))?;
        let before = goal.status;
        // Another team's task as it stands there, or a brief somebody wrote.
        let most = match actor {
            Actor::Leading(_) => usize::MAX,
            _ => BRIEF_MAX,
        };
        if *actor != Actor::System {
            fits(
                "The title",
                patch.title.as_deref().unwrap_or_default(),
                TITLE_MAX,
            )?;
            fits(
                "The brief",
                patch.brief.as_deref().unwrap_or_default(),
                most,
            )?;
            fits(
                "The report",
                patch.report.as_deref().unwrap_or_default(),
                REPORT_MAX,
            )?;
        }
        let title = match &patch.title {
            Some(t) => {
                let t = clean(t, TITLE_MAX);
                if t.is_empty() {
                    return Err(BoardError::Invalid("A goal needs a title.".into()));
                }
                Some(t)
            }
            None => None,
        };
        let plan = match &patch.plan_ref {
            Some(p) => Some(plan_ref(p)?),
            None => None,
        };
        let report = patch.report.as_deref().map(|r| clean(r, REPORT_MAX));
        let after = match &patch.after {
            Some(a) => Some(self.check_after(Some(id), a)?),
            None => None,
        };
        let ordered = after.as_ref().filter(|a| **a != goal.after);
        // Its own work may start: what it comes after (as it will be) is
        // done.
        let free = self.after_done(ordered.unwrap_or(&goal.after));
        let pull_request = match patch.pull_request.as_deref() {
            Some(p) => Some(pull_request_of(p)?),
            None => None,
        };
        let ruling = match &patch.ruling {
            Some(r) => {
                may_rule(actor)?;
                Some(r.cleaned()?)
            }
            None => None,
        };
        let mut to = patch.status.filter(|s| *s != before);
        // The user approves this team's plans: the lead's `active` asks them.
        let lead = matches!(actor, Actor::Session { lead: true, .. });
        let mut ask = false;
        if lead && rule.by_user && to == Some(GoalStatus::Active) {
            if before == GoalStatus::Planning {
                to = None;
                ask = true;
            } else if before.ended() {
                to = Some(GoalStatus::Planning);
            }
        }
        // What it ended with is the leading team's: its task opens the goal
        // again, and nothing here does.
        let opens = to.is_some_and(|s| before.ended() && !s.ended());
        if let Some(f) = goal.with_leader().filter(|_| opens) {
            if !matches!(actor, Actor::Leading(_)) {
                return Err(BoardError::Conflict(with_leader_words(goal, f, actor)));
            }
        }
        // The lead asks for (or gives) a plan's approval once the questions
        // it asked on it are answered or withdrawn.
        if lead && before == GoalStatus::Planning && patch.status == Some(GoalStatus::Active) {
            let open: Vec<u64> = goal.open_questions().map(|q| q.id).collect();
            if !open.is_empty() {
                let list: Vec<String> = open.iter().map(u64::to_string).collect();
                return Err(BoardError::Conflict(format!(
                    "Goal {id} has {} your user has not answered yet: its plan's approval waits \
                     for their answers. Plan on meanwhile, or withdraw what you no longer need \
                     to know (team_goal {{\"id\": {id}, \"withdraw\": [{}]}}).",
                    questions_named(&open),
                    list.join(", ")
                )));
            }
        }
        // The team it is for reads why it is given up.
        if let Some(f) = goal.from.as_ref().filter(|f| lead && !f.gone) {
            let why = report.as_deref().is_some_and(|r| !r.is_empty());
            if to == Some(GoalStatus::Cancelled) && !why {
                return Err(BoardError::Invalid(format!(
                    "Goal {id} is task {} of the {} team, which waits for it: cancelled, it fails \
                     that task. Say why with it (report), or ask them first (ask).",
                    f.task, f.label
                )));
            }
        }
        // What the lead would change in its team: given with the goal's
        // close, and only by the lead.
        let suggested = match patch.suggestions.as_deref() {
            None | Some([]) => Vec::new(),
            Some(drafts) => {
                if !lead {
                    return Err(BoardError::Denied(
                        "Only the lead suggests changes to its team, as it closes a goal.".into(),
                    ));
                }
                if to != Some(GoalStatus::Done) {
                    return Err(BoardError::Invalid(
                        "Suggestions go with the goal's close (status done, with its report)."
                            .into(),
                    ));
                }
                let new = suggestions_of(drafts)?;
                self.room_for_suggestions(goal, new.len())?;
                new
            }
        };
        // An approval that names the plan its giver read: refused once that
        // plan has changed (its brief, its plan's place or a task's packet).
        if let (Some(seen), Some(GoalStatus::Active), GoalStatus::Planning) =
            (patch.plan_rev.as_deref(), to, before)
        {
            if seen.trim() != plan_rev(goal, self.work_of(id)) {
                return Err(BoardError::PlanChanged(format!(
                    "Goal {id}'s plan changed since it was read: its brief, its plan or its \
                     tasks are not what they were. Read it again, then approve it as it is."
                )));
            }
        }
        let open_tasks: Vec<u64> = self
            .tasks
            .iter()
            .filter(|t| t.goal_id == Some(id) && !t.status.ended())
            .map(|t| t.id)
            .collect();
        // Its work: reviews are Mother Claude's, and end with the goal.
        let open_work: Vec<u64> = self
            .work_of(id)
            .filter(|t| !t.status.ended())
            .map(|t| t.id)
            .collect();
        // None of it done, nothing changed: such a goal closes with its
        // report alone, with nothing to review or finish.
        let worked = self.work_of(id).any(|t| t.status == TaskStatus::Done);
        if pull_request.is_some() && to != Some(GoalStatus::Done) {
            return Err(BoardError::Invalid(
                "A pull request is named when the goal is closed (status done).".into(),
            ));
        }
        if pull_request.is_some() && !worked {
            return Err(BoardError::Invalid(format!(
                "Goal {id} has no task done: nothing of it changed, so it closes with its report \
                 alone, no pull request."
            )));
        }
        if let Some(to) = to {
            if before.ended() && to.ended() {
                return Err(BoardError::Conflict(format!(
                    "Goal {id} is {}: open it again first (status planning or active).",
                    before.as_str()
                )));
            }
            if before.ended() {
                self.room_for_a_goal()?;
            }
            if to == GoalStatus::Done {
                if !open_work.is_empty() {
                    let ids: Vec<String> = open_work.iter().map(u64::to_string).collect();
                    return Err(BoardError::Conflict(format!(
                        "Goal {id} has tasks that have not ended ({}): finish or cancel them \
                         first.",
                        ids.join(", ")
                    )));
                }
                let reported = match &report {
                    Some(r) => !r.is_empty(),
                    None => goal.report.as_deref().is_some_and(|r| !r.is_empty()),
                };
                if !reported {
                    return Err(BoardError::Invalid(
                        "A goal is done with its report: say what came of it (report).".into(),
                    ));
                }
                if lead && worked {
                    self.may_close(goal, rule, pull_request.is_some())?;
                }
                // What the team it is for asked for last is done, or ruled
                // not to be.
                if let Some(asked) = goal.asked_changes().filter(|_| lead && ruling.is_none()) {
                    let fixed = self
                        .work_of(id)
                        .any(|t| t.ended_at.is_some_and(|e| e > asked.at));
                    if !fixed {
                        return Err(BoardError::Conflict(format!(
                            "The team goal {id} is for asked for changes, and no work of it ended \
                             since: write the fix tasks it needs (task_create with goalId {id}) — \
                             or, when none is needed, close it with a ruling that says why."
                        )));
                    }
                }
            }
        }
        // The goals whose work starts once this one is closed.
        let starting = match to {
            Some(GoalStatus::Done) => self.starting_after(id),
            _ => Vec::new(),
        };
        let ordered = ordered.cloned();
        let by = actor.label();
        let mut tasks = Vec::new();
        if to == Some(GoalStatus::Cancelled) {
            for tid in &open_tasks {
                let task = self.get_mut(*tid)?;
                let from = task.status;
                let held_by = task.claimed_by.take();
                task.status = TaskStatus::Cancelled;
                task.ended_at = Some(now);
                task.log(
                    now,
                    &by,
                    "status",
                    Some(format!(
                        "{} → cancelled (goal {id} was cancelled)",
                        from.as_str()
                    )),
                );
                tasks.push(Change {
                    task: task.clone(),
                    kinds: vec![ChangeKind::Cancelled],
                    actor: actor.clone(),
                    before: from,
                    held_by,
                });
            }
        }
        let goal = self.goal_mut(id)?;
        let mut kinds = Vec::new();
        let mut edited = false;
        if let Some(t) = title.filter(|t| *t != goal.title) {
            goal.title = t;
            edited = true;
        }
        if let Some(b) = patch.brief.as_deref().map(|b| clean(b, most)) {
            if b != goal.brief {
                goal.brief = b;
                edited = true;
            }
        }
        if let Some(p) = plan.filter(|p| *p != goal.plan_ref) {
            goal.plan_ref = p;
            edited = true;
        }
        if edited {
            goal.log(now, &by, "edited", None);
            kinds.push(GoalChangeKind::Edited);
        }
        if let Some(a) = ordered {
            goal.log(now, &by, "comes after", Some(after_detail(&a)));
            goal.after = a;
            kinds.push(GoalChangeKind::Ordered);
        }
        if let Some(r) = report.map(|r| (!r.is_empty()).then_some(r)) {
            if r != goal.report {
                goal.report = r;
                goal.log(now, &by, "report", None);
                kinds.push(GoalChangeKind::Reported);
            }
        }
        if ask && goal.asked_at.is_none() {
            goal.asked_at = Some(now);
            goal.log(now, &by, "asked", None);
            kinds.push(GoalChangeKind::Asked);
        }
        if let Some(to) = to {
            goal.status = to;
            goal.ended_at = to.ended().then_some(now);
            if to != GoalStatus::Planning {
                // Approved, or it ended: nothing waits for an answer.
                goal.asked_at = None;
                goal.for_user = false;
            }
            if let Some(f) = goal.from.as_mut().filter(|_| to.ended()) {
                f.asked = None;
            }
            if to == GoalStatus::Active && goal.base.is_none() && free {
                goal.base = rule.base.clone();
            }
            goal.log(
                now,
                &by,
                "status",
                Some(format!("{} → {}", before.as_str(), to.as_str())),
            );
            kinds.push(GoalChangeKind::Status);
            if to == GoalStatus::Done && worked {
                let finish = finished(goal, rule, pull_request, now, &by);
                goal.log(now, SYSTEM, "finish", Some(finish_line(&finish)));
                goal.finish = Some(finish);
            } else if before.ended() || to == GoalStatus::Done {
                // Open again: it has not ended.
                goal.finish = None;
            }
        }
        if !suggested.is_empty() {
            let mut next = goal.suggestions.iter().map(|s| s.id).max().unwrap_or(0);
            let mut ids = Vec::new();
            for mut s in suggested {
                next += 1;
                s.id = next;
                s.suggested_at = now;
                s.suggested_by = by.clone();
                ids.push(s.id);
                goal.suggestions.push(s);
            }
            goal.log(now, &by, "suggested", Some(suggestions_named(&ids)));
            kinds.push(GoalChangeKind::Suggested);
        }
        // What it comes after is done now: its work starts here.
        if kinds.contains(&GoalChangeKind::Ordered)
            && goal.status == GoalStatus::Active
            && goal.base.is_none()
            && free
        {
            goal.base = rule.base.clone();
        }
        let decision = ruling.map(|r| {
            goal.log(now, &by, "ruling", Some(r.line()));
            kinds.push(GoalChangeKind::Ruled);
            Decision::of(r, now, &by, None, Some(id))
        });
        let change = GoalChange {
            goal: goal.clone(),
            kinds,
            actor: actor.clone(),
            before,
            tasks,
            questions: Vec::new(),
        };
        for s in starting {
            if let Ok(next) = self.goal_mut(s) {
                next.base = rule.base.clone();
                next.log(now, SYSTEM, "may start", Some(format!("goal {id} is done")));
            }
        }
        if let Some(d) = decision {
            self.record(d);
        }
        Ok(change)
    }

    /// The user sends a goal's plan back to the lead, with what to change
    /// (`note`): it stays in planning, and the lead asks again once the plan
    /// is changed.
    pub fn send_back(
        &mut self,
        id: u64,
        note: &str,
        actor: &Actor,
        now: i64,
    ) -> Result<GoalChange, BoardError> {
        if !matches!(actor, Actor::User(_) | Actor::Leading(_)) {
            return Err(BoardError::Denied(
                "Only the one who approves a plan sends it back.".into(),
            ));
        }
        fits("The note", note, NOTE_MAX)?;
        let note = clean(note, NOTE_MAX);
        let goal = self.goal_mut(id)?;
        if goal.asked_at.is_none() {
            return Err(BoardError::Conflict(format!(
                "The plan of goal {id} does not wait for approval: there is nothing to send back."
            )));
        }
        if note.is_empty() {
            return Err(BoardError::Invalid(
                "Say what to change in the plan (note).".into(),
            ));
        }
        goal.asked_at = None;
        goal.for_user = false;
        goal.log(now, &actor.label(), "sent back", Some(note));
        Ok(GoalChange {
            goal: goal.clone(),
            kinds: vec![GoalChangeKind::SentBack],
            actor: actor.clone(),
            before: goal.status,
            tasks: Vec::new(),
            questions: Vec::new(),
        })
    }

    /// Whether one more goal may be open.
    pub(super) fn room_for_a_goal(&self) -> Result<(), BoardError> {
        if self.open_goals().count() >= MAX_OPEN_GOALS {
            return Err(BoardError::Conflict(format!(
                "This board has {MAX_OPEN_GOALS} goals open: close or cancel one first."
            )));
        }
        Ok(())
    }

    /// Keep the goals bounded: beyond [`MAX_GOALS`], the oldest ended ones
    /// that no task names, and no open goal comes after, go first.
    pub(super) fn prune_goals(&mut self) {
        if self.goals.len() <= MAX_GOALS {
            return;
        }
        // A goal an open one comes after stays too: it decides when that
        // one starts.
        let mut named: std::collections::HashSet<u64> =
            self.tasks.iter().filter_map(|t| t.goal_id).collect();
        named.extend(self.open_goals().flat_map(|g| g.after.iter().copied()));
        let mut ended: Vec<(i64, u64)> = self
            .goals
            .iter()
            .filter(|g| g.status.ended() && !named.contains(&g.id))
            .map(|g| (g.ended_at.unwrap_or(g.updated_at), g.id))
            .collect();
        ended.sort();
        let excess = self.goals.len() - MAX_GOALS;
        let drop: Vec<u64> = ended.into_iter().take(excess).map(|(_, id)| id).collect();
        self.goals.retain(|g| !drop.contains(&g.id));
    }
}
