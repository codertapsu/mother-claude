//! Rulings: what the lead and the user decided, and why.

use super::*;

/// A ruling: what the lead or the user decided rather than let the work
/// stall, why, and what it costs if it is wrong (docs/TEAMS.md
/// "Rulings"). The board keeps the last [`MAX_DECISIONS`].
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Decision {
    pub at: i64,
    /// Who ruled, as the history names them.
    pub by: String,
    /// The task it was given on, and that task's goal then; or the goal.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub task: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub goal: Option<u64>,
    pub decided: String,
    pub why: String,
    pub cost_if_wrong: String,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl Decision {
    pub(super) fn of(r: Ruling, at: i64, by: &str, task: Option<u64>, goal: Option<u64>) -> Self {
        Self {
            at,
            by: by.to_string(),
            task,
            goal,
            decided: r.decided,
            why: r.why,
            cost_if_wrong: r.cost_if_wrong,
            extra: BTreeMap::new(),
        }
    }
}

/// A ruling as the lead or the user gives it, on a task or a goal: each
/// part is needed.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Ruling {
    pub decided: String,
    pub why: String,
    pub cost_if_wrong: String,
}

impl Ruling {
    /// As the board keeps it; refused when a part is missing.
    pub(super) fn cleaned(&self) -> Result<Self, BoardError> {
        fits("What was decided (decided)", &self.decided, ITEM_MAX)?;
        fits("The ruling's why", &self.why, NOTE_MAX)?;
        fits(
            "What it costs if it is wrong (costIfWrong)",
            &self.cost_if_wrong,
            ITEM_MAX,
        )?;
        let r = Self {
            decided: clean(&self.decided, ITEM_MAX),
            why: clean(&self.why, NOTE_MAX),
            cost_if_wrong: clean(&self.cost_if_wrong, ITEM_MAX),
        };
        if r.decided.is_empty() || r.why.is_empty() || r.cost_if_wrong.is_empty() {
            return Err(BoardError::Invalid(
                "A ruling says what was decided (decided), why (why) and what it costs if it \
                 is wrong (costIfWrong)."
                    .into(),
            ));
        }
        Ok(r)
    }

    /// How a history line says it.
    pub(super) fn line(&self) -> String {
        format!(
            "{} (why: {}; if it is wrong: {})",
            self.decided, self.why, self.cost_if_wrong
        )
    }
}

/// Who may give a ruling: the lead or the user.
pub(super) fn may_rule(actor: &Actor) -> Result<(), BoardError> {
    match actor.manages() {
        true => Ok(()),
        false => Err(BoardError::Denied(
            "Only the lead or the user records a ruling (ruling): say what you need with \
             task_update (blocked, need) instead."
                .into(),
        )),
    }
}

impl Board {
    /// Keep a ruling, and only the last [`MAX_DECISIONS`].
    pub(super) fn record(&mut self, d: Decision) {
        self.decisions.push(d);
        if self.decisions.len() > MAX_DECISIONS {
            let excess = self.decisions.len() - MAX_DECISIONS;
            self.decisions.drain(..excess);
        }
    }

    /// The rulings, oldest first: those on `goal` (given on it or on a task
    /// of it then) and on `task`, when named.
    pub fn decisions_for(&self, goal: Option<u64>, task: Option<u64>) -> Vec<&Decision> {
        self.decisions
            .iter()
            .filter(|d| goal.is_none_or(|g| d.goal == Some(g)))
            .filter(|d| task.is_none_or(|t| d.task == Some(t)))
            .collect()
    }
}
