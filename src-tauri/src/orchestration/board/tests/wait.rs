//! What a task waits for: its goal's plan, the tasks it depends on, a
//! proposal's acceptance, an answer.

use super::*;

#[test]
fn a_goals_plan_keeps_its_tasks_waiting_until_it_is_approved() {
    let mut b = Board::new("/p");
    let rule = GoalRule::default();
    let w = worker("w1", "frontend");
    b.create_goal(set("Login"), &lead(), &rule, 1).unwrap();
    let ready = GoalDraft {
        status: Some(GoalStatus::Active),
        ..set("Docs")
    };
    b.create_goal(ready, &user(), &rule, 1).unwrap();
    let in_goal = |title: &str, goal: u64| TaskDraft {
        goal_id: Some(goal),
        ..draft(title, "frontend")
    };
    // A task of a goal still planning waits, its blocked text saying so.
    let a = b.create(in_goal("Form", 1), &lead(), &roles(), 2).unwrap();
    let text = "Waits for the plan of goal 1 to be approved.";
    assert_eq!(
        a.task.wait.as_ref().map(|w| (w.kind.clone(), w.on.clone())),
        Some((WaitKind::Goal, vec![1]))
    );
    assert_eq!(a.task.blocked.as_deref(), Some(text));
    assert_eq!(a.task.history.last().unwrap().action, "waits");
    // One of an active goal, or of none, does not.
    let d = b.create(in_goal("Guide", 2), &lead(), &roles(), 2).unwrap();
    assert!(!d.task.waits());
    assert_eq!(
        b.next_for(&role_ref("frontend")).map(|t| t.id),
        Some(d.task.id)
    );
    b.update(
        d.task.id,
        TaskPatch {
            status: Some(TaskStatus::Cancelled),
            ..Default::default()
        },
        &lead(),
        &roles(),
        2,
    )
    .unwrap();
    assert_eq!(
        b.next_for(&role_ref("frontend")),
        None,
        "the waiting one is never next"
    );
    assert_eq!(b.claim(1, &w, &roles(), 3).unwrap_err().code(), "conflict");
    assert_eq!(
        b.assign(1, "w1", &role_ref("frontend"), 3)
            .unwrap_err()
            .code(),
        "conflict"
    );
    // The wait is Mother Claude's: unblocking it by hand is refused…
    let unblock = TaskPatch {
        blocked: Some(String::new()),
        ..Default::default()
    };
    for who in [lead(), user()] {
        let e = b.update(1, unblock.clone(), &who, &roles(), 3).unwrap_err();
        assert_eq!(e.code(), "conflict");
        assert!(
            e.to_string().contains("waits for the plan of goal 1"),
            "{e}"
        );
    }
    // …but a reason somebody gave comes and goes over it.
    let why = TaskPatch {
        blocked: Some("Ask the designer first.".into()),
        ..Default::default()
    };
    let t = b.update(1, why, &user(), &roles(), 3).unwrap().task;
    assert_eq!(t.blocked.as_deref(), Some("Ask the designer first."));
    assert!(t.wait.is_some());
    let t = b
        .update(1, unblock.clone(), &user(), &roles(), 3)
        .unwrap()
        .task;
    assert_eq!(t.blocked.as_deref(), Some(text), "still waiting");
    // The lead approves its own plan: the task may start, and the goal
    // keeps where its work starts.
    let approve = GoalRule {
        by_user: false,
        base: Some("abc123".into()),
        ..Default::default()
    };
    let c = b
        .update_goal(1, to(GoalStatus::Active), &lead(), &approve, 4)
        .unwrap();
    assert_eq!(c.goal.status, GoalStatus::Active);
    assert_eq!(c.goal.base.as_deref(), Some("abc123"));
    let settled = b.settle(4);
    assert_eq!(settled.len(), 1);
    assert_eq!(settled[0].kinds, vec![ChangeKind::Unblocked]);
    assert_eq!(settled[0].actor, Actor::System);
    assert!(!settled[0].task.waits());
    assert_eq!(settled[0].task.history.last().unwrap().action, "ready");
    assert!(b.settle(4).is_empty(), "settled once");
    assert_eq!(b.next_for(&role_ref("frontend")).map(|t| t.id), Some(1));
    // Put back to planning, it waits again.
    b.update_goal(1, to(GoalStatus::Planning), &user(), &rule, 5)
        .unwrap();
    let settled = b.settle(5);
    assert_eq!(settled[0].kinds, vec![ChangeKind::Blocked]);
    assert_eq!(settled[0].task.blocked.as_deref(), Some(text));
    // The user approves this team's plans: the lead's `active` asks,
    // once, and the goal stays planning.
    let asks = GoalRule {
        by_user: true,
        base: Some("def456".into()),
        ..Default::default()
    };
    let c = b
        .update_goal(1, to(GoalStatus::Active), &lead(), &asks, 6)
        .unwrap();
    assert_eq!(c.kinds, vec![GoalChangeKind::Asked]);
    assert_eq!(
        (c.goal.status, c.goal.asked_at),
        (GoalStatus::Planning, Some(6))
    );
    let again = b
        .update_goal(1, to(GoalStatus::Active), &lead(), &asks, 7)
        .unwrap();
    assert!(again.kinds.is_empty());
    assert_eq!(again.goal.asked_at, Some(6));
    assert!(b.settle(7).is_empty(), "nothing starts on an ask");
    // Sent back: the user's, with what to change.
    assert_eq!(
        b.send_back(1, "Smaller.", &lead(), 8).unwrap_err().code(),
        "denied"
    );
    assert_eq!(
        b.send_back(1, "  ", &user(), 8).unwrap_err().code(),
        "invalid_arguments"
    );
    let c = b.send_back(1, "Split the form.", &user(), 8).unwrap();
    assert_eq!(c.kinds, vec![GoalChangeKind::SentBack]);
    assert_eq!(c.goal.asked_at, None);
    let last = c.goal.history.last().unwrap();
    assert_eq!(
        (last.action.as_str(), last.detail.as_deref()),
        ("sent back", Some("Split the form."))
    );
    assert_eq!(
        b.send_back(1, "Again.", &user(), 8).unwrap_err().code(),
        "conflict"
    );
    // Asked again and approved by the user: the first base stays.
    b.update_goal(1, to(GoalStatus::Active), &lead(), &asks, 9)
        .unwrap();
    let c = b
        .update_goal(1, to(GoalStatus::Active), &user(), &asks, 10)
        .unwrap();
    assert_eq!((c.goal.status, c.goal.asked_at), (GoalStatus::Active, None));
    assert_eq!(c.goal.base.as_deref(), Some("abc123"));
    assert_eq!(b.settle(10)[0].kinds, vec![ChangeKind::Unblocked]);
    // The lead's new goal starts in planning however it asks, and an
    // ended one it opens again is planning too.
    let eager = GoalDraft {
        status: Some(GoalStatus::Active),
        ..set("Payments")
    };
    let c = b.create_goal(eager, &lead(), &asks, 11).unwrap();
    assert_eq!(c.goal.status, GoalStatus::Planning);
    let id = c.goal.id;
    b.update_goal(id, to(GoalStatus::Cancelled), &lead(), &asks, 11)
        .unwrap();
    let c = b
        .update_goal(id, to(GoalStatus::Active), &lead(), &asks, 12)
        .unwrap();
    assert_eq!(
        (c.goal.status, c.goal.asked_at),
        (GoalStatus::Planning, None)
    );
    // A task held while its goal went back to planning keeps going; let
    // go, it waits.
    b.claim(1, &w, &roles(), 13).unwrap();
    b.update_goal(1, to(GoalStatus::Planning), &user(), &rule, 13)
        .unwrap();
    assert!(b.settle(13).is_empty(), "held: no wait");
    let released = b.release("w1", "its session ended", 14);
    assert_eq!(released[0].task.blocked.as_deref(), Some(text));
    // A board an older version wrote, its text cleared: it waits again.
    b.tasks[0].blocked = None;
    let settled = b.settle(15);
    assert_eq!(settled[0].kinds, vec![ChangeKind::Blocked]);
    assert_eq!(settled[0].task.blocked.as_deref(), Some(text));
    // A wait a newer version set stays as it is.
    let read: Task = serde_json::from_value(serde_json::json!({
        "id": 9, "title": "x", "status": "todo", "goalId": 1,
        "blocked": "Waits for a vote.", "wait": { "kind": "vote", "on": [3], "why": 1 }
    }))
    .unwrap();
    assert_eq!(
        read.wait.as_ref().unwrap().kind,
        WaitKind::Other("vote".into())
    );
    b.tasks.push(read);
    assert!(b.settle(16).is_empty());
    let v = serde_json::to_value(b.get(9).unwrap()).unwrap();
    assert_eq!(
        v["wait"],
        serde_json::json!({ "kind": "vote", "on": [3], "why": 1 })
    );
    assert_eq!(v["blocked"], "Waits for a vote.");
    // The lead finishes a waiting task itself: no wait is left on it.
    let c = b
        .finish(
            1,
            TaskReport {
                summary: "Done by hand.".into(),
                ..Default::default()
            },
            Outcome::Done,
            true,
            &lead(),
            17,
        )
        .unwrap();
    assert_eq!(
        (
            c.task.status,
            c.task.wait.is_none(),
            c.task.blocked.is_none()
        ),
        (TaskStatus::Done, true, true)
    );
}

