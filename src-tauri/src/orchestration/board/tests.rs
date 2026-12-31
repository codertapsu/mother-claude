//! The board's tests, one file for each part of the board in `board/`,
//! and the helpers more than one of them uses.

use super::*;

mod aside;
mod decision;
mod deliver;
mod gate;
mod goal;
mod lanes;
mod merge;
mod order;
mod question;
mod review;
mod rounds;
mod store;
mod suggestion;
mod task;
mod team;
mod text;
mod wait;
mod whole;

fn roles() -> Vec<RoleRef> {
    ["lead", "frontend", "backend"]
        .iter()
        .map(|s| role_ref(s))
        .collect()
}

fn role_ref(id: &str) -> RoleRef {
    RoleRef::new(id, None)
}

fn lead() -> Actor {
    Actor::Session {
        session: "s-lead".into(),
        role: "lead".into(),
        lead: true,
    }
}

fn worker(session: &str, role: &str) -> Actor {
    Actor::Session {
        session: session.into(),
        role: role.into(),
        lead: false,
    }
}

fn draft(title: &str, role: &str) -> TaskDraft {
    TaskDraft {
        title: title.into(),
        goal: "Do it".into(),
        role: Some(role.into()),
        ..Default::default()
    }
}

fn user() -> Actor {
    Actor::User("desktop".into())
}

fn set(title: &str) -> GoalDraft {
    GoalDraft {
        title: title.into(),
        ..Default::default()
    }
}

fn to(status: GoalStatus) -> GoalPatch {
    GoalPatch {
        status: Some(status),
        ..Default::default()
    }
}

fn status(s: TaskStatus) -> TaskPatch {
    TaskPatch {
        status: Some(s),
        ..Default::default()
    }
}

fn report(concerns: &[&str]) -> TaskReport {
    TaskReport {
        summary: "Built it".into(),
        concerns: concerns.iter().map(|c| c.to_string()).collect(),
        ..Default::default()
    }
}

fn logged(t: &Task, action: &str, detail: &str) -> bool {
    t.history
        .iter()
        .any(|h| h.action == action && h.detail.as_deref() == Some(detail))
}

fn ruling(decided: &str) -> Ruling {
    Ruling {
        decided: decided.into(),
        why: "The API has it already".into(),
        cost_if_wrong: "A day to switch".into(),
    }
}

// ─────────────────────────────── review stages ───────────────────────────────

/// A lead, two implementers of one kind, a checker and docs.
fn crew() -> Vec<RoleRef> {
    vec![
        RoleRef::new("lead", None),
        RoleRef::new("impl-a", Some("implementer")),
        RoleRef::new("impl-b", Some("implementer")),
        RoleRef::new("checker", None),
        RoleRef::new("docs", None),
    ]
}

/// The review of a team with `stages` (an id, who reviews there).
fn staged(stages: &[(&str, &str)]) -> ReviewRule {
    ReviewRule {
        reviews: true,
        stages: stages
            .iter()
            .map(|(id, by)| crate::orchestration::templates::Stage {
                id: id.to_string(),
                by: by.to_string(),
                ..Default::default()
            })
            .collect(),
        roles: crew(),
        lead: Some("lead".into()),
        ..Default::default()
    }
}

/// A board whose task 1, for `role`, its session (`s-<role>`) finished
/// under `rule`.
fn finished(rule: &ReviewRule, role: &str) -> Board {
    let mut b = Board::new("/p");
    b.create(draft("Parser", role), &lead(), &crew(), 1)
        .unwrap();
    let w = worker(&format!("s-{role}"), role);
    b.claim(1, &w, &crew(), 2).unwrap();
    b.finish_with(1, report(&[]), Outcome::Done, rule, &w, 3)
        .unwrap();
    b
}

fn verdict(v: &str) -> VerdictDraft {
    VerdictDraft {
        verdict: v.into(),
        summary: "Read the diff".into(),
        ..Default::default()
    }
}

fn finding(severity: &str, text: &str) -> FindingDraft {
    FindingDraft {
        severity: severity.into(),
        file: Some("src/parse.rs".into()),
        line: Some(12),
        text: text.into(),
    }
}

fn changes(severity: &str, text: &str) -> VerdictDraft {
    VerdictDraft {
        findings: vec![finding(severity, text)],
        ..verdict("changes")
    }
}

/// A team without stages (the lead reviews when `reviews`).
fn unstaged(reviews: bool) -> ReviewRule {
    ReviewRule {
        roles: crew(),
        lead: Some("lead".into()),
        ..ReviewRule::plain(reviews)
    }
}
