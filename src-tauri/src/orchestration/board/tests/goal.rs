//! Goals: set, planned, closed and cancelled; a goal's final review and its
//! finish step.

use super::*;

#[test]
fn goals_are_set_closed_with_a_report_and_cancelled_with_their_tasks() {
    let mut b = Board::new("/p");
    // The lead, the user and Mother Claude set goals; a worker does not.
    let w = worker("w1", "frontend");
    assert_eq!(
        b.create_goal(set("x"), &w, &GoalRule::default(), 1)
            .unwrap_err()
            .code(),
        "denied"
    );
    assert_eq!(
        b.create_goal(set("  "), &lead(), &GoalRule::default(), 1)
            .unwrap_err()
            .code(),
        "invalid_arguments"
    );
    let ended = GoalDraft {
        status: Some(GoalStatus::Done),
        ..set("x")
    };
    assert_eq!(
        b.create_goal(ended, &lead(), &GoalRule::default(), 1)
            .unwrap_err()
            .code(),
        "invalid_arguments"
    );
    let two_lines = GoalDraft {
        plan_ref: Some("docs/a.md\ndocs/b.md".into()),
        ..set("x")
    };
    assert_eq!(
        b.create_goal(two_lines, &lead(), &GoalRule::default(), 1)
            .unwrap_err()
            .code(),
        "invalid_arguments"
    );
    let login = GoalDraft {
        brief: "Sign in and out.".into(),
        plan_ref: Some("docs/plans/login.md".into()),
        ..set("Login")
    };
    let c = b
        .create_goal(login, &user(), &GoalRule::default(), 1)
        .unwrap();
    assert_eq!(c.goal.id, 1);
    assert_eq!(c.goal.status, GoalStatus::Planning);
    assert_eq!(c.goal.created_by, "user (desktop)");
    assert_eq!(c.goal.plan_ref.as_deref(), Some("docs/plans/login.md"));
    assert!(c.goal.by_user() && c.is(GoalChangeKind::Created));
    let docs = GoalDraft {
        status: Some(GoalStatus::Active),
        ..set("Docs")
    };
    let c = b
        .create_goal(docs, &lead(), &GoalRule::default(), 2)
        .unwrap();
    assert_eq!((c.goal.id, c.goal.status), (2, GoalStatus::Active));
    assert!(!c.goal.by_user());

    // A task is for an open goal of the board.
    let for_goal = |id: u64, title: &str| TaskDraft {
        goal_id: Some(id),
        ..draft(title, "frontend")
    };
    let t = b.create(for_goal(1, "Form"), &lead(), &roles(), 3).unwrap();
    let tid = t.task.id;
    assert_eq!(t.task.goal_id, Some(1));
    assert_eq!(t.task.row().goal_id, Some(1));
    let e = b
        .create(for_goal(9, "x"), &lead(), &roles(), 3)
        .unwrap_err();
    assert_eq!(e.to_string(), "No goal 9 on this board (open goals: 1, 2).");
    let rows = b.goal_rows();
    assert_eq!((rows[0].id, rows[0].tasks, rows[0].open), (1, 1, 1));

    // Done: once its tasks ended, and with a report.
    let done = |report: Option<&str>| GoalPatch {
        report: report.map(str::to_string),
        ..to(GoalStatus::Done)
    };
    let e = b
        .update_goal(1, done(Some("ok")), &lead(), &GoalRule::default(), 4)
        .unwrap_err();
    assert_eq!(e.code(), "conflict");
    assert!(
        e.to_string().contains("tasks that have not ended (1)"),
        "{e}"
    );
    let e = b
        .update_goal(2, done(None), &lead(), &GoalRule::default(), 4)
        .unwrap_err();
    assert_eq!(e.code(), "invalid_arguments");
    let c = b
        .update_goal(2, done(Some("Written.")), &lead(), &GoalRule::default(), 5)
        .unwrap();
    assert!(c.is(GoalChangeKind::Status) && c.is(GoalChangeKind::Reported));
    assert_eq!((c.before, c.goal.ended_at), (GoalStatus::Active, Some(5)));
    // An ended goal takes no task and ends no other way.
    let e = b
        .create(for_goal(2, "x"), &lead(), &roles(), 6)
        .unwrap_err();
    assert_eq!(e.code(), "conflict");
    let e = b
        .update_goal(
            2,
            to(GoalStatus::Cancelled),
            &lead(),
            &GoalRule::default(),
            6,
        )
        .unwrap_err();
    assert_eq!(e.code(), "conflict");
    let rename = GoalPatch {
        title: Some("y".into()),
        ..Default::default()
    };
    assert_eq!(
        b.update_goal(1, rename, &w, &GoalRule::default(), 6)
            .unwrap_err()
            .code(),
        "denied"
    );
    assert_eq!(
        b.update_goal(7, to(GoalStatus::Active), &lead(), &GoalRule::default(), 6)
            .unwrap_err()
            .code(),
        "not_found"
    );

    // Cancelled: its open tasks with it, their holders named (its plan
    // approved first: its task waited until then).
    b.update_goal(1, to(GoalStatus::Active), &lead(), &GoalRule::default(), 6)
        .unwrap();
    assert_eq!(b.settle(6).len(), 1);
    b.assign(tid, "w1", &role_ref("frontend"), 6).unwrap();
    let c = b
        .update_goal(
            1,
            to(GoalStatus::Cancelled),
            &user(),
            &GoalRule::default(),
            7,
        )
        .unwrap();
    assert_eq!(c.tasks.len(), 1);
    assert_eq!(c.tasks[0].task.status, TaskStatus::Cancelled);
    assert_eq!(c.tasks[0].held_by.as_deref(), Some("w1"));
    assert_eq!(b.get(tid).unwrap().claimed_by, None);
    // Its task opens again only with its goal, or for another one.
    let again = TaskPatch {
        status: Some(TaskStatus::Todo),
        ..Default::default()
    };
    let e = b
        .update(tid, again.clone(), &lead(), &roles(), 8)
        .unwrap_err();
    assert!(e.to_string().contains("open the goal again first"), "{e}");
    let c = b
        .update_goal(1, to(GoalStatus::Active), &lead(), &GoalRule::default(), 9)
        .unwrap();
    assert_eq!((c.before, c.goal.ended_at), (GoalStatus::Cancelled, None));
    b.update(tid, again, &lead(), &roles(), 10).unwrap();
    // A manager moves a task to another open goal, or out of every one.
    let moved = |g: u64| TaskPatch {
        goal_id: Some(g),
        ..Default::default()
    };
    assert_eq!(
        b.update(tid, moved(2), &lead(), &roles(), 11)
            .unwrap_err()
            .code(),
        "conflict"
    );
    assert_eq!(
        b.update(tid, moved(1), &w, &roles(), 11)
            .unwrap_err()
            .code(),
        "denied"
    );
    let c = b.update(tid, moved(0), &user(), &roles(), 11).unwrap();
    assert_eq!(c.task.goal_id, None);
}

