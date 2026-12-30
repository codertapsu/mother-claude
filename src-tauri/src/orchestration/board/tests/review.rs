//! A task's review: its stages, verdicts, send-backs and their rounds.

use super::*;

#[test]
fn a_finished_task_goes_through_its_stages_and_never_to_its_own_role() {
    let rule = staged(&[("peer", "implementer"), ("final", "lead")]);
    let mut b = finished(&rule, "impl-a");
    let (a, bee) = (worker("s-impl-a", "impl-a"), worker("s-impl-b", "impl-b"));
    let t = b.get(1).unwrap().clone();
    assert_eq!(t.status, TaskStatus::Review);
    let st = t.stage().unwrap();
    assert_eq!(
        (
            st.stage.as_str(),
            st.reviewer,
            st.by.as_deref(),
            st.round,
            st.child
        ),
        ("peer", Reviewer::Kind, Some("implementer"), 1, None)
    );
    assert!(logged(&t, "stage", "peer, by any implementer"));
    assert_eq!(t.row().stage.as_deref(), Some("peer"));
    // Mother Claude opens its review task, once.
    let opened = b.open_review(1, &rule, 4);
    assert_eq!(opened.len(), 2);
    assert!(opened[0].is(ChangeKind::Created));
    let r = &opened[0].task;
    assert_eq!(r.id, 2);
    assert_eq!(
        (r.role.as_deref(), r.kind.as_deref()),
        (None, Some("implementer"))
    );
    assert_eq!(r.class.as_deref(), Some("review"));
    assert_eq!((r.review_of, r.row().review_of), (Some(1), Some(1)));
    assert_eq!(r.title, "Review task 1: Parser");
    assert!(r.goal.contains("at stage peer"), "{}", r.goal);
    assert_eq!(r.created_by, "Mother Claude");
    assert_eq!(b.get(1).unwrap().stage().unwrap().child, Some(2));
    assert!(b.open_review(1, &rule, 4).is_empty(), "one at a time");
    // Never the role that did the work: not claimed, not handed to it.
    assert!(!may_take(&b.tasks, b.get(2).unwrap(), &role_ref("impl-a")));
    assert!(may_take(&b.tasks, b.get(2).unwrap(), &role_ref("impl-b")));
    let e = b.claim(2, &a, &crew(), 5).unwrap_err();
    assert_eq!(e.code(), "denied");
    assert!(e.to_string().contains("never reviews its own work"), "{e}");
    assert_eq!(
        b.assign(2, "s-impl-a", &crew()[1], 5).unwrap_err().code(),
        "conflict"
    );
    // While its task is in review, its role takes only reviews.
    b.create(draft("Lexer", "impl-a"), &lead(), &crew(), 5)
        .unwrap();
    let e = b.claim(3, &a, &crew(), 5).unwrap_err();
    assert_eq!(e.code(), "conflict");
    assert!(
        e.to_string().contains("Task 1 of your role is in review"),
        "{e}"
    );
    // Until its review task is claimed nobody gives the verdict; then
    // its holder alone — not the lead, not the user.
    assert_eq!(
        b.review(1, verdict("approve"), &bee, &rule, 5)
            .unwrap_err()
            .code(),
        "denied"
    );
    let c = b.claim(2, &bee, &crew(), 6).unwrap();
    assert_eq!(c.task.role.as_deref(), Some("impl-b"));
    let e = b
        .review(1, verdict("approve"), &lead(), &rule, 6)
        .unwrap_err();
    assert_eq!(e.code(), "denied");
    assert!(e.to_string().contains("its verdict decides"), "{e}");
    let e = b
        .review(1, verdict("approve"), &user(), &rule, 6)
        .unwrap_err();
    assert!(e.to_string().contains("accept it outright"), "{e}");
    // A review ends with its verdict, never task_done.
    let e = b
        .finish_with(2, report(&[]), Outcome::Done, &rule, &bee, 6)
        .unwrap_err();
    assert_eq!(e.code(), "conflict");
    assert!(e.to_string().contains("task_review"), "{e}");
    // Sent back: the review task is done, the work goes back to its role.
    let out = b
        .review(
            2,
            changes("critical", "Drops the last line"),
            &bee,
            &rule,
            7,
        )
        .unwrap();
    assert_eq!(out.len(), 2);
    let (closed, work) = (&out[0].task, &out[1]);
    assert_eq!((closed.id, closed.status), (2, TaskStatus::Done));
    assert_eq!(
        closed.result.as_ref().unwrap().summary,
        "Verdict: changes at stage peer (1 finding, 1 critical): Read the diff"
    );
    assert!(work.is(ChangeKind::Reviewed) && work.is(ChangeKind::Reopened));
    assert_eq!(work.before, TaskStatus::Review);
    assert_eq!(work.held_by.as_deref(), Some("s-impl-a"));
    let w = &work.task;
    assert_eq!(
        (w.status, w.claimed_by.as_deref(), w.role.as_deref()),
        (TaskStatus::Todo, None, Some("impl-a"))
    );
    let v = w.verdicts.last().unwrap();
    assert_eq!(
        (v.by.as_str(), v.stage.as_str(), v.round, v.verdict),
        ("impl-b", "peer", 1, VerdictKind::Changes)
    );
    assert_eq!(v.findings[0].severity, Severity::Critical);
    assert_eq!(
        (v.findings[0].file.as_deref(), v.findings[0].line),
        (Some("src/parse.rs"), Some(12))
    );
    let kept = w.review.as_ref().unwrap();
    assert_eq!(
        (kept.stage.as_str(), kept.round, kept.child),
        ("peer", 1, None)
    );
    assert_eq!(w.stage(), None, "a stage only while in review");
    // Done again: the same stage, a round on.
    b.claim(1, &a, &crew(), 8).unwrap();
    b.finish_with(1, report(&[]), Outcome::Done, &rule, &a, 9)
        .unwrap();
    let st = b.get(1).unwrap().stage().unwrap().clone();
    assert_eq!((st.stage.as_str(), st.round), ("peer", 2));
    assert!(logged(
        b.get(1).unwrap(),
        "stage",
        "peer, by any implementer (round 2)"
    ));
    // Approved there, it goes on to the lead's stage.
    let child = b.open_review(1, &rule, 10)[0].task.id;
    assert_eq!(child, 4);
    b.claim(child, &bee, &crew(), 10).unwrap();
    let out = b.review(1, verdict("approve"), &bee, &rule, 11).unwrap();
    let work = out.last().unwrap();
    assert!(work.is(ChangeKind::Reviewed) && work.is(ChangeKind::Review));
    let st = work.task.stage().unwrap();
    assert_eq!(
        (st.stage.as_str(), st.reviewer, st.round),
        ("final", Reviewer::Lead, 2)
    );
    assert!(
        b.open_review(1, &rule, 11).is_empty(),
        "the lead's stage has no review task"
    );
    // The lead's verdict ends it.
    let out = b.review(1, verdict("approve"), &lead(), &rule, 12).unwrap();
    assert_eq!(out.len(), 1);
    assert!(out[0].is(ChangeKind::Reviewed) && out[0].is(ChangeKind::Done));
    let w = b.get(1).unwrap();
    assert_eq!(w.status, TaskStatus::Done);
    let rounds: Vec<u8> = w.verdicts.iter().map(|v| v.round).collect();
    assert_eq!(rounds, vec![1, 2, 2]);
    // Its role takes new work again.
    b.claim(3, &a, &crew(), 13).unwrap();
}

