//! A task's gate, between its task_done and its review.

use super::*;

/// `rule` with Mother Claude's gate (`npm test`) on the tasks of
/// `roles`.
fn gated(rule: ReviewRule, roles: &[&str]) -> ReviewRule {
    ReviewRule {
        gate: Some(GateRule::gate("npm test", roles)),
        ..rule
    }
}

/// A run of the template's gate (`npm test`) alone.
fn the_gate() -> Vec<GateStep> {
    vec![GateStep::new(
        crate::orchestration::templates::GATE_CHECK,
        "npm test",
    )]
}

fn gate_end(state: GateState, exit: Option<i32>, tail: &str) -> GateEnd {
    GateEnd {
        state,
        exit,
        tail: tail.into(),
        ..Default::default()
    }
}

fn noted(state: GateState, note: &str) -> GateEnd {
    GateEnd {
        state,
        note: Some(note.into()),
        ..Default::default()
    }
}

#[test]
fn a_run_takes_the_checks_for_its_roles_folder_and_its_class() {
    use crate::orchestration::templates::Check;
    let check = |id: &str, cmd: &str, folder: Option<&str>, classes: &[&str]| Check {
        id: id.into(),
        cmd: cmd.into(),
        folder: folder.map(Into::into),
        classes: classes.iter().map(|c| c.to_string()).collect(),
        ..Default::default()
    };
    let mut gate = GateRule::gate("npm test", &["impl-a", "impl-b"]);
    gate.checks
        .push(check("lint", "npm run lint", Some("home"), &[]));
    gate.checks
        .push(check("api", "cargo test", Some("api"), &["implement"]));
    gate.folders.insert("impl-b".into(), "api".into());
    let task = |role: &str, class: Option<&str>| Task {
        role: Some(role.into()),
        class: class.map(Into::into),
        ..Default::default()
    };
    let ids = |t: &Task| -> Vec<String> {
        gate.steps_for(t, None)
            .into_iter()
            .map(|s| s.check)
            .collect()
    };
    assert_eq!(ids(&task("impl-a", None)), ["gate", "lint"]);
    assert_eq!(ids(&task("impl-b", Some("implement"))), ["gate", "api"]);
    assert_eq!(ids(&task("impl-b", Some("test"))), ["gate"]);

    // Queued: a run of several keeps its steps, the first's command its
    // own; the gate alone is one command, as it always was; one check
    // besides the gate keeps its step, so its run knows which it is.
    let mut b = Board::new("/p");
    b.create(
        TaskDraft {
            class: Some("implement".into()),
            ..draft("Parser", "impl-b")
        },
        &lead(),
        &crew(),
        1,
    )
    .unwrap();
    let w = worker("s-impl-b", "impl-b");
    b.claim(1, &w, &crew(), 2).unwrap();
    let rule = ReviewRule {
        gate: Some(gate.clone()),
        ..unstaged(true)
    };
    let c = b
        .finish_with(1, report(&[]), Outcome::Done, &rule, &w, 3)
        .unwrap();
    let g = c.task.gate.clone().unwrap();
    let steps: Vec<(&str, &str)> = g.parts();
    assert_eq!(steps, [("gate", "npm test"), ("api", "cargo test")]);
    assert_eq!(
        (g.cmd.as_str(), g.named().as_str()),
        ("npm test", "the checks (`npm test`, then `cargo test`)")
    );
    let alone = GateRun::queued(None, vec![GateStep::new("gate", "npm test")], false, 4);
    assert!(alone.steps.is_empty() && alone.cmd == "npm test");
    assert_eq!(alone.named(), "the gate (`npm test`)");
    let lint = GateRun::queued(None, vec![GateStep::new("lint", "npm run lint")], false, 4);
    assert_eq!(lint.parts(), [("lint", "npm run lint")]);
    assert_eq!(lint.named(), "the check (`npm run lint`)");

    // None that apply: no run, as for a role the gate skips.
    let only_api = GateRule {
        checks: vec![check("api", "cargo test", Some("api"), &[])],
        ..gate.clone()
    };
    let rule = ReviewRule {
        gate: Some(only_api),
        ..unstaged(false)
    };
    b.create(draft("Lexer", "impl-a"), &lead(), &crew(), 5)
        .unwrap();
    let a = worker("s-impl-a", "impl-a");
    b.claim(2, &a, &crew(), 6).unwrap();
    let c = b
        .finish_with(2, report(&[]), Outcome::Done, &rule, &a, 7)
        .unwrap();
    assert_eq!(c.task.status, TaskStatus::Done);
    assert!(c.task.gate.is_none() && !c.kinds.contains(&ChangeKind::GateQueued));
}

