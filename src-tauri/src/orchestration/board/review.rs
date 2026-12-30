//! A task's review: its stages, the reviewers, their verdicts, and a send-back.

use super::*;

/// Who reviews a task at its stage (docs/TEAMS.md "Review stages").
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Reviewer {
    /// A role ([`ReviewState::by`]) holds a review task of it.
    Role,
    /// Any role of a kind ([`ReviewState::by`]) but the one that did the
    /// work holds a review task of it.
    Kind,
    /// The lead gives the verdict itself.
    Lead,
    /// The lead of the team this one works for, last in the final review of
    /// a goal that team gave, when its code is a repository of its own
    /// ([`ReviewRule::final_stages_for`]).
    Leading,
    /// The user does. (A reviewer a newer version writes reads as this: it
    /// asks rather than goes ahead.)
    #[default]
    #[serde(other)]
    User,
}

/// Who gives that verdict, as a stage's `by` says it: no template can.
const BY_LEADING: &str = "@leading";
/// That stage's id.
const LEADING_STAGE: &str = "leading team";

/// Where a worker's finished task stands in its team's review stages
/// (docs/TEAMS.md "Review stages"). Kept for the task's life: sent back, it
/// resumes at the stage that sent it, its round one higher.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReviewState {
    /// The stage it is at (its id in the template's review).
    pub stage: String,
    pub reviewer: Reviewer,
    /// The role or the kind that reviews there.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    /// 1 for its first review; one more each time it comes back to review
    /// after it was sent back.
    pub round: u8,
    /// The review task open for this stage (a role's or a kind's).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub child: Option<u64>,
    /// Sent back in its role's last round (the template's `maxRounds`) or
    /// the one after: a new session of the role takes it — never its
    /// conversation resumed — on a stronger model, unless the user chose the
    /// role's. Cleared once one does.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub fresh: bool,
    /// Sent back after the new sessions' rounds too: it waits at this stage
    /// for the lead's ruling ([`Reviewer::Lead`]), and the lead's verdict
    /// carries one.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub needs_ruling: bool,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl ReviewState {
    /// Who reviews, as a notice names them ("the checker role", "any
    /// implementer", "the lead", "the user").
    pub fn who(&self) -> String {
        let by = self.by.as_deref().unwrap_or_default();
        match self.reviewer {
            Reviewer::Role => format!("the {by} role"),
            Reviewer::Kind => format!("any {by}"),
            Reviewer::Lead => "the lead".into(),
            Reviewer::Leading => "the lead of the team it is for".into(),
            Reviewer::User => "the user".into(),
        }
    }
}

/// A verdict on a task's work.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum VerdictKind {
    Approve,
    /// It goes back to its role with the findings. (A verdict a newer
    /// version writes reads as this.)
    #[default]
    #[serde(other)]
    Changes,
}

/// Whether the work does what its packet asks.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Spec {
    #[default]
    Ok,
    /// It does more than the packet asks.
    Extra,
    /// Something the packet asks is not done. (A value a newer version
    /// writes reads as this.)
    #[serde(other)]
    Missing,
}

/// How much a finding matters.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Severity {
    /// Wrong or unsafe: it must be fixed.
    Critical,
    /// Worth knowing.
    Minor,
    /// It should be fixed before the work is accepted. (A value a newer
    /// version writes reads as this.)
    #[default]
    #[serde(other)]
    Important,
}

/// What a reviewer found.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Finding {
    pub severity: Severity,
    /// The file, as the reviewer named it (shown, never read).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
    pub text: String,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// A reviewer's verdict on a task's work at one stage.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Verdict {
    pub at: i64,
    /// Who gave it, as the history names them.
    pub by: String,
    /// The stage (empty: the lead's review of a team without stages).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub stage: String,
    /// Its round (0: a team without stages).
    #[serde(skip_serializing_if = "is_zero_u8")]
    pub round: u8,
    pub verdict: VerdictKind,
    pub spec: Spec,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub summary: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub findings: Vec<Finding>,
    /// What the reviewer could not check.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub cannot_verify: Vec<String>,
    /// Where its work ended as the board kept it when the verdict was given
    /// ([`Work::head`]; a goal's: where the team's branch was, the commit
    /// that stage read): where `task_diff`'s `from: lastReview` starts.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub head: Option<String>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl Verdict {
    /// Its findings that are critical, and those that are important.
    pub fn weight(&self) -> (usize, usize) {
        let n = |s: Severity| self.findings.iter().filter(|f| f.severity == s).count();
        (n(Severity::Critical), n(Severity::Important))
    }
}

pub(super) fn is_zero_u8(n: &u8) -> bool {
    *n == 0
}

/// A verdict as a reviewer gives it (`task_review`, the review route):
/// every value is checked before anything changes.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct VerdictDraft {
    /// `approve` or `changes`.
    pub verdict: String,
    /// `ok` (the default), `missing` or `extra`.
    pub spec: Option<String>,
    pub summary: String,
    pub findings: Vec<FindingDraft>,
    pub cannot_verify: Vec<String>,
    /// What the lead or the user decided with it ([`Decision`]).
    pub ruling: Option<Ruling>,
    /// The commit its giver read (the `head` `task_diff` gave): refused
    /// once the work has moved on from it (`work_moved`). None: a verdict
    /// on the work as it is, as before.
    pub head: Option<String>,
}

