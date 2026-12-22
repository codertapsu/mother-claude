//! Suggestions at a goal's close (docs/TEAMS.md "Suggestions"): what the
//! lead would change in its team after a goal — a line for a role's
//! charter, the review rounds, a review stage, a check — each with what the
//! goal showed. A state on the goal, never a card: a suggestion changes the
//! team only once the user applies it, as a roster edit of their own
//! (`orchestration::roster`), and none can name a permission mode, a
//! computer, an account, a budget, or a role's paths or tools — its kinds
//! cannot say them.

use super::super::templates::{Check, Stage, ROUNDS_MAX};
use super::*;

/// What a suggestion would change.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SuggestionKind {
    /// A line added to the end of a role's charter (`role`, `text`).
    CharterAppend,
    /// The rounds of review a task's work gets from its role's
    /// conversation (`value`: 1 to [`ROUNDS_MAX`]).
    ReviewRounds,
    /// A review stage added after the team's (`value`: the stage, as a
    /// template writes it).
    Stage,
    /// A check added after the team's (`value`: the check, as a template
    /// writes it).
    Check,
    /// None of these: one a newer version wrote, shown and never applied.
    #[default]
    #[serde(other)]
    Other,
}

impl SuggestionKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::CharterAppend => "charterAppend",
            Self::ReviewRounds => "reviewRounds",
            Self::Stage => "stage",
            Self::Check => "check",
            Self::Other => "other",
        }
    }
}

/// Where a suggestion stands.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SuggestionState {
    /// The user applied it: the team changed.
    Applied,
    /// The user dismissed it.
    Dismissed,
    /// It waits for the user. (A state a newer version writes reads as
    /// this.)
    #[default]
    #[serde(other)]
    Open,
}

/// A change the lead suggests to its team as it closes a goal.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Suggestion {
    /// Its number on its goal, from 1; never given again.
    pub id: u64,
    pub kind: SuggestionKind,
    /// The role whose charter it adds to (`charterAppend`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    /// What it says: the line it adds to a charter, or the change in a
    /// line.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub text: String,
    /// What it sets: the rounds, or the stage or the check it adds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<Value>,
    /// Why: what the goal showed.
    pub why: String,
    pub state: SuggestionState,
    pub suggested_at: i64,
    pub suggested_by: String,
    /// Who applied or dismissed it, and when.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub decided: Option<SuggestionDecided>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// Who decided a [`Suggestion`], and when.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SuggestionDecided {
    pub at: i64,
    pub by: String,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// A suggestion as the lead gives it (`team_goal {"status": "done",
/// "suggestions": [...]}`).
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SuggestionDraft {
    pub kind: SuggestionKind,
    pub role: Option<String>,
    pub text: String,
    pub value: Option<Value>,
    pub why: String,
}

impl Suggestion {
    /// It waits for the user.
    pub fn is_open(&self) -> bool {
        self.state == SuggestionState::Open
    }

    /// The stage it adds (`stage`).
    pub fn stage(&self) -> Option<Stage> {
        match self.kind {
            SuggestionKind::Stage => serde_json::from_value(self.value.clone()?).ok(),
            _ => None,
        }
    }

    /// The check it adds (`check`).
    pub fn check(&self) -> Option<Check> {
        match self.kind {
            SuggestionKind::Check => serde_json::from_value(self.value.clone()?).ok(),
            _ => None,
        }
    }

    /// The rounds it sets (`reviewRounds`).
    pub fn rounds(&self) -> Option<u8> {
        match self.kind {
            SuggestionKind::ReviewRounds => self
                .value
                .as_ref()?
                .as_u64()
                .and_then(|n| u8::try_from(n).ok()),
            _ => None,
        }
    }
}

/// Suggestions as a line names them: "suggestion 3", "suggestions 3, 4".
pub fn suggestions_named(ids: &[u64]) -> String {
    let list: Vec<String> = ids.iter().map(u64::to_string).collect();
    match list.as_slice() {
        [one] => format!("suggestion {one}"),
        _ => format!("suggestions {}", list.join(", ")),
    }
}

/// `value`'s fields that a `T` would keep only as unknown ones: a newer
/// version's, or ones a suggestion never sets.
fn unknown_fields(extra: &BTreeMap<String, Value>) -> Option<String> {
    (!extra.is_empty()).then(|| extra.keys().cloned().collect::<Vec<_>>().join(", "))
}

/// The fields of a stage, as a suggestion's value gives them.
const STAGE_FIELDS: &str = "{\"id\", \"by\", \"focus\", \"classes\", \"paths\", \"finalOnly\"}";
/// The fields of a check, as a suggestion's value gives them.
const CHECK_FIELDS: &str =
    "{\"id\", \"title\", \"cmd\", \"folder\", \"classes\", \"paths\", \"minutes\", \"whole\", \
     \"artifacts\"}";