fn after(title: &str, role: &str, on: &[u64]) -> TaskDraft {
    TaskDraft {
        depends_on: on.to_vec(),
        ..draft(title, role)
    }
}

#[test]
fn a_task_starts_once_what_it_depends_on_is_done() {
    let mut b = Board::new("/p");
    let api = b
        .create(draft("API", "backend"), &lead(), &roles(), 1)
        .unwrap()
        .task
        .id;
    // A task waits for what it builds on, its blocked text saying so.
    let form = b
        .create(after("Form", "frontend", &[api]), &lead(), &roles(), 1)
        .unwrap()
        .task;
    assert_eq!(form.depends_on, vec![api]);
    let w = form.wait.clone().unwrap();
    assert_eq!((w.kind, w.on, w.ended), (WaitKind::Deps, vec![api], vec![]));
    assert_eq!(
        form.blocked.as_deref(),
        Some("Waits for task 1 to be done.")
    );
    assert_eq!(b.next_for(&role_ref("frontend")), None);
    assert_eq!(
        b.assign(form.id, "wf", &role_ref("frontend"), 2)
            .unwrap_err()
            .code(),
        "conflict"
    );
    // Finished by its worker, the API is not done yet: in review.
    b.assign(api, "wb", &role_ref("backend"), 2).unwrap();
    let done = TaskReport {
        summary: "In.".into(),
        ..Default::default()
    };
    b.finish(api, done, Outcome::Done, true, &worker("wb", "backend"), 3)
        .unwrap();
    assert!(b.settle(3).is_empty(), "in review is not done");
    // Accepted: the form may start, by itself.
    b.update(api, status(TaskStatus::Done), &lead(), &roles(), 4)
        .unwrap();
    let settled = b.settle(4);
    assert_eq!(settled.len(), 1);
    assert_eq!(settled[0].task.id, form.id);
    assert_eq!(settled[0].kinds, vec![ChangeKind::Unblocked]);
    assert_eq!(settled[0].actor, Actor::System);
    assert_eq!(settled[0].task.blocked, None);
    assert_eq!(settled[0].task.history.last().unwrap().action, "ready");
    assert_eq!(
        b.next_for(&role_ref("frontend")).map(|t| t.id),
        Some(form.id)
    );
    // One that depends on a task done already never waits.
    let docs = b
        .create(after("Docs", "frontend", &[api]), &lead(), &roles(), 5)
        .unwrap()
        .task;
    assert!(!docs.waits());

    // ── one it depends on ends without being done ──
    let schema = b
        .create(draft("Schema", "backend"), &lead(), &roles(), 6)
        .unwrap()
        .task
        .id;
    let table = b
        .create(
            after("Table", "frontend", &[schema, api]),
            &lead(),
            &roles(),
            6,
        )
        .unwrap()
        .task;
    assert_eq!(
        table.wait.as_ref().unwrap().on,
        vec![schema],
        "the API is done"
    );
    b.update(schema, status(TaskStatus::Failed), &user(), &roles(), 7)
        .unwrap();
    let settled = b.settle(7);
    assert_eq!(settled.len(), 1);
    assert_eq!(
        settled[0].kinds,
        vec![ChangeKind::Blocked, ChangeKind::Stuck]
    );
    let stuck = "Cannot start: task 4 ended without being done (reopen it, or change \
                 dependsOn).";
    assert_eq!(settled[0].task.blocked.as_deref(), Some(stuck));
    assert_eq!(settled[0].task.wait.as_ref().unwrap().ended, vec![schema]);
    assert!(b.settle(8).is_empty(), "said once");
    // Nobody clears that by hand…
    let unblock = TaskPatch {
        blocked: Some(String::new()),
        ..Default::default()
    };
    let e = b
        .update(table.id, unblock.clone(), &lead(), &roles(), 8)
        .unwrap_err();
    assert_eq!(e.code(), "conflict");
    assert_eq!(
        e.to_string(),
        "Task 5 cannot start: task 4 ended without being done. Reopen it, or change what it \
         depends on (dependsOn)."
    );
    // …the task it depends on opened again, it waits as before, and is
    // not said to be stuck.
    b.update(schema, status(TaskStatus::Todo), &lead(), &roles(), 9)
        .unwrap();
    let settled = b.settle(9);
    assert_eq!(settled[0].kinds, vec![ChangeKind::Blocked]);
    assert_eq!(
        settled[0].task.blocked.as_deref(),
        Some("Waits for task 4 to be done.")
    );
    let e = b
        .update(table.id, unblock.clone(), &user(), &roles(), 9)
        .unwrap_err();
    assert!(
        e.to_string()
            .starts_with("Task 5 waits for task 4 to be done, and starts once it is"),
        "{e}"
    );
    // Cancelled, it is stuck again — and the lead hears of it again.
    b.update(schema, status(TaskStatus::Cancelled), &lead(), &roles(), 10)
        .unwrap();
    assert_eq!(
        b.settle(10)[0].kinds,
        vec![ChangeKind::Blocked, ChangeKind::Stuck]
    );
    // What it depends on is the lead's or the user's to change: without
    // the cancelled one, it may start.
    let mine = TaskPatch {
        depends_on: Some(vec![]),
        ..Default::default()
    };
    assert_eq!(
        b.update(
            table.id,
            mine.clone(),
            &worker("wf", "frontend"),
            &roles(),
            11
        )
        .unwrap_err()
        .code(),
        "denied"
    );
    let c = b.update(table.id, mine, &lead(), &roles(), 11).unwrap();
    assert!(c.kinds.contains(&ChangeKind::Edited));
    assert!(
        c.task.depends_on.is_empty() && !c.task.waits(),
        "{:?}",
        c.task
    );
    let actions: Vec<&str> = c.task.history.iter().map(|h| h.action.as_str()).collect();
    assert!(actions.ends_with(&["depends", "ready"]), "{actions:?}");
    // A goal's plan comes first: approved, the task waits for its
    // dependencies, then starts.
    b.create_goal(set("Later"), &lead(), &GoalRule::default(), 12)
        .unwrap();
    let in_goal = TaskDraft {
        goal_id: Some(1),
        ..after("Polish", "frontend", &[schema])
    };
    let polish = b.create(in_goal, &lead(), &roles(), 12).unwrap().task;
    assert_eq!(polish.wait.as_ref().unwrap().kind, WaitKind::Goal);
    b.update_goal(1, to(GoalStatus::Active), &lead(), &GoalRule::default(), 13)
        .unwrap();
    let settled = b.settle(13);
    let w = settled[0].task.wait.as_ref().unwrap();
    assert_eq!(
        (w.kind.clone(), w.ended.clone()),
        (WaitKind::Deps, vec![schema])
    );
}

