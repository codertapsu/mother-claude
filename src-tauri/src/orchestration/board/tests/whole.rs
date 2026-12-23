//! The checks on a goal's whole change: queued as a round of its final
//! review opens, run before its review task, a pass opening it and a
//! failure asking the lead for the fixes.

use super::goal::{done_by, goal_board, goal_logged};
use super::*;
use crate::orchestration::templates::Check;

const AT: &str = "0123456789abcdef0123456789abcdef01234567";

/// Stages `check` (the checker) and `final` (the lead), with Mother Claude
/// running `npm test` on each task, and `npm run e2e` and — when docs/**
/// changed — `make docs` on each goal's whole change.
fn whole_rule() -> ReviewRule {
    let mut rule = staged(&[("check", "checker"), ("final", "lead")]);
    let check = |id: &str, cmd: &str, whole: bool| Check {
        id: id.into(),
        cmd: cmd.into(),
        whole,
        ..Default::default()
    };
    rule.gate = Some(GateRule {
        checks: vec![
            check("unit", "npm test", false),
            check("e2e", "npm run e2e", true),
            Check {
                paths: vec!["docs/**".into()],
                ..check("docs", "make docs", true)
            },
        ],
        roles: vec!["impl-a".into(), "impl-b".into()],
        ..Default::default()
    });
    rule
}

/// How a run ended, step by step: every check passed, or `failing` failed
/// (with exit code 1).
fn ended(steps: &[&str], failing: Option<&str>) -> GateEnd {
    let mut out = Vec::new();
    for check in steps {
        let failed = failing == Some(*check);
        out.push(GateStep {
            check: check.to_string(),
            state: match failed {
                true => GateState::Failed,
                false => GateState::Passed,
            },
            exit: Some(i32::from(failed)),
            tail: format!("{check} output"),
            ..Default::default()
        });
        if failed {
            break;
        }
    }
    GateEnd {
        state: match failing {
            Some(_) => GateState::Failed,
            None => GateState::Passed,
        },
        exit: Some(i32::from(failing.is_some())),
        tail: out.last().map(|s| s.tail.clone()).unwrap_or_default(),
        note: None,
        steps: out,
    }
}