#[test]
fn a_check_for_some_files_runs_when_they_changed_or_nobody_can_tell() {
    use crate::orchestration::templates::Check;
    let mut gate = GateRule::gate("npm test", &["impl-a"]);
    gate.checks = vec![
        Check {
            id: "rust".into(),
            cmd: "cargo test".into(),
            paths: vec!["src-tauri/**".into(), "Cargo.toml".into()],
            ..Default::default()
        },
        Check {
            id: "ui".into(),
            cmd: "npm test".into(),
            paths: vec!["src/**".into()],
            ..Default::default()
        },
    ];
    let task = Task {
        role: Some("impl-a".into()),
        ..Default::default()
    };
    let changed = |names: &[&str], from: &[&str], files: u32, prefix: Option<&str>| Changed {
        files,
        names: names.iter().map(|n| n.to_string()).collect(),
        from: from.iter().map(|n| n.to_string()).collect(),
        prefix: prefix.map(Into::into),
        ..Default::default()
    };
    let ids = |c: Option<&Changed>| -> Vec<String> {
        gate.steps_for(&task, c)
            .into_iter()
            .map(|s| s.check)
            .collect()
    };
    // What it changed decides; a rename by either of its paths.
    assert_eq!(
        ids(Some(&changed(&["src-tauri/src/lib.rs"], &[], 1, None))),
        ["rust"]
    );
    assert_eq!(
        ids(Some(&changed(
            &["src/app/a.ts", "Cargo.toml"],
            &[],
            2,
            None
        ))),
        ["rust", "ui"]
    );
    assert_eq!(
        ids(Some(&changed(&["lib/a.rs"], &["src-tauri/a.rs"], 1, None))),
        ["rust"]
    );
    assert!(ids(Some(&changed(&["README.md"], &[], 1, None))).is_empty());
    // From its role's folder below the repository's top, or from the top.
    let sub = changed(&["app/src/main.ts"], &[], 1, Some("app"));
    assert_eq!(ids(Some(&sub)), ["ui"]);
    // When it cannot tell: no read, more files than names, a name cut.
    assert_eq!(ids(None), ["rust", "ui"]);
    assert_eq!(
        ids(Some(&changed(&["README.md"], &[], 70, None))),
        ["rust", "ui"]
    );
    let long = format!("docs/{}", "x".repeat(400));
    let cut = changed(&[&Changed::name(&long)], &[], 1, None);
    assert_eq!(ids(Some(&cut)), ["rust", "ui"]);
}

