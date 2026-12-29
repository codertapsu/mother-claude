//! Tasks: created, handed out, claimed, updated, finished and released.

use super::*;

#[tokio::test]
async fn a_draft_without_a_class_is_classified_by_the_scheduler() {
    let st = crate::state::Inner::new(
        crate::claude::ClaudeHome::with_base(std::env::temp_dir().join("mc-board-no-home")),
        crate::state::ServerConfig {
            host: "127.0.0.1".into(),
            port: 0,
        },
        crate::server::auth::Auth::ephemeral(),
    );
    let mut fix = TaskDraft {
        title: "Fix the crash on login".into(),
        goal: "The app crashes with an error when the password is empty.".into(),
        ..Default::default()
    };
    classify_draft(&st, &mut fix).await;
    assert_eq!(fix.class.as_deref(), Some("fix"));
    // A class given stays.
    let mut given = TaskDraft {
        title: "Fix the crash on login".into(),
        class: Some("review".into()),
        ..Default::default()
    };
    classify_draft(&st, &mut given).await;
    assert_eq!(given.class.as_deref(), Some("review"));
    // Nothing matched: no class (the role's default model applies).
    let mut vague = TaskDraft {
        title: "Something about the thing".into(),
        ..Default::default()
    };
    classify_draft(&st, &mut vague).await;
    assert_eq!(vague.class, None);
}

#[test]
fn a_task_for_a_kind_goes_to_the_first_of_its_roles_and_stays_with_it() {
    let roster = [
        RoleRef::new("lead", None),
        RoleRef::new("impl-a", Some("implementer")),
        RoleRef::new("impl-b", Some("implementer")),
        RoleRef::new("docs", None),
    ];
    let (one, other, docs) = (&roster[1], &roster[2], &roster[3]);
    let for_kind = |title: &str| TaskDraft {
        title: title.into(),
        goal: "Do it".into(),
        kind: Some(" implementer ".into()),
        ..Default::default()
    };
    let mut b = Board::new("/p");
    // Written for the kind: for any role of it, and for no other.
    let c = b.create(for_kind("A"), &lead(), &roster, 1).unwrap();
    assert_eq!(c.task.role, None);
    assert_eq!(c.task.kind.as_deref(), Some("implementer"));
    assert_eq!(c.task.for_whom().as_deref(), Some("any implementer"));
    assert_eq!(
        c.task.history[0].detail.as_deref(),
        Some("for any implementer")
    );
    b.create(for_kind("B"), &lead(), &roster, 2).unwrap();
    assert_eq!(b.next_for(one).map(|t| t.id), Some(1));
    assert_eq!(b.next_for(other).map(|t| t.id), Some(1));
    assert_eq!(b.next_for(docs), None);
    // The first that takes it keeps it; the other takes the next.
    b.assign(1, "s-a", one, 3).unwrap();
    let task = b.get(1).unwrap();
    assert_eq!(task.role.as_deref(), Some("impl-a"));
    assert!(task
        .history
        .iter()
        .any(|h| h.action == "role" && h.detail.as_deref() == Some("impl-a")));
    assert_eq!(b.next_for(other).map(|t| t.id), Some(2));
    assert_eq!(b.assign(1, "s-b", other, 4).unwrap_err().code(), "conflict");
    // Sent back, it returns to the role that took it, with its worktree.
    b.update(
        1,
        TaskPatch {
            status: Some(TaskStatus::Todo),
            ..Default::default()
        },
        &lead(),
        &roster,
        5,
    )
    .unwrap();
    assert_eq!(b.next_for(one).map(|t| t.id), Some(1));
    assert_eq!(b.next_for(other).map(|t| t.id), Some(2));
    let e = b.assign(1, "s-b", other, 6).unwrap_err();
    assert_eq!(e.to_string(), "Task 1 is for impl-a, not the impl-b role.");
    // A role of no kind, or of another, claims none of them; one of the
    // kind claims a task for itself.
    assert_eq!(
        b.claim(2, &worker("s-d", "docs"), &roster, 7)
            .unwrap_err()
            .to_string(),
        "Task 2 is for a role of kind implementer, which the docs role is not."
    );
    assert_eq!(
        b.claim(1, &worker("s-b", "impl-b"), &roster, 7)
            .unwrap_err()
            .code(),
        "denied"
    );
    b.claim(2, &worker("s-b", "impl-b"), &roster, 8).unwrap();
    assert_eq!(b.get(2).unwrap().role.as_deref(), Some("impl-b"));
    // The lead gives task 1 back to the kind: whichever is free takes
    // it…
    let c = b
        .update(
            1,
            TaskPatch {
                kind: Some("implementer".into()),
                ..Default::default()
            },
            &lead(),
            &roster,
            9,
        )
        .unwrap();
    assert!(c.is(ChangeKind::Reassigned));
    assert_eq!(
        (c.task.role, c.task.kind.as_deref()),
        (None, Some("implementer"))
    );
    assert_eq!(b.next_for(other).map(|t| t.id), Some(1));
    // …while the one it holds stays where it is: no change.
    let c = b
        .update(
            2,
            TaskPatch {
                role: Some("impl-b".into()),
                ..Default::default()
            },
            &lead(),
            &roster,
            10,
        )
        .unwrap();
    assert!(c.kinds.is_empty());
    assert_eq!(c.task.status, TaskStatus::Claimed);
    // Given to the other one of its kind, it stays for the kind; to a
    // role of none, it is that role's alone.
    let c = b
        .update(
            2,
            TaskPatch {
                role: Some("impl-a".into()),
                ..Default::default()
            },
            &lead(),
            &roster,
            11,
        )
        .unwrap();
    assert_eq!(
        (
            c.task.role.as_deref(),
            c.task.kind.as_deref(),
            c.task.status
        ),
        (Some("impl-a"), Some("implementer"), TaskStatus::Todo)
    );
    assert_eq!(c.task.claimed_by, None);
    let c = b
        .update(
            2,
            TaskPatch {
                role: Some("docs".into()),
                ..Default::default()
            },
            &lead(),
            &roster,
            12,
        )
        .unwrap();
    assert_eq!((c.task.role.as_deref(), c.task.kind), (Some("docs"), None));
    // Neither both, nor a kind the team does not have, nor a worker's
    // change of either.
    let both = TaskDraft {
        role: Some("docs".into()),
        ..for_kind("C")
    };
    assert_eq!(
        b.create(both, &lead(), &roster, 13)
            .unwrap_err()
            .to_string(),
        "A task is for one role (role) or for any role of a kind (kind), not both."
    );
    let tester = TaskDraft {
        kind: Some("tester".into()),
        ..for_kind("C")
    };
    assert_eq!(
        b.create(tester.clone(), &lead(), &roster, 13)
            .unwrap_err()
            .to_string(),
        "No role of kind \"tester\" in this team (kinds: implementer)."
    );
    assert_eq!(
        b.create(tester, &lead(), &roles(), 13)
            .unwrap_err()
            .to_string(),
        "No role of kind \"tester\" in this team: none of its roles has a kind."
    );
    assert_eq!(
        b.update(
            1,
            TaskPatch {
                kind: Some("implementer".into()),
                ..Default::default()
            },
            &worker("s-a", "impl-a"),
            &roster,
            14,
        )
        .unwrap_err()
        .code(),
        "denied"
    );
}