#[test]
fn the_checks_run_on_a_goals_whole_change_before_its_final_review() {
    let rule = whole_rule();
    // Each task's run takes the checks on tasks only.
    let task = draft("x", "impl-a");
    let task = Task {
        role: task.role.clone(),
        ..Default::default()
    };
    let gate = rule.gate.as_ref().unwrap();
    let ids = |steps: Vec<GateStep>| steps.into_iter().map(|s| s.check).collect::<Vec<_>>();
    assert_eq!(ids(gate.steps_for(&task, None)), vec!["unit"]);
    assert_eq!(ids(gate.whole_steps(None)), vec!["e2e", "docs"]);
    assert!(gate.whole_reads_changes());

    let mut b = goal_board();
    done_by(&mut b, 1, "impl-a", 3);
    done_by(&mut b, 2, "impl-b", 5);
    assert_eq!(b.final_reviews_due(&rule), vec![1]);
    // The round opens, its review task waits for the run.
    let c = b
        .open_final_review_with(1, &rule, Some("head1".into()), None, 6)
        .unwrap();
    assert_eq!(c.kinds, vec![GoalChangeKind::FinalReview]);
    assert!(c.tasks.is_empty());
    let r = c.goal.review.as_ref().unwrap();
    assert!(r.checks_pending() && r.at.child.is_none());
    let run = r.gate.as_ref().unwrap();
    assert_eq!(
        (run.run, run.state, run.cmd.as_str(), run.queued_at),
        (1, GateState::Queued, "npm run e2e", 6)
    );
    assert_eq!(ids(run.steps.clone()), vec!["e2e", "docs"]);
    assert!(goal_logged(
        &c.goal,
        "final review",
        "check, by the checker role — Mother Claude runs the checks (`npm run e2e`, then \
         `make docs`) on the whole change first"
    ));
    // Nothing else is due meanwhile, and nobody gives a verdict.
    assert!(b.final_reviews_due(&rule).is_empty());
    assert_eq!(b.whole_queued(), vec![(1, 1, 6)]);
    for who in [lead(), user()] {
        let e = b
            .review_goal(1, verdict("approve"), &who, &rule, None, 7)
            .unwrap_err();
        assert_eq!(e.code(), "conflict");
        assert!(
            e.to_string()
                .contains("its final review opens at stage check once they pass"),
            "{e}"
        );
    }
    // It starts at the team's branch; a restart cuts it, to run again.
    assert!(b.whole_started(1, 2, Some(AT.into()), 7).is_none());
    let c = b.whole_started(1, 1, Some(AT.into()), 7).unwrap();
    let run = c.goal.review.as_ref().unwrap().gate.clone().unwrap();
    assert_eq!(
        (run.state, run.commit.as_deref(), run.started_at),
        (GateState::Running, Some(AT), Some(7))
    );
    assert_eq!(b.whole_running(), vec![(1, 1)]);
    let c = b.whole_cut(1, 1, "Mother Claude stopped", 8).unwrap();
    let run = c.goal.review.as_ref().unwrap().gate.clone().unwrap();
    assert_eq!((run.state, run.commit), (GateState::Queued, None));
    assert!(goal_logged(
        &c.goal,
        "checks",
        "run 1 was cut (Mother Claude stopped): it runs again"
    ));
    b.whole_started(1, 1, Some(AT.into()), 9).unwrap();
    // A pass opens the round's review task, which says so.
    let c = b
        .whole_ended(1, 1, ended(&["e2e", "docs"], None), &rule, 10)
        .unwrap();
    assert_eq!(c.kinds, vec![GoalChangeKind::ChecksPassed]);
    assert_eq!(c.tasks.len(), 1);
    let t = &c.tasks[0].task;
    assert_eq!((t.id, t.role.as_deref()), (3, Some("checker")));
    assert!(
        t.goal.contains(
            "Mother Claude ran the checks (`npm run e2e`, then `make docs`) on it at \
             0123456789ab: they passed."
        ),
        "{}",
        t.goal
    );
    let r = c.goal.review.as_ref().unwrap();
    let run = r.gate.as_ref().unwrap();
    assert_eq!((r.state, r.at.child), (FinalState::Open, Some(3)));
    assert_eq!(run.state, GateState::Passed);
    assert!(run.steps.iter().all(|s| s.state == GateState::Passed));
    assert!(goal_logged(
        &c.goal,
        "checks",
        "run 1 on the whole change passed"
    ));
    // Ended once: a late end of the same run changes nothing.
    assert!(b
        .whole_ended(1, 1, ended(&["e2e"], Some("e2e")), &rule, 11)
        .is_none());
    assert!(b.whole_queued().is_empty() && b.whole_running().is_empty());
    // The review goes on as it always did.
    let checker = worker("s-checker", "checker");
    b.claim(3, &checker, &crew(), 12).unwrap();
    let c = b
        .review_goal(1, verdict("approve"), &checker, &rule, None, 13)
        .unwrap();
    assert!(c.is(GoalChangeKind::FinalReview));
    assert_eq!(c.goal.review.as_ref().unwrap().at.stage, "final");
}