#[test]
fn a_board_without_goals_is_written_as_before_and_goals_stay_bounded() {
    // A board from before goals is written back without their keys.
    let mut b = Board::new("/p");
    b.create(draft("A", "frontend"), &lead(), &roles(), 1)
        .unwrap();
    let v = serde_json::to_value(&b).unwrap();
    assert!(
        v.get("goals").is_none() && v.get("nextGoalId").is_none(),
        "{v}"
    );
    assert!(v["tasks"][0].get("goalId").is_none(), "{v}");
    assert!(v["tasks"][0].get("wait").is_none(), "{v}");
    // A newer version's status reads as planning, never as an end.
    let read: Goal = serde_json::from_value(serde_json::json!({
        "id": 4, "title": "x", "status": "parked", "createdBy": "lead (lead)",
        "createdAt": 1, "updatedAt": 1, "sparkle": true
    }))
    .unwrap();
    assert_eq!(read.status, GoalStatus::Planning);
    assert_eq!(read.extra["sparkle"], true);
    // A brief's title is its first line that says something.
    assert_eq!(
        title_of("\n  Build the login page.\n\nWith a link."),
        "Build the login page."
    );
    let long = "word ".repeat(40);
    let title = title_of(&long);
    assert!(
        title.ends_with('…') && title.chars().count() <= 121,
        "{title}"
    );
    // At most so many goals open at once…
    for i in 0..MAX_OPEN_GOALS {
        b.create_goal(set(&format!("g{i}")), &lead(), &GoalRule::default(), 2)
            .unwrap();
    }
    assert_eq!(
        b.create_goal(set("one more"), &lead(), &GoalRule::default(), 3)
            .unwrap_err()
            .code(),
        "conflict"
    );
    let report = GoalPatch {
        report: Some("Done.".into()),
        ..to(GoalStatus::Done)
    };
    b.update_goal(1, report.clone(), &lead(), &GoalRule::default(), 3)
        .unwrap();
    b.create_goal(set("in its place"), &lead(), &GoalRule::default(), 3)
        .unwrap();
    assert_eq!(
        b.update_goal(
            1,
            to(GoalStatus::Planning),
            &lead(),
            &GoalRule::default(),
            4
        )
        .unwrap_err()
        .code(),
        "conflict",
        "opened again past the limit"
    );
    // …and so many kept: the oldest ended ones go first, never one a
    // task names.
    b.create(
        TaskDraft {
            goal_id: Some(2),
            ..draft("B", "frontend")
        },
        &lead(),
        &roles(),
        4,
    )
    .unwrap();
    let cancel = |b: &mut Board, id: u64, at: i64| {
        b.update_goal(
            id,
            to(GoalStatus::Cancelled),
            &lead(),
            &GoalRule::default(),
            at,
        )
        .unwrap();
    };
    cancel(&mut b, 2, 5);
    for id in 3..=u64::try_from(MAX_OPEN_GOALS).unwrap() + 1 {
        cancel(&mut b, id, 6);
    }
    let mut at = 7;
    while b.goals.len() < MAX_GOALS + 3 {
        let c = b
            .create_goal(set("later"), &lead(), &GoalRule::default(), at)
            .unwrap();
        b.update_goal(c.goal.id, report.clone(), &lead(), &GoalRule::default(), at)
            .unwrap();
        at += 1;
        if b.goals.len() == MAX_GOALS {
            break;
        }
    }
    assert_eq!(b.goals.len(), MAX_GOALS);
    let c = b
        .create_goal(set("one more"), &lead(), &GoalRule::default(), at)
        .unwrap();
    assert_eq!(b.goals.len(), MAX_GOALS);
    assert!(b.goal(1).is_none(), "the oldest ended one went");
    assert!(b.goal(2).is_some(), "a task names it");
    assert!(b.goal(c.goal.id).is_some());
    assert_eq!(b.next_goal_id, c.goal.id + 1);
}

// ─────────────────────────── a goal's final review ───────────────────────────

/// A board with goal 1 ("Login", active from `base0`) and its tasks 1
/// and 2, P2 and P3, claimed by impl-a and impl-b.
pub(super) fn goal_board() -> Board {
    let mut b = Board::new("/p");
    let active = GoalDraft {
        brief: "Sign in and out.".into(),
        status: Some(GoalStatus::Active),
        ..set("Login")
    };
    let rule = GoalRule {
        base: Some("base0".into()),
        ..Default::default()
    };
    b.create_goal(active, &lead(), &rule, 1).unwrap();
    for (id, role) in [(1, "impl-a"), (2, "impl-b")] {
        let d = TaskDraft {
            goal_id: Some(1),
            priority: Some(id as u8 + 1),
            ..draft(&format!("Part {id}"), role)
        };
        b.create(d, &lead(), &crew(), 1).unwrap();
        b.claim(id, &worker(&format!("s-{role}"), role), &crew(), 2)
            .unwrap();
    }
    b
}

/// The worker of `role` finishes task `id` as done at `at`.
pub(super) fn done_by(b: &mut Board, id: u64, role: &str, at: i64) {
    let w = worker(&format!("s-{role}"), role);
    b.finish_with(id, report(&[]), Outcome::Done, &unstaged(false), &w, at)
        .unwrap();
}

/// The stages of `rule`'s final review: (id, by).
fn final_ids(rule: &ReviewRule) -> Vec<(String, String)> {
    rule.final_stages()
        .into_iter()
        .map(|s| (s.id, s.by))
        .collect()
}

fn pairs(v: &[(&str, &str)]) -> Vec<(String, String)> {
    v.iter()
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .collect()
}

fn close(report: &str) -> GoalPatch {
    GoalPatch {
        status: Some(GoalStatus::Done),
        report: Some(report.into()),
        ..Default::default()
    }
}

pub(super) fn goal_logged(g: &Goal, action: &str, detail: &str) -> bool {
    g.history
        .iter()
        .any(|h| h.action == action && h.detail.as_deref() == Some(detail))
}

#[test]
fn a_goals_final_review_takes_the_teams_stages_and_the_user_last() {
    // A team that reviews nothing has no final review; one that
    // reviews without stages, the lead's.
    assert!(unstaged(false).final_stages().is_empty());
    assert_eq!(final_ids(&unstaged(true)), pairs(&[("lead", "lead")]));
    // The team's stages, each on the whole change, whatever classes
    // it takes for a task.
    let mut rule = staged(&[("check", "checker"), ("final", "lead")]);
    rule.stages[0].classes = vec!["implement".into()];
    assert_eq!(
        final_ids(&rule),
        pairs(&[("check", "checker"), ("final", "lead")])
    );
    assert!(rule.final_stages().iter().all(|s| s.classes.is_empty()));
    // The user last when the team asks them, in place of a stage of
    // theirs among the team's, under an id no other stage has.
    let mut rule = staged(&[("user", "checker"), ("me", "user"), ("final", "lead")]);
    rule.finish_by_user = true;
    assert_eq!(
        final_ids(&rule),
        pairs(&[("user", "checker"), ("final", "lead"), ("user-2", "user")])
    );
    let mut alone = unstaged(false);
    alone.finish_by_user = true;
    assert_eq!(final_ids(&alone), pairs(&[("user", "user")]));
}