#[test]
fn a_task_goes_from_packet_to_done_through_review() {
    let mut b = Board::new("/p");
    let c = b
        .create(draft("Login form", "frontend"), &lead(), &roles(), 1)
        .unwrap();
    assert_eq!(c.task.id, 1);
    assert_eq!(c.task.priority, 2, "default priority");
    assert!(c.is(ChangeKind::Created));
    // A worker that holds no task writes none (it proposes from the one
    // it holds).
    assert_eq!(
        b.create(
            draft("x", "frontend"),
            &worker("w1", "frontend"),
            &roles(),
            1
        )
        .unwrap_err()
        .code(),
        "denied"
    );
    // Only the frontend role claims it.
    assert_eq!(
        b.claim(1, &worker("w2", "backend"), &roles(), 2)
            .unwrap_err()
            .code(),
        "denied"
    );
    let c = b.claim(1, &worker("w1", "frontend"), &roles(), 2).unwrap();
    assert_eq!(c.task.status, TaskStatus::Claimed);
    assert_eq!(c.task.claimed_by.as_deref(), Some("w1"));
    assert_eq!(c.task.started_at, Some(2));
    // Claiming again is a no-op; another session cannot.
    assert!(b
        .claim(1, &worker("w1", "frontend"), &roles(), 3)
        .unwrap()
        .kinds
        .is_empty());
    assert_eq!(
        b.claim(1, &worker("w9", "frontend"), &roles(), 3)
            .unwrap_err()
            .code(),
        "conflict"
    );
    // The holder reports progress and moves it along.
    let c = b
        .update(
            1,
            TaskPatch {
                status: Some(TaskStatus::InProgress),
                note: Some("form drafted".into()),
                ..Default::default()
            },
            &worker("w1", "frontend"),
            &roles(),
            4,
        )
        .unwrap();
    assert!(c.is(ChangeKind::Started) && c.is(ChangeKind::Note));
    // A worker cannot reprioritise, edit or mark done directly.
    for patch in [
        TaskPatch {
            priority: Some(0),
            ..Default::default()
        },
        TaskPatch {
            title: Some("x".into()),
            ..Default::default()
        },
    ] {
        assert_eq!(
            b.update(1, patch, &worker("w1", "frontend"), &roles(), 5)
                .unwrap_err()
                .code(),
            "denied"
        );
    }
    assert_eq!(
        b.update(
            1,
            TaskPatch {
                status: Some(TaskStatus::Done),
                ..Default::default()
            },
            &worker("w1", "frontend"),
            &roles(),
            5
        )
        .unwrap_err()
        .code(),
        "conflict"
    );
    // Another worker cannot touch it at all.
    assert_eq!(
        b.update(
            1,
            TaskPatch {
                note: Some("hi".into()),
                ..Default::default()
            },
            &worker("w2", "backend"),
            &roles(),
            5
        )
        .unwrap_err()
        .code(),
        "denied"
    );
    // Finished by the worker: review first.
    let c = b
        .finish(
            1,
            TaskReport {
                summary: "Form and validation".into(),
                branch: Some("worktree-frontend".into()),
                changed_files: vec!["src/app/login.ts".into()],
                ..Default::default()
            },
            Outcome::Done,
            true,
            &worker("w1", "frontend"),
            6,
        )
        .unwrap();
    assert_eq!(c.task.status, TaskStatus::Review);
    assert!(c.is(ChangeKind::Review) && !c.ended());
    // The lead accepts it.
    let c = b
        .update(
            1,
            TaskPatch {
                status: Some(TaskStatus::Done),
                ..Default::default()
            },
            &lead(),
            &roles(),
            7,
        )
        .unwrap();
    assert!(c.is(ChangeKind::Done) && c.ended());
    assert_eq!(c.task.ended_at, Some(7));
    assert!(c.task.history.iter().any(|h| h.action == "claimed"));
}

#[test]
fn the_lead_sends_work_back_with_an_escalation_and_the_user_manages() {
    let mut b = Board::new("/p");
    b.create(draft("A", "backend"), &lead(), &roles(), 1)
        .unwrap();
    b.assign(1, "w1", &role_ref("backend"), 2).unwrap();
    let c = b
        .finish(
            1,
            TaskReport {
                summary: "tried".into(),
                ..Default::default()
            },
            Outcome::Failed,
            true,
            &worker("w1", "backend"),
            3,
        )
        .unwrap();
    assert_eq!(c.task.status, TaskStatus::Failed);
    assert!(c.ended());
    let c = b
        .update(
            1,
            TaskPatch {
                status: Some(TaskStatus::Todo),
                escalate: true,
                ..Default::default()
            },
            &lead(),
            &roles(),
            4,
        )
        .unwrap();
    assert!(c.is(ChangeKind::Reopened) && c.is(ChangeKind::Escalated));
    assert_eq!(c.task.escalations, 1);
    assert!(c.task.claimed_by.is_none());
    // Escalate needs a send-back.
    assert_eq!(
        b.update(
            1,
            TaskPatch {
                escalate: true,
                ..Default::default()
            },
            &lead(),
            &roles(),
            5
        )
        .unwrap_err()
        .code(),
        "invalid_arguments"
    );
    // The user reprioritises, reassigns and cancels.
    let user = Actor::User("phone".into());
    let c = b
        .update(
            1,
            TaskPatch {
                priority: Some(0),
                role: Some("frontend".into()),
                ..Default::default()
            },
            &user,
            &roles(),
            6,
        )
        .unwrap();
    assert!(c.is(ChangeKind::Reprioritised) && c.is(ChangeKind::Reassigned));
    assert_eq!(b.next_for(&role_ref("frontend")).map(|t| t.id), Some(1));
    assert_eq!(
        b.update(
            1,
            TaskPatch {
                role: Some("nobody".into()),
                ..Default::default()
            },
            &user,
            &roles(),
            7
        )
        .unwrap_err()
        .code(),
        "invalid_arguments"
    );
    let c = b
        .update(
            1,
            TaskPatch {
                status: Some(TaskStatus::Cancelled),
                ..Default::default()
            },
            &user,
            &roles(),
            8,
        )
        .unwrap();
    assert!(c.is(ChangeKind::Cancelled) && c.ended());
    assert!(b.next_for(&role_ref("frontend")).is_none());
}