#[test]
fn a_failure_on_the_whole_change_asks_the_lead_for_the_fixes() {
    let rule = whole_rule();
    let mut b = goal_board();
    done_by(&mut b, 1, "impl-a", 3);
    done_by(&mut b, 2, "impl-b", 5);
    b.open_final_review_with(1, &rule, Some("head1".into()), None, 6)
        .unwrap();
    b.whole_started(1, 1, Some(AT.into()), 7).unwrap();
    let c = b
        .whole_ended(1, 1, ended(&["e2e", "docs"], Some("e2e")), &rule, 8)
        .unwrap();
    assert_eq!(c.kinds, vec![GoalChangeKind::ChecksFailed]);
    assert!(c.tasks.is_empty());
    let r = c.goal.review.as_ref().unwrap();
    assert_eq!(
        (r.state, r.at.stage.as_str()),
        (FinalState::Changes, "check")
    );
    assert!(r.checks_failed());
    let run = r.gate.as_ref().unwrap();
    assert_eq!(
        (run.state, run.exit, run.tail.as_str()),
        (GateState::Failed, Some(1), "e2e output")
    );
    // The step it never came to.
    assert_eq!(
        (run.steps[1].state, run.steps[1].note.as_deref()),
        (GateState::Cancelled, Some("not run"))
    );
    assert!(goal_logged(
        &c.goal,
        "checks",
        "run 1 on the whole change failed with exit code 1: changes asked for at stage check, \
         the lead writes the fix tasks"
    ));
    // Not the lead's to overrule; the user may accept the change as it is.
    let ruled = VerdictDraft {
        ruling: Some(ruling("It is flaky")),
        ..verdict("approve")
    };
    let e = b
        .review_goal(1, ruled, &lead(), &rule, None, 9)
        .unwrap_err();
    assert_eq!(e.code(), "denied");
    assert!(e.to_string().contains("Only your user can accept"), "{e}");
    let mut by_user = b.clone();
    let c = by_user
        .review_goal(1, verdict("approve"), &user(), &rule, None, 9)
        .unwrap();
    assert_eq!(c.goal.review.as_ref().unwrap().at.stage, "final");
    // Nor the leading lead's, whose stage the checks come before, whatever
    // it asked for in a round of its own.
    let mut theirs = b.clone();
    let review = theirs.goal_mut(1).unwrap().review.as_mut().unwrap();
    review.at.reviewer = Reviewer::Leading;
    let shop = Actor::Leading("shop".into());
    let e = theirs
        .review_goal(1, verdict("approve"), &shop, &rule, None, 9)
        .unwrap_err();
    assert_eq!(e.code(), "denied");
    assert!(
        e.to_string().contains("its lead writes the fix tasks")
            && e.to_string().contains("Only your user can accept"),
        "{e}"
    );
    // Nothing is due until the fixes have ended; then a round runs the
    // checks again — those for the files the whole change touched.
    assert!(b.final_reviews_due(&rule).is_empty());
    let fix = TaskDraft {
        goal_id: Some(1),
        ..draft("Fix the e2e", "impl-a")
    };
    let id = b.create(fix, &lead(), &crew(), 10).unwrap().task.id;
    b.claim(id, &worker("s-impl-a", "impl-a"), &crew(), 11)
        .unwrap();
    done_by(&mut b, id, "impl-a", 12);
    assert_eq!(b.final_reviews_due(&rule), vec![1]);
    let touched = Changed {
        files: 1,
        names: vec!["src/app.ts".into()],
        ..Default::default()
    };
    let c = b
        .open_final_review_with(1, &rule, Some("head2".into()), Some(&touched), 13)
        .unwrap();
    let r = c.goal.review.as_ref().unwrap();
    let run = r.gate.as_ref().unwrap();
    assert_eq!((r.at.round, r.at.stage.as_str()), (2, "check"));
    assert_eq!((run.run, run.state), (2, GateState::Queued));
    assert_eq!(
        run.steps
            .iter()
            .map(|s| s.check.as_str())
            .collect::<Vec<_>>(),
        vec!["e2e"]
    );
}

#[test]
fn a_cancelled_run_lets_the_review_go_on_and_a_closed_goal_ends_its_run() {
    let rule = whole_rule();
    let mut b = goal_board();
    done_by(&mut b, 1, "impl-a", 3);
    done_by(&mut b, 2, "impl-b", 5);
    b.open_final_review_with(1, &rule, Some("head1".into()), None, 6)
        .unwrap();
    let mut closed = b.clone();
    let cancelled = GateEnd {
        state: GateState::Cancelled,
        note: Some("by user (desktop)".into()),
        ..Default::default()
    };
    let c = b.whole_ended(1, 1, cancelled, &rule, 7).unwrap();
    assert_eq!(c.kinds, vec![GoalChangeKind::ChecksSkipped]);
    let t = &c.tasks[0].task;
    assert!(
        t.goal.contains(
            "Mother Claude's run of the checks (`npm run e2e`, then `make docs`) on it was \
             cancelled by user (desktop): it goes on without them."
        ),
        "{}",
        t.goal
    );
    assert_eq!(c.goal.review.as_ref().unwrap().at.child, Some(t.id));
    // A goal cancelled while its run waits: the run waits for nothing.
    closed
        .update_goal(
            1,
            to(GoalStatus::Cancelled),
            &lead(),
            &GoalRule::default(),
            8,
        )
        .unwrap();
    closed.settle(9);
    let g = closed.goal(1).unwrap();
    let run = g.review.as_ref().unwrap().gate.as_ref().unwrap();
    assert_eq!(
        (run.state, run.note.as_deref()),
        (GateState::Cancelled, Some("as its goal is cancelled now"))
    );
    assert!(closed.whole_queued().is_empty());
    // A team without checks on the whole change opens its review task at
    // once, as it always did.
    let mut plain = goal_board();
    done_by(&mut plain, 1, "impl-a", 3);
    done_by(&mut plain, 2, "impl-b", 5);
    let mut rule = whole_rule();
    rule.gate.as_mut().unwrap().checks.retain(|c| !c.whole);
    let c = plain
        .open_final_review_with(1, &rule, Some("head1".into()), None, 6)
        .unwrap();
    assert_eq!(c.tasks.len(), 1);
    assert!(c.goal.review.as_ref().unwrap().gate.is_none());
    let json = serde_json::to_value(c.goal.review.as_ref().unwrap()).unwrap();
    assert!(json.get("gate").is_none(), "{json}");
}