#[test]
fn what_a_task_depends_on_is_checked_and_kept() {
    let mut b = Board::new("/p");
    for t in ["A", "B", "C"] {
        b.create(draft(t, "frontend"), &lead(), &roles(), 1)
            .unwrap();
    }
    let refused = |b: &mut Board, id: u64, on: Vec<u64>| {
        let patch = TaskPatch {
            depends_on: Some(on),
            ..Default::default()
        };
        let e = b.update(id, patch, &lead(), &roles(), 2).unwrap_err();
        assert_eq!(e.code(), "invalid_arguments", "{e}");
        e.to_string()
    };
    assert_eq!(
        refused(&mut b, 1, vec![1]),
        "Task 1 cannot depend on itself."
    );
    assert!(refused(&mut b, 1, vec![9]).starts_with("No task 9 on this board"));
    assert_eq!(
        refused(&mut b, 1, (2..=18).collect()),
        "A task depends on at most 16 others."
    );
    // Each one once.
    let d = b
        .create(after("D", "frontend", &[1, 1, 2]), &lead(), &roles(), 3)
        .unwrap()
        .task;
    assert_eq!(d.depends_on, vec![1, 2]);
    assert_eq!(
        d.blocked.as_deref(),
        Some("Waits for tasks 1, 2 to be done.")
    );
    // A cycle never starts: refused, named.
    let on = |b: &mut Board, id: u64, deps: Vec<u64>| {
        let patch = TaskPatch {
            depends_on: Some(deps),
            ..Default::default()
        };
        b.update(id, patch, &user(), &roles(), 4).unwrap();
    };
    on(&mut b, 2, vec![3]);
    on(&mut b, 3, vec![1]);
    assert_eq!(
        refused(&mut b, 1, vec![2]),
        "That would be a cycle, which never starts: task 1 → task 2 → task 3 → task 1 (each \
         waits for the next)."
    );
    assert!(refused(&mut b, 1, vec![4]).contains("task 1 → task 4 → task 1"));
    assert!(b.get(1).unwrap().depends_on.is_empty(), "nothing changed");
    // A dependency is in the task's row and in its JSON.
    let row = serde_json::to_value(b.get(4).unwrap().row()).unwrap();
    assert_eq!(row["dependsOn"], serde_json::json!([1, 2]));
    let v = serde_json::to_value(b.get(4).unwrap()).unwrap();
    assert_eq!(v["dependsOn"], serde_json::json!([1, 2]));
    assert_eq!(
        v["wait"],
        serde_json::json!({ "kind": "deps", "on": [1, 2] }),
        "nothing ended"
    );

    // ── a board that lost its waits is repaired ──
    let mut old: Board = serde_json::from_value(serde_json::json!({
        "project": "/p", "nextId": 3,
        "tasks": [
            { "id": 1, "title": "API", "status": "in_progress", "role": "backend" },
            { "id": 2, "title": "Form", "status": "todo", "role": "frontend",
              "dependsOn": [1] }
        ]
    }))
    .unwrap();
    assert_eq!(
        old.next_for(&role_ref("frontend")).map(|t| t.id),
        Some(2),
        "unguarded"
    );
    let settled = old.settle(5);
    assert_eq!(settled[0].kinds, vec![ChangeKind::Blocked]);
    assert_eq!(
        settled[0].task.blocked.as_deref(),
        Some("Waits for task 1 to be done.")
    );
    assert_eq!(old.next_for(&role_ref("frontend")), None);
    // A task no longer on the board counts as done.
    old.tasks.remove(0);
    assert_eq!(old.settle(6)[0].kinds, vec![ChangeKind::Unblocked]);

    // ── what an open task depends on outlives the board's bound ──
    let mut big = Board::new("/p");
    for id in 1..=MAX_TASKS as u64 + 1 {
        big.tasks.push(Task {
            id,
            title: "x".into(),
            status: TaskStatus::Done,
            ended_at: Some(id as i64),
            ..Default::default()
        });
    }
    big.tasks.push(Task {
        id: 9999,
        title: "open".into(),
        depends_on: vec![1],
        ..Default::default()
    });
    big.prune();
    assert_eq!(big.tasks.len(), MAX_TASKS);
    assert!(big.get(1).is_some(), "an open task depends on it");
    assert!(
        big.get(2).is_none() && big.get(3).is_none(),
        "the oldest others went"
    );
}

