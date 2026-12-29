//! Questions on a goal (docs/TEAMS.md "Questions on a goal"): what the lead
//! asks the user about a goal — a few options, the one it recommends, what
//! the answer changes — answered on the goal's sheet from any device, and
//! kept with the goal as what was agreed. A state on the board, never a
//! card: it survives a restart and reaches the lead as a notice.

use super::*;

/// A question the lead asks the user about a goal.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Question {
    /// Its number on its goal, from 1; never given again.
    pub id: u64,
    pub text: String,
    /// The answers it offers, at most [`MAX_OPTIONS`]; none: an answer in
    /// words.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<String>,
    /// More than one option may be picked.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub multi: bool,
    /// An answer in words is welcome beside the options.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub free_text: bool,
    /// What its answer changes: why the lead asks.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub why: String,
    /// The option the lead recommends, by its number (from 1).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recommended: Option<u8>,
    pub asked_at: i64,
    pub asked_by: String,
    /// The user's answer, once given.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub answer: Option<Answer>,
    /// When the lead took it back unanswered.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub withdrawn_at: Option<i64>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// The user's answer to a [`Question`].
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Answer {
    pub at: i64,
    pub by: String,
    /// The options picked, by their numbers (from 1).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub picked: Vec<u8>,
    /// What they wrote.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub text: String,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl Question {
    /// It waits for the user's answer: neither answered nor withdrawn.
    pub fn is_open(&self) -> bool {
        self.answer.is_none() && self.withdrawn_at.is_none()
    }

    /// Its answer as the lead hears it: the options picked, by their words,
    /// then what the user wrote. `None` while it has none.
    pub fn answer_words(&self) -> Option<String> {
        let a = self.answer.as_ref()?;
        let picked: Vec<String> = a
            .picked
            .iter()
            .filter_map(|n| self.options.get(usize::from(*n).checked_sub(1)?))
            .map(|o| format!("«{o}»"))
            .collect();
        let text = (!a.text.is_empty()).then(|| format!("«{}»", a.text));
        Some(match (picked.is_empty(), text) {
            (false, Some(t)) => format!("{}, and wrote {t}", picked.join(" and ")),
            (false, None) => picked.join(" and "),
            (true, Some(t)) => t,
            (true, None) => "nothing".into(),
        })
    }
}

/// A question as the lead asks it (`team_goal {"id", "ask": [...]}`).
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct QuestionDraft {
    pub text: String,
    pub options: Vec<String>,
    pub multi: bool,
    pub free_text: bool,
    pub why: String,
    pub recommended: Option<u8>,
}

/// The user's answer as they give it (`POST …/questions/{q}`).
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AnswerDraft {
    pub picked: Vec<u8>,
    pub text: String,
}

/// Question `draft`, the `n`th of its call, as a goal keeps it (its
/// number, time and asker left to the caller).
fn question_of(draft: QuestionDraft, n: usize) -> Result<Question, BoardError> {
    let invalid = |m: String| Err(BoardError::Invalid(m));
    fits(&format!("Question {n}"), &draft.text, QUESTION_MAX)?;
    fits(&format!("Question {n}'s why"), &draft.why, WHY_MAX)?;
    let text = clean(&draft.text, QUESTION_MAX);
    if text.is_empty() {
        return invalid(format!("Question {n} needs its text."));
    }
    let why = clean(&draft.why, WHY_MAX);
    if why.is_empty() {
        return invalid(format!(
            "Question {n} needs its why: what its answer changes."
        ));
    }
    if draft.options.len() > MAX_OPTIONS {
        return invalid(format!(
            "Question {n} offers {} options: at most {MAX_OPTIONS}.",
            draft.options.len()
        ));
    }
    let mut options: Vec<String> = Vec::new();
    for (k, raw) in draft.options.iter().enumerate() {
        fits(&format!("Question {n}'s option {}", k + 1), raw, OPTION_MAX)?;
        let o = clean(raw, OPTION_MAX).replace(['\n', '\t'], " ");
        if o.is_empty() {
            return invalid(format!("Question {n}'s option {} is empty.", k + 1));
        }
        if options.iter().any(|x| x.to_lowercase() == o.to_lowercase()) {
            return invalid(format!("Question {n} offers «{o}» twice."));
        }
        options.push(o);
    }
    if options.len() == 1 {
        return invalid(format!(
            "Question {n} offers one option: give two at least, or none for an answer in \
             words."
        ));
    }
    if draft.multi && options.is_empty() {
        return invalid(format!(
            "Question {n} lets several options be picked (multi) but offers none."
        ));
    }
    if let Some(r) = draft.recommended {
        if options.is_empty() {
            return invalid(format!(
                "Question {n} recommends an option but offers none: say what you recommend \
                 in its why."
            ));
        }
        if r == 0 || usize::from(r) > options.len() {
            return invalid(format!(
                "Question {n} recommends option {r}: its options are 1 to {}.",
                options.len()
            ));
        }
    }
    Ok(Question {
        text,
        free_text: draft.free_text && !options.is_empty(),
        multi: draft.multi,
        recommended: draft.recommended,
        options,
        why,
        ..Default::default()
    })
}