#[test]
fn the_lead_accepts_only_at_its_own_last_stage_and_the_user_may_override() {
    let rule = staged(&[("check", "checker"), ("final", "lead")]);
    let mut b = finished(&rule, "impl-a");
    let done = |note: &str| TaskPatch {
        status: Some(TaskStatus::Done),
        note: Some(note.into()),
        ..Default::default()
    };
    // At the checker's stage the lead's done is refused…
    let e = b
        .update_with(1, done("fine"), &lead(), &crew(), &rule, 4)
        .unwrap_err();
    assert_eq!(e.code(), "denied");
    assert!(
        e.to_string()
            .contains("is in review at stage check (the checker role)"),
        "{e}"
    );
    // …and so is its done on a task a worker holds: it goes through the
    // stages.
    let docs = worker("s-docs", "docs");
    b.create(draft("Docs", "docs"), &lead(), &crew(), 4)
        .unwrap();
    b.claim(2, &docs, &crew(), 4).unwrap();
    let e = b
        .update_with(2, done("fine"), &lead(), &crew(), &rule, 5)
        .unwrap_err();
    assert!(e.to_string().contains("reviewed in stages"), "{e}");
    // The checker approves; at its own last stage the lead's done is
    // its approval.
    let checker = worker("s-checker", "checker");
    let child = b.open_review(1, &rule, 5)[0].task.id;
    b.claim(child, &checker, &crew(), 5).unwrap();
    b.review(child, verdict("approve"), &checker, &rule, 6)
        .unwrap();
    let c = b
        .update_with(1, done("Looks right"), &lead(), &crew(), &rule, 7)
        .unwrap();
    assert!(c.is(ChangeKind::Done) && c.is(ChangeKind::Reviewed));
    let v = c.task.verdicts.last().unwrap();
    assert_eq!(
        (v.by.as_str(), v.stage.as_str(), v.round, v.verdict),
        ("lead (lead)", "final", 1, VerdictKind::Approve)
    );
    assert_eq!(v.summary, "Looks right");
    // The user accepts outright at any stage, and its open review task
    // ends.
    b.finish_with(2, report(&[]), Outcome::Done, &rule, &docs, 8)
        .unwrap();
    let child = b.open_review(2, &rule, 8)[0].task.id;
    b.claim(child, &checker, &crew(), 8).unwrap();
    let c = b
        .update_with(2, done("Good enough"), &user(), &crew(), &rule, 9)
        .unwrap();
    assert!(c.is(ChangeKind::Done) && !c.is(ChangeKind::Reviewed));
    let settled = b.settle(10);
    let cancelled = settled.iter().find(|c| c.task.id == child).unwrap();
    assert!(cancelled.is(ChangeKind::Cancelled));
    assert_eq!(cancelled.held_by.as_deref(), Some("s-checker"));
    assert_eq!(cancelled.actor, Actor::System);
    assert!(b.settle(11).is_empty());
}

#[test]
fn a_stage_that_would_be_the_workers_own_is_the_leads_and_classes_choose_stages() {
    let reviewer = |rule: &ReviewRule, role: &str| {
        finished(rule, role)
            .get(1)
            .unwrap()
            .stage()
            .unwrap()
            .reviewer
    };
    // The checker's own work at the checker's stage: the lead's.
    assert_eq!(
        reviewer(&staged(&[("c", "checker")]), "checker"),
        Reviewer::Lead
    );
    assert_eq!(
        reviewer(&staged(&[("c", "checker")]), "docs"),
        Reviewer::Role
    );
    // A kind with no other role that can run, a role that cannot run:
    // the lead's too.
    let mut alone = staged(&[("peer", "implementer")]);
    assert_eq!(reviewer(&alone, "impl-a"), Reviewer::Kind);
    alone.roles.retain(|r| r.id != "impl-b");
    assert_eq!(reviewer(&alone, "impl-a"), Reviewer::Lead);
    let mut gone = staged(&[("c", "checker")]);
    gone.roles.retain(|r| r.id != "checker");
    assert_eq!(reviewer(&gone, "docs"), Reviewer::Lead);
    assert_eq!(reviewer(&staged(&[("l", "lead")]), "docs"), Reviewer::Lead);
    assert_eq!(reviewer(&staged(&[("u", "user")]), "docs"), Reviewer::User);
    // A stage reviews the classes it names.
    let mut rule = staged(&[("ui", "checker"), ("final", "lead")]);
    rule.stages[0].classes = vec!["implement".into()];
    let mut b = Board::new("/p");
    let ui = TaskDraft {
        class: Some("implement".into()),
        ..draft("Form", "impl-a")
    };
    let fix = TaskDraft {
        class: Some("fix".into()),
        ..draft("Crash", "impl-b")
    };
    b.create(ui, &lead(), &crew(), 1).unwrap();
    b.create(fix, &lead(), &crew(), 1).unwrap();
    for (id, role) in [(1, "impl-a"), (2, "impl-b")] {
        let w = worker(&format!("s-{role}"), role);
        b.claim(id, &w, &crew(), 2).unwrap();
        b.finish_with(id, report(&[]), Outcome::Done, &rule, &w, 3)
            .unwrap();
    }
    assert_eq!(b.get(1).unwrap().stage().unwrap().stage, "ui");
    assert_eq!(b.get(2).unwrap().stage().unwrap().stage, "final");
    // A task no stage takes waits for the lead's review as without
    // stages (`integration.review`), or is done.
    rule.stages.truncate(1);
    let docs = worker("s-docs", "docs");
    for (id, reviews, to) in [(3, true, TaskStatus::Review), (4, false, TaskStatus::Done)] {
        rule.reviews = reviews;
        let d = TaskDraft {
            class: Some("fix".into()),
            ..draft("Typos", "docs")
        };
        b.create(d, &lead(), &crew(), 4).unwrap();
        b.claim(id, &docs, &crew(), 4).unwrap();
        let c = b
            .finish_with(id, report(&[]), Outcome::Done, &rule, &docs, 5)
            .unwrap();
        assert_eq!((c.task.status, c.task.stage()), (to, None));
    }
    // The lead's own task goes through none.
    b.create(draft("Plan", "lead"), &lead(), &crew(), 6)
        .unwrap();
    let c = b
        .finish_with(5, report(&[]), Outcome::Done, &rule, &lead(), 7)
        .unwrap();
    assert_eq!(c.task.status, TaskStatus::Done);
}