/// The commit a verdict names, checked: hex digits, at least seven of
/// them, in lower case.
pub(super) fn named_head(raw: &str) -> Result<String, BoardError> {
    let head = raw.trim().to_ascii_lowercase();
    if (7..=64).contains(&head.len()) && head.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Ok(head);
    }
    Err(BoardError::Invalid(format!(
        "{:?} is not a commit: head is the one task_diff gave you (its head), whole or its \
         first 7 characters at least.",
        raw.chars().take(80).collect::<String>()
    )))
}

/// Where the work is now, when a verdict names a commit it has moved on
/// from: `now`, the head the board keeps (`None`: not recorded, which
/// takes any).
pub(super) fn moved_from<'a>(
    named: Option<&str>,
    now: Option<&'a str>,
) -> Result<Option<(String, &'a str)>, BoardError> {
    let Some(named) = named else {
        return Ok(None);
    };
    let named = named_head(named)?;
    Ok(now.filter(|h| !h.starts_with(&named)).map(|h| (named, h)))
}

/// A finding as a reviewer gives it.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FindingDraft {
    /// `critical`, `important` or `minor`.
    pub severity: String,
    pub file: Option<String>,
    pub line: Option<u32>,
    pub text: String,
}

impl VerdictDraft {
    /// The verdict it gives, checked: refused when a value is not one the
    /// tool names, when changes asks for nothing (no critical or important
    /// finding, the spec met), or when an approval comes with a critical
    /// finding or an unmet spec.
    pub(super) fn checked(
        &self,
    ) -> Result<(VerdictKind, Spec, Vec<Finding>, Vec<String>), BoardError> {
        let verdict = match self.verdict.trim() {
            "approve" => VerdictKind::Approve,
            "changes" => VerdictKind::Changes,
            v => {
                return Err(BoardError::Invalid(format!(
                    "{v:?} is not a verdict: approve or changes."
                )))
            }
        };
        let spec = match self.spec.as_deref().map(str::trim) {
            None | Some("ok") => Spec::Ok,
            Some("missing") => Spec::Missing,
            Some("extra") => Spec::Extra,
            Some(s) => {
                return Err(BoardError::Invalid(format!(
                    "{s:?} is not a spec verdict: ok, missing or extra."
                )))
            }
        };
        if self.findings.len() > MAX_FINDINGS {
            return Err(BoardError::Invalid(format!(
                "At most {MAX_FINDINGS} findings: give the ones that matter most."
            )));
        }
        fits("The summary", &self.summary, SUMMARY_MAX)?;
        let mut findings = Vec::new();
        for (n, f) in self.findings.iter().enumerate() {
            fits(&format!("Finding {}", n + 1), &f.text, ITEM_MAX)?;
            let file = f.file.as_deref().unwrap_or_default();
            fits(
                &format!("The file of finding {}", n + 1),
                file,
                FILE_REF_MAX,
            )?;
            let severity = match f.severity.trim() {
                "critical" => Severity::Critical,
                "important" => Severity::Important,
                "minor" => Severity::Minor,
                s => {
                    return Err(BoardError::Invalid(format!(
                        "{s:?} is not a finding's severity: critical, important or minor."
                    )))
                }
            };
            let text = clean(&f.text, ITEM_MAX);
            if text.is_empty() {
                return Err(BoardError::Invalid(
                    "Say what is wrong in each finding (text).".into(),
                ));
            }
            if f.line == Some(0) {
                return Err(BoardError::Invalid(
                    "A finding's line counts from 1.".into(),
                ));
            }
            let file = f
                .file
                .as_deref()
                .map(|p| clean(p, FILE_REF_MAX).replace(['\n', '\t'], " "))
                .filter(|p| !p.is_empty());
            findings.push(Finding {
                severity,
                line: f.line.filter(|_| file.is_some()),
                file,
                text,
                extra: BTreeMap::new(),
            });
        }
        if self.cannot_verify.len() > MAX_CANNOT_VERIFY {
            return Err(BoardError::Invalid(format!(
                "Say what you could not check in at most {MAX_CANNOT_VERIFY} items."
            )));
        }
        let open = &self.cannot_verify;
        all_fit(
            "What you could not check, item",
            open,
            MAX_CANNOT_VERIFY,
            ITEM_MAX,
        )?;
        let cannot_verify = clean_list(open, MAX_CANNOT_VERIFY, ITEM_MAX);
        let critical = findings.iter().any(|f| f.severity == Severity::Critical);
        let important = findings.iter().any(|f| f.severity == Severity::Important);
        match verdict {
            VerdictKind::Changes if !critical && !important && spec == Spec::Ok => {
                return Err(BoardError::Invalid(
                    "Changes needs a finding that is critical or important, or a spec that is \
                     not met (spec: missing or extra): say what must change. Minor findings \
                     alone go with approve."
                        .into(),
                ))
            }
            VerdictKind::Approve if critical => {
                return Err(BoardError::Invalid(
                    "A critical finding must be fixed: send the work back (verdict: changes)."
                        .into(),
                ))
            }
            VerdictKind::Approve if spec != Spec::Ok => {
                return Err(BoardError::Invalid(
                    "Approve says the work does what its packet asks: with spec missing or \
                     extra, send it back (verdict: changes)."
                        .into(),
                ))
            }
            _ => {}
        }
        Ok((verdict, spec, findings, cannot_verify))
    }
}

