//! What the lead's suggestions at a goal's close would do to its team
//! (docs/TEAMS.md "Suggestions"): each is checked against the team's
//! template as the lead gives it — the role it names, the rounds, the stage
//! or the check, with the template's own — so only a change the team would
//! take waits for the user, and the lead hears at once what it would not.
//! Applying one is the user's roster edit (`orchestration::roster`).

use super::board::{Suggestion, SuggestionKind};
use super::teams::Team;
use super::templates::{self, GateRunner, Review, Template};

/// `charter` with `line` at its end, as a paragraph of its own.
pub fn appended(charter: &str, line: &str) -> String {
    let charter = charter.trim_end();
    let line = line.trim();
    match charter.is_empty() {
        true => line.to_string(),
        false => format!("{charter}\n\n{line}"),
    }
}

/// Template `t` with suggestion `s` applied: a line at the end of a role's
/// charter, the review rounds set, a stage or a check added after the
/// team's. Refused, with why, when it would change nothing or the template
/// would not take it (a problem [`templates::validate`] finds that `t`
/// does not have).
pub fn applied(t: &Template, s: &Suggestion) -> Result<Template, String> {
    let mut new = t.clone();
    match s.kind {
        SuggestionKind::CharterAppend => {
            let role = s.role.as_deref().unwrap_or_default();
            let Some(r) = new.roles.iter_mut().find(|r| r.id == role) else {
                return Err(format!(
                    "Your team has no role {role:?} (team_roles lists them)."
                ));
            };
            if r.charter.contains(s.text.trim()) {
                return Err(format!("{role}'s charter says this already."));
            }
            r.charter = appended(&r.charter, &s.text);
        }
        SuggestionKind::ReviewRounds => {
            let Some(n) = s.rounds() else {
                return Err("The review rounds are a number.".into());
            };
            if t.stages().is_empty() && t.integration.gate_runner != Some(GateRunner::Auto) {
                return Err(
                    "Your team has no review stages and no gate Mother Claude runs: its review \
                     rounds change nothing."
                        .into(),
                );
            }
            if n == t.max_rounds() {
                return Err(format!("Your team's review rounds are {n} already."));
            }
            new.review.get_or_insert_with(Review::default).max_rounds = Some(n);
        }
        SuggestionKind::Stage => {
            let Some(stage) = s.stage() else {
                return Err("The stage is not one a template takes.".into());
            };
            new.review
                .get_or_insert_with(Review::default)
                .stages
                .push(stage);
        }
        SuggestionKind::Check => {
            let Some(check) = s.check() else {
                return Err("The check is not one a template takes.".into());
            };
            new.integration.checks.push(check);
        }
        SuggestionKind::Other => {
            return Err(
                "Mother Claude does not know this kind of suggestion: it cannot be applied.".into(),
            )
        }
    }
    let before = templates::validate(t);
    let after = templates::validate(&new);
    if let Some(e) = after.errors.iter().find(|e| !before.errors.contains(e)) {
        return Err(match e.path.is_empty() {
            true => e.message.clone(),
            false => format!("{}: {}", e.path, e.message),
        });
    }
    Ok(new)
}