#[test]
fn a_worker_proposes_a_task_and_the_lead_or_the_user_decides() {
    let mut b = Board::new("/p");
    b.create_goal(set("Login"), &lead(), &GoalRule::default(), 1)
        .unwrap();
    b.update_goal(1, to(GoalStatus::Active), &lead(), &GoalRule::default(), 1)
        .unwrap();
    let form = TaskDraft {
        goal_id: Some(1),
        priority: Some(1),
        ..draft("Form", "frontend")
    };
    b.create(form, &lead(), &roles(), 1).unwrap();
    b.assign(1, "wf", &role_ref("frontend"), 2).unwrap();
    let wf = worker("wf", "frontend");
    // Its task_create proposes: from the task it holds, for that task's
    // goal, never more urgent than it.
    let asked = TaskDraft {
        priority: Some(0),
        ..draft("Rate limits", "backend")
    };
    let c = b.create(asked, &wf, &roles(), 3).unwrap();
    assert_eq!(c.kinds, vec![ChangeKind::Created]);
    let t = c.task;
    assert_eq!(
        (
            t.id,
            t.parent,
            t.proposed_by.as_deref(),
            t.goal_id,
            t.priority
        ),
        (2, Some(1), Some("frontend"), Some(1), 1)
    );
    assert!(t.is_proposal());
    assert_eq!(
        t.blocked.as_deref(),
        Some("Proposed: waits for the lead or the user to accept it.")
    );
    let actions: Vec<&str> = t.history.iter().map(|h| h.action.as_str()).collect();
    assert_eq!(actions, ["proposed", "waits"]);
    assert_eq!(
        t.history[0].detail.as_deref(),
        Some("for backend, from task 1")
    );
    let row = serde_json::to_value(t.row()).unwrap();
    assert_eq!(row["proposedBy"], "frontend");
    let v = serde_json::to_value(&t).unwrap();
    assert_eq!(
        (&v["parent"], &v["proposedBy"], &v["wait"]),
        (
            &serde_json::json!(1),
            &serde_json::json!("frontend"),
            &serde_json::json!({ "kind": "proposal" })
        )
    );
    // Nobody takes it, and the board leaves it waiting.
    assert_eq!(b.next_for(&role_ref("backend")), None);
    assert_eq!(
        b.assign(2, "wb", &role_ref("backend"), 4)
            .unwrap_err()
            .code(),
        "conflict"
    );
    assert!(b.settle(4).is_empty());
    // Only the lead or the user decides on it.
    let unblock = TaskPatch {
        blocked: Some(String::new()),
        ..Default::default()
    };
    for w in [&wf, &worker("wb", "backend")] {
        let e = b.update(2, unblock.clone(), w, &roles(), 4).unwrap_err();
        assert_eq!(e.code(), "denied");
    }
    // The lead accepts it: it may start, and who proposed it stays known.
    let c = b.update(2, unblock.clone(), &lead(), &roles(), 5).unwrap();
    assert_eq!(c.kinds, vec![ChangeKind::Accepted]);
    assert!(!c.task.waits(), "{:?}", c.task);
    assert_eq!(c.task.history.last().unwrap().action, "accepted");
    assert_eq!(c.task.proposed_by.as_deref(), Some("frontend"));
    assert_eq!(b.next_for(&role_ref("backend")).map(|t| t.id), Some(2));

    // ── accepted, it waits for what else holds it back ──
    b.create_goal(set("Later"), &lead(), &GoalRule::default(), 6)
        .unwrap();
    let later = TaskDraft {
        goal_id: Some(2),
        ..draft("Audit", "backend")
    };
    let p = b.create(later, &wf, &roles(), 6).unwrap().task;
    assert_eq!(p.goal_id, Some(2), "the goal it names");
    assert_eq!(p.wait.as_ref().unwrap().kind, WaitKind::Proposal);
    let c = b
        .update(p.id, unblock.clone(), &user(), &roles(), 7)
        .unwrap();
    assert_eq!(c.task.wait.as_ref().unwrap().kind, WaitKind::Goal);
    assert_eq!(
        c.task.blocked.as_deref(),
        Some("Waits for the plan of goal 2 to be approved.")
    );

    // ── declined ──
    let p = b
        .create(draft("Dark mode", "frontend"), &wf, &roles(), 8)
        .unwrap()
        .task;
    let decline = TaskPatch {
        status: Some(TaskStatus::Cancelled),
        note: Some("Later.".into()),
        ..Default::default()
    };
    let c = b.update(p.id, decline, &lead(), &roles(), 9).unwrap();
    assert!(c.is(ChangeKind::Cancelled) && c.is(ChangeKind::Declined));
    assert!(
        c.task.wait.is_none() && c.task.blocked.is_none(),
        "{:?}",
        c.task
    );
    // An ordinary task cancelled is declined by nobody.
    let c = b.update(1, status(TaskStatus::Cancelled), &lead(), &roles(), 9);
    assert!(!c.unwrap().is(ChangeKind::Declined));
}