/// The goals' questions as a line names them: "question 3", "questions 3, 4".
pub fn questions_named(ids: &[u64]) -> String {
    let list: Vec<String> = ids.iter().map(u64::to_string).collect();
    match list.as_slice() {
        [one] => format!("question {one}"),
        _ => format!("questions {}", list.join(", ")),
    }
}

impl Goal {
    /// Its questions that wait for the user's answer, oldest first.
    pub fn open_questions(&self) -> impl Iterator<Item = &Question> {
        self.questions.iter().filter(|q| q.is_open())
    }

    /// Since when its oldest open question waits.
    pub fn asking_since(&self) -> Option<i64> {
        self.open_questions().map(|q| q.asked_at).min()
    }

    /// Once nothing of it waits for an answer, what it asks for next is its
    /// leading lead's again ([`Self::for_user`]).
    fn nothing_waits(&mut self) {
        if self.asked_at.is_none() && self.asking_since().is_none() {
            self.for_user = false;
        }
    }
}

impl Board {
    /// The lead asks the user questions on goal `id` (`ask`, at most
    /// [`ASK_AT_ONCE`]) or takes some back unanswered (`withdraw`). The goal
    /// is open; at most [`MAX_OPEN_QUESTIONS`] wait at once. A plan that
    /// waits for the user's approval waits for the answers first: its ask
    /// is taken back, and the lead asks again once they are in. Everything
    /// is checked before anything changes.
    pub fn ask_questions(
        &mut self,
        id: u64,
        ask: Vec<QuestionDraft>,
        withdraw: Vec<u64>,
        actor: &Actor,
        now: i64,
    ) -> Result<GoalChange, BoardError> {
        if !matches!(actor, Actor::Session { lead: true, .. }) {
            return Err(BoardError::Denied(
                "Only the lead asks the user questions on a goal: write to the lead instead \
                 (team_send, to: \"lead\")."
                    .into(),
            ));
        }
        if ask.is_empty() && withdraw.is_empty() {
            return Err(BoardError::Invalid(
                "Nothing to ask or withdraw: ask gives the questions, withdraw their numbers."
                    .into(),
            ));
        }
        if ask.len() > ASK_AT_ONCE {
            return Err(BoardError::Invalid(format!(
                "Ask at most {ASK_AT_ONCE} questions at a time: your user answers a few at once \
                 better, and you may ask more once they have."
            )));
        }
        let goal = self.goal(id).ok_or(BoardError::NoGoal(id))?;
        if goal.status.ended() {
            return Err(BoardError::Conflict(format!(
                "Goal {id} is {}: nothing is asked on it now.",
                goal.status.as_str()
            )));
        }
        let mut gone: Vec<u64> = Vec::new();
        for q in withdraw {
            if gone.contains(&q) {
                continue;
            }
            match goal.questions.iter().find(|x| x.id == q) {
                None => return Err(BoardError::NoQuestion(id, q)),
                Some(x) if x.answer.is_some() => {
                    return Err(BoardError::Conflict(format!(
                        "Question {q} on goal {id} is answered already: there is nothing to \
                         withdraw."
                    )))
                }
                Some(x) if x.withdrawn_at.is_some() => {
                    return Err(BoardError::Conflict(format!(
                        "Question {q} on goal {id} was withdrawn already."
                    )))
                }
                Some(_) => gone.push(q),
            }
        }
        let asked = ask
            .into_iter()
            .enumerate()
            .map(|(n, d)| question_of(d, n + 1))
            .collect::<Result<Vec<_>, _>>()?;
        let open = goal.open_questions().count() - gone.len() + asked.len();
        if open > MAX_OPEN_QUESTIONS {
            return Err(BoardError::Conflict(format!(
                "Goal {id} would have {open} questions waiting for your user: at most \
                 {MAX_OPEN_QUESTIONS} wait at once. Wait for their answers, or withdraw some."
            )));
        }
        if goal.questions.len() + asked.len() > MAX_QUESTIONS {
            return Err(BoardError::Conflict(format!(
                "Goal {id} has had {} questions: at most {MAX_QUESTIONS} are kept on a goal. \
                 Write to your user instead (team_send).",
                goal.questions.len()
            )));
        }
        let by = actor.label();
        let goal = self.goal_mut(id)?;
        let mut kinds = Vec::new();
        let mut ids = Vec::new();
        for q in &gone {
            if let Some(x) = goal.questions.iter_mut().find(|x| x.id == *q) {
                x.withdrawn_at = Some(now);
            }
        }
        if !gone.is_empty() {
            goal.log(now, &by, "withdrew", Some(questions_named(&gone)));
            kinds.push(GoalChangeKind::Withdrawn);
            ids.extend(&gone);
        }
        let mut next = goal.questions.iter().map(|q| q.id).max().unwrap_or(0);
        let mut new = Vec::new();
        for mut q in asked {
            next += 1;
            q.id = next;
            q.asked_at = now;
            q.asked_by = by.clone();
            new.push(q.id);
            goal.questions.push(q);
        }
        if !new.is_empty() {
            goal.log(now, &by, "asked", Some(questions_named(&new)));
            kinds.push(GoalChangeKind::Questions);
            ids.extend(&new);
            // The plan waits for the answers: its approval is asked again
            // once they are in.
            if goal.asked_at.take().is_some() {
                goal.log(now, &by, "ask taken back", Some("questions first".into()));
                kinds.push(GoalChangeKind::Unasked);
            }
        }
        goal.nothing_waits();
        Ok(GoalChange {
            goal: goal.clone(),
            kinds,
            actor: actor.clone(),
            before: goal.status,
            tasks: Vec::new(),
            questions: ids,
        })
    }