/// A stage for the final review alone that names classes (a tester) is for
/// the goals with such work: one that only found something out goes past it.
#[test]
fn a_tester_is_asked_only_about_a_goal_with_something_to_try() {
    let mut rule = staged(&[("check", "checker"), ("try", "docs"), ("final", "lead")]);
    rule.stages[1].final_only = true;
    rule.stages[1].classes = vec!["implement".into(), "fix".into()];
    let ids = |b: &Board| -> Vec<String> {
        let stages = b.final_stages(b.goal(1).unwrap(), &rule);
        stages.into_iter().map(|s| s.id).collect()
    };
    let with = |classes: [Option<&str>; 2]| {
        let mut b = goal_board();
        for (t, c) in b.tasks.iter_mut().zip(classes) {
            t.class = c.map(str::to_string);
        }
        done_by(&mut b, 1, "impl-a", 3);
        done_by(&mut b, 2, "impl-b", 4);
        b
    };
    let all = ["check", "try", "final"];
    let mut found = with([Some("search"), Some("other")]);
    assert_eq!(ids(&found), ["check", "final"]);
    assert_eq!(ids(&with([Some("search"), Some("fix")])), all);
    // Work nobody named a class for may be such work.
    assert_eq!(ids(&with([Some("search"), None])), all);
    // Only what was done counts.
    let mut dropped = with([Some("implement"), Some("search")]);
    assert_eq!(ids(&dropped), all);
    dropped.tasks[0].status = TaskStatus::Cancelled;
    assert_eq!(ids(&dropped), ["check", "final"]);

    // The review goes past it: from the checker to the lead.
    let checker = worker("s-checker", "checker");
    let checked = |b: &mut Board| {
        b.open_final_review(1, &rule, Some("head1".into()), 6)
            .unwrap();
        b.claim(3, &checker, &crew(), 7).unwrap();
        let c = b.review_goal(1, verdict("approve"), &checker, &rule, None, 8);
        c.unwrap().goal.review.unwrap().at.stage
    };
    assert_eq!(checked(&mut found), "final");
    // One that stands there goes on from there, whatever its tasks are
    // called since: never approved without the stages after it.
    let mut built = with([Some("implement"), Some("other")]);
    assert_eq!(checked(&mut built), "try");
    built.tasks[0].class = Some("other".into());
    assert_eq!(ids(&built), all);
    built
        .open_final_review(1, &rule, Some("head1".into()), 9)
        .unwrap();
    let docs = worker("s-docs", "docs");
    built.claim(4, &docs, &crew(), 9).unwrap();
    let c = built.review_goal(1, verdict("approve"), &docs, &rule, None, 10);
    let r = c.unwrap().goal.review.unwrap();
    assert_eq!((r.at.stage.as_str(), r.state), ("final", FinalState::Open));
}

/// Who only read a goal's pieces, in checks its lead had written, may still read
/// the whole; who made one of them may not.
#[test]
fn who_checked_the_pieces_may_read_the_whole() {
    let rule = staged(&[("whole", "checker"), ("final", "lead")]);
    let open = |class: &str| {
        let mut b = goal_board();
        b.tasks[1].role = Some("checker".into());
        b.tasks[1].class = Some(class.into());
        done_by(&mut b, 1, "impl-a", 3);
        b.tasks[1].status = TaskStatus::Done;
        b.tasks[1].ended_at = Some(4);
        b.open_final_review(1, &rule, Some("head1".into()), 6)
            .unwrap();
        b
    };
    let read = open("review");
    let at = &read.goal(1).unwrap().review.as_ref().unwrap().at;
    assert_eq!(
        (at.reviewer, at.by.as_deref()),
        (Reviewer::Role, Some("checker"))
    );
    let task = read.get(3).unwrap();
    assert!(may_take(&read.tasks, task, &role_ref("checker")));
    assert!(!may_take(&read.tasks, task, &role_ref("impl-a")));
    let made = open("docs");
    let at = &made.goal(1).unwrap().review.as_ref().unwrap().at;
    assert_eq!(at.reviewer, Reviewer::Lead);
}

/// A role that changes nothing made none of a goal's work, whatever class the
/// lead gave what it was to read ("every task the class other"): the review of
/// the whole is still its own to give, and never the lead's instead.
#[test]
fn a_role_that_changes_nothing_reads_the_whole_whatever_it_read_before() {
    let mut rule = staged(&[("whole", "checker")]);
    for r in rule.roles.iter_mut().filter(|r| r.id == "checker") {
        r.read_only = true;
    }
    let mut b = goal_board();
    done_by(&mut b, 1, "impl-a", 3);
    b.tasks[1].role = Some("checker".into());
    b.tasks[1].class = Some("other".into());
    b.tasks[1].claimed_by = Some("s-checker".into());
    done_by(&mut b, 2, "checker", 5);
    b.open_final_review(1, &rule, Some("head1".into()), 6)
        .unwrap();
    let at = b.goal(1).unwrap().review.as_ref().unwrap().at.clone();
    assert_eq!(
        (at.reviewer, at.by.as_deref()),
        (Reviewer::Role, Some("checker"))
    );
    let me = rule.roles.iter().find(|r| r.id == "checker").unwrap();
    assert!(may_take(&b.tasks, b.get(3).unwrap(), me));
    let checker = worker("s-checker", "checker");
    b.claim(3, &checker, &rule.roles, 7).unwrap();
}