#[test]
fn blocked_tasks_wait_and_released_ones_return() {
    let mut b = Board::new("/p");
    b.create(draft("A", "frontend"), &lead(), &roles(), 1)
        .unwrap();
    b.create(
        TaskDraft {
            priority: Some(0),
            ..draft("B", "frontend")
        },
        &lead(),
        &roles(),
        2,
    )
    .unwrap();
    assert_eq!(
        b.next_for(&role_ref("frontend")).map(|t| t.id),
        Some(2),
        "P0 first"
    );
    b.assign(2, "w1", &role_ref("frontend"), 3).unwrap();
    assert_eq!(b.held_by("w1").map(|t| t.id), Some(2));
    let c = b
        .update(
            2,
            TaskPatch {
                blocked: Some("Which API?".into()),
                ..Default::default()
            },
            &worker("w1", "frontend"),
            &roles(),
            4,
        )
        .unwrap();
    assert!(c.is(ChangeKind::Blocked));
    let c = b
        .update(
            2,
            TaskPatch {
                blocked: Some(String::new()),
                ..Default::default()
            },
            &lead(),
            &roles(),
            5,
        )
        .unwrap();
    assert!(c.is(ChangeKind::Unblocked));
    let released = b.release("w1", "its session ended", 6);
    assert_eq!(released.len(), 1);
    assert_eq!(b.get(2).unwrap().status, TaskStatus::Todo);
    assert!(b.held_by("w1").is_none());
}

#[test]
fn a_new_session_takes_over_only_a_task_its_last_one_still_holds() {
    let mut b = Board::new("/p");
    b.create(draft("A", "frontend"), &lead(), &roles(), 1)
        .unwrap();
    b.assign(1, "w1", &role_ref("frontend"), 2).unwrap();
    // The role's new session (a fork, a new conversation) holds it now…
    b.rehold(1, "w1", "w2", 3).unwrap();
    let t = b.get(1).unwrap();
    assert_eq!(
        (t.status, t.claimed_by.as_deref()),
        (TaskStatus::Claimed, Some("w2"))
    );
    let last = t.history.last().unwrap();
    assert_eq!(
        (last.action.as_str(), last.detail.as_deref()),
        ("taken over", Some("w2"))
    );
    // …and a copy that still names the one before takes nothing.
    assert_eq!(b.rehold(1, "w1", "w3", 4).unwrap_err().code(), "conflict");
    assert_eq!(b.get(1).unwrap().claimed_by.as_deref(), Some("w2"));
    // Given to another role meanwhile, then to its session: never taken
    // back.
    b.update(
        1,
        TaskPatch {
            role: Some("backend".into()),
            ..Default::default()
        },
        &lead(),
        &roles(),
        5,
    )
    .unwrap();
    assert_eq!(b.rehold(1, "w2", "w4", 6).unwrap_err().code(), "conflict");
    assert_eq!(b.get(1).unwrap().status, TaskStatus::Todo);
    b.assign(1, "wb", &role_ref("backend"), 7).unwrap();
    assert_eq!(b.rehold(1, "w2", "w4", 8).unwrap_err().code(), "conflict");
    assert_eq!(b.get(1).unwrap().claimed_by.as_deref(), Some("wb"));
    // Back on the board, or ended: neither.
    b.release("wb", "its session ended", 9);
    assert_eq!(b.rehold(1, "wb", "w5", 10).unwrap_err().code(), "conflict");
    b.assign(1, "wb", &role_ref("backend"), 11).unwrap();
    b.update(
        1,
        TaskPatch {
            status: Some(TaskStatus::Cancelled),
            ..Default::default()
        },
        &lead(),
        &roles(),
        12,
    )
    .unwrap();
    assert_eq!(b.rehold(1, "wb", "w5", 13).unwrap_err().code(), "conflict");
    // The session that holds it goes on with it: nothing to record.
    b.create(draft("B", "frontend"), &lead(), &roles(), 14)
        .unwrap();
    b.assign(2, "w6", &role_ref("frontend"), 15).unwrap();
    let before = b.get(2).unwrap().history.len();
    b.rehold(2, "w6", "w6", 16).unwrap();
    assert_eq!(b.get(2).unwrap().history.len(), before);
    assert_eq!(b.rehold(9, "w6", "w7", 17).unwrap_err().code(), "not_found");
}

#[test]
fn each_round_of_a_task_starts_at_its_own_assignment() {
    let mut b = Board::new("/w/app");
    b.create(draft("Login", "frontend"), &lead(), &roles(), 1)
        .unwrap();
    let c = b.assign(1, "w1", &role_ref("frontend"), 2).unwrap();
    assert_eq!(
        (c.task.started_at, c.task.round_started_at),
        (Some(2), Some(2))
    );
    // A new session that takes it over goes on with the same round.
    b.rehold(1, "w1", "w2", 3).unwrap();
    assert_eq!(b.get(1).unwrap().round_started_at, Some(2));
    // Sent back from review, its next round begins when it is handed out
    // again; the task still says when it was first claimed.
    b.finish(
        1,
        TaskReport {
            summary: "Form done".into(),
            ..Default::default()
        },
        Outcome::Done,
        true,
        &worker("w2", "frontend"),
        4,
    )
    .unwrap();
    b.update(
        1,
        TaskPatch {
            status: Some(TaskStatus::Todo),
            ..Default::default()
        },
        &lead(),
        &roles(),
        5,
    )
    .unwrap();
    let c = b.claim(1, &worker("w2", "frontend"), &roles(), 6).unwrap();
    assert_eq!(
        (c.task.started_at, c.task.round_started_at),
        (Some(2), Some(6))
    );
    // Claiming what it holds already changes nothing.
    let c = b.claim(1, &worker("w2", "frontend"), &roles(), 7).unwrap();
    assert_eq!(c.task.round_started_at, Some(6));
    let json = serde_json::to_value(b.get(1).unwrap()).unwrap();
    assert_eq!(json["roundStartedAt"], 6);
    assert_eq!(json["startedAt"], 2);
}

