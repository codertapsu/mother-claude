//! The model and the effort a role's running session takes its next task
//! with (docs/TEAMS.md "How a team runs"): what [`choose`] gives that task,
//! set in the session where it runs with another — the policy's for its
//! class, a step up for a hard one, a step back down after it. What a person
//! set in the session themselves stays until the session ends, and the board
//! says what it runs with either way.

use serde::{Deserialize, Serialize};

use super::*;
use crate::claude::control::OwnedLive;

/// How long a session gets to take a choice: the loop that hands out every
/// team's tasks waits for it.
const WAIT: Duration = Duration::from_secs(10);

/// `decision` as `role`'s running session `session` takes it: set there
/// first, and corrected to what the session goes on with where that is
/// another. `task`: the one it is for; a model the user chose for it wins
/// over what was set in the session.
pub(super) async fn tune(
    state: &AppState,
    team: &Team,
    role: &RoleDef,
    session: &str,
    task: Option<&Task>,
    mut decision: router::Decision,
) -> router::Decision {
    let slot = team.slot(&role.id);
    if slot.foreign {
        // Nobody here changes a session that was started elsewhere: what it
        // runs with, as far as its page knows.
        let seen = state.snapshot.read().await;
        let its = seen.sessions.iter().find(|s| s.id == session);
        if let Some((s, model)) = its.and_then(|s| Some((s, s.model.as_ref()?))) {
            decision.choice = ModelChoice::new(&model.id, s.effort.as_deref());
            decision.reason = "what its session runs with: it was started elsewhere".into();
        }
        return decision;
    }
    // (No kind of task chooses for a role of ChatGPT's: another choice is an
    // edit of its team, or its pace. What a person set in the conversation
    // since stays until then.)
    if role.is_chatgpt() && slot.model.as_ref() == Some(&decision.choice) {
        return decision;
    }
    let ask = Ask {
        choice: decision.choice.clone(),
        named: task.is_some_and(|t| t.model_override.is_some()),
    };
    let asked = async {
        match &slot.remote {
            Some(_) => {
                use crate::machines::work::roles::lead;
                lead::tune(state, team, &role.id, &ask).await
            }
            None => take(state, session, &ask).await,
        }
    };
    let took = tokio::time::timeout(WAIT, asked).await.unwrap_or_else(|_| {
        tracing::warn!(session, role = %role.id, "a role's session did not say in time what it runs with");
        None
    });
    // Not known: as it started.
    let took = took.or_else(|| slot.model.clone().map(|choice| Took { choice, yours: "" }));
    if let Some(took) = took {
        if took.choice != decision.choice {
            decision = router::Decision {
                reason: why(&decision.reason, took.yours),
                choice: took.choice,
            };
        }
        let (choice, reason) = (decision.choice.clone(), decision.reason.clone());
        state.teams.update(&team.id, |t| {
            if let Some(slot) = t.roles.get_mut(&role.id) {
                slot.model = Some(choice);
                slot.model_reason = Some(reason);
            }
        });
    }
    decision
}

/// Why a session goes on with another choice than the one made for `reason`.
fn why(reason: &str, yours: &str) -> String {
    match yours {
        "" => "what its session runs with: it could not be changed for this task".into(),
        "model and effort" => "the model and effort you set in its session".into(),
        what => format!("{reason}; the {what} is the one you set in its session"),
    }
}

/// What a session is asked to run its next task with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Ask {
    pub choice: ModelChoice,
    /// The task names it itself: it wins over what a person set in the
    /// session, for that task.
    #[serde(default)]
    pub named: bool,
}

/// What a session runs with once it was asked to take a choice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Took {
    pub choice: ModelChoice,
    /// What of it a person set in the session ("model", "effort", "model and
    /// effort"); empty: nothing.
    pub yours: &'static str,
}

impl Took {
    /// As the computer the session runs on says it.
    pub fn read(v: &Value) -> Option<Self> {
        let said = v.get("yours").and_then(Value::as_str).unwrap_or_default();
        let known = ["model", "effort", "model and effort"];
        Some(Self {
            choice: serde_json::from_value(v.get("choice")?.clone()).ok()?,
            yours: known.into_iter().find(|k| *k == said).unwrap_or_default(),
        })
    }

    pub fn said(&self) -> Value {
        json!({ "choice": self.choice, "yours": self.yours })
    }
}