#[test]
fn mother_claude_opens_a_goals_final_review_once_its_work_has_ended() {
    let rule = staged(&[("check", "checker"), ("final", "lead")]);
    let mut b = goal_board();
    done_by(&mut b, 1, "impl-a", 3);
    // A task of its work is open: not yet.
    assert!(b.final_reviews_due(&rule).is_empty());
    assert!(b
        .open_final_review(1, &rule, Some("head1".into()), 4)
        .is_none());
    done_by(&mut b, 2, "impl-b", 5);
    // A team that reviews no goal never opens one.
    assert!(b.final_reviews_due(&unstaged(false)).is_empty());
    assert_eq!(b.final_reviews_due(&rule), vec![1]);
    let c = b
        .open_final_review(1, &rule, Some("head1".into()), 6)
        .unwrap();
    assert_eq!(c.kinds, vec![GoalChangeKind::FinalReview]);
    assert_eq!(c.actor, Actor::System);
    assert_eq!(c.tasks.len(), 1);
    assert!(c.tasks[0].is(ChangeKind::Created));
    let t = &c.tasks[0].task;
    assert_eq!(
        (t.id, t.role.as_deref(), t.class.as_deref(), t.priority),
        (3, Some("checker"), Some("review"), 2)
    );
    assert_eq!(
        (t.goal_id, t.review_of_goal, t.review_of),
        (Some(1), Some(1), None)
    );
    assert!(t.is_review());
    assert_eq!(t.title, "Final review of goal 1: Login");
    assert!(t.goal.contains(r#"task_review {"goal": 1}"#), "{}", t.goal);
    assert_eq!(t.row().review_of_goal, Some(1));
    let r = c.goal.review.as_ref().unwrap();
    assert_eq!(
        (
            r.at.stage.as_str(),
            r.at.reviewer,
            r.at.by.as_deref(),
            r.at.round,
            r.at.child
        ),
        ("check", Reviewer::Role, Some("checker"), 1, Some(3))
    );
    assert_eq!(
        (r.state, r.base.as_deref(), r.head.as_deref(), r.opened_at),
        (FinalState::Open, Some("base0"), Some("head1"), 6)
    );
    assert!(goal_logged(
        &c.goal,
        "final review",
        "check, by the checker role"
    ));
    // Once: its review task is open.
    assert!(b.final_reviews_due(&rule).is_empty());
    // The goal's row counts its work, not its review; so does the board.
    let row = &b.goal_rows()[0];
    assert_eq!((row.tasks, row.open, row.done), (2, 0, 2));
    assert_eq!((b.counts()["done"], b.counts()["todo"]), (2, 0));
    assert_eq!(
        (row.review, row.stage.as_deref()),
        (Some(FinalState::Open), Some("check"))
    );
    // The roles that did its work never review it.
    let review = b.get(3).unwrap().clone();
    assert!(!may_take(&b.tasks, &review, &role_ref("impl-a")));
    assert!(!may_take(&b.tasks, &review, &role_ref("impl-b")));
    assert!(may_take(&b.tasks, &review, &role_ref("checker")));
    // Only the holder of its review task gives that stage's verdict.
    let e = b
        .review_goal(1, verdict("approve"), &lead(), &rule, None, 7)
        .unwrap_err();
    assert_eq!(e.code(), "denied");
    assert!(e.to_string().contains("review task 3"), "{e}");
    let checker = worker("s-checker", "checker");
    let e = b
        .review_goal(1, verdict("approve"), &checker, &rule, None, 7)
        .unwrap_err();
    assert!(e.to_string().contains("which you do not hold"), "{e}");
    // Its verdict is the goal's: never task_done, nor a task's review,
    // nor done or failed by hand.
    b.claim(3, &checker, &crew(), 7).unwrap();
    let e = b
        .finish_with(3, report(&[]), Outcome::Done, &rule, &checker, 7)
        .unwrap_err();
    assert!(e.to_string().contains(r#"task_review {"goal": 1"#), "{e}");
    let e = b
        .review(3, verdict("approve"), &checker, &rule, 7)
        .unwrap_err();
    assert!(e.to_string().contains(r#"task_review {"goal": 1"#), "{e}");
    let by_hand = TaskPatch {
        status: Some(TaskStatus::Done),
        ..Default::default()
    };
    assert!(b
        .update_with(3, by_hand, &lead(), &crew(), &rule, 7)
        .is_err());
    let moved = TaskPatch {
        role: Some("docs".into()),
        ..Default::default()
    };
    assert_eq!(
        b.update_with(3, moved, &lead(), &crew(), &rule, 7)
            .unwrap_err()
            .code(),
        "denied"
    );
    let c = b
        .review_goal(1, verdict("approve"), &checker, &rule, None, 8)
        .unwrap();
    assert_eq!(
        c.kinds,
        vec![GoalChangeKind::Verdict, GoalChangeKind::FinalReview]
    );
    assert_eq!(c.tasks.len(), 1);
    assert_eq!(
        (c.tasks[0].task.id, c.tasks[0].task.status),
        (3, TaskStatus::Done)
    );
    let r = c.goal.review.as_ref().unwrap();
    assert_eq!(
        (r.at.stage.as_str(), r.at.reviewer, r.at.child, r.state),
        ("final", Reviewer::Lead, None, FinalState::Open)
    );
    let v = &r.verdicts[0];
    assert_eq!(
        (v.stage.as_str(), v.by.as_str(), v.head.as_deref()),
        ("check", "checker", Some("head1"))
    );
    // The lead's stage has no review task.
    assert!(b.final_reviews_due(&rule).is_empty());
    // The lead closes it only once the review approved it.
    let keep = GoalRule {
        final_review: true,
        ..Default::default()
    };
    let e = b
        .update_goal(1, close("Login works."), &lead(), &keep, 9)
        .unwrap_err();
    assert_eq!(e.code(), "conflict");
    assert!(
        e.to_string()
            .contains("is in its final review, at stage final, by the lead"),
        "{e}"
    );
    let c = b
        .review_goal(1, verdict("approve"), &lead(), &rule, None, 9)
        .unwrap();
    assert_eq!(
        c.kinds,
        vec![GoalChangeKind::Verdict, GoalChangeKind::Approved]
    );
    let r = c.goal.review.as_ref().unwrap();
    assert_eq!((r.state, r.approved_at), (FinalState::Approved, Some(9)));
    assert!(b.final_reviews_due(&rule).is_empty());
    let e = b
        .review_goal(1, verdict("approve"), &lead(), &rule, None, 10)
        .unwrap_err();
    assert!(e.to_string().contains("approved it already"), "{e}");
    let c = b
        .update_goal(1, close("Login works."), &lead(), &keep, 10)
        .unwrap();
    assert_eq!(c.goal.status, GoalStatus::Done);
    let f = c.goal.finish.as_ref().unwrap();
    assert_eq!(
        (f.step, f.commit.as_deref(), f.merged, f.by.as_str()),
        (FinishStep::Keep, Some("head1"), false, "lead (lead)")
    );
    assert!(goal_logged(
        &c.goal,
        "finish",
        "its work stays on the team's branch at head1"
    ));
    // Opened again, it has not ended.
    let again = b
        .update_goal(1, to(GoalStatus::Active), &user(), &keep, 11)
        .unwrap();
    assert_eq!(again.goal.finish, None);
}

#[test]
fn a_final_verdict_keeps_the_commit_its_stage_read() {
    // The goal's diff reads the team's branch as it is, so a commit
    // that lands after the round opened — the lead committing a role's
    // accepted work from a shared checkout — is what the stage read:
    // its verdict keeps it, and the review approves it.
    let mut rule = staged(&[("check", "checker")]);
    rule.finish_by_user = true;
    let mut b = goal_board();
    done_by(&mut b, 1, "impl-a", 3);
    done_by(&mut b, 2, "impl-b", 5);
    let (opened, committed) = ("a".repeat(40), "b".repeat(40));
    b.open_final_review(1, &rule, Some(opened), 6).unwrap();
    let checker = worker("s-checker", "checker");
    b.claim(3, &checker, &crew(), 7).unwrap();
    let c = b
        .review_goal(
            1,
            verdict("approve"),
            &checker,
            &rule,
            Some(committed.clone()),
            8,
        )
        .unwrap();
    let r = c.goal.review.as_ref().unwrap();
    assert_eq!(r.verdicts[0].head.as_deref(), Some(committed.as_str()));
    assert_eq!(r.head.as_deref(), Some(committed.as_str()));
    // Not a commit: the head it has stays.
    let c = b
        .review_goal(
            1,
            verdict("approve"),
            &user(),
            &rule,
            Some("main".into()),
            9,
        )
        .unwrap();
    let r = c.goal.review.as_ref().unwrap();
    assert_eq!(r.state, FinalState::Approved);
    assert_eq!(r.verdicts[1].head.as_deref(), Some(committed.as_str()));
    assert_eq!(r.head.as_deref(), Some(committed.as_str()));
}

#[test]
fn a_final_verdict_on_a_change_the_branch_moved_on_from_is_refused() {
    let rule = staged(&[("check", "checker")]);
    let mut b = goal_board();
    done_by(&mut b, 1, "impl-a", 3);
    done_by(&mut b, 2, "impl-b", 5);
    let (read, tip) = ("c".repeat(40), "d".repeat(40));
    b.open_final_review(1, &rule, Some(read.clone()), 6)
        .unwrap();
    let checker = worker("s-checker", "checker");
    b.claim(3, &checker, &crew(), 7).unwrap();
    let named = |head: &str| VerdictDraft {
        head: Some(head.into()),
        ..verdict("approve")
    };
    let before = serde_json::to_value(&b).unwrap();
    // The team's branch went on since the verdict's giver read it.
    let e = b
        .review_goal(1, named(&read), &checker, &rule, Some(tip.clone()), 8)
        .unwrap_err();
    assert_eq!(e.code(), "work_moved");
    assert_eq!(
        e.to_string(),
        format!(
            "Goal 1's change moved on since it was read: the verdict names {}, and the team's \
             branch is at {} now. Read it again (task_diff {{\"goal\": 1}}) and give your \
             verdict on it as it is, with that head.",
            &read[..12],
            &tip[..12]
        )
    );
    let e = b
        .review_goal(1, named(&read[..7]), &user(), &rule, Some(tip.clone()), 8)
        .unwrap_err();
    assert!(
        e.to_string()
            .ends_with("now. Look at it again, then give your verdict."),
        "{e}"
    );
    // Where the branch is could not be read: the head its review keeps.
    let e = b
        .review_goal(1, named(&tip), &checker, &rule, Some("main".into()), 8)
        .unwrap_err();
    assert_eq!(e.code(), "work_moved");
    assert!(
        e.to_string().contains(&format!("at {} now", &read[..12])),
        "{e}"
    );
    let e = b
        .review_goal(1, named("tip"), &checker, &rule, Some(tip.clone()), 8)
        .unwrap_err();
    assert_eq!(e.code(), "invalid_arguments");
    assert_eq!(
        serde_json::to_value(&b).unwrap(),
        before,
        "a refused verdict changes nothing"
    );
    // The tip it read is the one it is at: taken, and kept.
    let c = b
        .review_goal(1, named(&tip[..9]), &checker, &rule, Some(tip.clone()), 9)
        .unwrap();
    let r = c.goal.review.as_ref().unwrap();
    assert_eq!(r.verdicts[0].head.as_deref(), Some(tip.as_str()));
    assert_eq!(r.head.as_deref(), Some(tip.as_str()));
}

#[test]
fn an_approval_names_the_plan_it_saw_and_one_that_changed_is_refused() {
    let mut b = Board::new("/p");
    let rule = GoalRule::default();
    let planning = GoalDraft {
        brief: "Sign in and out.".into(),
        ..set("Login")
    };
    b.create_goal(planning, &lead(), &rule, 1).unwrap();
    for title in ["Form", "Session"] {
        let d = TaskDraft {
            goal_id: Some(1),
            acceptance: vec!["It signs in".into()],
            ..draft(title, "frontend")
        };
        b.create(d, &lead(), &roles(), 2).unwrap();
    }
    let seen = b.plan_rev(1).unwrap();
    assert_eq!(seen.len(), 16);
    assert!(seen.bytes().all(|c| c.is_ascii_hexdigit()));
    assert_eq!(
        b.plan_rev(1),
        Some(seen.clone()),
        "the same plan, the same revision"
    );
    // Shown to the screens while it plans; never kept.
    let shown = b.shown_goal(b.goal(1).unwrap());
    assert_eq!(shown.plan_rev.as_deref(), Some(seen.as_str()));
    assert_eq!(
        serde_json::to_value(&shown).unwrap()["planRev"],
        seen.as_str()
    );
    let kept = serde_json::to_value(b.goal(1).unwrap()).unwrap();
    assert!(kept.get("planRev").is_none(), "{kept}");
    let back: Goal = serde_json::from_value(serde_json::to_value(&shown).unwrap()).unwrap();
    assert_eq!(back.plan_rev, None);
    assert!(!b.shown_goal(&back).extra.contains_key("planRev"));
    // What its approver read: the brief, the plan's place, each task's
    // packet, the tasks themselves — not the goal's title.
    let rev = |b: &Board| b.plan_rev(1).unwrap();
    let mut c = b.clone();
    let title = GoalPatch {
        title: Some("Log in".into()),
        ..Default::default()
    };
    c.update_goal(1, title, &lead(), &rule, 3).unwrap();
    assert_eq!(rev(&c), seen);
    let changes: [fn(&mut Board); 5] = [
        |b| {
            let p = GoalPatch {
                brief: Some("Sign in only.".into()),
                ..Default::default()
            };
            b.update_goal(1, p, &lead(), &GoalRule::default(), 3)
                .unwrap();
        },
        |b| {
            let p = GoalPatch {
                plan_ref: Some("docs/login.md".into()),
                ..Default::default()
            };
            b.update_goal(1, p, &lead(), &GoalRule::default(), 3)
                .unwrap();
        },
        |b| {
            let p = TaskPatch {
                acceptance: Some(vec!["It signs in and out".into()]),
                ..Default::default()
            };
            b.update(2, p, &lead(), &roles(), 3).unwrap();
        },
        |b| {
            b.update(2, status(TaskStatus::Cancelled), &lead(), &roles(), 3)
                .unwrap();
        },
        |b| {
            let d = TaskDraft {
                goal_id: Some(1),
                ..draft("Logout", "backend")
            };
            b.create(d, &lead(), &roles(), 3).unwrap();
        },
    ];
    for (i, change) in changes.iter().enumerate() {
        let mut c = b.clone();
        change(&mut c);
        assert_ne!(rev(&c), seen, "change {i}");
    }
    // An approval that names another plan is refused, and changes nothing.
    let approve = |plan: Option<&str>| GoalPatch {
        status: Some(GoalStatus::Active),
        plan_rev: plan.map(str::to_string),
        ..Default::default()
    };
    let mut changed = b.clone();
    changes[0](&mut changed);
    let before = serde_json::to_value(&changed).unwrap();
    let e = changed
        .update_goal(1, approve(Some(&seen)), &user(), &rule, 4)
        .unwrap_err();
    assert_eq!(e.code(), "plan_changed");
    assert_eq!(
        e.to_string(),
        "Goal 1's plan changed since it was read: its brief, its plan or its tasks are not what \
         they were. Read it again, then approve it as it is."
    );
    assert_eq!(serde_json::to_value(&changed).unwrap(), before);
    // The plan it names, or none (as before), is approved.
    let now = changed.plan_rev(1).unwrap();
    for plan in [Some(now.as_str()), None] {
        let mut ok = changed.clone();
        let c = ok.update_goal(1, approve(plan), &user(), &rule, 5).unwrap();
        assert_eq!(c.goal.status, GoalStatus::Active, "{plan:?}");
        assert_eq!(ok.shown_goal(&c.goal).plan_rev, None, "only while it plans");
    }
    // A revision on anything but an approval from planning is not looked at.
    let mut ok = changed.clone();
    let rename = GoalPatch {
        title: Some("Log in".into()),
        plan_rev: Some(seen.clone()),
        ..Default::default()
    };
    ok.update_goal(1, rename, &user(), &rule, 5).unwrap();
}

#[test]
fn a_final_review_asks_for_fixes_once_then_the_lead_rules() {
    let rule = staged(&[("check", "checker")]);
    let mut b = goal_board();
    done_by(&mut b, 1, "impl-a", 3);
    done_by(&mut b, 2, "impl-b", 4);
    b.open_final_review(1, &rule, Some("head1".into()), 5)
        .unwrap();
    let checker = worker("s-checker", "checker");
    b.claim(3, &checker, &crew(), 5).unwrap();
    // A verdict is checked as a task's is.
    assert_eq!(
        b.review_goal(1, verdict("changes"), &checker, &rule, None, 6)
            .unwrap_err()
            .code(),
        "invalid_arguments"
    );
    let c = b
        .review_goal(
            1,
            changes("important", "No sign-out"),
            &checker,
            &rule,
            None,
            6,
        )
        .unwrap();
    assert_eq!(
        c.kinds,
        vec![GoalChangeKind::Verdict, GoalChangeKind::FixesAsked]
    );
    let r = c.goal.review.as_ref().unwrap();
    assert_eq!(
        (r.state, r.at.stage.as_str(), r.at.child),
        (FinalState::Changes, "check", None)
    );
    assert!(goal_logged(
        &c.goal,
        "final review",
        "changes asked for at stage check: the lead writes the fix tasks"
    ));
    // Nothing to review until the fixes have ended; the lead writes
    // them (a reviewer has no more to say meanwhile).
    assert!(b.final_reviews_due(&rule).is_empty());
    let e = b
        .review_goal(1, verdict("approve"), &checker, &rule, None, 7)
        .unwrap_err();
    assert_eq!(e.code(), "denied");
    let e = b
        .review_goal(1, verdict("approve"), &lead(), &rule, None, 7)
        .unwrap_err();
    assert!(e.to_string().contains("rule that none is needed"), "{e}");
    let fix = TaskDraft {
        goal_id: Some(1),
        ..draft("Sign out", "impl-a")
    };
    b.create(fix, &lead(), &crew(), 7).unwrap();
    b.claim(4, &worker("s-impl-a", "impl-a"), &crew(), 7)
        .unwrap();
    // While it runs, the goal is not closed, nor reviewed.
    let e = b
        .review_goal(1, verdict("approve"), &lead(), &rule, None, 8)
        .unwrap_err();
    assert!(e.to_string().contains("work under way (task 4)"), "{e}");
    done_by(&mut b, 4, "impl-a", 9);
    // The stage that asked reads the change again, a round on.
    assert_eq!(b.final_reviews_due(&rule), vec![1]);
    let c = b
        .open_final_review(1, &rule, Some("head2".into()), 10)
        .unwrap();
    let r = c.goal.review.as_ref().unwrap();
    assert_eq!(
        (
            r.at.stage.as_str(),
            r.at.round,
            r.at.child,
            r.state,
            r.head.as_deref()
        ),
        ("check", 2, Some(5), FinalState::Open, Some("head2"))
    );
    assert!(c.tasks[0].task.goal.contains("round 2"));
    b.claim(5, &checker, &crew(), 10).unwrap();
    // Asked again: it waits for the lead's ruling.
    let c = b
        .review_goal(
            1,
            changes("critical", "Tokens leak"),
            &checker,
            &rule,
            None,
            11,
        )
        .unwrap();
    assert_eq!(
        c.kinds,
        vec![GoalChangeKind::Verdict, GoalChangeKind::RulingDue]
    );
    let r = c.goal.review.as_ref().unwrap();
    assert_eq!(
        (r.state, r.at.reviewer, r.at.needs_ruling, r.at.child),
        (FinalState::Open, Reviewer::Lead, true, None)
    );
    assert_eq!(c.tasks[0].task.status, TaskStatus::Done);
    let e = b
        .review_goal(1, verdict("approve"), &checker, &rule, None, 12)
        .unwrap_err();
    assert!(e.to_string().contains("waits for the lead's ruling"), "{e}");
    let e = b
        .review_goal(1, verdict("approve"), &lead(), &rule, None, 12)
        .unwrap_err();
    assert!(e.to_string().contains("A ruling is due on goal 1"), "{e}");
    let ruled = VerdictDraft {
        ruling: Some(ruling("Ship it; the leak is in a test fixture")),
        ..verdict("approve")
    };
    let c = b.review_goal(1, ruled, &lead(), &rule, None, 12).unwrap();
    assert_eq!(
        c.kinds,
        vec![
            GoalChangeKind::Verdict,
            GoalChangeKind::Approved,
            GoalChangeKind::Ruled
        ]
    );
    assert_eq!(c.goal.review.as_ref().unwrap().state, FinalState::Approved);
    let d = b.decisions_for(Some(1), None);
    assert_eq!(d.len(), 1);
    assert_eq!(
        (d[0].goal, d[0].task, d[0].by.as_str()),
        (Some(1), None, "lead (lead)")
    );
}

#[test]
fn the_lead_may_rule_that_no_fix_is_needed_and_the_user_reviews_at_any_stage() {
    let mut rule = staged(&[("check", "checker")]);
    rule.finish_by_user = true;
    let mut b = goal_board();
    done_by(&mut b, 1, "impl-a", 3);
    done_by(&mut b, 2, "impl-b", 4);
    b.open_final_review(1, &rule, None, 5).unwrap();
    let checker = worker("s-checker", "checker");
    b.claim(3, &checker, &crew(), 5).unwrap();
    b.review_goal(
        1,
        changes("important", "No sign-out"),
        &checker,
        &rule,
        None,
        6,
    )
    .unwrap();
    // The lead rules that no fix is needed: the review goes on, to you.
    let ruled = |decided: &str| VerdictDraft {
        ruling: Some(ruling(decided)),
        ..verdict("approve")
    };
    let c = b
        .review_goal(
            1,
            ruled("Sign-out comes with the next goal"),
            &lead(),
            &rule,
            None,
            7,
        )
        .unwrap();
    assert_eq!(
        c.kinds,
        vec![
            GoalChangeKind::Verdict,
            GoalChangeKind::FinalReview,
            GoalChangeKind::Ruled
        ]
    );
    let r = c.goal.review.as_ref().unwrap();
    assert_eq!(
        (r.at.stage.as_str(), r.at.reviewer, r.state),
        ("user", Reviewer::User, FinalState::Open)
    );
    // Your stage: the lead neither gives its verdict nor overrules yours.
    assert!(b.final_reviews_due(&rule).is_empty());
    let e = b
        .review_goal(1, verdict("approve"), &lead(), &rule, None, 8)
        .unwrap_err();
    assert!(e.to_string().contains("your user's verdict"), "{e}");
    let c = b
        .review_goal(
            1,
            changes("important", "Add a sign-out test"),
            &user(),
            &rule,
            None,
            8,
        )
        .unwrap();
    assert!(c.is(GoalChangeKind::FixesAsked));
    let e = b
        .review_goal(1, ruled("Tests later"), &lead(), &rule, None, 9)
        .unwrap_err();
    assert_eq!(e.code(), "denied");
    assert!(e.to_string().contains("Your user asked for changes"), "{e}");
    // You may take it back: it is approved as it is.
    assert_eq!(
        b.review_goal(1, changes("minor", "Typo"), &user(), &rule, None, 9)
            .unwrap_err()
            .code(),
        "invalid_arguments"
    );
    let c = b
        .review_goal(1, verdict("approve"), &user(), &rule, None, 9)
        .unwrap();
    assert_eq!(
        c.kinds,
        vec![GoalChangeKind::Verdict, GoalChangeKind::Approved]
    );
    // Work that ends after the approval sends it through its stages
    // again.
    let more = TaskDraft {
        goal_id: Some(1),
        ..draft("Polish", "impl-b")
    };
    b.create(more, &lead(), &crew(), 10).unwrap();
    b.claim(4, &worker("s-impl-b", "impl-b"), &crew(), 10)
        .unwrap();
    assert!(b.final_reviews_due(&rule).is_empty());
    done_by(&mut b, 4, "impl-b", 11);
    let c = b.open_final_review(1, &rule, None, 12).unwrap();
    let r = c.goal.review.as_ref().unwrap();
    assert_eq!(
        (r.at.stage.as_str(), r.at.child, r.state, r.approved_at),
        ("check", Some(5), FinalState::Open, None)
    );
    b.claim(5, &checker, &crew(), 12).unwrap();
    // You give the verdict of a stage a role reviews: its review task
    // is no longer wanted.
    let c = b
        .review_goal(1, verdict("approve"), &user(), &rule, None, 13)
        .unwrap();
    assert_eq!(
        c.kinds,
        vec![GoalChangeKind::Verdict, GoalChangeKind::FinalReview]
    );
    assert!(c.tasks.is_empty(), "you hold no review task");
    let r = c.goal.review.as_ref().unwrap();
    assert_eq!(
        (
            r.at.stage.as_str(),
            r.at.reviewer,
            r.verdicts.last().unwrap().by.as_str()
        ),
        ("user", Reviewer::User, "user (desktop)")
    );
    let out = b.settle(13);
    assert_eq!(out.len(), 1);
    assert_eq!(
        (out[0].task.id, out[0].task.status),
        (5, TaskStatus::Cancelled)
    );
    assert_eq!(out[0].held_by.as_deref(), Some("s-checker"));
    assert!(logged(
        &out[0].task,
        "status",
        "claimed → cancelled (goal 1 no longer waits for this review)"
    ));
}

#[test]
fn a_review_task_whose_goal_has_work_again_is_cancelled_and_comes_back() {
    let rule = staged(&[("check", "implementer")]);
    let mut b = goal_board();
    done_by(&mut b, 1, "impl-a", 3);
    // Task 2 ends without being done: impl-b did no work of the goal,
    // so it may review it.
    let failed = worker("s-impl-b", "impl-b");
    b.finish_with(
        2,
        report(&[]),
        Outcome::Failed,
        &unstaged(false),
        &failed,
        4,
    )
    .unwrap();
    let c = b.open_final_review(1, &rule, None, 5).unwrap();
    let r = c.goal.review.as_ref().unwrap();
    assert_eq!(
        (r.at.reviewer, r.at.by.as_deref()),
        (Reviewer::Kind, Some("implementer"))
    );
    let review = b.get(3).unwrap().clone();
    assert_eq!(review.kind.as_deref(), Some("implementer"));
    assert!(!may_take(&b.tasks, &review, &role_ref("impl-a")));
    assert!(may_take(&b.tasks, &review, &role_ref("impl-b")));
    // More work in the goal: its review waits for it.
    let more = TaskDraft {
        goal_id: Some(1),
        ..draft("Retry part 2", "impl-a")
    };
    b.create(more, &lead(), &crew(), 6).unwrap();
    let out = b.settle(6);
    let cancelled = out.iter().find(|c| c.task.id == 3).unwrap();
    assert_eq!(cancelled.task.status, TaskStatus::Cancelled);
    assert!(logged(
        &cancelled.task,
        "status",
        "todo → cancelled (work of goal 1 is under way again: its final review waits for it)"
    ));
    assert!(b.final_reviews_due(&rule).is_empty());
    b.claim(4, &worker("s-impl-a", "impl-a"), &crew(), 7)
        .unwrap();
    done_by(&mut b, 4, "impl-a", 8);
    // The same stage and round read the change as it is now.
    let c = b.open_final_review(1, &rule, None, 9).unwrap();
    let r = c.goal.review.as_ref().unwrap();
    assert_eq!(
        (r.at.stage.as_str(), r.at.round, r.at.child),
        ("check", 1, Some(5))
    );
    // A review task lost to a cancel comes back, in no new round.
    let cancel = TaskPatch {
        status: Some(TaskStatus::Cancelled),
        ..Default::default()
    };
    b.update_with(5, cancel, &user(), &crew(), &rule, 10)
        .unwrap();
    assert_eq!(b.final_reviews_due(&rule), vec![1]);
    let c = b.open_final_review(1, &rule, None, 11).unwrap();
    assert!(c.kinds.is_empty());
    assert_eq!(c.goal.review.as_ref().unwrap().at.child, Some(6));
    assert_eq!(c.goal.review.as_ref().unwrap().opened_at, 9);
    // A goal that is cancelled takes its review task with it.
    let c = b
        .update_goal(
            1,
            to(GoalStatus::Cancelled),
            &lead(),
            &GoalRule::default(),
            12,
        )
        .unwrap();
    assert!(c.tasks.iter().any(|t| t.task.id == 6));
}

#[test]
fn a_goal_closes_once_its_finish_step_is_done() {
    let rule = staged(&[("final", "lead")]);
    let mut b = goal_board();
    done_by(&mut b, 1, "impl-a", 3);
    done_by(&mut b, 2, "impl-b", 4);
    // Without its final review open, the lead is told it comes.
    let merge = |merged: Option<MergeCheck>| GoalRule {
        final_review: true,
        finish: FinishStep::Merge,
        branch: Some("team/login".into()),
        target: Some("main".into()),
        merged,
        ..Default::default()
    };
    let e = b
        .update_goal(1, close("Done."), &lead(), &merge(None), 5)
        .unwrap_err();
    assert!(e.to_string().contains("has not opened yet"), "{e}");
    b.open_final_review(1, &rule, Some("a".repeat(40)), 5)
        .unwrap();
    b.review_goal(1, verdict("approve"), &lead(), &rule, None, 6)
        .unwrap();
    // A merge: Mother Claude checks the target holds the approved
    // commit.
    let check = |tip: Option<&str>, commit: &str, holds: bool| {
        Some(MergeCheck {
            commit: commit.into(),
            target_tip: tip.map(str::to_string),
            holds,
        })
    };
    let approved = "a".repeat(40);
    for (m, says) in [
        (None, "could not check that main holds goal 1's work"),
        (
            check(None, &approved, false),
            "There is no branch main here",
        ),
        (
            check(Some(&"b".repeat(40)), &approved, false),
            "main (at bbbbbbbbbbbb) does not hold the approved commit (aaaaaaaaaaaa)",
        ),
        (
            check(Some(&"b".repeat(40)), &"c".repeat(40), true),
            "approved commit changed meanwhile",
        ),
    ] {
        let e = b
            .update_goal(1, close("Done."), &lead(), &merge(m), 7)
            .unwrap_err();
        assert_eq!(e.code(), "conflict");
        assert!(e.to_string().contains(says), "{e}");
    }
    // A pull request is named when the goal closes, and is an address.
    let pr = |p: &str| GoalPatch {
        pull_request: Some(p.into()),
        ..close("Done.")
    };
    let to_pr = GoalRule {
        finish: FinishStep::Pr,
        ..merge(None)
    };
    let e = b
        .update_goal(1, close("Done."), &lead(), &to_pr, 7)
        .unwrap_err();
    assert!(e.to_string().contains("gh pr create"), "{e}");
    for bad in ["http://example.com/1", "https://", "https://x/1 2"] {
        assert_eq!(
            b.update_goal(1, pr(bad), &lead(), &to_pr, 7)
                .unwrap_err()
                .code(),
            "invalid_arguments",
            "{bad}"
        );
    }
    let early = GoalPatch {
        pull_request: Some("https://github.com/o/r/pull/7".into()),
        ..Default::default()
    };
    assert_eq!(
        b.update_goal(1, early, &lead(), &to_pr, 7)
            .unwrap_err()
            .code(),
        "invalid_arguments"
    );
    // Merged: closed, and its finish says so.
    let c = b
        .update_goal(
            1,
            close("Done."),
            &lead(),
            &merge(check(Some(&"d".repeat(40)), &approved, true)),
            8,
        )
        .unwrap();
    let f = c.goal.finish.as_ref().unwrap();
    assert_eq!(
        (
            f.step,
            f.merged,
            f.target.as_deref(),
            f.target_tip.clone(),
            f.commit.clone()
        ),
        (
            FinishStep::Merge,
            true,
            Some("main"),
            Some("d".repeat(40)),
            Some(approved.clone())
        )
    );
    assert!(goal_logged(
        &c.goal,
        "finish",
        "merged into main at aaaaaaaaaaaa, which Mother Claude checked"
    ));
    // A pull request, as named; and you close a goal whatever its
    // review and finish step say — the finish as Mother Claude finds it.
    b.update_goal(1, to(GoalStatus::Active), &user(), &to_pr, 9)
        .unwrap();
    let c = b
        .update_goal(1, pr("https://github.com/o/r/pull/7"), &lead(), &to_pr, 10)
        .unwrap();
    assert!(goal_logged(
        &c.goal,
        "finish",
        "pull request https://github.com/o/r/pull/7, as named (Mother Claude does not check it)"
    ));
    let f = c.goal.finish.as_ref().unwrap();
    assert_eq!((f.pushed, f.pushed_ref.as_deref()), (None, None));
    // Where its branch was pushed, as the home repository knows it:
    // at the approved commit, elsewhere, or no such branch here.
    let pushed = |tip: Option<&str>, commit: &str| GoalRule {
        pushed: Some(PushCheck {
            commit: commit.into(),
            tracking: "origin/team/login".into(),
            tip: tip.map(str::to_string),
        }),
        ..to_pr.clone()
    };
    let b_tip = "b".repeat(40);
    let mut c = c;
    for (rule, is, says) in [
        (
            pushed(Some(&approved), &approved),
            Some(true),
            "; origin/team/login is at aaaaaaaaaaaa here, the commit it closed at",
        ),
        (
            pushed(Some(&b_tip), &approved),
            Some(false),
            "; origin/team/login is at bbbbbbbbbbbb here, not at aaaaaaaaaaaa, the commit it \
             closed at",
        ),
        (
            pushed(None, &approved),
            None,
            "; there is no origin/team/login here: Mother Claude cannot tell whether \
             aaaaaaaaaaaa was pushed",
        ),
        // The review's approval is what counts, not a tip read meanwhile.
        (
            pushed(Some(&b_tip), &b_tip),
            Some(false),
            "; origin/team/login is at bbbbbbbbbbbb here, not at aaaaaaaaaaaa, the commit it \
             closed at",
        ),
    ] {
        b.update_goal(1, to(GoalStatus::Active), &user(), &to_pr, 10)
            .unwrap();
        c = b
            .update_goal(1, pr("https://github.com/o/r/pull/7"), &lead(), &rule, 10)
            .unwrap();
        let f = c.goal.finish.as_ref().unwrap();
        assert_eq!(f.pushed, is, "{says}");
        assert_eq!(f.commit.as_deref(), Some(approved.as_str()));
        let line = c
            .goal
            .history
            .iter()
            .rev()
            .find(|h| h.action == "finish")
            .and_then(|h| h.detail.clone())
            .unwrap_or_default();
        assert_eq!(
            line,
            format!(
                "pull request https://github.com/o/r/pull/7, as named (Mother Claude does not \
                 check it){says}"
            )
        );
    }
    let text = serde_json::to_string(c.goal.finish.as_ref().unwrap()).unwrap();
    assert!(
        text.contains(r#""pushed":false,"pushedRef":"origin/team/login","pushedTip":"#),
        "{text}"
    );
    b.update_goal(1, to(GoalStatus::Active), &user(), &to_pr, 11)
        .unwrap();
    let c = b
        .update_goal(1, close("Done."), &user(), &merge(None), 12)
        .unwrap();
    assert_eq!(c.goal.status, GoalStatus::Done);
    assert!(goal_logged(
        &c.goal,
        "finish",
        "closed without a merge into main found"
    ));
    // Written only when there is one.
    let text = serde_json::to_string(&b.goal(1).unwrap()).unwrap();
    assert!(text.contains(r#""finish":{"step":"merge""#), "{text}");
    let fresh = serde_json::to_string(&goal_board().goal(1).unwrap()).unwrap();
    assert!(
        !fresh.contains("finish") && !fresh.contains("review"),
        "{fresh}"
    );
}

#[test]
fn a_goal_none_of_whose_work_is_done_closes_with_its_report_alone() {
    // Its tasks failed: nothing of it changed, so there is nothing to
    // review or finish.
    let mut b = goal_board();
    for (id, role) in [(1, "impl-a"), (2, "impl-b")] {
        let w = worker(&format!("s-{role}"), role);
        b.finish_with(id, report(&[]), Outcome::Failed, &unstaged(false), &w, 3)
            .unwrap();
    }
    assert!(b.final_reviews_due(&unstaged(true)).is_empty());
    let rule = GoalRule {
        final_review: true,
        finish: FinishStep::Pr,
        branch: Some("team/login".into()),
        target: Some("main".into()),
        ..Default::default()
    };
    // A pull request would carry nothing.
    let pr = GoalPatch {
        pull_request: Some("https://github.com/o/r/pull/7".into()),
        ..close("Nothing was needed.")
    };
    let e = b.update_goal(1, pr, &lead(), &rule, 4).unwrap_err();
    assert_eq!(e.code(), "invalid_arguments");
    assert!(e.to_string().contains("has no task done"), "{e}");
    let c = b
        .update_goal(1, close("Nothing was needed."), &lead(), &rule, 5)
        .unwrap();
    assert_eq!(c.goal.status, GoalStatus::Done);
    assert!(c.goal.finish.is_none() && c.goal.review.is_none());
    assert!(!c.goal.history.iter().any(|h| h.action == "finish"));
}