#[test]
fn a_holder_with_no_result_is_asked_once_a_round_then_its_task_waits_for_the_lead() {
    let mut b = Board::new("/w/app");
    b.create(draft("Login", "frontend"), &lead(), &roles(), 1)
        .unwrap();
    b.assign(1, "w1", &role_ref("frontend"), 2).unwrap();
    // Not asked yet: nothing to go to the lead about.
    assert_eq!(b.no_result(1, "w1", 3).unwrap_err().code(), "conflict");
    // Only the session that holds it is asked, once a round.
    assert_eq!(b.ask_result(1, "w2", 3).unwrap_err().code(), "conflict");
    let c = b.ask_result(1, "w1", 4).unwrap();
    assert_eq!(c.kinds, vec![ChangeKind::ResultAsked]);
    assert_eq!(c.actor, Actor::System);
    assert_eq!(c.task.result_asked_at, Some(4));
    assert!(logged(&c.task, "result asked", "w1"));
    assert_eq!(b.ask_result(1, "w1", 5).unwrap_err().code(), "conflict");
    // Stopped again without one: it waits for the lead's decision, still
    // held by its session.
    assert_eq!(b.no_result(1, "w2", 6).unwrap_err().code(), "conflict");
    let c = b.no_result(1, "w1", 6).unwrap();
    assert_eq!(
        c.kinds,
        vec![ChangeKind::Blocked, ChangeKind::Needs, ChangeKind::NoResult]
    );
    let t = &c.task;
    assert_eq!(
        (t.status, t.claimed_by.as_deref()),
        (TaskStatus::Claimed, Some("w1"))
    );
    let w = t.wait.as_ref().unwrap();
    assert_eq!(
        (&w.kind, w.need.as_deref(), w.ask_user),
        (&WaitKind::Need, Some("decision"), false)
    );
    let why = t.blocked.as_deref().unwrap();
    assert!(why.contains("stopped twice without a result"), "{why}");
    assert!(logged(t, "needs", "decision"));
    // The board keeps it so; while it waits, it is neither asked nor
    // blocked again.
    assert_eq!(b.settle(7), Vec::new());
    assert_eq!(b.no_result(1, "w1", 8).unwrap_err().code(), "conflict");
    // The lead's answer reaches its session as any answer does.
    let c = b
        .update(
            1,
            TaskPatch {
                blocked: Some(String::new()),
                note: Some("Use the email field.".into()),
                ..Default::default()
            },
            &lead(),
            &roles(),
            9,
        )
        .unwrap();
    assert!(c.is(ChangeKind::Answered) && c.task.wait.is_none());
    // In the same round it is not asked again…
    assert_eq!(b.ask_result(1, "w1", 10).unwrap_err().code(), "conflict");
    // …and its next round starts unasked.
    b.release("w1", "its session ended", 11);
    let c = b.assign(1, "w3", &role_ref("frontend"), 12).unwrap();
    assert_eq!(c.task.result_asked_at, None);
    let json = serde_json::to_value(&c.task).unwrap();
    assert!(json.get("resultAskedAt").is_none(), "{json}");
    b.ask_result(1, "w3", 13).unwrap();
    assert_eq!(
        serde_json::to_value(b.get(1).unwrap()).unwrap()["resultAskedAt"],
        13
    );
    // A review task waits for a verdict, not a result.
    b.create(draft("Check", "backend"), &lead(), &roles(), 14)
        .unwrap();
    b.get_mut(2).unwrap().review_of = Some(1);
    b.assign(2, "w4", &role_ref("backend"), 15).unwrap();
    b.ask_result(2, "w4", 16).unwrap();
    let c = b.no_result(2, "w4", 17).unwrap();
    let why = c.task.blocked.unwrap();
    assert!(why.contains("without a verdict"), "{why}");
}

#[test]
fn a_refused_change_changes_nothing() {
    let mut b = Board::new("/p");
    for t in ["API", "Form"] {
        b.create(draft(t, "frontend"), &lead(), &roles(), 1)
            .unwrap();
    }
    b.assign(2, "wf", &role_ref("frontend"), 2).unwrap();
    let was = serde_json::to_value(&b).unwrap();
    let (holder, lead) = (worker("wf", "frontend"), lead());
    // Each of these used to be refused after its first parts were
    // written.
    let refused = [
        // The holder's note and reason, with a move only the lead makes.
        (
            &holder,
            TaskPatch {
                note: Some("Drafted.".into()),
                blocked: Some("Needs the API.".into()),
                status: Some(TaskStatus::Done),
                ..Default::default()
            },
            "conflict",
        ),
        // A priority, then an empty title.
        (
            &lead,
            TaskPatch {
                priority: Some(0),
                title: Some(" ".into()),
                ..Default::default()
            },
            "invalid_arguments",
        ),
        // What it depends on, then an empty title.
        (
            &lead,
            TaskPatch {
                depends_on: Some(vec![1]),
                title: Some(String::new()),
                ..Default::default()
            },
            "invalid_arguments",
        ),
        // A priority, then a class that is none.
        (
            &lead,
            TaskPatch {
                priority: Some(1),
                class: Some("nonsense".into()),
                ..Default::default()
            },
            "invalid_arguments",
        ),
        // Another role, which takes it from its holder, then escalated
        // without being sent back.
        (
            &lead,
            TaskPatch {
                role: Some("backend".into()),
                escalate: true,
                ..Default::default()
            },
            "invalid_arguments",
        ),
        // Another role, then done: back in todo, nobody finished it.
        (
            &lead,
            TaskPatch {
                role: Some("backend".into()),
                status: Some(TaskStatus::Done),
                ..Default::default()
            },
            "conflict",
        ),
    ];
    for (actor, patch, code) in refused {
        let e = b.update(2, patch.clone(), actor, &roles(), 3).unwrap_err();
        assert_eq!(e.code(), code, "{patch:?}: {e}");
        assert_eq!(serde_json::to_value(&b).unwrap(), was, "{patch:?}");
    }
    // Without what was refused, each goes through.
    let c = b
        .update(
            2,
            TaskPatch {
                note: Some("Drafted.".into()),
                status: Some(TaskStatus::InProgress),
                ..Default::default()
            },
            &holder,
            &roles(),
            4,
        )
        .unwrap();
    assert!(c.is(ChangeKind::Started) && c.is(ChangeKind::Note));
    let c = b
        .update(
            2,
            TaskPatch {
                status: Some(TaskStatus::Todo),
                escalate: true,
                ..Default::default()
            },
            &lead,
            &roles(),
            5,
        )
        .unwrap();
    assert!(c.is(ChangeKind::Escalated) && c.task.claimed_by.is_none());
    let c = b
        .update(
            2,
            TaskPatch {
                role: Some("backend".into()),
                priority: Some(1),
                ..Default::default()
            },
            &lead,
            &roles(),
            6,
        )
        .unwrap();
    assert!(c.is(ChangeKind::Reassigned) && c.is(ChangeKind::Reprioritised));
}