/// Session `session`, which Mother Claude runs here, takes `ask`: its model,
/// then its effort (which follows the model) — none named: the model's own —,
/// each only where it is another, and what a person set there in its place.
/// What it runs with then; `None`: it does not run. A change Claude Code
/// refuses leaves it as it was, and so does a model a plan limit pauses: the
/// session would be stopped with it.
pub(crate) async fn take(state: &AppState, session: &str, ask: &Ask) -> Option<Took> {
    if state.chatgpt.threads.has(session) {
        return converse(state, session, &ask.choice).await;
    }
    let live = state.control.state(session)?;
    let hand = match ask.named {
        true => Default::default(),
        false => live.by_hand.clone(),
    };
    let mut now = ModelChoice {
        model: hand
            .model
            .clone()
            .unwrap_or_else(|| ask.choice.model.clone()),
        effort: hand.effort.clone().or_else(|| ask.choice.effort.clone()),
    };
    if !runs_model(&live, &now.model) {
        let account = state.control.account_of(session).unwrap_or_default();
        use crate::claude::usage_guard::admission_reason;
        let paused = admission_reason(state, &account, &now.model, now_ms());
        let changed = match paused {
            Some(why) => Err(why),
            None => owned::set_model(state, session, &now.model)
                .await
                .map_err(|e| e.message),
        };
        if let Err(why) = changed {
            tracing::info!(session, model = %now.model, why, "a role's session keeps its model");
            let runs = live.asked_model.clone().or_else(|| live.model.clone());
            now.model = runs.unwrap_or(now.model);
        }
    }
    if live.effort != now.effort {
        let changed = owned::set_effort_level(state, session, now.effort.as_deref()).await;
        if let Err(e) = changed {
            tracing::info!(session, effort = ?now.effort, error = %e.message, "a role's session keeps its effort");
            now.effort.clone_from(&live.effort);
        }
    }
    let yours = match (&hand.model, &hand.effort) {
        (Some(_), Some(_)) => "model and effort",
        (Some(_), None) => "model",
        (None, Some(_)) => "effort",
        (None, None) => "",
    };
    Some(Took { choice: now, yours })
}

/// [`take`] of a conversation ChatGPT runs: with its next turn.
async fn converse(state: &AppState, session: &str, choice: &ModelChoice) -> Option<Took> {
    use crate::chatgpt::threads;
    use crate::claude::model::Access;
    let model = Some(choice.model.as_str()).filter(|m| *m != CHATGPTS_OWN);
    let effort = choice.effort.as_deref();
    match threads::set_up(state, session, model, effort, Access::Read).await {
        Ok(()) => Some(Took {
            choice: choice.clone(),
            yours: "",
        }),
        Err(e) => {
            tracing::info!(session, error = %e.message, "a role's conversation keeps its model");
            None
        }
    }
}

/// Whether the session runs `model`: Mother Claude asked for it by that name
/// last, and Claude Code runs it — for an alias a model of its family, which
/// it reports by its full id; not another one it fell back to.
fn runs_model(live: &OwnedLive, model: &str) -> bool {
    use super::super::policy::{family, ALIASES};
    if live.asked_model.as_deref() != Some(model) {
        return false;
    }
    let plain = |m: &str| m.strip_suffix("[1m]").unwrap_or(m).to_string();
    live.model.as_deref().is_none_or(|now| {
        now == model
            || match ALIASES.contains(&model) {
                true => family(now) == Some(model),
                false => plain(now) == plain(model),
            }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_runs_the_model_it_was_asked_for_until_it_fell_back() {
        let runs = |asked: Option<&str>, now: Option<&str>, model: &str| {
            let live = OwnedLive {
                asked_model: asked.map(str::to_string),
                model: now.map(str::to_string),
                ..Default::default()
            };
            runs_model(&live, model)
        };
        // An alias, which Claude Code reports by the full id.
        assert!(runs(Some("opus"), Some("claude-opus-5-6"), "opus"));
        assert!(runs(Some("opus"), None, "opus"), "not started on it yet");
        // Another one it fell back to, or was pinned to for an earlier task.
        assert!(!runs(Some("opus"), Some("claude-sonnet-5-6"), "opus"));
        assert!(!runs(
            Some("claude-opus-5-5"),
            Some("claude-opus-5-5"),
            "opus"
        ));
        assert!(!runs(None, Some("claude-opus-5-6"), "opus"), "not known");
        // A full id is that very model.
        let pinned = Some("claude-opus-5-5[1m]");
        assert!(runs(pinned, Some("claude-opus-5-5"), "claude-opus-5-5[1m]"));
        assert!(!runs(
            pinned,
            Some("claude-opus-5-6"),
            "claude-opus-5-5[1m]"
        ));
    }

    #[test]
    fn the_board_says_whose_choice_a_session_runs_with() {
        let policy = "the policy for test tasks";
        assert_eq!(
            why(policy, "effort"),
            "the policy for test tasks; the effort is the one you set in its session"
        );
        assert_eq!(
            why(policy, "model and effort"),
            "the model and effort you set in its session"
        );
        assert!(why(policy, "").contains("could not be changed"));
        // Another computer's answer, one it does not know read as none.
        let took = Took {
            choice: ModelChoice::new("opus", Some("high")),
            yours: "model",
        };
        assert_eq!(Took::read(&took.said()), Some(took));
        let v = json!({ "choice": { "model": "opus" }, "yours": "mood" });
        assert_eq!(Took::read(&v).unwrap().yours, "");
        assert_eq!(Took::read(&json!({ "kept": true })), None);
    }
}