/// How the board's team reviews a worker's finished task (docs/TEAMS.md
/// "Review stages"): its template's stages, `integration.review` for a task
/// no stage takes, and the roles that can run (`Team::roster`) with the
/// lead's id — a stage is never given to the role that did the work.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ReviewRule {
    /// A task no stage takes waits for the lead's review.
    pub reviews: bool,
    pub stages: Vec<super::super::templates::Stage>,
    pub roles: Vec<RoleRef>,
    pub lead: Option<String>,
    /// The template's `maxRounds` (0: the default).
    pub max_rounds: u8,
    /// The gate Mother Claude runs on a worker's finished task
    /// (`Team::gate_rule`); `None`: the lead runs the team's gate, if any.
    pub gate: Option<GateRule>,
    /// The user gives a goal's final review its last verdict
    /// (`approvals.finish`).
    pub finish_by_user: bool,
    /// The team this one works for, while its lead answers for the goals it
    /// gave (`links::Plans::Lead`): theirs need no last verdict of the
    /// user's, who gives the one on the whole application.
    pub leading: Option<String>,
    /// The team wants a first version soon (`Team::quick`): no stage takes a
    /// task by itself and none waits for the lead's review — but one finished
    /// with concerns —; a goal's final review reads the whole, as ever.
    pub quick: bool,
}

impl ReviewRule {
    /// The gate Mother Claude runs on `task`'s work when it is finished:
    /// a task of a role [`GateRule::roles`] names, never a review task or
    /// the lead's own.
    pub fn gates(&self, task: &Task) -> Option<&GateRule> {
        let gate = self.gate.as_ref()?;
        if task.team.is_some() {
            // What another team hands over: checked here as it is.
            return Some(gate);
        }
        let role = task.role.as_deref()?;
        let ok = !task.is_review()
            && Some(role) != self.lead.as_deref()
            && gate.roles.iter().any(|r| r == role);
        ok.then_some(gate)
    }

    /// A team without stages: the lead reviews when `reviews`.
    pub fn plain(reviews: bool) -> Self {
        Self {
            reviews,
            ..Default::default()
        }
    }

    /// The rounds of review a task's work gets from its role's
    /// conversation before a new session takes it.
    pub fn rounds(&self) -> u8 {
        match self.max_rounds {
            0 => super::super::templates::DEFAULT_MAX_ROUNDS,
            n => n,
        }
    }

    /// Whether a send-back in `round` hands the task to a new session of
    /// its role: in its role's last round, or the new sessions' rounds
    /// but the last.
    fn fresh_after(&self, round: u8) -> bool {
        round >= self.rounds() && !self.ruling_after(round)
    }

    /// Whether a send-back in `round` is past the new sessions' rounds as
    /// well: the lead rules.
    pub(super) fn ruling_after(&self, round: u8) -> bool {
        round
            >= self
                .rounds()
                .saturating_add(super::super::templates::FRESH_ROUNDS)
    }

    /// The stages that take `task`, in order: none for a review task, or
    /// the lead's own, or in a team that wants a first version soon
    /// ([`Self::quick`]); never one for final reviews alone; one that names
    /// `paths` only when Mother Claude's read of its work
    /// ([`TaskReport::changed`]) touches one of them, or cannot tell, or
    /// there is none.
    pub fn stages_for(&self, task: &Task) -> Vec<&super::super::templates::Stage> {
        let changed = task.result.as_ref().and_then(|r| r.changed.as_ref());
        self.stages_with(task, changed)
    }

    /// [`Self::stages_for`], with `changed` as what its work changed.
    pub fn stages_with(
        &self,
        task: &Task,
        changed: Option<&Changed>,
    ) -> Vec<&super::super::templates::Stage> {
        if self.quick || task.is_review() || task.role.is_some() && task.role == self.lead {
            return Vec::new();
        }
        let touched = |paths: &[String]| {
            paths.is_empty()
                || changed.is_none_or(|ch| ch.touches(paths, cfg!(windows)) != Some(false))
        };
        self.stages
            .iter()
            .filter(|s| s.covers(task.class.as_deref()) && touched(&s.paths))
            .collect()
    }