#[test]
fn a_task_finishes_with_concerns_and_evidence() {
    let mut b = Board::new("/p");
    for t in ["A", "B", "C", "D", "E"] {
        b.create(draft(t, "frontend"), &lead(), &roles(), 1)
            .unwrap();
    }
    // A worker's concerns are reviewed, even in a team that does not
    // review; said with done, they make it done with concerns.
    let w1 = worker("w1", "frontend");
    b.claim(1, &w1, &roles(), 2).unwrap();
    let c = b
        .finish(
            1,
            report(&["The retry is untested", " "]),
            Outcome::Done,
            false,
            &w1,
            3,
        )
        .unwrap();
    assert_eq!(c.task.status, TaskStatus::Review);
    assert!(c.is(ChangeKind::Review) && !c.ended());
    assert_eq!(
        c.task.result.as_ref().unwrap().concerns,
        ["The retry is untested"]
    );
    assert!(logged(
        &c.task,
        "status",
        "claimed → review (with concerns)"
    ));
    // Done with concerns names them: refused without, nothing changed.
    let w2 = worker("w2", "frontend");
    b.claim(2, &w2, &roles(), 4).unwrap();
    for concerns in [&[][..], &["  "][..]] {
        assert_eq!(
            b.finish(2, report(concerns), Outcome::DoneWithConcerns, true, &w2, 5)
                .unwrap_err()
                .code(),
            "invalid_arguments"
        );
    }
    assert_eq!(b.get(2).unwrap().status, TaskStatus::Claimed);
    assert!(b.get(2).unwrap().result.is_none());
    // Evidence: the last five commands, each with the end of what it
    // printed; one without a command is none, and nothing but the
    // command, its exit code and the output is kept — never a role's
    // word that Mother Claude ran it.
    let mut evidence: Vec<Evidence> = (0..7)
        .map(|i| Evidence {
            cmd: format!("npm test -- part{i}"),
            exit: Some(i),
            tail: format!("{}end {i}\n", "x".repeat(3000)),
            verified: true,
            on: "DESKTOP-PC".into(),
            extra: [("pid".to_string(), serde_json::json!(42))].into(),
        })
        .collect();
    evidence.push(Evidence {
        cmd: "  ".into(),
        ..Default::default()
    });
    let c = b
        .finish(
            2,
            TaskReport {
                summary: "Built it".into(),
                evidence,
                ..Default::default()
            },
            Outcome::Done,
            false,
            &w2,
            6,
        )
        .unwrap();
    assert_eq!(c.task.status, TaskStatus::Done, "no review, no concerns");
    let ev = &c.task.result.as_ref().unwrap().evidence;
    assert_eq!(ev.len(), MAX_EVIDENCE);
    assert_eq!(ev[0].cmd, "npm test -- part2");
    assert_eq!(ev[4].exit, Some(6));
    assert_eq!(ev[4].tail.chars().count(), EVIDENCE_TAIL_MAX);
    assert!(ev[4].tail.ends_with("xend 6"), "{}", ev[4].tail);
    assert!(ev.iter().all(|e| e.extra.is_empty() && !e.verified));
    // With a team that reviews, done goes to review as before.
    let w3 = worker("w3", "frontend");
    b.claim(3, &w3, &roles(), 7).unwrap();
    let c = b
        .finish(3, report(&[]), Outcome::Done, true, &w3, 8)
        .unwrap();
    assert_eq!(c.task.status, TaskStatus::Review);
    assert!(logged(&c.task, "status", "claimed → review"));
    // The lead's own concerns: it finishes the task itself, done.
    let c = b
        .finish(4, report(&["Slow"]), Outcome::Done, true, &lead(), 9)
        .unwrap();
    assert_eq!(c.task.status, TaskStatus::Done);
    assert!(logged(&c.task, "status", "todo → done (with concerns)"));
    // Failed stays failed, with what it said; five concerns at most, and one
    // too many is refused, never dropped.
    let w5 = worker("w5", "frontend");
    b.claim(5, &w5, &roles(), 10).unwrap();
    let many: Vec<String> = (0..8).map(|i| format!("concern {i}")).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    let e = b
        .finish(5, report(&many), Outcome::Failed, true, &w5, 11)
        .unwrap_err();
    assert_eq!(e.code(), "invalid_arguments", "{e}");
    let most = &many[..MAX_CONCERNS];
    let c = b
        .finish(5, report(most), Outcome::Failed, true, &w5, 11)
        .unwrap();
    assert_eq!(c.task.status, TaskStatus::Failed);
    assert_eq!(c.task.result.as_ref().unwrap().concerns, most);
    // A report without them is written as before.
    let plain = serde_json::to_value(report(&[])).unwrap();
    assert_eq!(plain, serde_json::json!({"summary": "Built it"}));
    assert_eq!(
        serde_json::from_value::<Outcome>(serde_json::json!("doneWithConcerns")).unwrap(),
        Outcome::DoneWithConcerns
    );
}