#[test]
fn a_verdict_is_checked_before_anything_changes() {
    let rule = staged(&[("final", "lead")]);
    let mut b = finished(&rule, "impl-a");
    let before = serde_json::to_value(&b).unwrap();
    let many: Vec<FindingDraft> = (0..31)
        .map(|i| finding("minor", &format!("n{i}")))
        .collect();
    let bad: Vec<(VerdictDraft, &str)> = vec![
        (verdict("maybe"), "not a verdict"),
        (
            VerdictDraft {
                spec: Some("half".into()),
                ..verdict("approve")
            },
            "not a spec verdict",
        ),
        (changes("bad", "x"), "not a finding's severity"),
        (changes("critical", "  "), "Say what is wrong"),
        (
            VerdictDraft {
                findings: vec![FindingDraft {
                    line: Some(0),
                    ..finding("critical", "x")
                }],
                ..verdict("changes")
            },
            "counts from 1",
        ),
        (
            VerdictDraft {
                findings: many,
                ..verdict("approve")
            },
            "At most 30 findings",
        ),
        (
            VerdictDraft {
                cannot_verify: vec!["x".into(); 11],
                ..verdict("approve")
            },
            "at most 10 items",
        ),
        (changes("minor", "A nit"), "Changes needs"),
        (
            VerdictDraft {
                findings: vec![finding("critical", "Unsafe")],
                ..verdict("approve")
            },
            "must be fixed",
        ),
        (
            VerdictDraft {
                spec: Some("missing".into()),
                ..verdict("approve")
            },
            "Approve says",
        ),
    ];
    for (d, says) in bad {
        let e = b.review(1, d, &lead(), &rule, 4).unwrap_err();
        assert_eq!(e.code(), "invalid_arguments");
        assert!(e.to_string().contains(says), "{says}: {e}");
    }
    assert_eq!(
        serde_json::to_value(&b).unwrap(),
        before,
        "a refused verdict changes nothing"
    );
    // A file on one line; a line only with a file; an unmet spec alone
    // sends the work back.
    let d = VerdictDraft {
        spec: Some("missing".into()),
        findings: vec![
            FindingDraft {
                file: Some("src/a\nb.rs".into()),
                ..finding("minor", "Odd name")
            },
            FindingDraft {
                file: None,
                line: Some(3),
                ..finding("minor", "No test")
            },
        ],
        cannot_verify: vec!["Windows paths".into()],
        ..verdict("changes")
    };
    let out = b.review(1, d, &lead(), &rule, 5).unwrap();
    let v = out[0].task.verdicts.last().unwrap();
    assert_eq!((v.verdict, v.spec), (VerdictKind::Changes, Spec::Missing));
    assert_eq!(v.findings[0].file.as_deref(), Some("src/a b.rs"));
    assert_eq!(
        (v.findings[1].file.as_deref(), v.findings[1].line),
        (None, None)
    );
    assert_eq!(v.cannot_verify, vec!["Windows paths".to_string()]);
    assert_eq!(v.weight(), (0, 0));
    // Minor findings go with an approval.
    let a = worker("s-impl-a", "impl-a");
    b.claim(1, &a, &crew(), 6).unwrap();
    b.finish_with(1, report(&[]), Outcome::Done, &rule, &a, 7)
        .unwrap();
    let d = VerdictDraft {
        findings: vec![finding("minor", "A nit")],
        ..verdict("approve")
    };
    assert!(b.review(1, d, &lead(), &rule, 8).unwrap()[0].is(ChangeKind::Done));
}