/// Suggestion `n`'s `value` as the `what` (a stage, a check) it adds, as a
/// template writes one (`fields`).
fn typed<T: serde::de::DeserializeOwned>(
    value: Value,
    n: usize,
    what: &str,
    fields: &str,
) -> Result<T, BoardError> {
    if !value.is_object() {
        return Err(BoardError::Invalid(format!(
            "Suggestion {n} adds a {what}: its value is the {what}, as a template writes one \
             ({fields})."
        )));
    }
    serde_json::from_value(value).map_err(|e| {
        BoardError::Invalid(format!(
            "Suggestion {n}'s {what} is not one a template takes: {e}."
        ))
    })
}

/// Draft `d`, the `n`th of its call, as a goal keeps it (its number, time
/// and giver left to the caller): every field its kind takes, nothing it
/// does not, and a stage or a check as a template writes one. Whether the
/// team takes it — the role it names, the rounds, the stage or the check
/// with the template's own — is `orchestration::suggestions` to say.
fn suggestion_of(d: &SuggestionDraft, n: usize) -> Result<Suggestion, BoardError> {
    let invalid = |m: String| Err(BoardError::Invalid(m));
    let kind = d.kind;
    let name = kind.as_str();
    if kind == SuggestionKind::Other {
        return invalid(format!(
            "Suggestion {n}'s kind is one of charterAppend, reviewRounds, stage or check: a \
             permission mode, a computer, an account, a budget, a role's paths or its tools stay \
             your user's to set."
        ));
    }
    let too_long = |what: &str, s: &str, max: usize| -> Result<String, BoardError> {
        let c = clean(s, usize::MAX);
        let chars = c.chars().count();
        if chars > max {
            return Err(BoardError::Invalid(format!(
                "Suggestion {n}'s {what} is {chars} characters: at most {max}."
            )));
        }
        Ok(unmarked(&c))
    };
    let why = too_long("why", &d.why, SUGGESTION_WHY_MAX)?;
    if why.is_empty() {
        return invalid(format!(
            "Suggestion {n} needs its why: what the goal showed."
        ));
    }
    let text = too_long("text", &d.text, SUGGESTION_MAX)?;
    let role = d
        .role
        .as_deref()
        .map(|r| clean(r, usize::MAX))
        .filter(|r| !r.is_empty());
    let value = d.value.clone().filter(|v| !v.is_null());
    let mut s = Suggestion {
        kind,
        why,
        text,
        ..Default::default()
    };
    if kind == SuggestionKind::CharterAppend {
        let Some(role) = role else {
            return invalid(format!(
                "Suggestion {n} adds to a role's charter: name the role (role)."
            ));
        };
        if s.text.is_empty() {
            return invalid(format!(
                "Suggestion {n} adds to {role}'s charter: give the line (text)."
            ));
        }
        if value.is_some() {
            return invalid(format!(
                "Suggestion {n} adds a line to {role}'s charter: the line is its text, and it \
                 takes no value."
            ));
        }
        s.role = Some(role);
        return Ok(s);
    }
    if role.is_some() {
        return invalid(format!(
            "Suggestion {n} is a {name}: it names no role (role is for charterAppend; a stage's \
             reviewer is its value's by)."
        ));
    }
    let Some(value) = value else {
        return invalid(format!(
            "Suggestion {n} is a {name}: give what it sets (value)."
        ));
    };
    s.value = Some(match kind {
        SuggestionKind::ReviewRounds => match value.as_u64() {
            Some(r) if (1..=u64::from(ROUNDS_MAX)).contains(&r) => Value::from(r),
            _ => {
                return invalid(format!(
                    "Suggestion {n} sets the review rounds: its value is a number from 1 to \
                     {ROUNDS_MAX}."
                ))
            }
        },
        SuggestionKind::Stage => {
            let stage: Stage = typed(value, n, "stage", STAGE_FIELDS)?;
            if let Some(fields) = unknown_fields(&stage.extra) {
                return invalid(format!(
                    "Suggestion {n}'s stage has what a stage does not take: {fields}."
                ));
            }
            serde_json::to_value(stage).map_err(|e| BoardError::Invalid(e.to_string()))?
        }
        SuggestionKind::Check => {
            let check: Check = typed(value, n, "check", CHECK_FIELDS)?;
            if let Some(fields) = unknown_fields(&check.extra) {
                return invalid(format!(
                    "Suggestion {n}'s check has what a check does not take: {fields}."
                ));
            }
            if check.machine_spec().is_some() {
                return invalid(format!(
                    "Suggestion {n}'s check names a computer (machine): which computer runs a \
                     check is your user's to set. Leave it out, and say in why where it should \
                     run."
                ));
            }
            serde_json::to_value(check).map_err(|e| BoardError::Invalid(e.to_string()))?
        }
        SuggestionKind::CharterAppend | SuggestionKind::Other => {
            return invalid(format!("Suggestion {n}'s kind takes no value."))
        }
    });
    Ok(s)
}