#[test]
fn a_finisher_answers_each_acceptance_criterion() {
    use serde_json::json;
    use AcceptanceStatus::{Blocked, Failed, NotRun, Passed};
    let mut b = Board::new("/p");
    // Tasks 1–4 and 6 have three criteria (a blank one is none); 5 has
    // none.
    for t in ["A", "B", "C", "D", "E", "F"] {
        let mut d = draft(t, "frontend");
        if t != "E" {
            d.acceptance = vec![
                "The form shows each error".into(),
                " ".into(),
                "npm test passes".into(),
                "Nothing else changes".into(),
            ];
        }
        b.create(d, &lead(), &roles(), 1).unwrap();
    }
    assert_eq!(b.get(1).unwrap().acceptance.len(), 3);
    let answer = |item: u32, status| AcceptanceResult {
        item,
        status,
        ..Default::default()
    };
    let answered = |answers: Vec<AcceptanceResult>, concerns: &[&str]| TaskReport {
        acceptance: answers,
        ..report(concerns)
    };
    let rule = ReviewRule::plain(true);
    let w1 = worker("w1", "frontend");
    b.claim(1, &w1, &roles(), 2).unwrap();

    // Told of the answers (strict): done needs each criterion answered as
    // passed. The refusal says which did not and what the honest outcome
    // is, and changes nothing.
    let refusal = |b: &mut Board, answers: Vec<AcceptanceResult>| {
        let e = b
            .finish_as(
                1,
                answered(answers, &[]),
                Outcome::Done,
                true,
                &rule,
                &w1,
                3,
            )
            .unwrap_err();
        assert_eq!(e.code(), "invalid_arguments");
        e.to_string()
    };
    assert_eq!(
        refusal(&mut b, vec![]),
        "Not every acceptance criterion of task 1 passed: criteria 1, 2 and 3 are not answered. \
         Outcome \"done\" needs each one answered as passed, by its number (acceptance: \
         [{\"item\": 1, \"status\": \"passed\", \"note\": \"what showed it\"}, …]). When one \
         did not pass, the honest outcome is \"doneWithConcerns\", with your concerns, or \
         \"failed\"."
    );
    let e = refusal(&mut b, vec![answer(3, Failed), answer(1, Passed)]);
    assert!(
        e.starts_with(
            "Not every acceptance criterion of task 1 passed: criterion 3 failed; criterion 2 \
             is not answered. "
        ),
        "{e}"
    );
    let e = refusal(
        &mut b,
        vec![answer(1, Blocked), answer(2, NotRun), answer(3, Passed)],
    );
    assert!(
        e.contains(" passed: criterion 1 was blocked; criterion 2 was not run. "),
        "{e}"
    );
    assert_eq!(b.get(1).unwrap().status, TaskStatus::Claimed);
    assert!(b.get(1).unwrap().result.is_none());

    // Their shape is checked for everybody: a number the task has, each
    // once; a task without criteria takes no answers.
    for strict in [true, false] {
        for (answers, said) in [
            (
                vec![answer(4, Passed)],
                "Task 1 has 3 acceptance criteria, numbered 1 to 3: there is no criterion 4.",
            ),
            (
                vec![answer(0, Passed)],
                "Task 1 has 3 acceptance criteria, numbered 1 to 3: there is no criterion 0.",
            ),
            (
                vec![answer(2, Passed), answer(2, Failed)],
                "Criterion 2 is answered twice: answer each one once.",
            ),
        ] {
            let e = b
                .finish_as(
                    1,
                    answered(answers, &[]),
                    Outcome::Failed,
                    strict,
                    &rule,
                    &w1,
                    3,
                )
                .unwrap_err();
            assert_eq!(
                (e.code(), e.to_string().as_str()),
                ("invalid_arguments", said)
            );
        }
    }
    let w5 = worker("w5", "frontend");
    b.claim(5, &w5, &roles(), 2).unwrap();
    let e = b
        .finish_as(
            5,
            answered(vec![answer(1, Passed)], &[]),
            Outcome::Done,
            false,
            &rule,
            &w5,
            3,
        )
        .unwrap_err();
    assert_eq!(
        e.to_string(),
        "Task 5 has no acceptance criteria: leave acceptance out."
    );
    // Without criteria, done is done as before.
    let c = b
        .finish_as(5, report(&[]), Outcome::Done, true, &rule, &w5, 4)
        .unwrap();
    assert_eq!(c.task.status, TaskStatus::Review);

    // Done with concerns is always honest: kept with the answers, in
    // order, each note cleaned, nothing else a caller sent.
    let mut slow = answer(3, Failed);
    let took = format!("Took {} s", "9".repeat(800));
    slow.note = format!("  {took}\n");
    slow.extra = [("by".to_string(), json!("w1"))].into();
    let c = b
        .finish_as(
            1,
            answered(
                vec![slow, answer(1, Passed), answer(2, Passed)],
                &["Criterion 3 is slow"],
            ),
            Outcome::DoneWithConcerns,
            true,
            &rule,
            &w1,
            4,
        )
        .unwrap();
    assert_eq!(c.task.status, TaskStatus::Review);
    let kept = &c.task.result.as_ref().unwrap().acceptance;
    assert_eq!(
        kept.iter().map(|a| (a.item, a.status)).collect::<Vec<_>>(),
        [(1, Passed), (2, Passed), (3, Failed)]
    );
    assert_eq!(kept[2].note, took, "whole");
    assert!(kept.iter().all(|a| a.extra.is_empty()));
    // So is failed.
    let w2 = worker("w2", "frontend");
    b.claim(2, &w2, &roles(), 5).unwrap();
    let c = b
        .finish_as(
            2,
            answered(vec![answer(1, Blocked)], &[]),
            Outcome::Failed,
            true,
            &rule,
            &w2,
            6,
        )
        .unwrap();
    assert_eq!(c.task.status, TaskStatus::Failed);
    // A concern said with done makes it done with concerns: honest too.
    let w3 = worker("w3", "frontend");
    b.claim(3, &w3, &roles(), 7).unwrap();
    let c = b
        .finish_as(
            3,
            answered(vec![answer(1, Failed)], &["1 fails on Safari"]),
            Outcome::Done,
            true,
            &rule,
            &w3,
            8,
        )
        .unwrap();
    assert!(logged(
        &c.task,
        "status",
        "claimed → review (with concerns)"
    ));
    // Every criterion passed: done.
    let w4 = worker("w4", "frontend");
    b.claim(4, &w4, &roles(), 9).unwrap();
    let all = vec![answer(2, Passed), answer(3, Passed), answer(1, Passed)];
    let c = b
        .finish_as(
            4,
            answered(all, &[]),
            Outcome::Done,
            true,
            &ReviewRule::plain(false),
            &w4,
            10,
        )
        .unwrap();
    assert_eq!(c.task.status, TaskStatus::Done);
    // A finisher never told of the answers finishes as before.
    let w6 = worker("w6", "frontend");
    b.claim(6, &w6, &roles(), 11).unwrap();
    let c = b
        .finish_with(
            6,
            report(&[]),
            Outcome::Done,
            &ReviewRule::plain(false),
            &w6,
            12,
        )
        .unwrap();
    assert_eq!(c.task.status, TaskStatus::Done);
    assert!(c.task.result.as_ref().unwrap().acceptance.is_empty());

    // What stays unmet, in a sentence each.
    assert!(unmet(2, &[answer(2, Passed), answer(1, Passed)]).is_empty());
    assert!(unmet(0, &[]).is_empty());
    assert_eq!(
        unmet(4, &[answer(2, Failed)]),
        ["criterion 2 failed", "criteria 1, 3 and 4 are not answered"]
    );
    assert_eq!(unmet(1, &[]), ["criterion 1 is not answered"]);
    // Kept as written; a status a newer version writes never reads as
    // passed; a request's status is one of four.
    assert_eq!(
        serde_json::to_value(answer(1, NotRun)).unwrap(),
        json!({"item": 1, "status": "notRun"})
    );
    let read: AcceptanceResult =
        serde_json::from_value(json!({"item": 2, "status": "waived", "by": "x"})).unwrap();
    assert_eq!(
        (read.status, read.extra["by"].clone()),
        (NotRun, json!("x"))
    );
    assert_eq!(AcceptanceStatus::parse(" notRun "), Some(NotRun));
    for other in ["pass", "not_run", "Passed", ""] {
        assert_eq!(AcceptanceStatus::parse(other), None, "{other}");
    }
}