#[test]
fn a_verdict_on_a_commit_the_work_moved_on_from_is_refused() {
    let rule = staged(&[("final", "lead")]);
    let mut b = finished(&rule, "impl-a");
    let (read, now) = ("a1".repeat(20), "b2".repeat(20));
    let named = |head: &str| VerdictDraft {
        head: Some(head.into()),
        ..verdict("approve")
    };
    // No head recorded: a verdict on the work as it is, as before.
    let mut unrecorded = b.clone();
    assert!(unrecorded
        .review(1, named(&read), &lead(), &rule, 4)
        .unwrap()[0]
        .is(ChangeKind::Done));
    b.end_work(1, Some(now.clone()), false, false).unwrap();
    let before = serde_json::to_value(&b).unwrap();
    for bad in [
        "",
        "HEAD",
        "b2b2b2",
        "main~1",
        &"g".repeat(40),
        &"b".repeat(65),
    ] {
        let e = b.review(1, named(bad), &lead(), &rule, 4).unwrap_err();
        assert_eq!(e.code(), "invalid_arguments", "{bad:?}");
        assert!(e.to_string().contains("is not a commit"), "{e}");
    }
    // Its role finished it again since the verdict's giver read it.
    let e = b.review(1, named(&read), &lead(), &rule, 4).unwrap_err();
    assert_eq!(e.code(), "work_moved");
    assert_eq!(
        e.to_string(),
        format!(
            "Task 1's work moved on since it was read: the verdict names {}, and its work is at \
             {} now. Read it again (task_diff {{\"id\": 1}}) and give your verdict on it as it \
             is, with that head.",
            &read[..12],
            &now[..12]
        )
    );
    let e = b
        .review(1, named(&read[..7]), &user(), &rule, 4)
        .unwrap_err();
    assert_eq!(e.code(), "work_moved");
    assert!(
        e.to_string()
            .ends_with("now. Look at it again, then give your verdict."),
        "{e}"
    );
    // Moved on is said before what else is wrong with it.
    let e = b
        .review(1, changes("minor", "A nit"), &lead(), &rule, 4)
        .unwrap_err();
    assert_eq!(e.code(), "invalid_arguments");
    let e = b
        .review(
            1,
            VerdictDraft {
                head: Some(read.clone()),
                ..changes("minor", "A nit")
            },
            &lead(),
            &rule,
            4,
        )
        .unwrap_err();
    assert_eq!(e.code(), "work_moved");
    assert_eq!(
        serde_json::to_value(&b).unwrap(),
        before,
        "a refused verdict changes nothing"
    );
    // The commit it is at: whole, its first characters, in capitals.
    for head in [
        now.clone(),
        now[..7].to_string(),
        now.to_uppercase(),
        format!(" {now} "),
    ] {
        let mut ok = b.clone();
        let out = ok.review(1, named(&head), &lead(), &rule, 5).unwrap();
        assert!(out[0].is(ChangeKind::Done), "{head}");
    }
    // A review task's verdict names the work it reviews.
    let rule = staged(&[("peer", "checker")]);
    let mut b = finished(&rule, "impl-a");
    b.end_work(1, Some(now.clone()), false, false).unwrap();
    b.open_review(1, &rule, 4);
    let checker = worker("s-checker", "checker");
    b.claim(2, &checker, &crew(), 4).unwrap();
    let e = b.review(2, named(&read), &checker, &rule, 5).unwrap_err();
    assert_eq!(e.code(), "work_moved");
    assert!(e.to_string().starts_with("Task 1's work moved on"), "{e}");
    let out = b.review(2, named(&now), &checker, &rule, 6).unwrap();
    assert!(out.iter().any(|c| c.task.id == 1 && c.is(ChangeKind::Done)));
}

#[test]
fn the_user_reviews_at_their_stage_and_a_team_without_stages_takes_verdicts_too() {
    let rule = staged(&[("peer", "implementer"), ("you", "user")]);
    let mut b = finished(&rule, "impl-a");
    let bee = worker("s-impl-b", "impl-b");
    let child = b.open_review(1, &rule, 4)[0].task.id;
    b.claim(child, &bee, &crew(), 4).unwrap();
    b.review(child, verdict("approve"), &bee, &rule, 5).unwrap();
    let st = b.get(1).unwrap().stage().unwrap().clone();
    assert_eq!((st.stage.as_str(), st.reviewer), ("you", Reviewer::User));
    assert!(b.open_review(1, &rule, 5).is_empty());
    let e = b
        .review(1, verdict("approve"), &lead(), &rule, 6)
        .unwrap_err();
    assert!(
        e.to_string()
            .contains("waits for your user's review at stage you"),
        "{e}"
    );
    let out = b.review(1, verdict("approve"), &user(), &rule, 6).unwrap();
    assert!(out[0].is(ChangeKind::Done));
    assert_eq!(out[0].task.verdicts.last().unwrap().by, "user (desktop)");

    // Without stages the lead or the user may give a verdict as well as
    // accept it.
    let plain = ReviewRule {
        roles: crew(),
        lead: Some("lead".into()),
        ..ReviewRule::plain(true)
    };
    let mut b = finished(&plain, "impl-a");
    let a = worker("s-impl-a", "impl-a");
    assert_eq!(
        (b.get(1).unwrap().status, b.get(1).unwrap().stage()),
        (TaskStatus::Review, None)
    );
    assert!(b.open_review(1, &plain, 4).is_empty());
    let e = b.review(1, verdict("approve"), &a, &plain, 4).unwrap_err();
    assert!(e.to_string().contains("waits for the lead's review"), "{e}");
    let out = b
        .review(1, changes("important", "No test"), &lead(), &plain, 5)
        .unwrap();
    assert!(out[0].is(ChangeKind::Reviewed) && out[0].is(ChangeKind::Reopened));
    let w = &out[0].task;
    assert_eq!((w.status, w.review.as_ref()), (TaskStatus::Todo, None));
    let v = serde_json::to_value(w.verdicts.last().unwrap()).unwrap();
    assert!(v.get("stage").is_none() && v.get("round").is_none(), "{v}");
    // Its role goes on meanwhile: without stages nothing holds it.
    b.claim(1, &a, &crew(), 6).unwrap();
    b.finish_with(1, report(&[]), Outcome::Done, &plain, &a, 7)
        .unwrap();
    b.create(draft("Next", "impl-a"), &lead(), &crew(), 7)
        .unwrap();
    b.claim(2, &a, &crew(), 8).unwrap();
    let out = b.review(1, verdict("approve"), &user(), &plain, 9).unwrap();
    assert!(out[0].is(ChangeKind::Reviewed) && out[0].is(ChangeKind::Done));
}

#[test]
fn a_review_task_follows_its_task_and_one_cancelled_comes_back() {
    let rule = staged(&[("check", "checker")]);
    let mut b = finished(&rule, "impl-a");
    let checker = worker("s-checker", "checker");
    let child = b.open_review(1, &rule, 4)[0].task.id;
    b.claim(child, &checker, &crew(), 4).unwrap();
    // Who reviews it and for what are Mother Claude's.
    for p in [
        TaskPatch {
            role: Some("docs".into()),
            ..Default::default()
        },
        TaskPatch {
            kind: Some("implementer".into()),
            ..Default::default()
        },
        TaskPatch {
            class: Some("fix".into()),
            ..Default::default()
        },
        TaskPatch {
            goal_id: Some(1),
            ..Default::default()
        },
        TaskPatch {
            depends_on: Some(vec![1]),
            ..Default::default()
        },
    ] {
        let e = b
            .update_with(child, p, &lead(), &crew(), &rule, 5)
            .unwrap_err();
        assert_eq!(e.code(), "denied");
    }
    for s in [TaskStatus::Done, TaskStatus::Failed] {
        let e = b
            .update_with(child, status(s), &user(), &crew(), &rule, 5)
            .unwrap_err();
        assert_eq!(e.code(), "conflict");
        assert!(e.to_string().contains("ends with its verdict"), "{e}");
    }
    // Cancelled, its stage gets a new one.
    let c = b
        .update_with(
            child,
            status(TaskStatus::Cancelled),
            &user(),
            &crew(),
            &rule,
            6,
        )
        .unwrap();
    assert_eq!(c.held_by.as_deref(), Some("s-checker"));
    let settled = b.settle(7);
    assert!(settled.iter().any(|c| c.task.id == 1 && c.kinds.is_empty()));
    assert_eq!(b.get(1).unwrap().stage().unwrap().child, None);
    let again = b.open_review(1, &rule, 8)[0].task.id;
    assert_ne!(again, child);
    // The work sent back meanwhile: its review task is cancelled.
    b.claim(again, &checker, &crew(), 8).unwrap();
    let c = b
        .update_with(1, status(TaskStatus::Todo), &lead(), &crew(), &rule, 9)
        .unwrap();
    assert!(c.is(ChangeKind::Reopened));
    let settled = b.settle(10);
    let gone = settled.iter().find(|c| c.task.id == again).unwrap();
    assert!(gone.is(ChangeKind::Cancelled));
    assert_eq!(gone.held_by.as_deref(), Some("s-checker"));
    assert!(logged(
        &gone.task,
        "status",
        "claimed → cancelled (task 1 no longer waits for this review)"
    ));
}