    /// The stages of a goal's final review (docs/TEAMS.md "Finishing a
    /// goal"), in order: the team's review stages, the ones for it alone
    /// among them, each on the whole change whatever classes of tasks it
    /// takes — else the lead's, when the team reviews
    /// — then the user's last when the team asks them (`approvals.finish`),
    /// in place of a stage of theirs among the team's. None: a goal closes
    /// without one, as before. One for it alone that names classes keeps
    /// them: which goals it is for, the board knows
    /// ([`super::Board::final_stages`]).
    pub fn final_stages(&self) -> Vec<super::super::templates::Stage> {
        use super::super::templates::{Stage, BY_LEAD, BY_USER};
        let stage = |id: &str, by: &str| Stage {
            id: id.to_string(),
            by: by.to_string(),
            ..Default::default()
        };
        let mut out: Vec<Stage> = self
            .stages
            .iter()
            .filter(|s| !(self.finish_by_user && s.by.trim() == BY_USER))
            .map(|s| Stage {
                classes: match s.final_only {
                    true => s.classes.clone(),
                    false => Vec::new(),
                },
                paths: Vec::new(),
                ..s.clone()
            })
            .collect();
        if self.stages.is_empty() && self.reviews {
            out.push(stage(BY_LEAD, BY_LEAD));
        }
        if self.finish_by_user {
            // Its id is one no other stage has.
            let id = (1..)
                .map(|n| match n {
                    1 => BY_USER.to_string(),
                    n => format!("{BY_USER}-{n}"),
                })
                .find(|id| !out.iter().any(|s| s.id == *id))
                .unwrap_or_default();
            out.push(stage(&id, BY_USER));
        }
        out
    }

    /// [`Self::final_stages`] for `goal`, whatever its work was
    /// ([`super::Board::final_stages`] leaves out the ones that are not for
    /// it). One that is the task of the team
    /// this one works for goes without the user's last verdict while that
    /// team's lead answers for it ([`Self::leading`]), and in a repository
    /// of its own ends with that lead's ([`Reviewer::Leading`]). (In a copy
    /// of the leading team's project the work is handed over, and reviewed
    /// there.)
    pub(super) fn final_stages_for(&self, goal: &Goal) -> Vec<super::super::templates::Stage> {
        let from = goal.from.as_ref();
        let theirs = from.is_some_and(|f| self.leading.as_ref() == Some(&f.team));
        let mut out = match self.finish_by_user && theirs {
            true => Self {
                finish_by_user: false,
                ..self.clone()
            }
            .final_stages(),
            false => self.final_stages(),
        };
        if from.is_some_and(|f| f.code.is_none()) {
            out.push(super::super::templates::Stage {
                id: LEADING_STAGE.to_string(),
                by: BY_LEADING.to_string(),
                ..Default::default()
            });
        }
        out
    }

    /// Whether a goal's final review asking for changes in `round` is the
    /// second time or later: the lead rules.
    pub(super) fn final_ruling_after(&self, round: u8) -> bool {
        round > FINAL_FIX_ROUNDS
    }

    /// Who reviews at `stage` the work of the roles `did` names: the
    /// stage's role, or any role of its kind — never a role that did the
    /// work: a stage that would be one of them (or a kind with no other role
    /// that can run, or a role that cannot run) is the lead's.
    fn reviewer(
        &self,
        stage: &super::super::templates::Stage,
        did: &[&str],
    ) -> (Reviewer, Option<String>) {
        use super::super::templates::{BY_LEAD, BY_USER};
        let by = stage.by.trim();
        match by {
            BY_LEADING => (Reviewer::Leading, None),
            BY_USER => (Reviewer::User, None),
            BY_LEAD => (Reviewer::Lead, None),
            _ if Some(by) == self.lead.as_deref() => (Reviewer::Lead, None),
            _ if self.roles.iter().any(|r| r.id == by) => match did.contains(&by) {
                true => (Reviewer::Lead, None),
                false => (Reviewer::Role, Some(by.to_string())),
            },
            _ if self
                .roles
                .iter()
                .any(|r| r.kind.as_deref() == Some(by) && !did.contains(&r.id.as_str())) =>
            {
                (Reviewer::Kind, Some(by.to_string()))
            }
            _ => (Reviewer::Lead, None),
        }
    }

    /// The roles that did goal `goal`'s work ([`did_work`]), as its final
    /// review counts them: one that changes nothing made none of it, whatever
    /// class the lead gave what it was to read.
    pub(super) fn makers<'a>(&self, tasks: &'a [Task], goal: u64) -> Vec<&'a str> {
        let reads = |id: &str| self.roles.iter().any(|r| r.read_only && r.id == id);
        let mut did = did_work(tasks, goal);
        did.retain(|id| !reads(id));
        did
    }

    /// The review state `task` takes at `stage`, in `round`.
    pub(super) fn state(
        &self,
        stage: &super::super::templates::Stage,
        task: &Task,
        round: u8,
    ) -> ReviewState {
        let did: Vec<&str> = task.role.as_deref().into_iter().collect();
        self.state_of(stage, &did, round)
    }

    /// The review state at `stage`, in `round`, of work the roles `did`
    /// names did.
    pub(super) fn state_of(
        &self,
        stage: &super::super::templates::Stage,
        did: &[&str],
        round: u8,
    ) -> ReviewState {
        let (reviewer, by) = self.reviewer(stage, did);
        ReviewState {
            stage: stage.id.clone(),
            reviewer,
            by,
            round,
            ..Default::default()
        }
    }
}