#[test]
fn a_task_keeps_where_its_work_started_and_ended() {
    let (a, b, c, d) = (
        "a".repeat(40),
        "b".repeat(40),
        "c".repeat(40),
        "d".repeat(40),
    );
    let mut board = Board::new("/p");
    let id = board
        .create(draft("Form", "frontend"), &lead(), &roles(), 1)
        .unwrap()
        .task
        .id;
    // Only for the session that holds it.
    assert!(board
        .start_work(id, "s-fe", Some(a.clone()), false)
        .is_none());
    board.assign(id, "s-fe", &role_ref("frontend"), 2).unwrap();
    assert!(board
        .start_work(id, "s-other", Some(a.clone()), false)
        .is_none());
    // Never an id git would not have given.
    assert!(board
        .start_work(id, "s-fe", Some("HEAD".into()), false)
        .is_none());
    let t = board.start_work(id, "s-fe", Some(a.clone()), true).unwrap();
    let w = t.work.unwrap();
    assert_eq!(
        (w.base.as_deref(), w.head, w.shared),
        (Some(a.as_str()), None, true)
    );
    // Once: a second read in the same round changes nothing.
    assert!(board
        .start_work(id, "s-fe", Some(b.clone()), false)
        .is_none());
    // Its end; its start stays.
    let t = board.end_work(id, Some(b.clone()), true, true).unwrap();
    let w = t.work.unwrap();
    assert_eq!(w.base.as_deref(), Some(a.as_str()));
    assert_eq!((w.head.as_deref(), w.dirty), (Some(b.as_str()), true));
    // A later round goes on from the same base, and its end replaces
    // the last one (one that could not be read is none).
    board.release("s-fe", "test", 3);
    board.assign(id, "s-fe2", &role_ref("frontend"), 4).unwrap();
    assert!(board
        .start_work(id, "s-fe2", Some(c.clone()), false)
        .is_none());
    let w = board.end_work(id, None, false, true).unwrap().work.unwrap();
    assert_eq!(
        (w.base.as_deref(), w.head, w.dirty),
        (Some(a.as_str()), None, false)
    );

    // A task first handed out before Mother Claude kept this gets no
    // base: one taken later would leave its first rounds out.
    let old = board
        .create(draft("Old", "frontend"), &lead(), &roles(), 5)
        .unwrap()
        .task
        .id;
    board
        .assign(old, "s-fe2", &role_ref("frontend"), 6)
        .unwrap();
    board.release("s-fe2", "test", 7);
    board.get_mut(old).unwrap().work = None;
    board
        .assign(old, "s-fe3", &role_ref("frontend"), 8)
        .unwrap();
    assert!(board
        .start_work(old, "s-fe3", Some(c.clone()), false)
        .is_none());

    // A role on another computer: the range of its first result for
    // the task, then each later result's commit, from the same base.
    let far = board
        .create(draft("Far", "backend"), &lead(), &roles(), 9)
        .unwrap()
        .task
        .id;
    board.assign(far, "s-be", &role_ref("backend"), 10).unwrap();
    let landed = |tip: &str, base: &str| RemoteWork {
        machine: "m-b".into(),
        machine_name: "B".into(),
        branch: Some("mother-claude/b/shop/backend".into()),
        tip: Some(tip.to_string()),
        base: Some(base.to_string()),
        commits: 1,
        files: 1,
        at: 11,
        ..Default::default()
    };
    let w = board
        .set_remote(far, landed(&b, &a), 11)
        .unwrap()
        .work
        .unwrap();
    assert_eq!(
        (w.base.as_deref(), w.head.as_deref()),
        (Some(a.as_str()), Some(b.as_str()))
    );
    assert!(
        !w.shared && !w.dirty,
        "its own worktree there; the commit holds it all"
    );
    let w = board
        .set_remote(far, landed(&d, &c), 12)
        .unwrap()
        .work
        .unwrap();
    assert_eq!(
        (w.base.as_deref(), w.head.as_deref()),
        (Some(a.as_str()), Some(d.as_str()))
    );
    // Its work still on its way when the task was done: the range
    // comes with the commit.
    let late = board
        .create(draft("Late", "backend"), &lead(), &roles(), 12)
        .unwrap()
        .task
        .id;
    board
        .assign(late, "s-be2", &role_ref("backend"), 12)
        .unwrap();
    let on_its_way = RemoteWork {
        tip: None,
        base: None,
        note: Some("Its work is still on its way".into()),
        ..landed(&b, &a)
    };
    assert_eq!(board.set_remote(late, on_its_way, 12).unwrap().work, None);
    let w = board
        .set_remote(late, landed(&d, &c), 13)
        .unwrap()
        .work
        .unwrap();
    assert_eq!(
        (w.base.as_deref(), w.head.as_deref()),
        (Some(c.as_str()), Some(d.as_str()))
    );
    // In place nothing came here: it ends where that computer read its
    // folder, and starts where it read it at the hand-out.
    let near = board
        .create(draft("Near", "backend"), &lead(), &roles(), 13)
        .unwrap()
        .task
        .id;
    board
        .assign(near, "s-be3", &role_ref("backend"), 13)
        .unwrap();
    board.start_work(near, "s-be3", Some(c.clone()), false);
    let there = RemoteWork {
        in_place: true,
        folder: Some(r"C:\work\api".into()),
        base: None,
        uncommitted: true,
        ..landed(&b, &a)
    };
    let w = board.set_remote(near, there, 14).unwrap().work.unwrap();
    assert_eq!(
        (w.base.as_deref(), w.head.as_deref(), w.dirty),
        (Some(c.as_str()), Some(b.as_str()), true)
    );
    // A folder there with no commit (or no repository) ends nowhere.
    let bare = board
        .create(draft("Bare", "backend"), &lead(), &roles(), 15)
        .unwrap()
        .task
        .id;
    let no_git = RemoteWork {
        in_place: true,
        tip: None,
        base: None,
        no_git: true,
        ..landed(&b, &a)
    };
    assert_eq!(board.set_remote(bare, no_git, 16).unwrap().work, None);
    // Kept as written, and a board without it reads as before.
    let text = serde_json::to_string(board.get(id).unwrap()).unwrap();
    assert!(
        text.contains(&format!(r#""work":{{"base":"{a}","shared":true}}"#)),
        "{text}"
    );
    let plain = serde_json::to_string(board.get(bare).unwrap()).unwrap();
    assert!(!plain.contains("\"work\""), "{plain}");
    assert!(plain.contains(r#""noGit":true"#), "{plain}");
}

#[test]
fn a_task_keeps_the_code_it_starts_from_through_its_hand_outs() {
    let (old, new, head, merged) = (
        "a".repeat(40),
        "b".repeat(40),
        "c".repeat(40),
        "d".repeat(40),
    );
    let start = |tip: &str, commands: &[&str]| Start {
        tip: tip.into(),
        from: old.clone(),
        commands: commands.iter().map(|c| c.to_string()).collect(),
        ..Default::default()
    };
    let mut b = Board::new("/p");
    b.create(draft("Form", "frontend"), &lead(), &roles(), 1)
        .unwrap();
    let merge = format!("git merge --no-edit {new}");
    let begin = Begin {
        base: None,
        shared: false,
        start: Some(start(&new, &[&merge])),
    };
    assert!(b.begin(1, "s-fe", begin.clone(), 2).is_none(), "not held");
    b.assign(1, "s-fe", &role_ref("frontend"), 2).unwrap();
    let t = b.begin(1, "s-fe", begin.clone(), 2).unwrap();
    assert_eq!(t.start.as_ref().unwrap().commands, [merge.as_str()]);
    assert_eq!(t.work, None, "the merge says where its work starts");
    assert!(logged(&t, "start", "from bbbbbbbbbbbb"));
    // It ran them; its session starts again and is told no more of them.
    assert!(b
        .still_to_run(1, Vec::new())
        .unwrap()
        .start
        .unwrap()
        .commands
        .is_empty());
    // Given back and taken again: it began where it first did.
    b.release("s-fe", "test", 3);
    b.assign(1, "s-fe2", &role_ref("frontend"), 4).unwrap();
    let again = Begin {
        start: Some(Start {
            from: head.clone(),
            ..start(&new, &[])
        }),
        ..begin
    };
    let t = b.begin(1, "s-fe2", again, 4).unwrap();
    assert_eq!(t.start.as_ref().unwrap().from, old);
    // Finished: the merge said where it began, once.
    b.end_work(1, Some(head.clone()), false, false);
    let t = b.began_at(1, &merged, false).unwrap();
    assert_eq!(t.work.as_ref().unwrap().base.as_deref(), Some(&*merged));
    let t = b.began_at(1, &old, false).unwrap();
    assert_eq!(t.work.as_ref().unwrap().base.as_deref(), Some(&*merged));
    let t = b.began_at(1, &old, true).unwrap();
    assert_eq!(t.work.as_ref().unwrap().base.as_deref(), Some(&*old));
    // What is kept apart is in its history; it reads as written.
    let set_aside = [
        "git add --update",
        "git commit -m x",
        "git branch mother-claude/kept/frontend-1",
        "git reset --hard bbbb",
    ];
    let t = b
        .begin(
            1,
            "s-fe2",
            Begin {
                start: Some(start(&new, &set_aside)),
                ..Default::default()
            },
            5,
        )
        .unwrap();
    assert!(logged(
        &t,
        "start",
        "from bbbbbbbbbbbb; its role's worktree held other work, which is kept on \
         mother-claude/kept/frontend-1"
    ));
    let text = serde_json::to_string(&b).unwrap();
    assert_eq!(serde_json::from_str::<Board>(&text).unwrap(), b);
}

#[test]
fn a_roles_finished_work_stands_until_it_is_merged() {
    let mut b = Board::new("/p");
    let at = |n: u64| format!("{n:040}");
    let states = [
        (TaskStatus::Review, None),
        (TaskStatus::Done, None),
        (TaskStatus::Done, Some(MergeState::Waiting)),
        (TaskStatus::Done, Some(MergeState::Found)),
        (TaskStatus::Done, Some(MergeState::Said)),
        (TaskStatus::Failed, None),
        (TaskStatus::Cancelled, None),
        (TaskStatus::Todo, None),
    ];
    for (n, (status, merge)) in states.into_iter().enumerate() {
        let id = n as u64 + 1;
        b.create(draft("Part", "frontend"), &lead(), &roles(), 1)
            .unwrap();
        let t = b.get_mut(id).unwrap();
        t.status = status;
        t.round_started_at = Some(id as i64);
        t.work = Some(Work {
            head: Some(at(id)),
            ..Default::default()
        });
        t.merge = merge.map(|state| Merge {
            state,
            commit: at(id),
            ..Default::default()
        });
    }
    // In review, done and not merged — or done before anybody followed
    // that: never work that was turned down, or that is merged.
    assert_eq!(b.standing("frontend"), [at(1), at(2), at(3)]);
    assert!(b.standing("backend").is_empty());
    // Its worktree is as the last task it was handed left it.
    assert!(b.last_of_role(8, "frontend") && !b.last_of_role(7, "frontend"));
    b.create(draft("New", "frontend"), &lead(), &roles(), 9)
        .unwrap();
    assert!(!b.last_of_role(9, "frontend"), "never handed out");
}

/// The other work of a board as a role's tasks go by it: whose it is and how
/// far from being the team's.
#[test]
fn the_other_work_of_a_board_says_whose_it_is_and_how_far_it_is() {
    let mut b = Board::new("/p");
    let at = |n: u64| format!("{n:040}");
    let stage = || crate::orchestration::board::ReviewState {
        stage: "check".into(),
        ..Default::default()
    };
    use OtherState::*;
    let states = [
        (TaskStatus::Review, true, Open),
        (TaskStatus::Todo, true, Open),
        (TaskStatus::InProgress, false, Open),
        (TaskStatus::Review, false, Waiting),
        (TaskStatus::Done, true, Accepted),
        (TaskStatus::Cancelled, true, Dropped),
        (TaskStatus::Failed, false, Dropped),
    ];
    for (n, (status, at_stage, _)) in states.into_iter().enumerate() {
        let id = n as u64 + 1;
        b.create(draft("Part", "frontend"), &lead(), &roles(), 1)
            .unwrap();
        let t = b.get_mut(id).unwrap();
        t.status = status;
        t.round_started_at = Some(id as i64);
        t.review = at_stage.then(stage);
        t.work = Some(Work {
            head: Some(at(id)),
            ..Default::default()
        });
    }
    // One that is handed out now, one that never finished, one that changed
    // nothing: none of them is work.
    for work in [
        None,
        Some(Work::default()),
        Some(Work {
            base: Some(at(70)),
            head: Some(at(70)),
            ..Default::default()
        }),
    ] {
        let t = b.create(draft("Part", "backend"), &lead(), &roles(), 2);
        let id = t.unwrap().task.id;
        b.get_mut(id).unwrap().work = work;
    }
    let of = |id: u64, mine: bool| Other {
        task: id,
        commit: at(id),
        mine,
        state: states[id as usize - 1].2,
    };
    let all = |mine: bool| (1..=7).map(|id| of(id, mine)).collect::<Vec<_>>();
    assert_eq!(b.others("backend", 8), all(false));
    assert_eq!(b.others("frontend", 3), {
        let mut all = all(true);
        all.remove(2);
        all
    });
    // What stays under the role's next task, and what its worktree shows.
    assert_eq!(b.standing("frontend"), [at(4), at(5)]);
    assert!(b.shown_by(7, "frontend") && !b.shown_by(4, "frontend"));
}

/// A task handed out again where it was goes on from where it began, on what
/// stood there then; with commands to run it begins there anew. What its role
/// is to move is told for where its worktree is.
#[test]
fn a_task_handed_out_again_begins_where_it_did_or_anew() {
    let mut b = Board::new("/p");
    let at = |n: u64| format!("{n:040}");
    b.create(draft("Form", "frontend"), &lead(), &roles(), 1)
        .unwrap();
    b.assign(1, "s-fe", &role_ref("frontend"), 2).unwrap();
    let other = |n: u64| Apart {
        task: n,
        commit: at(n),
    };
    let start = |from: u64, stays: Option<u64>, apart: &[u64], commands: &[&str]| Begin {
        start: Some(Start {
            tip: at(90),
            from: at(from),
            stays: stays.map(at),
            apart: apart.iter().map(|n| other(*n)).collect(),
            commands: commands.iter().map(|c| c.to_string()).collect(),
            ..Default::default()
        }),
        ..Default::default()
    };
    let t = b.begin(1, "s-fe", start(5, Some(4), &[7], &["git x"]), 2);
    assert_eq!(t.unwrap().start.unwrap().given_at(), at(5));
    let t = b
        .begin(1, "s-fe", start(6, Some(6), &[7, 8], &[]), 3)
        .unwrap();
    let s = t.start.unwrap();
    assert_eq!((s.from.clone(), s.stays.clone()), (at(5), Some(at(4))));
    assert_eq!(s.apart, [other(7), other(8)]);
    let t = b.begin(1, "s-fe", start(6, None, &[8], &["git y"]), 4);
    let s = t.unwrap().start.unwrap();
    assert_eq!((s.from.clone(), s.stays.clone()), (at(6), None));
    assert_eq!(s.apart, [other(8)]);

    // Its own commits are to leave other work: from where it is now.
    let t = b.moves_off(1, &at(9), vec!["git z".into()]).unwrap();
    let s = t.start.unwrap();
    assert_eq!((s.given_at(), s.from.as_str()), (&*at(9), &*at(6)));
    let t = b.moves_off(1, &at(6), vec!["git z".into()]).unwrap();
    assert_eq!(t.start.as_ref().unwrap().at, None);
    // What its finished work brings along is read again at each finish.
    b.end_work(1, Some(at(10)), false, false);
    let t = b.keep_along(1, vec![other(8), other(0)]).unwrap();
    assert_eq!(t.work.as_ref().unwrap().along.len(), 2);
    let text = serde_json::to_string(&b).unwrap();
    assert_eq!(serde_json::from_str::<Board>(&text).unwrap(), b);
    let t = b.end_work(1, Some(at(11)), false, false).unwrap();
    assert!(t.work.unwrap().along.is_empty());
}