#[test]
fn mother_claudes_gate_runs_between_task_done_and_done() {
    let rule = gated(unstaged(false), &["impl-a"]);
    let mut b = Board::new("/p");
    for t in ["Parser", "Lexer"] {
        b.create(draft(t, "impl-a"), &lead(), &crew(), 1).unwrap();
    }
    b.create(draft("Guide", "docs"), &lead(), &crew(), 1)
        .unwrap();
    let a = worker("s-impl-a", "impl-a");
    b.claim(1, &a, &crew(), 2).unwrap();
    // What a role says of the gate, and of what it ran, is its claim.
    let said = TaskReport {
        gate_passed: Some(true),
        evidence: vec![Evidence {
            cmd: "cargo test".into(),
            exit: Some(0),
            tail: "ok".into(),
            verified: true,
            on: String::new(),
            extra: BTreeMap::new(),
        }],
        ..report(&[])
    };
    let c = b.finish_with(1, said, Outcome::Done, &rule, &a, 3).unwrap();
    assert_eq!(c.kinds, vec![ChangeKind::Review, ChangeKind::GateQueued]);
    let t = &c.task;
    assert_eq!(t.status, TaskStatus::Review);
    assert!(t.gate_pending() && t.review.is_none());
    let g = t.gate.clone().unwrap();
    assert_eq!(
        (g.run, g.state, g.cmd.as_str(), g.queued_at, g.then_done),
        (1, GateState::Queued, "npm test", 3, true)
    );
    let r = t.result.as_ref().unwrap();
    assert_eq!(r.gate_passed, None, "Mother Claude's run decides");
    assert!(!r.evidence[0].verified);
    assert!(logged(t, "gate", "run 1 waits for its turn"));
    let json = serde_json::to_value(t).unwrap();
    assert_eq!(json["gate"]["state"], "queued", "{json}");
    assert_eq!(json["gate"]["thenDone"], true, "{json}");
    assert!(json["gate"].get("failedBefore").is_none(), "{json}");
    assert!(json["gate"].get("startedAt").is_none(), "{json}");
    // Its role takes nothing while the gate reads its worktree; the
    // others go on.
    assert_eq!((b.gating("impl-a"), b.gating("impl-b")), (Some(1), None));
    assert!(b.next_for(&crew()[1]).is_none());
    let e = b.claim(2, &a, &crew(), 4).unwrap_err();
    assert_eq!(e.code(), "conflict");
    assert!(
        e.to_string()
            .contains("Task 1's gate runs in your worktree: you take no task until it ends"),
        "{e}"
    );
    b.claim(3, &worker("s-docs", "docs"), &crew(), 4).unwrap();
    // Nobody reviews it meanwhile, and the lead does not accept it.
    let e = b
        .update_with(1, status(TaskStatus::Done), &lead(), &crew(), &rule, 4)
        .unwrap_err();
    assert_eq!(e.code(), "conflict");
    assert!(
        e.to_string().contains(
            "Task 1's gate waits for its turn: Mother Claude runs `npm test` in its role's \
             worktree"
        ),
        "{e}"
    );
    let e = b
        .review(1, verdict("approve"), &lead(), &rule, 4)
        .unwrap_err();
    assert!(e.to_string().contains("You can send it back"), "{e}");
    let user = Actor::User("desktop".into());
    let e = b
        .review(1, verdict("approve"), &user, &rule, 4)
        .unwrap_err();
    assert!(e.to_string().contains("You can cancel the gate"), "{e}");
    // It starts at the worktree's commit, once.
    assert_eq!(b.gates_queued(), vec![(1, 1, 3)]);
    let oid = "0123456789abcdef0123456789abcdef01234567";
    assert!(b.gate_started(1, 2, Some(oid.into()), 5).is_none());
    let c = b.gate_started(1, 1, Some(oid.into()), 5).unwrap();
    assert!(c.kinds.is_empty());
    let g = c.task.gate.as_ref().unwrap();
    assert_eq!(
        (g.state, g.started_at, g.commit.as_deref()),
        (GateState::Running, Some(5), Some(oid))
    );
    assert!(logged(&c.task, "gate", "run 1 started"));
    assert!(b.gates_queued().is_empty());
    assert_eq!(b.gates_running(), vec![(1, 1)]);
    assert!(b.gate_started(1, 1, None, 6).is_none(), "once");
    let e = b
        .update_with(1, status(TaskStatus::Done), &lead(), &crew(), &rule, 6)
        .unwrap_err();
    assert!(e.to_string().contains("Task 1's gate runs:"), "{e}");
    // It passes: done, with its run as verified evidence.
    let end = gate_end(GateState::Passed, Some(0), "42 passed");
    let c = b.gate_ended(1, 1, end, &rule, 9).unwrap();
    assert_eq!(c.kinds, vec![ChangeKind::GatePassed, ChangeKind::Done]);
    assert!(matches!(c.actor, Actor::System));
    let t = b.get(1).unwrap();
    assert_eq!((t.status, t.ended_at), (TaskStatus::Done, Some(9)));
    let r = t.result.as_ref().unwrap();
    assert_eq!(r.gate_passed, Some(true));
    let e = r.evidence.last().unwrap();
    assert_eq!(
        (e.cmd.as_str(), e.exit, e.tail.as_str(), e.verified),
        ("npm test", Some(0), "42 passed", true)
    );
    assert!(logged(t, "gate", "run 1 passed"));
    assert!(logged(t, "status", "review → done"));
    let json = serde_json::to_value(r).unwrap();
    assert_eq!(json["evidence"][1]["verified"], true, "{json}");
    assert!(json["evidence"][0].get("verified").is_none(), "{json}");
    assert!(
        b.gate_ended(1, 1, gate_end(GateState::Failed, Some(1), ""), &rule, 10)
            .is_none(),
        "it ended"
    );
    // Its role takes its next task; a failed one gets no gate.
    assert_eq!(b.gating("impl-a"), None);
    assert_eq!(b.next_for(&crew()[1]).map(|t| t.id), Some(2));
    b.claim(2, &a, &crew(), 11).unwrap();
    let c = b
        .finish_with(2, report(&[]), Outcome::Failed, &rule, &a, 12)
        .unwrap();
    assert_eq!(c.kinds, vec![ChangeKind::Failed]);
    assert!(c.task.gate.is_none());
    // A state a newer version writes reads as one that could not run.
    let g: GateRun = serde_json::from_value(serde_json::json!({
        "run": 2, "state": "paused", "cmd": "npm test", "queuedAt": 1, "lane": 3
    }))
    .unwrap();
    assert_eq!(
        (g.state, g.extra["lane"].clone()),
        (GateState::Error, 3.into())
    );
}