/// Whether team `team` would take suggestion `s` (`applied`), and a check
/// it adds is one Mother Claude would run in the team's home folder
/// (`pending::sensitive_command`). The refusal says which and why.
pub fn check(team: &Team, s: &Suggestion) -> Result<(), String> {
    applied(&team.template, s)?;
    if let Some(c) = s.check() {
        let env = crate::pending::DangerEnv::current(Some(&team.project));
        if let Some(why) = crate::pending::sensitive_command(&c.cmd, &env) {
            return Err(format!(
                "Mother Claude would never run the check {}: the command {why}.",
                c.id
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::orchestration::board::{suggestions_of, SuggestionDraft};
    use serde_json::json;

    fn one(d: SuggestionDraft) -> Suggestion {
        suggestions_of(&[d]).unwrap().remove(0)
    }

    fn draft(kind: SuggestionKind, value: serde_json::Value) -> SuggestionDraft {
        SuggestionDraft {
            kind,
            value: Some(value),
            why: "Seen twice in goal 3.".into(),
            ..Default::default()
        }
    }

    fn software() -> Template {
        templates::builtins()
            .into_iter()
            .find(|t| t.id == "software-delivery")
            .expect("the built-in")
    }

    #[test]
    fn a_suggestion_is_the_template_changed_or_why_the_team_would_not_take_it() {
        let t = software();
        // A line at the end of a role's charter, a paragraph of its own.
        let line = one(SuggestionDraft {
            kind: SuggestionKind::CharterAppend,
            role: Some("frontend".into()),
            text: "Run the linter before task_done.".into(),
            why: "Two send-backs for lint in goal 3.".into(),
            ..Default::default()
        });
        let new = applied(&t, &line).unwrap();
        let charter = &new.role("frontend").unwrap().charter;
        assert!(
            charter.ends_with("\n\nRun the linter before task_done."),
            "{charter}"
        );
        assert_eq!(
            charter.trim_end_matches("\n\nRun the linter before task_done."),
            t.role("frontend").unwrap().charter.trim_end()
        );
        // ...once: a charter that says it already, or a role the team lacks.
        assert_eq!(
            applied(&new, &line).unwrap_err(),
            "frontend's charter says this already."
        );
        let nobody = Suggestion {
            role: Some("designer".into()),
            ..line.clone()
        };
        assert_eq!(
            applied(&t, &nobody).unwrap_err(),
            "Your team has no role \"designer\" (team_roles lists them)."
        );

        // The rounds: set, unless they are those already.
        let rounds = one(draft(SuggestionKind::ReviewRounds, json!(2)));
        assert_eq!(applied(&t, &rounds).unwrap().max_rounds(), 2);
        let same = one(draft(
            SuggestionKind::ReviewRounds,
            json!(templates::DEFAULT_MAX_ROUNDS),
        ));
        assert_eq!(
            applied(&t, &same).unwrap_err(),
            "Your team's review rounds are 3 already."
        );
        let mut plain = t.clone();
        plain.review = None;
        plain.integration.gate_runner = None;
        assert!(applied(&plain, &rounds)
            .unwrap_err()
            .contains("its review rounds change nothing"));

        // A stage after the team's: the template's own rules hold.
        let stage = one(draft(
            SuggestionKind::Stage,
            json!({ "id": "security", "by": "reviewer", "focus": "Auth and secrets.",
                    "paths": ["server/auth/"] }),
        ));
        let new = applied(&t, &stage).unwrap();
        assert_eq!(new.stages().last().unwrap().id, "security");
        assert_eq!(new.stages().len(), t.stages().len() + 1);
        let twice = applied(&new, &stage).unwrap_err();
        assert!(twice.starts_with("review.stages["), "{twice}");
        let stranger = one(draft(
            SuggestionKind::Stage,
            json!({ "id": "ux", "by": "designer" }),
        ));
        let e = applied(&t, &stranger).unwrap_err();
        assert!(e.starts_with("review.stages["), "{e}");

        // A check after the team's, as a template takes one.
        let check = one(draft(
            SuggestionKind::Check,
            json!({ "id": "lint", "title": "Lint", "cmd": "npm run lint", "paths": ["src/"] }),
        ));
        let new = applied(&t, &check).unwrap();
        assert_eq!(new.integration.checks.last().unwrap().cmd, "npm run lint");
        let empty = one(draft(
            SuggestionKind::Check,
            json!({ "id": "lint", "cmd": " " }),
        ));
        let e = applied(&t, &empty).unwrap_err();
        assert!(e.starts_with("integration.checks["), "{e}");

        // A kind a newer version wrote is never applied.
        let newer = Suggestion {
            kind: SuggestionKind::Other,
            ..line
        };
        assert!(applied(&t, &newer)
            .unwrap_err()
            .contains("cannot be applied"));
    }
}