#[test]
fn a_proposal_comes_from_the_task_its_worker_holds_and_stays_bounded() {
    let mut b = Board::new("/p");
    for t in ["A", "B"] {
        b.create(draft(t, "frontend"), &lead(), &roles(), 1)
            .unwrap();
    }
    let wf = worker("wf", "frontend");
    let e = b
        .create(draft("x", "backend"), &wf, &roles(), 2)
        .unwrap_err();
    assert_eq!(e.code(), "denied");
    assert!(e.to_string().contains("you hold none"), "{e}");
    b.assign(1, "wf", &role_ref("frontend"), 2).unwrap();
    b.assign(2, "wf", &role_ref("frontend"), 2).unwrap();
    // It holds two: it names the one this comes from.
    let e = b
        .create(draft("x", "backend"), &wf, &roles(), 3)
        .unwrap_err();
    assert_eq!(
        e.to_string(),
        "You hold tasks 1, 2: name the one this comes from (parent)."
    );
    let from = |p: u64| TaskDraft {
        parent: Some(p),
        ..draft("x", "backend")
    };
    let e = b.create(from(7), &wf, &roles(), 3).unwrap_err();
    assert_eq!(e.code(), "denied");
    assert_eq!(
        b.create(from(2), &wf, &roles(), 3).unwrap().task.parent,
        Some(2)
    );
    // No model: the lead or the user chooses it.
    let with_model = TaskDraft {
        model: Some(ModelChoice::new("opus", None)),
        ..from(1)
    };
    let e = b.create(with_model, &wf, &roles(), 3).unwrap_err();
    assert_eq!(e.code(), "invalid_arguments");
    // Nor does it say that its role is told nothing of the goal.
    let alone = TaskDraft {
        packet_only: true,
        ..from(1)
    };
    let e = b.create(alone, &wf, &roles(), 3).unwrap_err();
    assert!(
        e.to_string().starts_with("Only the lead or the user"),
        "{e}"
    );
    // At most so many of a role's wait at once…
    for _ in 1..MAX_OPEN_PROPOSALS {
        b.create(from(1), &wf, &roles(), 4).unwrap();
    }
    let e = b.create(from(1), &wf, &roles(), 5).unwrap_err();
    assert_eq!(e.code(), "conflict");
    assert!(
        e.to_string()
            .starts_with("The frontend role has 5 proposals waiting for the lead"),
        "{e}"
    );
    // …another role's are its own, and one decided on no longer counts.
    let c = b
        .create(draft("C", "backend"), &lead(), &roles(), 5)
        .unwrap()
        .task
        .id;
    b.assign(c, "wb", &role_ref("backend"), 5).unwrap();
    let theirs = b
        .create(
            draft("y", "frontend"),
            &worker("wb", "backend"),
            &roles(),
            5,
        )
        .unwrap()
        .task;
    assert_eq!(theirs.proposed_by.as_deref(), Some("backend"));
    let unblock = TaskPatch {
        blocked: Some(String::new()),
        ..Default::default()
    };
    b.update(3, unblock, &lead(), &roles(), 6).unwrap();
    b.create(from(1), &wf, &roles(), 6).unwrap();
    // The lead's and the user's tasks are no proposals; theirs may come
    // from any task on the board.
    let c = b
        .create(
            TaskDraft {
                parent: Some(1),
                ..draft("z", "backend")
            },
            &lead(),
            &roles(),
            7,
        )
        .unwrap();
    assert_eq!(
        (c.task.parent, c.task.proposed_by.clone(), c.task.waits()),
        (Some(1), None, false)
    );
    let e = b
        .create(
            TaskDraft {
                parent: Some(99),
                ..draft("z", "backend")
            },
            &user(),
            &roles(),
            7,
        )
        .unwrap_err();
    assert_eq!(e.code(), "invalid_arguments");
}