#[test]
fn a_goal_keeps_what_its_checks_made_the_newest_of_each() {
    let rule = whole_rule();
    let mut b = goal_board();
    done_by(&mut b, 1, "impl-a", 3);
    done_by(&mut b, 2, "impl-b", 5);
    b.open_final_review_with(1, &rule, Some(AT.into()), None, 6)
        .unwrap();
    let made = |check: &str, run: u32, names: &[&str]| Package {
        check: check.into(),
        machine: Some("pc".into()),
        machine_name: "DESKTOP-PC".into(),
        run,
        files: names
            .iter()
            .map(|n| PackageFile {
                path: format!("dist/{n}"),
                size: 2048,
                ..Default::default()
            })
            .collect(),
        ..Default::default()
    };
    b.whole_started(1, 1, Some(AT.into()), 7).unwrap();
    let c = b.keep_package(1, made("e2e", 1, &["app.msi"]), 8).unwrap();
    assert!(c.kinds.is_empty() && c.goal.status == GoalStatus::Active);
    assert!(goal_logged(
        &c.goal,
        "package",
        "check e2e made app.msi (2 KB) on DESKTOP-PC"
    ));
    // Another check's stays beside it; its own newer one takes its place.
    b.keep_package(1, made("docs", 1, &["a", "b"]), 8).unwrap();
    b.keep_package(1, made("e2e", 1, &["app-2.msi"]), 9)
        .unwrap();
    let of = |b: &Board| -> Vec<String> {
        let packages = &b.goal(1).unwrap().packages;
        packages.iter().map(|p| p.files[0].path.clone()).collect()
    };
    assert_eq!(of(&b), ["dist/a", "dist/app-2.msi"]);
    // Only the run under way brings some, and no other goal's.
    assert!(b.keep_package(1, made("e2e", 2, &["late"]), 9).is_none());
    assert!(b.keep_package(7, made("e2e", 1, &["none"]), 9).is_none());

    // The review's task names them, and the lead hears of them.
    let c = b
        .whole_ended(1, 1, ended(&["e2e", "docs"], None), &rule, 10)
        .unwrap();
    let words = " It made a (2 KB), b (2 KB) on DESKTOP-PC, and app-2.msi (2 KB) on DESKTOP-PC: \
                 your user has it on the goal's sheet.";
    assert_eq!(c.goal.made_words(1), words);
    assert_eq!(c.goal.made_words(2), "");
    let review = &c.tasks[0].task.goal;
    assert!(
        review.contains(&format!("they passed.{words} Give your verdict")),
        "{review}"
    );
    assert_eq!(
        b.packages_in_use(),
        [(1, "docs".to_string(), 1), (1, "e2e".to_string(), 1)],
        "the run is over"
    );

    // Long after the goal ended they go.
    assert!(b.old_packages(i64::MAX).is_empty(), "it goes on");
    b.goals[0].ended_at = Some(50);
    assert!(b.old_packages(50).is_empty());
    assert_eq!(b.old_packages(51), [1]);
    assert!(b.drop_packages(1, 60).unwrap().goal.packages.is_empty());
    assert!(b.drop_packages(1, 61).is_none());
}