/// How a history line names a review stage and who reviews there.
pub fn stage_line(s: &ReviewState) -> String {
    match (s.needs_ruling, s.round) {
        (true, r) => format!("{}, a ruling by the lead (round {r})", s.stage),
        (false, 0 | 1) => format!("{}, by {}", s.stage, s.who()),
        (false, r) => format!("{}, by {} (round {r})", s.stage, s.who()),
    }
}

/// How a history line (and a notice) says a verdict.
pub fn verdict_line(v: &Verdict) -> String {
    let what = match v.verdict {
        VerdictKind::Approve => "approve",
        VerdictKind::Changes => "changes",
    };
    let at = match v.stage.as_str() {
        "" => String::new(),
        s => format!(" at stage {s}"),
    };
    let (critical, important) = v.weight();
    let found = match v.findings.len() {
        0 => String::new(),
        n => format!(
            " ({n} finding{}{})",
            if n == 1 { "" } else { "s" },
            match (critical, important) {
                (0, 0) => String::new(),
                (0, i) => format!(", {i} important"),
                (c, 0) => format!(", {c} critical"),
                (c, i) => format!(", {c} critical, {i} important"),
            }
        ),
    };
    let spec = match v.spec {
        Spec::Ok => "",
        Spec::Missing => "; something it asks is missing",
        Spec::Extra => "; it does more than it asks",
    };
    format!("{what}{at}{found}{spec}")
}

/// A review task's result: its verdict in a sentence.
pub(super) fn verdict_summary(v: &Verdict) -> String {
    let said = match v.summary.as_str() {
        "" => String::new(),
        s => format!(": {s}"),
    };
    format!("Verdict: {}{said}", verdict_line(v))
}

/// Keep a verdict on its task, the last [`MAX_VERDICTS`].
pub(super) fn keep_verdict(task: &mut Task, v: Verdict) {
    task.verdicts.push(v);
    if task.verdicts.len() > MAX_VERDICTS {
        let excess = task.verdicts.len() - MAX_VERDICTS;
        task.verdicts.drain(..excess);
    }
}

/// Task `task`'s work goes back from review — a reviewer's changes, or its
/// gate's failure (`by` says who) — to its role, one round more when it
/// comes back: in its role's last round and the new sessions' but the
/// last, to a new session ([`ReviewState::fresh`]). Past those (`ruling`:
/// a reviewer's or the gate's send-back) it stays at its stage for the
/// lead's ruling instead ([`ReviewState::needs_ruling`]). What happened
/// goes into `kinds`.
pub(super) fn send_back(
    task: &mut Task,
    rule: &ReviewRule,
    ruling: bool,
    by: &str,
    now: i64,
    kinds: &mut Vec<ChangeKind>,
) {
    if ruling {
        // Its role's session and the new sessions did not get it through:
        // it waits here for the lead's ruling.
        if let Some(s) = task.review.as_mut() {
            s.reviewer = Reviewer::Lead;
            s.by = None;
            s.child = None;
            s.needs_ruling = true;
            let line = stage_line(s);
            task.log(now, SYSTEM, "stage", Some(line));
        }
        kinds.push(ChangeKind::Review);
        kinds.push(ChangeKind::RulingDue);
        return;
    }
    let round = task.review.as_ref().map_or(0, |s| s.round);
    task.status = TaskStatus::Todo;
    task.claimed_by = None;
    task.ended_at = None;
    // Sent back in its role's last round (or a new session's but the
    // last): a new session of the role takes it.
    // (Another team goes on as it does its own work.)
    let fresh = task.review.is_some() && task.team.is_none() && rule.fresh_after(round);
    if let Some(s) = task.review.as_mut() {
        s.child = None;
        s.needs_ruling = false;
        s.fresh = fresh;
    }
    task.log(now, by, "status", Some("review → todo".into()));
    kinds.push(ChangeKind::Reopened);
    if fresh {
        task.log(
            now,
            SYSTEM,
            "fresh",
            Some(format!(
                "sent back in round {round}: a new session of its role takes it"
            )),
        );
        kinds.push(ChangeKind::Fresh);
    }
}

/// What a review task says its stage looks at (its `focus`), as a
/// sentence after the rest.
pub(super) fn looks_at(stage: Option<&super::super::templates::Stage>) -> String {
    stage
        .map(|s| clean(&s.focus, super::super::templates::STAGE_FOCUS_MAX))
        .filter(|f| !f.is_empty())
        .map(|f| match f.ends_with(['.', '!', '?']) {
            true => format!(" It looks at: {f}"),
            false => format!(" It looks at: {f}."),
        })
        .unwrap_or_default()
}

/// Whether `role` may take `task`: never a review of the work its own role
/// did (`tasks`: the board's, the work task among them) — for a goal's
/// final review, a task of the goal that its role did ([`did_work`]), which
/// one that changes nothing never does.
pub fn may_take(tasks: &[Task], task: &Task, role: &RoleRef) -> bool {
    match (task.review_of, task.review_of_goal) {
        (Some(of), _) => !tasks
            .iter()
            .any(|w| w.id == of && w.role.as_ref() == Some(&role.id)),
        (None, Some(g)) => role.read_only || !did_work(tasks, g).contains(&role.id.as_str()),
        (None, None) => true,
    }
}