    /// The user answers question `q` on goal `id`: the options picked (by
    /// their numbers, one unless it is `multi`) and what they wrote — one of
    /// them at least; words only when it offers no option.
    pub fn answer_question(
        &mut self,
        id: u64,
        q: u64,
        draft: AnswerDraft,
        actor: &Actor,
        now: i64,
    ) -> Result<GoalChange, BoardError> {
        if !matches!(actor, Actor::User(_) | Actor::Leading(_)) {
            return Err(BoardError::Denied(
                "Only the one it asks answers the lead's questions.".into(),
            ));
        }
        let goal = self.goal(id).ok_or(BoardError::NoGoal(id))?;
        if goal.status.ended() {
            return Err(BoardError::Conflict(format!(
                "Goal {id} is {}: its questions need no answer now.",
                goal.status.as_str()
            )));
        }
        let question = goal
            .questions
            .iter()
            .find(|x| x.id == q)
            .ok_or(BoardError::NoQuestion(id, q))?;
        if question.answer.is_some() {
            return Err(BoardError::Conflict(format!(
                "Question {q} on goal {id} is answered already."
            )));
        }
        if question.withdrawn_at.is_some() {
            return Err(BoardError::Conflict(format!(
                "The lead withdrew question {q} on goal {id}: it needs no answer now."
            )));
        }
        let mut picked: Vec<u8> = Vec::new();
        for n in draft.picked {
            if question.options.is_empty() {
                return Err(BoardError::Invalid(format!(
                    "Question {q} offers no options: answer it in words (text)."
                )));
            }
            if n == 0 || usize::from(n) > question.options.len() {
                return Err(BoardError::Invalid(format!(
                    "Question {q}'s options are 1 to {}: there is no option {n}.",
                    question.options.len()
                )));
            }
            if !picked.contains(&n) {
                picked.push(n);
            }
        }
        if picked.len() > 1 && !question.multi {
            return Err(BoardError::Invalid(format!(
                "Question {q} takes one option."
            )));
        }
        fits("The answer", &draft.text, ANSWER_MAX)?;
        let text = clean(&draft.text, ANSWER_MAX);
        if picked.is_empty() && text.is_empty() {
            return Err(BoardError::Invalid(if question.options.is_empty() {
                "Answer it in words (text).".into()
            } else {
                "Pick an option (picked: its number), or answer in words (text).".into()
            }));
        }
        let by = actor.label();
        let goal = self.goal_mut(id)?;
        if let Some(x) = goal.questions.iter_mut().find(|x| x.id == q) {
            x.answer = Some(Answer {
                at: now,
                by: by.clone(),
                picked,
                text,
                extra: BTreeMap::new(),
            });
        }
        goal.log(now, &by, "answered", Some(questions_named(&[q])));
        goal.nothing_waits();
        Ok(GoalChange {
            goal: goal.clone(),
            kinds: vec![GoalChangeKind::Answered],
            actor: actor.clone(),
            before: goal.status,
            tasks: Vec::new(),
            questions: vec![q],
        })
    }
}