#[test]
fn a_task_reopened_after_its_review_goes_through_every_stage_again() {
    let rule = staged(&[("check", "checker"), ("final", "lead")]);
    let mut b = finished(&rule, "impl-a");
    let (a, checker) = (worker("s-impl-a", "impl-a"), worker("s-checker", "checker"));
    let child = b.open_review(1, &rule, 4)[0].task.id;
    b.claim(child, &checker, &crew(), 4).unwrap();
    b.review(child, verdict("approve"), &checker, &rule, 5)
        .unwrap();
    // Sent back at the lead's stage, done again it comes back there.
    b.review(1, changes("important", "Needs a test"), &lead(), &rule, 6)
        .unwrap();
    b.claim(1, &a, &crew(), 7).unwrap();
    b.finish_with(1, report(&[]), Outcome::Done, &rule, &a, 8)
        .unwrap();
    let st = b.get(1).unwrap().stage().unwrap().clone();
    assert_eq!((st.stage.as_str(), st.round), ("final", 2));
    b.review(1, verdict("approve"), &lead(), &rule, 9).unwrap();
    // Opened again once done: from the first stage, a round on.
    b.update_with(1, status(TaskStatus::Todo), &lead(), &crew(), &rule, 10)
        .unwrap();
    b.claim(1, &a, &crew(), 11).unwrap();
    b.finish_with(1, report(&[]), Outcome::Done, &rule, &a, 12)
        .unwrap();
    let st = b.get(1).unwrap().stage().unwrap().clone();
    assert_eq!((st.stage.as_str(), st.round), ("check", 3));
}

#[test]
fn a_ruling_goes_with_a_verdict_of_the_lead_or_the_user() {
    let rule = staged(&[("check", "checker"), ("final", "lead")]);
    let mut b = finished(&rule, "impl-a");
    let checker = worker("s-checker", "checker");
    let child = b.open_review(1, &rule, 4)[0].task.id;
    b.claim(child, &checker, &crew(), 4).unwrap();
    let ruled = VerdictDraft {
        ruling: Some(ruling("Keep the old parser")),
        ..verdict("approve")
    };
    let e = b
        .review(child, ruled.clone(), &checker, &rule, 5)
        .unwrap_err();
    assert_eq!(e.code(), "denied");
    assert!(e.to_string().contains("records a ruling"), "{e}");
    b.review(child, verdict("approve"), &checker, &rule, 5)
        .unwrap();
    let out = b.review(1, ruled, &lead(), &rule, 6).unwrap();
    assert!(out[0].is(ChangeKind::Ruled) && out[0].is(ChangeKind::Done));
    let d = b.decisions_for(None, Some(1));
    assert_eq!(d.len(), 1);
    assert_eq!(
        (d[0].decided.as_str(), d[0].by.as_str()),
        ("Keep the old parser", "lead (lead)")
    );
}

/// One round of task 1's review: Mother Claude opens its review task,
/// `reviewer` takes it and sends the work back.
fn sent_back(b: &mut Board, rule: &ReviewRule, reviewer: &Actor, at: i64) -> Change {
    let child = b.open_review(1, rule, at)[0].task.id;
    b.claim(child, reviewer, &crew(), at).unwrap();
    b.review(
        child,
        changes("important", "Still drops it"),
        reviewer,
        rule,
        at,
    )
    .unwrap()
    .pop()
    .unwrap()
}