/// The lead's `drafts` as a goal would keep them: at most
/// [`MAX_SUGGESTIONS`], each with what its kind takes (see
/// [`suggestion_of`]). Their numbers, time and giver are the goal's to
/// give.
pub fn suggestions_of(drafts: &[SuggestionDraft]) -> Result<Vec<Suggestion>, BoardError> {
    if drafts.len() > MAX_SUGGESTIONS {
        return Err(BoardError::Invalid(format!(
            "Give at most {MAX_SUGGESTIONS} suggestions: the ones that matter most."
        )));
    }
    drafts
        .iter()
        .enumerate()
        .map(|(k, d)| suggestion_of(d, k + 1))
        .collect()
}

impl Goal {
    /// Its suggestions that wait for the user, oldest first.
    pub fn open_suggestions(&self) -> impl Iterator<Item = &Suggestion> {
        self.suggestions.iter().filter(|s| s.is_open())
    }
}

impl Board {
    /// Room on goal `goal` for `new` suggestions: at most
    /// [`MAX_SUGGESTIONS`] wait for the user at once, and a goal keeps at
    /// most [`MAX_SUGGESTIONS_KEPT`].
    pub(super) fn room_for_suggestions(&self, goal: &Goal, new: usize) -> Result<(), BoardError> {
        let open = goal.open_suggestions().count();
        if open + new > MAX_SUGGESTIONS {
            return Err(BoardError::Conflict(format!(
                "Goal {} has {open} suggestions your user has not decided yet: at most \
                 {MAX_SUGGESTIONS} wait at once. Close it with fewer, or without them.",
                goal.id
            )));
        }
        if goal.suggestions.len() + new > MAX_SUGGESTIONS_KEPT {
            return Err(BoardError::Conflict(format!(
                "Goal {} has had {} suggestions: at most {MAX_SUGGESTIONS_KEPT} are kept on a \
                 goal. Write to your user instead (team_send).",
                goal.id,
                goal.suggestions.len()
            )));
        }
        Ok(())
    }
}

impl Board {
    /// The user decides suggestion `s` on goal `id`: applied (the team
    /// changed: the caller made its roster edit first) or dismissed. Once
    /// decided it stays so.
    pub fn decide_suggestion(
        &mut self,
        id: u64,
        s: u64,
        state: SuggestionState,
        actor: &Actor,
        now: i64,
    ) -> Result<GoalChange, BoardError> {
        if !matches!(actor, Actor::User(_)) {
            return Err(BoardError::Denied(
                "Only the user applies or dismisses the lead's suggestions.".into(),
            ));
        }
        let action = match state {
            SuggestionState::Applied => "applied",
            SuggestionState::Dismissed => "dismissed",
            SuggestionState::Open => {
                return Err(BoardError::Invalid(
                    "A suggestion is applied or dismissed.".into(),
                ))
            }
        };
        let goal = self.goal(id).ok_or(BoardError::NoGoal(id))?;
        let found = goal
            .suggestions
            .iter()
            .find(|x| x.id == s)
            .ok_or(BoardError::NoSuggestion(id, s))?;
        if !found.is_open() {
            return Err(BoardError::Conflict(format!(
                "Suggestion {s} on goal {id} was {} already{}.",
                match found.state {
                    SuggestionState::Applied => "applied",
                    _ => "dismissed",
                },
                found
                    .decided
                    .as_ref()
                    .map(|d| format!(" ({})", d.by))
                    .unwrap_or_default()
            )));
        }
        let by = actor.label();
        let goal = self.goal_mut(id)?;
        if let Some(x) = goal.suggestions.iter_mut().find(|x| x.id == s) {
            x.state = state;
            x.decided = Some(SuggestionDecided {
                at: now,
                by: by.clone(),
                extra: BTreeMap::new(),
            });
        }
        goal.log(now, &by, action, Some(suggestions_named(&[s])));
        Ok(GoalChange {
            goal: goal.clone(),
            kinds: vec![GoalChangeKind::SuggestionDecided],
            actor: actor.clone(),
            before: goal.status,
            tasks: Vec::new(),
            questions: Vec::new(),
        })
    }
}