fn needs(need: &str, question: &str) -> TaskPatch {
    TaskPatch {
        need: Some(need.into()),
        blocked: Some(question.into()),
        ..Default::default()
    }
}

fn ask_user() -> TaskPatch {
    TaskPatch {
        ask_user: true,
        ..Default::default()
    }
}

#[test]
fn a_worker_says_what_it_needs_and_the_lead_or_the_user_answers() {
    let mut b = Board::new("/p");
    for t in ["A", "B"] {
        b.create(draft(t, "frontend"), &lead(), &roles(), 1)
            .unwrap();
    }
    let w = worker("w1", "frontend");
    b.claim(1, &w, &roles(), 2).unwrap();
    // The holder or the lead says what a task needs: one of three, with
    // its question.
    let refused = |b: &mut Board, patch: TaskPatch, actor: &Actor| {
        b.update(1, patch, actor, &roles(), 3).unwrap_err().code()
    };
    assert_eq!(
        refused(
            &mut b,
            needs("decision", "Which?"),
            &worker("w2", "frontend")
        ),
        "denied"
    );
    assert_eq!(
        refused(&mut b, needs("decision", "Which?"), &user()),
        "denied"
    );
    assert_eq!(
        refused(&mut b, needs("money", "Which?"), &w),
        "invalid_arguments"
    );
    assert_eq!(
        refused(&mut b, needs("decision", " "), &w),
        "invalid_arguments"
    );
    let bare = TaskPatch {
        need: Some("decision".into()),
        ..Default::default()
    };
    assert_eq!(refused(&mut b, bare, &w), "invalid_arguments");
    assert!(b.get(1).unwrap().blocked.is_none());
    // A decision: the lead hears of it, and the task waits while its
    // question stands — settling the board keeps it.
    let c = b
        .update(1, needs("decision", "REST or GraphQL?"), &w, &roles(), 4)
        .unwrap();
    assert!(c.is(ChangeKind::Blocked) && c.is(ChangeKind::Needs));
    assert!(!c.is(ChangeKind::AskedUser));
    let wait = c.task.wait.clone().unwrap();
    assert_eq!(wait.kind, WaitKind::Need);
    assert_eq!(wait.need.as_deref(), Some("decision"));
    assert!(!wait.ask_user);
    assert_eq!(wait.text(), "Needs a decision to go on.");
    assert_eq!(c.task.blocked.as_deref(), Some("REST or GraphQL?"));
    assert_eq!(c.task.status, TaskStatus::Claimed);
    assert!(logged(&c.task, "needs", "decision"));
    assert!(b.settle(5).is_empty());
    // Only the lead passes a question on to the user, and only one that
    // stands.
    assert_eq!(refused(&mut b, ask_user(), &w), "denied");
    assert_eq!(refused(&mut b, ask_user(), &user()), "denied");
    assert_eq!(
        b.update(2, ask_user(), &lead(), &roles(), 6)
            .unwrap_err()
            .code(),
        "conflict"
    );
    let unblock_and_ask = TaskPatch {
        blocked: Some(String::new()),
        ask_user: true,
        ..Default::default()
    };
    assert_eq!(refused(&mut b, unblock_and_ask, &lead()), "conflict");
    let c = b.update(1, ask_user(), &lead(), &roles(), 7).unwrap();
    assert!(c.is(ChangeKind::AskedUser) && !c.is(ChangeKind::Needs));
    let wait = c.task.wait.clone().unwrap();
    assert!(wait.ask_user);
    assert_eq!(wait.need.as_deref(), Some("decision"));
    assert_eq!(c.task.blocked.as_deref(), Some("REST or GraphQL?"));
    assert!(logged(&c.task, "asked", "the user"));
    // Asked once: asking again changes nothing.
    assert!(b
        .update(1, ask_user(), &lead(), &roles(), 8)
        .unwrap()
        .kinds
        .is_empty());
    // The user answers: the need ends with its question.
    let c = b
        .update(
            1,
            TaskPatch {
                blocked: Some(String::new()),
                note: Some("REST".into()),
                ..Default::default()
            },
            &user(),
            &roles(),
            9,
        )
        .unwrap();
    assert!(c.is(ChangeKind::Unblocked) && c.is(ChangeKind::Answered));
    assert!(c.task.wait.is_none() && c.task.blocked.is_none());
    // Access is the user's at once.
    let c = b
        .update(1, needs("access", "The staging password"), &w, &roles(), 10)
        .unwrap();
    assert!(c.is(ChangeKind::Needs) && c.is(ChangeKind::AskedUser));
    let wait = c.task.wait.clone().unwrap();
    assert!(wait.ask_user);
    assert_eq!(wait.text(), "Needs access from the user to go on.");
    assert_eq!(
        serde_json::to_value(&wait).unwrap(),
        serde_json::json!({"kind": "need", "need": "access", "askUser": true})
    );
    // Its session ends: the task goes back to the board still waiting
    // for the answer, and nobody takes it meanwhile.
    assert_eq!(b.release("w1", "its session ended", 11).len(), 1);
    let t = b.get(1).unwrap();
    assert_eq!(t.status, TaskStatus::Todo);
    assert_eq!(t.wait.as_ref().map(|w| &w.kind), Some(&WaitKind::Need));
    assert!(b.settle(12).is_empty());
    assert_eq!(b.next_for(&role_ref("frontend")).unwrap().id, 2);
    // An older version cleared the question: the need goes with it.
    b.get_mut(1).unwrap().blocked = None;
    assert_eq!(b.settle(13).len(), 1);
    assert!(b.get(1).unwrap().wait.is_none());
    assert_eq!(b.next_for(&role_ref("frontend")).unwrap().id, 1);
    // The lead says what a task needs and asks the user at once; the
    // need ends with the task.
    let c = b
        .update(
            2,
            TaskPatch {
                ask_user: true,
                ..needs("decision", "Which payment provider?")
            },
            &lead(),
            &roles(),
            14,
        )
        .unwrap();
    assert!(c.is(ChangeKind::Needs) && c.is(ChangeKind::AskedUser));
    let c = b
        .update(2, status(TaskStatus::Cancelled), &lead(), &roles(), 15)
        .unwrap();
    assert!(c.task.wait.is_none());
    assert!(b.settle(16).is_empty());
}