#[test]
fn a_run_is_its_steps_and_one_command_reads_as_it_always_did() {
    // One command: no steps, written as before.
    let one = GateRun {
        run: 1,
        cmd: "npm test".into(),
        queued_at: 3,
        ..Default::default()
    };
    assert_eq!(one.parts(), vec![("gate", "npm test")]);
    assert_eq!(one.commands_words(), "`npm test`");
    assert_eq!(one.shown_cmd(), "npm test");
    let json = serde_json::to_value(&one).unwrap();
    assert_eq!(
        json,
        serde_json::json!({"run": 1, "state": "queued", "cmd": "npm test", "queuedAt": 3})
    );
    let back: GateRun = serde_json::from_value(json).unwrap();
    assert_eq!(back, one);
    assert_eq!(
        commands_sha256(&["npm test"]),
        crate::claude::secrets::sha256_hex(b"npm test"),
        "the hash a running team keeps"
    );
    assert_eq!(
        commands_sha256(&["npm run lint", "npm test"]),
        crate::claude::secrets::sha256_hex(br#"["npm run lint","npm test"]"#)
    );

    // Several: each in turn, the run stopping at the first that fails.
    let rule = gated(unstaged(false), &["impl-a"]);
    let mut b = Board::new("/p");
    b.create(draft("Parser", "impl-a"), &lead(), &crew(), 1)
        .unwrap();
    let a = worker("s-impl-a", "impl-a");
    b.claim(1, &a, &crew(), 2).unwrap();
    b.finish_with(1, report(&[]), Outcome::Done, &rule, &a, 3)
        .unwrap();
    let steps = vec![
        GateStep::new("lint", "npm run lint"),
        GateStep::new("test", "npm test"),
        GateStep::new("build", "npm run build"),
    ];
    // As a run of several is queued: its own command is the first's.
    let stepped = |b: &mut Board, steps: &[GateStep]| {
        let g = b.get_mut(1).unwrap().gate.as_mut().unwrap();
        g.cmd = steps[0].cmd.clone();
        g.steps = steps.to_vec();
    };
    stepped(&mut b, &steps);
    let g = b.get(1).unwrap().gate.clone().unwrap();
    assert_eq!(
        g.parts(),
        vec![
            ("lint", "npm run lint"),
            ("test", "npm test"),
            ("build", "npm run build")
        ]
    );
    assert_eq!(
        g.commands_words(),
        "`npm run lint`, then `npm test`, then `npm run build`"
    );
    let json = serde_json::to_value(&g).unwrap();
    assert_eq!(
        json["steps"][1],
        serde_json::json!({"check": "test", "cmd": "npm test", "state": "queued"})
    );
    b.gate_started(1, 1, None, 4).unwrap();
    let step = |check: &str, cmd: &str, state, exit, tail: &str| GateStep {
        state,
        exit,
        tail: tail.into(),
        ..GateStep::new(check, cmd)
    };
    let end = GateEnd {
        state: GateState::Failed,
        exit: Some(1),
        tail: "1 failed".into(),
        steps: vec![
            step("lint", "npm run lint", GateState::Passed, Some(0), "clean"),
            step("test", "npm test", GateState::Failed, Some(1), "1 failed"),
        ],
        ..Default::default()
    };
    let c = b.gate_ended(1, 1, end, &rule, 5).unwrap();
    assert!(c.kinds.contains(&ChangeKind::GateFailed), "{:?}", c.kinds);
    let g = c.task.gate.as_ref().unwrap();
    let states: Vec<(&str, GateState, Option<&str>)> = g
        .steps
        .iter()
        .map(|s| (s.check.as_str(), s.state, s.note.as_deref()))
        .collect();
    assert_eq!(
        states,
        vec![
            ("lint", GateState::Passed, None),
            ("test", GateState::Failed, None),
            ("build", GateState::Cancelled, Some("not run")),
        ]
    );
    assert_eq!((g.state, g.exit), (GateState::Failed, Some(1)));
    assert_eq!(g.failing().map(|s| s.check.as_str()), Some("test"));
    assert_eq!(g.shown_cmd(), "npm test");
    assert_eq!(g.cmd, "npm run lint", "an older build reads the first");
    assert_eq!(c.task.status, TaskStatus::Todo, "back to its role");

    // A run that passes: each command it ran is verified evidence.
    b.claim(1, &a, &crew(), 6).unwrap();
    let said = TaskReport {
        evidence: (0..5)
            .map(|i| Evidence {
                cmd: format!("check {i}"),
                exit: Some(0),
                tail: String::new(),
                verified: false,
                on: String::new(),
                extra: BTreeMap::new(),
            })
            .collect(),
        ..report(&[])
    };
    b.finish_with(1, said, Outcome::Done, &rule, &a, 7).unwrap();
    stepped(&mut b, &steps);
    b.gate_started(1, 2, None, 8).unwrap();
    let end = GateEnd {
        state: GateState::Passed,
        exit: Some(0),
        tail: "built".into(),
        steps: vec![
            step("lint", "npm run lint", GateState::Passed, Some(0), "clean"),
            step("test", "npm test", GateState::Passed, Some(0), "9 passed"),
            step(
                "build",
                "npm run build",
                GateState::Passed,
                Some(0),
                "built",
            ),
        ],
        ..Default::default()
    };
    b.gate_ended(1, 2, end, &rule, 9).unwrap();
    let r = b.get(1).unwrap().result.clone().unwrap();
    let verified: Vec<&str> = r
        .evidence
        .iter()
        .filter(|e| e.verified)
        .map(|e| e.cmd.as_str())
        .collect();
    assert_eq!(verified, vec!["npm run lint", "npm test", "npm run build"]);
    assert_eq!(r.evidence.len(), 5, "the role's own make room for them");
}

#[test]
fn the_review_opens_once_the_gate_passed_and_a_failure_goes_back_with_the_output() {
    let rule = gated(
        staged(&[("check", "checker"), ("final", "lead")]),
        &["impl-a"],
    );
    let mut b = finished(&rule, "impl-a");
    let t = b.get(1).unwrap();
    assert!(t.gate_pending());
    assert_eq!(t.stage().unwrap().stage, "check");
    assert!(!t.gate.as_ref().unwrap().then_done, "its review comes next");
    // Nobody reviews it while the gate is due.
    assert!(b.open_review(1, &rule, 4).is_empty());
    // The gate fails: back to its role, with the output.
    b.gate_started(1, 1, None, 4).unwrap();
    let end = gate_end(GateState::Failed, Some(3), "missing ok.txt");
    let c = b.gate_ended(1, 1, end, &rule, 5).unwrap();
    assert_eq!(c.kinds, vec![ChangeKind::GateFailed, ChangeKind::Reopened]);
    assert_eq!(
        (c.before, c.held_by.as_deref()),
        (TaskStatus::Review, Some("s-impl-a"))
    );
    let t = b.get(1).unwrap();
    assert_eq!(
        (t.status, t.claimed_by.as_deref()),
        (TaskStatus::Todo, None)
    );
    assert_eq!(t.result.as_ref().unwrap().gate_passed, Some(false));
    assert!(!t.wants_fresh(), "round 1 of 3");
    let g = t.gate_sent_back().unwrap();
    assert_eq!(
        (g.state, g.exit, g.tail.as_str(), g.ended_at),
        (GateState::Failed, Some(3), "missing ok.txt", Some(5))
    );
    assert!(logged(t, "gate", "run 1 failed with exit code 3"));
    assert!(logged(t, "status", "review → todo"));
    // Its role fixes it; the second run passes and opens the review.
    let a = worker("s-impl-a", "impl-a");
    b.claim(1, &a, &crew(), 6).unwrap();
    let c = b
        .finish_with(1, report(&[]), Outcome::Done, &rule, &a, 7)
        .unwrap();
    assert_eq!(c.kinds, vec![ChangeKind::Review, ChangeKind::GateQueued]);
    let g = c.task.gate.as_ref().unwrap();
    assert_eq!((g.run, g.failed_before, g.state), (2, 1, GateState::Queued));
    assert_eq!(c.task.stage().unwrap().round, 2);
    assert!(c.task.gate_sent_back().is_none());
    b.gate_started(1, 2, None, 8).unwrap();
    let end = gate_end(GateState::Passed, Some(0), "all good");
    let c = b.gate_ended(1, 2, end, &rule, 9).unwrap();
    assert_eq!(c.kinds, vec![ChangeKind::GatePassed, ChangeKind::Review]);
    let opened = b.open_review(1, &rule, 9);
    let review = &opened[0].task;
    assert_eq!(review.role.as_deref(), Some("checker"));
    assert!(
        review
            .goal
            .contains("Mother Claude ran the gate on it (`npm test`): it passed."),
        "{}",
        review.goal
    );
    let t = b.get(1).unwrap();
    assert!(t.result.as_ref().unwrap().evidence.last().unwrap().verified);
    // A pass ends the count of failures in a row.
    let checker = worker("s-checker", "checker");
    b.claim(review.id, &checker, &crew(), 10).unwrap();
    b.review(
        review.id,
        changes("important", "Drops the last line"),
        &checker,
        &rule,
        11,
    )
    .unwrap();
    b.claim(1, &a, &crew(), 12).unwrap();
    let c = b
        .finish_with(1, report(&[]), Outcome::Done, &rule, &a, 13)
        .unwrap();
    let g = c.task.gate.as_ref().unwrap();
    assert_eq!((g.run, g.failed_before), (3, 0));
}

#[test]
fn a_gate_that_keeps_failing_counts_the_rounds_of_its_review() {
    let rule = ReviewRule {
        max_rounds: 1,
        ..gated(staged(&[("check", "checker")]), &["impl-a"])
    };
    let mut b = finished(&rule, "impl-a");
    let fail = |b: &mut Board, run: u32, at: i64| {
        b.gate_started(1, run, None, at).unwrap();
        let end = gate_end(GateState::Failed, Some(1), "1 failed");
        b.gate_ended(1, run, end, &rule, at + 1).unwrap()
    };
    let finish = |b: &mut Board, session: &str, at: i64| {
        b.assign(1, session, &crew()[1], at).unwrap();
        b.took_fresh(1, session, Some(2), at).unwrap();
        let w = worker(session, "impl-a");
        b.finish_with(1, report(&[]), Outcome::Done, &rule, &w, at + 1)
            .unwrap();
    };
    // Round 1 is its role's last: a new session takes it.
    let c = fail(&mut b, 1, 10);
    assert_eq!(
        c.kinds,
        vec![
            ChangeKind::GateFailed,
            ChangeKind::Reopened,
            ChangeKind::Fresh
        ]
    );
    assert!(c.task.wants_fresh());
    assert!(logged(
        &c.task,
        "fresh",
        "sent back in round 1: a new session of its role takes it, on a stronger model"
    ));
    finish(&mut b, "s-new-1", 12);
    // Round 2: a new session again.
    let c = fail(&mut b, 2, 20);
    assert!(c.is(ChangeKind::Fresh));
    finish(&mut b, "s-new-2", 22);
    // Round 3, after two new sessions: the lead rules.
    let c = fail(&mut b, 3, 30);
    assert_eq!(
        c.kinds,
        vec![
            ChangeKind::GateFailed,
            ChangeKind::Review,
            ChangeKind::RulingDue
        ]
    );
    let t = b.get(1).unwrap();
    assert_eq!(t.status, TaskStatus::Review);
    let st = t.stage().unwrap();
    assert_eq!(
        (st.reviewer, st.needs_ruling, st.round),
        (Reviewer::Lead, true, 3)
    );
    assert_eq!(t.gate.as_ref().unwrap().failed_before, 2);
    assert!(b.open_review(1, &rule, 32).is_empty(), "no reviewer now");
    // The lead's ruling sends it back: its packet then says the
    // ruling's findings, not the gate's output.
    assert!(b.get(1).unwrap().gate_sent_back().is_some());
    let ruled = VerdictDraft {
        ruling: Some(ruling("Split the parser first")),
        ..changes("important", "Too big to fix in place")
    };
    let out = b.review(1, ruled, &lead(), &rule, 33).unwrap();
    let c = out.last().unwrap();
    assert!(c.is(ChangeKind::Reopened) && c.is(ChangeKind::Ruled));
    assert!(b.get(1).unwrap().gate_sent_back().is_none());
}

#[test]
fn without_stages_the_gate_fails_its_rounds_then_stays_for_the_lead() {
    let rule = gated(unstaged(true), &["impl-a"]);
    assert_eq!(rule.rounds(), 3);
    let mut b = finished(&rule, "impl-a");
    let a = worker("s-impl-a", "impl-a");
    let user = Actor::User("desktop".into());
    let run = |b: &mut Board, run: u32, end: GateEnd, at: i64| {
        b.gate_started(1, run, None, at).unwrap();
        b.gate_ended(1, run, end, &rule, at + 1).unwrap()
    };
    let again = |b: &mut Board, at: i64| {
        b.claim(1, &a, &crew(), at).unwrap();
        b.finish_with(1, report(&[]), Outcome::Done, &rule, &a, at)
            .unwrap()
    };
    // A failure goes back to its role, outside any round.
    let c = run(&mut b, 1, gate_end(GateState::Failed, Some(1), "x"), 10);
    assert_eq!(c.kinds, vec![ChangeKind::GateFailed, ChangeKind::Reopened]);
    assert!(!c.task.wants_fresh() && c.task.review.is_none());
    let c = again(&mut b, 12);
    assert_eq!(c.task.gate.as_ref().unwrap().failed_before, 1);
    // A run cancelled neither ends the count nor adds to it.
    let c = run(&mut b, 2, noted(GateState::Cancelled, "by desktop"), 20);
    assert_eq!(c.kinds, vec![ChangeKind::GateSkipped, ChangeKind::Review]);
    let c = b.gate_again(1, the_gate(), &user, 22).unwrap();
    assert_eq!(c.task.gate.as_ref().unwrap().failed_before, 1);
    // Out of time is a failure.
    let c = run(&mut b, 3, noted(GateState::TimedOut, "within 30 min"), 30);
    assert!(c.is(ChangeKind::Reopened));
    let g = c.task.gate_sent_back().unwrap();
    assert_eq!(g.line(), "did not finish within 30 min");
    let c = again(&mut b, 32);
    let g = c.task.gate.as_ref().unwrap();
    assert_eq!((g.run, g.failed_before), (4, 2));
    let json = serde_json::to_value(g).unwrap();
    assert_eq!(json["failedBefore"], 2, "{json}");
    // The third failure in a row stays in review for the lead.
    let c = run(&mut b, 4, gate_end(GateState::Failed, Some(2), "y"), 40);
    assert_eq!(c.kinds, vec![ChangeKind::GateFailed, ChangeKind::Review]);
    let t = b.get(1).unwrap();
    assert_eq!(
        (t.status, t.claimed_by.as_deref()),
        (TaskStatus::Review, Some("s-impl-a"))
    );
    assert!(!t.gate_pending());
    assert!(logged(
        t,
        "gate",
        "failed 3 times in a row: it stays in review for the lead"
    ));
    // The lead sends it back with what to change; its packet keeps the
    // gate's output.
    let back = TaskPatch {
        status: Some(TaskStatus::Todo),
        note: Some("Mock the clock".into()),
        escalate: true,
        ..Default::default()
    };
    b.update_with(1, back, &lead(), &crew(), &rule, 42).unwrap();
    assert!(b.get(1).unwrap().gate_sent_back().is_some());
    let c = again(&mut b, 44);
    assert_eq!(c.task.gate.as_ref().unwrap().failed_before, 3);
    let c = run(&mut b, 5, gate_end(GateState::Passed, Some(0), "ok"), 50);
    assert_eq!(c.kinds, vec![ChangeKind::GatePassed, ChangeKind::Review]);
    assert!(!c.task.gate.as_ref().unwrap().then_done, "the lead reviews");
    let c = b.gate_again(1, the_gate(), &user, 52).unwrap();
    assert_eq!(c.task.gate.as_ref().unwrap().failed_before, 0);
}

#[test]
fn a_gate_that_did_not_run_lets_the_review_go_on_and_runs_again_on_request() {
    let rule = gated(staged(&[("check", "checker")]), &["impl-a"]);
    let mut b = finished(&rule, "impl-a");
    let user = Actor::User("desktop".into());
    let c = b
        .gate_ended(1, 1, noted(GateState::Cancelled, "by desktop"), &rule, 5)
        .unwrap();
    assert_eq!(c.kinds, vec![ChangeKind::GateSkipped, ChangeKind::Review]);
    let t = b.get(1).unwrap();
    assert_eq!(t.status, TaskStatus::Review);
    assert_eq!(t.result.as_ref().unwrap().gate_passed, None);
    assert!(logged(t, "gate", "run 1 was cancelled by desktop"));
    assert!(t.gate_sent_back().is_none());
    let opened = b.open_review(1, &rule, 6);
    assert!(
        opened[0]
            .task
            .goal
            .contains("Mother Claude's run of the gate (`npm test`) was cancelled by desktop."),
        "{}",
        opened[0].task.goal
    );
    // It runs again on request, once at a time, and its pass leads
    // where the first one's would have.
    let c = b.gate_again(1, the_gate(), &user, 7).unwrap();
    assert_eq!(c.kinds, vec![ChangeKind::GateQueued]);
    let g = c.task.gate.as_ref().unwrap();
    assert_eq!(
        (g.run, g.state, g.then_done, g.queued_at),
        (2, GateState::Queued, false, 7)
    );
    assert!(logged(&c.task, "gate", "run 2 waits for its turn"));
    let e = b.gate_again(1, the_gate(), &user, 8).unwrap_err();
    assert_eq!(e.code(), "conflict");
    assert!(
        e.to_string().contains("Task 1's gate waits for its turn"),
        "{e}"
    );
    // It could not run: why, in its line; a state no job ends with
    // reads as that too.
    let why = "the impl-a role's worktree is not there";
    b.gate_ended(1, 2, noted(GateState::Error, why), &rule, 9)
        .unwrap();
    let g = b.get(1).unwrap().gate.clone().unwrap();
    assert_eq!(g.line(), format!("could not run: {why}"));
    b.gate_again(1, the_gate(), &user, 10).unwrap();
    let c = b
        .gate_ended(1, 3, gate_end(GateState::Running, None, ""), &rule, 11)
        .unwrap();
    assert_eq!(c.task.gate.as_ref().unwrap().state, GateState::Error);
    // Only while in review.
    b.update_with(1, status(TaskStatus::Cancelled), &user, &crew(), &rule, 12)
        .unwrap();
    let e = b.gate_again(1, the_gate(), &user, 13).unwrap_err();
    assert!(
        e.to_string()
            .contains("Task 1 is cancelled: its gate runs again only while it is in review"),
        "{e}"
    );
}

#[test]
fn a_gate_cut_off_runs_again_and_one_nothing_waits_for_is_cancelled() {
    let rule = gated(staged(&[("check", "checker")]), &["impl-a", "impl-b"]);
    let mut b = finished(&rule, "impl-a");
    b.create(draft("Lexer", "impl-b"), &lead(), &crew(), 4)
        .unwrap();
    let bee = worker("s-impl-b", "impl-b");
    b.claim(2, &bee, &crew(), 4).unwrap();
    b.finish_with(2, report(&[]), Outcome::Done, &rule, &bee, 5)
        .unwrap();
    // The longest waiting first.
    assert_eq!(b.gates_queued(), vec![(1, 1, 3), (2, 1, 5)]);
    // Mother Claude stopped while run 1 ran: it waits again.
    b.gate_started(1, 1, Some("abc".into()), 6).unwrap();
    assert_eq!(b.get(1).unwrap().gate.as_ref().unwrap().commit, None);
    assert!(b.gate_cut(1, 2, "Mother Claude stopped", 7).is_none());
    let c = b.gate_cut(1, 1, "Mother Claude stopped", 7).unwrap();
    assert!(c.kinds.is_empty());
    let g = c.task.gate.as_ref().unwrap();
    assert_eq!((g.state, g.started_at), (GateState::Queued, None));
    assert!(logged(
        &c.task,
        "gate",
        "run 1 was cut (Mother Claude stopped): it runs again"
    ));
    assert!(b.gate_cut(1, 1, "again", 8).is_none(), "only one that runs");
    assert_eq!(b.gates_queued(), vec![(1, 1, 3), (2, 1, 5)]);
    // Task 2 is sent back while its gate waits: nothing waits for the
    // gate any more.
    let back = TaskPatch {
        status: Some(TaskStatus::Todo),
        note: Some("Wrong file".into()),
        ..Default::default()
    };
    b.update_with(2, back, &lead(), &crew(), &rule, 9).unwrap();
    let out = b.settle(9);
    assert!(out.iter().any(|c| c.task.id == 2 && c.kinds.is_empty()));
    let t = b.get(2).unwrap();
    let g = t.gate.as_ref().unwrap();
    assert_eq!((g.state, g.ended_at), (GateState::Cancelled, Some(9)));
    assert_eq!(g.line(), "was cancelled as its task is todo now");
    assert!(logged(
        t,
        "gate",
        "run 1 was cancelled as its task is todo now"
    ));
    assert_eq!(b.gating("impl-b"), None);
    assert_eq!(b.gates_queued(), vec![(1, 1, 3)]);
    assert!(b.settle(10).iter().all(|c| c.task.id != 2), "once");
    // The end of a run nothing waits for changes nothing.
    let end = gate_end(GateState::Passed, Some(0), "");
    assert!(b.gate_ended(2, 1, end, &rule, 10).is_none());
}