#[test]
fn a_task_sent_back_past_its_rounds_goes_to_a_new_session_then_waits_for_a_ruling() {
    let rule = staged(&[("peer", "implementer"), ("final", "lead")]);
    assert_eq!(rule.rounds(), 3);
    let mut b = finished(&rule, "impl-a");
    let bee = worker("s-impl-b", "impl-b");
    let finish = |b: &mut Board, session: &str, at: i64| {
        let w = worker(session, "impl-a");
        if !b.get(1).unwrap().status.held() {
            b.claim(1, &w, &crew(), at).unwrap();
        }
        b.finish_with(1, report(&[]), Outcome::Done, &rule, &w, at)
            .unwrap();
    };
    // Rounds 1 and 2 go back to its role's conversation.
    for round in 1..=2u8 {
        let c = sent_back(&mut b, &rule, &bee, i64::from(round) * 10);
        assert!(c.is(ChangeKind::Reopened) && !c.is(ChangeKind::Fresh));
        let st = c.task.review.as_ref().unwrap();
        assert_eq!((st.round, st.fresh, st.needs_ruling), (round, false, false));
        assert!(!c.task.wants_fresh());
        finish(&mut b, "s-impl-a", i64::from(round) * 10 + 5);
    }
    // Sent back in its role's last round: a new session takes it.
    let c = sent_back(&mut b, &rule, &bee, 30);
    assert!(c.is(ChangeKind::Reviewed) && c.is(ChangeKind::Reopened));
    assert!(c.is(ChangeKind::Fresh) && !c.is(ChangeKind::Escalated));
    assert!(c.task.wants_fresh());
    assert_eq!(c.task.escalations, 0, "kept once a new session runs");
    assert!(logged(
        &c.task,
        "fresh",
        "sent back in round 3: a new session of its role takes it"
    ));
    let json = serde_json::to_value(&c.task).unwrap();
    assert_eq!(json["review"]["fresh"], true, "{json}");
    assert!(json["review"].get("needsRuling").is_none(), "{json}");
    // Its role's session may not take it back itself.
    let e = b
        .claim(1, &worker("s-impl-a", "impl-a"), &crew(), 31)
        .unwrap_err();
    assert_eq!(e.code(), "conflict");
    assert!(e.to_string().contains("sent back 3 times"), "{e}");
    // Mother Claude hands it to a new session, which keeps the step.
    b.assign(1, "s-new-1", &crew()[1], 32).unwrap();
    assert!(b.took_fresh(1, "s-impl-a", Some(2), 32).is_none());
    let c = b.took_fresh(1, "s-new-1", Some(2), 32).unwrap();
    assert!(!c.task.review.as_ref().unwrap().fresh);
    assert_eq!(c.task.escalations, 2);
    assert!(logged(
        &c.task,
        "escalated",
        "step 2: a new session of its role took it"
    ));
    assert!(b.took_fresh(1, "s-new-1", Some(3), 33).is_none(), "once");
    // Round 4: a new session again; the step never goes down.
    finish(&mut b, "s-new-1", 35);
    let c = sent_back(&mut b, &rule, &bee, 40);
    assert!(c.is(ChangeKind::Fresh));
    b.assign(1, "s-new-2", &crew()[1], 41).unwrap();
    let c = b.took_fresh(1, "s-new-2", Some(1), 41).unwrap();
    assert_eq!(c.task.escalations, 2);
    // Round 5, after two new sessions: it waits for the lead's ruling.
    finish(&mut b, "s-new-2", 45);
    let c = sent_back(&mut b, &rule, &bee, 50);
    assert!(c.is(ChangeKind::Reviewed) && c.is(ChangeKind::Review));
    assert!(c.is(ChangeKind::RulingDue) && !c.is(ChangeKind::Reopened));
    let t = b.get(1).unwrap();
    assert_eq!(t.status, TaskStatus::Review);
    let st = t.stage().unwrap();
    assert_eq!(
        (
            st.stage.as_str(),
            st.reviewer,
            st.child,
            st.needs_ruling,
            st.round
        ),
        ("peer", Reviewer::Lead, None, true, 5)
    );
    assert_eq!(stage_line(st), "peer, a ruling by the lead (round 5)");
    assert!(logged(t, "stage", "peer, a ruling by the lead (round 5)"));
    assert_eq!(t.verdicts.last().unwrap().round, 5);
    assert!(b.open_review(1, &rule, 51).is_empty(), "no reviewer now");
    // Nobody but the lead (or the user) gives it, and the lead with a
    // ruling.
    let e = b
        .review(1, verdict("approve"), &bee, &rule, 51)
        .unwrap_err();
    assert!(e.to_string().contains("waits for the lead's ruling"), "{e}");
    let e = b
        .review(1, verdict("approve"), &lead(), &rule, 51)
        .unwrap_err();
    assert_eq!(e.code(), "invalid_arguments");
    assert!(e.to_string().contains("A ruling is due on task 1"), "{e}");
    let done = TaskPatch {
        status: Some(TaskStatus::Done),
        ..Default::default()
    };
    let e = b
        .update_with(1, done, &lead(), &crew(), &rule, 51)
        .unwrap_err();
    assert!(e.to_string().contains("a ruling is due"), "{e}");
    // The ruling approves: on to the next stage, recorded.
    let ruled = VerdictDraft {
        ruling: Some(ruling("Accept it: the last line is never empty")),
        ..verdict("approve")
    };
    let out = b.review(1, ruled, &lead(), &rule, 52).unwrap();
    let c = out.last().unwrap();
    assert!(c.is(ChangeKind::Ruled) && c.is(ChangeKind::Review));
    let st = c.task.stage().unwrap();
    assert_eq!(
        (st.stage.as_str(), st.needs_ruling, st.round),
        ("final", false, 5)
    );
    assert_eq!(b.decisions_for(None, Some(1)).len(), 1);
    b.review(1, verdict("approve"), &lead(), &rule, 53).unwrap();
    assert_eq!(b.get(1).unwrap().status, TaskStatus::Done);
}