impl Board {
    /// Mother Claude opens the review task of task `id`'s stage, when a
    /// role or a kind reviews there and none is open (docs/TEAMS.md "Review
    /// stages"): a task of class `review` for that role or kind, in the
    /// task's goal and at its priority, saying what the stage looks at. The
    /// changes: the review task, then the task that names it — none when
    /// there is nothing to open.
    pub fn open_review(&mut self, id: u64, rule: &ReviewRule, now: i64) -> Vec<Change> {
        let Some(work) = self.get(id) else {
            return Vec::new();
        };
        // Its gate first: the review opens once the gate let it through.
        if work.gate_pending() {
            return Vec::new();
        }
        let Some(st) = work
            .stage()
            .filter(|s| matches!(s.reviewer, Reviewer::Role | Reviewer::Kind) && s.child.is_none())
            .cloned()
        else {
            return Vec::new();
        };
        let Some(by) = st.by.clone() else {
            return Vec::new();
        };
        let focus = looks_at(rule.stages.iter().find(|s| s.id == st.stage));
        let whose = work
            .for_whom()
            .map(|w| format!(" ({w})"))
            .unwrap_or_default();
        let round = match st.round {
            0 | 1 => String::new(),
            r => format!(", round {r}"),
        };
        let gate = match work.gate.as_ref() {
            Some(g) if g.state == GateState::Passed => {
                format!(
                    " Mother Claude ran the gate on it ({}): it passed.",
                    g.commands_words()
                )
            }
            Some(g) if g.went_without() => {
                format!(" Mother Claude's run of the gate: {}.", g.told_without())
            }
            Some(g) => format!(
                " Mother Claude's run of the gate ({}) {}.",
                g.shown(),
                g.line()
            ),
            None => String::new(),
        };
        let child_id = self.next_id.max(1);
        let mut child = Task {
            id: child_id,
            title: clean(&format!("Review task {id}: {}", work.title), TITLE_MAX),
            goal: format!(
                "Review the work of task {id}{whose} at stage {}{round}: does it do what its \
                 packet asks, and is it right?{focus}{gate} Give your verdict with task_review.",
                st.stage
            ),
            role: (st.reviewer == Reviewer::Role).then(|| by.clone()),
            kind: (st.reviewer == Reviewer::Kind).then(|| by.clone()),
            class: Some("review".into()),
            goal_id: work.goal_id,
            priority: work.priority,
            status: TaskStatus::Todo,
            review_of: Some(id),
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
                "for {}, to review task {id} at stage {}",
                child.for_whom().unwrap_or_default(),
                st.stage
            )),
        );
        let want = self.wait_facts().wanted(&child);
        set_wait(&mut child, want, now);
        self.next_id = child_id + 1;
        self.tasks.push(child.clone());
        let Ok(work) = self.get_mut(id) else {
            return Vec::new();
        };
        if let Some(s) = work.review.as_mut() {
            s.child = Some(child_id);
        }
        work.updated_at = now;
        let work = Change {
            task: work.clone(),
            kinds: Vec::new(),
            actor: Actor::System,
            before: TaskStatus::Review,
            held_by: None,
        };
        self.prune();
        vec![
            Change {
                task: child,
                kinds: vec![ChangeKind::Created],
                actor: Actor::System,
                before: TaskStatus::Todo,
                held_by: None,
            },
            work,
        ]
    }

    /// A session took task `id` after it was sent back past its role's
    /// rounds ([`ReviewState::fresh`]): `step` when it is a new session of
    /// the role, the escalation it runs at (one above what the role's
    /// conversation would run at: kept as the task's own); `None` when the
    /// role's session is one Mother Claude does not start, which goes on
    /// with it. `None` back: not such a task, or `session` does not hold
    /// it.
    pub fn took_fresh(
        &mut self,
        id: u64,
        session: &str,
        step: Option<u8>,
        now: i64,
    ) -> Option<Change> {
        let task = self.get_mut(id).ok()?;
        if !task.status.held() || task.claimed_by.as_deref() != Some(session) {
            return None;
        }
        task.review.as_mut().filter(|s| s.fresh)?.fresh = false;
        match step {
            Some(step) => {
                task.escalations = task.escalations.max(step);
                let line = format!(
                    "step {}: a new session of its role took it",
                    task.escalations
                );
                task.log(now, SYSTEM, "escalated", Some(line));
            }
            None => task.log(
                now,
                SYSTEM,
                "fresh",
                Some("its role's session is one Mother Claude does not start: it goes on".into()),
            ),
        }
        task.updated_at = now;
        Some(Change {
            task: task.clone(),
            kinds: Vec::new(),
            actor: Actor::System,
            before: task.status,
            held_by: Some(session.to_string()),
        })
    }

    /// A verdict on the work of task `id` (the task, or a review task of
    /// it) at the stage it waits at (docs/TEAMS.md "Review stages"): from
    /// the session that holds its open review task, from the lead at the
    /// lead's stage, from the user at the lead's or the user's — and, in a
    /// team without stages, from the lead or the user. Approve: the next
    /// stage that takes it, or done. Changes: back to its role with the
    /// findings, one round more; done again, it resumes at this stage. In
    /// the role's last round (`rule.rounds()`) and the new sessions' but
    /// the last, a new session of the role takes it ([`ReviewState::fresh`]);
    /// after those a reviewer's changes leave it here for the lead's ruling
    /// ([`ReviewState::needs_ruling`]), and the lead's verdict then — or its
    /// changes past those rounds — carries a ruling. Each verdict is kept
    /// with where its work ended ([`Verdict::head`]). The changes: the
    /// review task its holder closed, then the task.
    pub fn review(
        &mut self,
        id: u64,
        draft: VerdictDraft,
        actor: &Actor,
        rule: &ReviewRule,
        now: i64,
    ) -> Result<Vec<Change>, BoardError> {
        let named = self.get(id).ok_or(BoardError::NotFound(id))?;
        if let Some(g) = named.review_of_goal {
            return Err(BoardError::Conflict(format!(
                "Task {id} is goal {g}'s final review: give the verdict on the goal (task_review \
                 {{\"goal\": {g}, …}})."
            )));
        }
        let wid = named.review_of.unwrap_or(id);
        let work = self.get(wid).ok_or(BoardError::NotFound(wid))?.clone();
        if work.status != TaskStatus::Review {
            return Err(BoardError::Conflict(format!(
                "Task {wid} is {}: it does not wait for a review.",
                work.status.as_str()
            )));
        }
        let lead = matches!(actor, Actor::Session { lead: true, .. });
        let user = matches!(actor, Actor::User(_));
        if work.gate_pending() {
            return Err(BoardError::Conflict(gate_runs(&work, user)));
        }
        let state = work.review.clone();
        let child = state
            .as_ref()
            .and_then(|s| s.child)
            .and_then(|c| self.get(c))
            .filter(|c| !c.status.ended())
            .cloned();
        // Who may give it.
        let mut closes = None;
        match &state {
            Some(st) if matches!(st.reviewer, Reviewer::Role | Reviewer::Kind) => {
                let holds = child.as_ref().is_some_and(|c| {
                    c.status.held()
                        && actor.session().is_some()
                        && c.claimed_by.as_deref() == actor.session()
                });
                if !holds {
                    return Err(BoardError::Denied(match &child {
                        Some(c) if lead || user => format!(
                            "Task {wid} is at review stage {} with {} (review task {}): its \
                             verdict decides. You can send the task back (status todo){} or \
                             cancel it.",
                            st.stage,
                            st.who(),
                            c.id,
                            if user {
                                ", accept it outright (status done)"
                            } else {
                                ""
                            }
                        ),
                        Some(c) => format!(
                            "Task {wid}'s review at stage {} is task {}, which you do not hold.",
                            st.stage, c.id
                        ),
                        None => format!(
                            "Task {wid} waits for its review task at stage {} ({}): Mother \
                             Claude opens it.",
                            st.stage,
                            st.who()
                        ),
                    }));
                }
                closes = child;
            }
            Some(st) if st.reviewer == Reviewer::Lead => {
                if !lead && !user {
                    return Err(BoardError::Denied(match st.needs_ruling {
                        true => format!(
                            "Task {wid} waits for the lead's ruling at stage {}: it was sent back \
                             {}.",
                            st.stage,
                            times(st.round)
                        ),
                        false => format!(
                            "Task {wid} waits for the lead's review at stage {}.",
                            st.stage
                        ),
                    }));
                }
            }
            Some(st) => {
                if !user {
                    return Err(BoardError::Denied(format!(
                        "Task {wid} waits for your user's review at stage {}: they give the \
                         verdict on the board.",
                        st.stage
                    )));
                }
            }
            None => {
                if !lead && !user {
                    return Err(BoardError::Denied(format!(
                        "Task {wid} waits for the lead's review."
                    )));
                }
            }
        }
        // A verdict on the commit its giver read: refused once the work has
        // moved on from it (its role finished it again meanwhile).
        let now_at = work.work.as_ref().and_then(|w| w.head.as_deref());
        if let Some((read, now_at)) = moved_from(draft.head.as_deref(), now_at)? {
            let again = match user {
                true => "Look at it again, then give your verdict.".to_string(),
                false => format!(
                    "Read it again (task_diff {{\"id\": {wid}}}) and give your verdict on it as it \
                     is, with that head."
                ),
            };
            return Err(BoardError::Moved(format!(
                "Task {wid}'s work moved on since it was read: the verdict names {}, and its work \
                 is at {} now. {again}",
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
        // Past its role's rounds and the new sessions', the work goes back
        // only on a ruling: the lead's verdict carries one (yours may).
        let round = state.as_ref().map_or(0, |s| s.round);
        let past = state.is_some() && rule.ruling_after(round);
        let ruling_due = state.as_ref().is_some_and(|s| s.needs_ruling)
            || past && verdict == VerdictKind::Changes;
        if lead && ruling_due && ruling.is_none() {
            return Err(BoardError::Invalid(format!(
                "A ruling is due on task {wid}: its review is in round {round}, after {} rounds \
                 with its role's session and {} with new sessions. Give your verdict with a \
                 ruling — what you decided, why, and what it costs if that is wrong (\"ruling\": \
                 {{\"decided\": …, \"why\": …, \"costIfWrong\": …}}).",
                rule.rounds(),
                super::super::templates::FRESH_ROUNDS
            )));
        }
        let by_reviewer = closes.is_some();
        // Nothing is refused from here on.
        let by = actor.label();
        let stages = rule.stages_for(&work);
        let next = state.as_ref().and_then(|st| {
            let at = stages.iter().position(|s| s.id == st.stage)?;
            stages.get(at + 1).map(|s| rule.state(s, &work, st.round))
        });
        let v = Verdict {
            at: now,
            by: by.clone(),
            stage: state.as_ref().map(|s| s.stage.clone()).unwrap_or_default(),
            round: state.as_ref().map_or(0, |s| s.round),
            verdict,
            spec,
            summary: clean(&draft.summary, SUMMARY_MAX),
            findings,
            cannot_verify,
            head: work.work.as_ref().and_then(|w| w.head.clone()),
            extra: BTreeMap::new(),
        };
        let mut out = Vec::new();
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
            out.push(Change {
                task: ct.clone(),
                kinds: vec![ChangeKind::Done],
                actor: actor.clone(),
                before,
                held_by: c.claimed_by.clone(),
            });
        }
        let facts = self.wait_facts();
        let task = self.get_mut(wid)?;
        let before = task.status;
        let held_by = task.claimed_by.clone();
        task.log(now, &by, "verdict", Some(verdict_line(&v)));
        keep_verdict(task, v);
        let mut kinds = vec![ChangeKind::Reviewed];
        match (verdict, next) {
            (VerdictKind::Approve, Some(st)) => {
                task.log(now, SYSTEM, "stage", Some(stage_line(&st)));
                task.review = Some(st);
                kinds.push(ChangeKind::Review);
            }
            (VerdictKind::Approve, None) => {
                task.status = TaskStatus::Done;
                task.ended_at = Some(now);
                task.blocked = None;
                if let Some(s) = task.review.as_mut() {
                    s.child = None;
                    s.needs_ruling = false;
                }
                task.log(now, &by, "status", Some("review → done".into()));
                kinds.push(ChangeKind::Done);
            }
            (VerdictKind::Changes, _) => {
                send_back(task, rule, past && by_reviewer, &by, now, &mut kinds);
            }
        }
        let want = facts.wanted(task);
        set_wait(task, want, now);
        let decision = ruling.map(|r| {
            task.log(now, &by, "ruling", Some(r.line()));
            kinds.push(ChangeKind::Ruled);
            Decision::of(r, now, &by, Some(wid), task.goal_id)
        });
        out.push(Change {
            task: task.clone(),
            kinds,
            actor: actor.clone(),
            before,
            held_by,
        });
        if let Some(d) = decision {
            self.record(d);
        }
        Ok(out)
    }

    /// The review tasks in line with the tasks they review: an open one its
    /// task no longer names (the task was sent back, accepted, cancelled or
    /// given to another role meanwhile) is cancelled, and a task whose
    /// review task ended without its verdict (cancelled, pruned) forgets it,
    /// so that Mother Claude opens another.
    pub(super) fn settle_reviews(&mut self, now: i64) -> Vec<Change> {
        let named: HashMap<u64, Option<u64>> = self
            .tasks
            .iter()
            .filter_map(|t| t.stage().map(|s| (t.id, s.child)))
            .collect();
        let open: HashSet<u64> = self
            .tasks
            .iter()
            .filter(|t| t.review_of.is_some() && !t.status.ended())
            .map(|t| t.id)
            .collect();
        let mut out = Vec::new();
        for task in &mut self.tasks {
            if let Some(of) = task.review_of {
                if task.status.ended() || named.get(&of).copied().flatten() == Some(task.id) {
                    continue;
                }
                let before = task.status;
                let held_by = task.claimed_by.take();
                task.status = TaskStatus::Cancelled;
                task.ended_at = Some(now);
                task.log(
                    now,
                    SYSTEM,
                    "status",
                    Some(format!(
                        "{} → cancelled (task {of} no longer waits for this review)",
                        before.as_str()
                    )),
                );
                set_wait(task, None, now);
                out.push(Change {
                    task: task.clone(),
                    kinds: vec![ChangeKind::Cancelled],
                    actor: Actor::System,
                    before,
                    held_by,
                });
                continue;
            }
            if task.status != TaskStatus::Review {
                continue;
            }
            let Some(st) = task.review.as_mut() else {
                continue;
            };
            if st.child.is_some_and(|c| !open.contains(&c)) {
                st.child = None;
                task.updated_at = now;
                out.push(Change {
                    task: task.clone(),
                    kinds: Vec::new(),
                    actor: Actor::System,
                    before: TaskStatus::Review,
                    held_by: None,
                });
            }
        }
        out
    }
}