#[test]
fn the_rounds_follow_the_template_and_a_ruling_ends_the_loop() {
    // One round with its role's conversation; the lead reviews.
    let rule = ReviewRule {
        max_rounds: 1,
        ..staged(&[("final", "lead")])
    };
    let mut b = finished(&rule, "impl-a");
    let a = worker("s-impl-a", "impl-a");
    let c = b
        .review(1, changes("critical", "Wrong"), &lead(), &rule, 4)
        .unwrap();
    assert!(c[0].is(ChangeKind::Fresh), "round 1 was its role's last");
    // Given to another role, it goes to that role as any task does.
    let other = TaskPatch {
        role: Some("impl-b".into()),
        ..Default::default()
    };
    let c = b.update_with(1, other, &lead(), &crew(), &rule, 5).unwrap();
    assert!(!c.task.wants_fresh());
    let back = TaskPatch {
        role: Some("impl-a".into()),
        ..Default::default()
    };
    b.update_with(1, back, &lead(), &crew(), &rule, 5).unwrap();
    b.claim(1, &a, &crew(), 6).unwrap();
    b.finish_with(1, report(&[]), Outcome::Done, &rule, &a, 6)
        .unwrap();
    let c = b
        .review(1, changes("critical", "Wrong"), &lead(), &rule, 7)
        .unwrap();
    assert!(c[0].is(ChangeKind::Fresh), "round 2: a new session's");
    b.assign(1, "s-new", &crew()[1], 8).unwrap();
    b.took_fresh(1, "s-new", Some(1), 8).unwrap();
    let n = worker("s-new", "impl-a");
    b.finish_with(1, report(&[]), Outcome::Done, &rule, &n, 9)
        .unwrap();
    // Round 3 is past them: at its own stage the lead sends it back only
    // with a ruling, and then to the session it has.
    let e = b
        .review(1, changes("critical", "Wrong"), &lead(), &rule, 10)
        .unwrap_err();
    assert!(e.to_string().contains("round 3"), "{e}");
    let ruled = VerdictDraft {
        ruling: Some(ruling("Use the streaming parser")),
        ..changes("critical", "Wrong")
    };
    let c = b.review(1, ruled, &lead(), &rule, 10).unwrap();
    assert!(c[0].is(ChangeKind::Reopened) && c[0].is(ChangeKind::Ruled));
    assert!(!c[0].is(ChangeKind::Fresh) && !c[0].task.wants_fresh());
    // An approval needs no ruling; your verdict never needs one.
    b.claim(1, &n, &crew(), 11).unwrap();
    b.finish_with(1, report(&[]), Outcome::Done, &rule, &n, 11)
        .unwrap();
    let c = b
        .review(1, changes("critical", "Wrong"), &user(), &rule, 12)
        .unwrap();
    assert!(c[0].is(ChangeKind::Reopened) && !c[0].is(ChangeKind::Ruled));
    b.claim(1, &n, &crew(), 13).unwrap();
    b.finish_with(1, report(&[]), Outcome::Done, &rule, &n, 13)
        .unwrap();
    b.review(1, verdict("approve"), &lead(), &rule, 14).unwrap();
    assert_eq!(b.get(1).unwrap().status, TaskStatus::Done);

    // A ruling due at the last stage: the lead's done carries it.
    let rule = ReviewRule {
        max_rounds: 1,
        ..staged(&[("check", "checker")])
    };
    let checker = worker("s-checker", "checker");
    let mut b = finished(&rule, "impl-a");
    for (at, session) in [(10, "s-impl-a"), (20, "s-n1"), (30, "s-n2")] {
        if at > 10 {
            b.assign(1, session, &crew()[1], at).unwrap();
            b.took_fresh(1, session, Some(1), at);
            b.finish_with(
                1,
                report(&[]),
                Outcome::Done,
                &rule,
                &worker(session, "impl-a"),
                at,
            )
            .unwrap();
        }
        sent_back(&mut b, &rule, &checker, at + 1);
    }
    let st = b.get(1).unwrap().stage().unwrap().clone();
    assert!(st.needs_ruling && st.reviewer == Reviewer::Lead);
    let e = b
        .update_with(
            1,
            TaskPatch {
                status: Some(TaskStatus::Done),
                ..Default::default()
            },
            &lead(),
            &crew(),
            &rule,
            40,
        )
        .unwrap_err();
    assert!(e.to_string().contains("A ruling is due on task 1"), "{e}");
    let c = b
        .update_with(
            1,
            TaskPatch {
                status: Some(TaskStatus::Done),
                ruling: Some(ruling("Good enough for now")),
                ..Default::default()
            },
            &lead(),
            &crew(),
            &rule,
            41,
        )
        .unwrap();
    assert!(c.is(ChangeKind::Done) && c.is(ChangeKind::Ruled) && c.is(ChangeKind::Reviewed));
    // Reopened, it starts over: no ruling due, nothing fresh.
    let c = b
        .update_with(
            1,
            TaskPatch {
                status: Some(TaskStatus::Todo),
                ..Default::default()
            },
            &lead(),
            &crew(),
            &rule,
            42,
        )
        .unwrap();
    let st = c.task.review.as_ref().unwrap();
    assert!(!st.needs_ruling && !st.fresh && st.stage.is_empty());
}

#[test]
fn a_task_without_review_stages_is_written_as_before() {
    let mut b = Board::new("/p");
    b.create(draft("Login form", "frontend"), &lead(), &roles(), 1)
        .unwrap();
    let w = worker("w1", "frontend");
    b.claim(1, &w, &roles(), 2).unwrap();
    b.finish(1, report(&[]), Outcome::Done, true, &w, 3)
        .unwrap();
    let json = serde_json::to_value(b.get(1).unwrap()).unwrap();
    for key in ["review", "reviewOf", "verdicts"] {
        assert!(json.get(key).is_none(), "{key}: {json}");
    }
    let row = serde_json::to_value(b.get(1).unwrap().row()).unwrap();
    assert!(
        row.get("reviewOf").is_none() && row.get("stage").is_none(),
        "{row}"
    );
    // What a newer version writes is read with care: an unknown
    // reviewer asks, an unknown verdict sends back, an unknown spec or
    // severity weighs more; unknown fields are kept.
    let t: Task = serde_json::from_value(serde_json::json!({
        "id": 9, "title": "x", "status": "review",
        "review": { "stage": "s", "reviewer": "robot", "round": 2, "future": 1 },
        "verdicts": [{ "verdict": "maybe", "spec": "partly",
                       "findings": [{ "severity": "blocker", "text": "t" }] }],
    }))
    .unwrap();
    let st = t.stage().unwrap();
    assert_eq!((st.reviewer, st.round), (Reviewer::User, 2));
    assert_eq!(st.extra.get("future"), Some(&serde_json::json!(1)));
    let v = &t.verdicts[0];
    assert_eq!(
        (v.verdict, v.spec, v.findings[0].severity),
        (VerdictKind::Changes, Spec::Missing, Severity::Important)
    );
}

#[test]
fn a_stage_for_some_files_takes_a_task_when_they_changed_or_nobody_can_tell() {
    let mut rule = staged(&[("check", "checker"), ("security", "docs")]);
    rule.stages[1].paths = vec!["server/auth/**".into()];
    let changed = |names: &[&str], files: u32| Changed {
        files,
        names: names.iter().map(|n| n.to_string()).collect(),
        ..Default::default()
    };
    let finish = |changed: Option<Changed>| {
        let mut b = Board::new("/p");
        b.create(draft("Login", "impl-a"), &lead(), &crew(), 1)
            .unwrap();
        let a = worker("s-impl-a", "impl-a");
        b.claim(1, &a, &crew(), 2).unwrap();
        let r = TaskReport {
            changed,
            ..report(&[])
        };
        b.finish_with(1, r, Outcome::Done, &rule, &a, 3).unwrap();
        b.get(1).unwrap().clone()
    };
    let ids = |t: &Task| -> Vec<String> {
        rule.stages_for(t)
            .into_iter()
            .map(|s| s.id.clone())
            .collect()
    };
    // A typo: the security stage does not take it.
    let t = finish(Some(changed(&["README.md"], 1)));
    assert_eq!(ids(&t), ["check"]);
    assert_eq!(t.stage().unwrap().stage, "check");
    // The code it is for: it does, after the first.
    let t = finish(Some(changed(&["server/auth/token.rs", "README.md"], 2)));
    assert_eq!(ids(&t), ["check", "security"]);
    // No repository, or more files than names: it takes it all the same.
    assert_eq!(ids(&finish(None)), ["check", "security"]);
    assert_eq!(
        ids(&finish(Some(changed(&["README.md"], 80)))),
        ["check", "security"]
    );
    // A goal's final review is in every stage, whatever files it names.
    assert!(rule.final_stages().iter().all(|s| s.paths.is_empty()));
    assert_eq!(rule.final_stages().len(), 2);
}

#[test]
fn a_stage_for_final_reviews_takes_the_goal_and_never_a_task() {
    let mut rule = staged(&[("check", "checker"), ("windows", "docs"), ("final", "lead")]);
    rule.stages[1].final_only = true;
    // A task: from the first stage on to the last, past the one between.
    let mut b = finished(&rule, "impl-a");
    assert_eq!(b.get(1).unwrap().stage().unwrap().stage, "check");
    let review = b.open_review(1, &rule, 4).remove(0).task.id;
    let checker = worker("s-checker", "checker");
    b.claim(review, &checker, &crew(), 5).unwrap();
    b.review(1, verdict("approve"), &checker, &rule, 6).unwrap();
    assert_eq!(b.get(1).unwrap().stage().unwrap().stage, "final");
    // A goal: all three.
    let ids: Vec<String> = rule.final_stages().into_iter().map(|s| s.id).collect();
    assert_eq!(ids, ["check", "windows", "final"]);

    // All of them for the goal alone: a task is the lead's to accept, as
    // without stages.
    for s in &mut rule.stages {
        s.final_only = true;
    }
    let mut b = finished(&rule, "impl-a");
    let t = b.get(1).unwrap();
    assert_eq!((t.status, t.stage().is_some()), (TaskStatus::Review, false));
    let done = TaskPatch {
        status: Some(TaskStatus::Done),
        ..Default::default()
    };
    b.update_with(1, done, &lead(), &crew(), &rule, 7).unwrap();
    assert_eq!(b.get(1).unwrap().status, TaskStatus::Done);
    assert_eq!(rule.final_stages().len(), 3);
}

/// A team that wants a first version soon (`Team::quick`): a finished task
/// is done at once, one with concerns waits for the lead, what is in review
/// goes on there, and the goal's final review has every stage.
#[test]
fn for_a_first_version_soon_no_task_is_reviewed_by_itself() {
    let careful = staged(&[("check", "checker"), ("final", "lead")]);
    let quick = ReviewRule {
        quick: true,
        ..careful.clone()
    };
    let b = finished(&quick, "impl-a");
    let t = b.get(1).unwrap();
    assert_eq!((t.status, t.stage()), (TaskStatus::Done, None));
    assert_eq!(quick.final_stages(), careful.final_stages());
    // A team without stages, whose lead reviews each task: the same.
    let plain = ReviewRule {
        reviews: true,
        quick: true,
        ..Default::default()
    };
    let b = finished(&plain, "impl-a");
    assert_eq!(b.get(1).unwrap().status, TaskStatus::Done);
    assert_eq!(plain.final_stages().len(), 1, "the lead, on the whole");

    // What its worker is not sure of the lead looks at.
    let mut b = Board::new("/p");
    b.create(draft("Parser", "impl-a"), &lead(), &crew(), 1)
        .unwrap();
    let w = worker("s-impl-a", "impl-a");
    b.claim(1, &w, &crew(), 2).unwrap();
    let unsure = report(&["Slow on large files"]);
    b.finish_with(1, unsure, Outcome::DoneWithConcerns, &quick, &w, 3)
        .unwrap();
    let t = b.get(1).unwrap();
    assert_eq!((t.status, t.stage()), (TaskStatus::Review, None));

    // Asked for while a task is in review: its reviewer's yes ends it.
    let mut b = finished(&careful, "impl-a");
    let child = b.open_review(1, &careful, 4)[0].task.id;
    let c = worker("s-checker", "checker");
    b.claim(child, &c, &crew(), 5).unwrap();
    b.review(1, verdict("approve"), &c, &quick, 6).unwrap();
    assert_eq!(b.get(1).unwrap().status, TaskStatus::Done);
    // One sent back is done once it is finished again.
    let mut b = finished(&careful, "impl-a");
    let child = b.open_review(1, &careful, 4)[0].task.id;
    b.claim(child, &c, &crew(), 5).unwrap();
    let mut no = verdict("changes");
    no.findings = vec![finding("important", "It loses the last line")];
    b.review(1, no, &c, &quick, 6).unwrap();
    assert_eq!(b.get(1).unwrap().status, TaskStatus::Todo);
    b.claim(1, &w, &crew(), 7).unwrap();
    b.finish_with(1, report(&[]), Outcome::Done, &quick, &w, 8)
        .unwrap();
    assert_eq!(b.get(1).unwrap().status, TaskStatus::Done);
}

/// The user gives the last verdict on the whole application, not on what a
/// team that works for another does of it — unless that team asks them.
#[test]
fn a_goal_another_team_gave_needs_no_last_verdict_of_the_users() {
    let mut rule = staged(&[("check", "checker"), ("final", "lead")]);
    rule.finish_by_user = true;
    let of = |rule: &ReviewRule, from: Option<GoalFrom>| -> Vec<String> {
        let goal = Goal {
            from,
            ..Default::default()
        };
        let stages = rule.final_stages_for(&goal).into_iter();
        stages.map(|s| s.id).collect()
    };
    let from = |team: &str, code: Option<&str>| {
        Some(GoalFrom {
            team: team.into(),
            code: code.map(str::to_string),
            ..Default::default()
        })
    };
    let copy = from("tm_shop", Some("c0de"));
    // That team asks the user (`plans: user`), or works for none.
    assert_eq!(of(&rule, copy.clone()), ["check", "final", "user"]);
    rule.leading = Some("tm_shop".into());
    assert_eq!(of(&rule, copy), ["check", "final"]);
    assert_eq!(
        of(&rule, from("tm_shop", None)),
        ["check", "final", "leading team"]
    );
    // One the user gave it, or a team it worked for before.
    assert_eq!(of(&rule, None), ["check", "final", "user"]);
    assert_eq!(
        of(&rule, from("tm_old", Some("c0de"))),
        ["check", "final", "user"]
    );
}
