//! Goals in order: a goal that comes after others waits for them, and its
//! work starts from where theirs left the team's branch.

use super::*;

/// A rule whose approvals and closes read the team's branch at `base`.
fn at(base: &str) -> GoalRule {
    GoalRule {
        base: Some(base.into()),
        ..Default::default()
    }
}

fn after(ids: &[u64]) -> GoalPatch {
    GoalPatch {
        after: Some(ids.to_vec()),
        ..Default::default()
    }
}

fn closed(report: &str) -> GoalPatch {
    GoalPatch {
        status: Some(GoalStatus::Done),
        report: Some(report.into()),
        ..Default::default()
    }
}

#[test]
fn a_goal_after_another_waits_for_it_and_starts_from_where_it_left_off() {
    let mut b = Board::new("/p");
    let active = |title: &str, after: Vec<u64>| GoalDraft {
        status: Some(GoalStatus::Active),
        after,
        ..set(title)
    };
    b.create_goal(active("Login", vec![]), &user(), &at("aaa"), 1)
        .unwrap();
    // Set to come after goal 1: its plan is written and approved meanwhile.
    let made = b
        .create_goal(
            GoalDraft {
                after: vec![1, 1],
                ..set("Profile")
            },
            &user(),
            &at("aaa"),
            2,
        )
        .unwrap();
    assert_eq!(made.goal.after, vec![1], "each goal once");
    assert!(logged_goal(&made.goal, "comes after", "goal 1"));
    let t = b
        .create(
            TaskDraft {
                goal_id: Some(2),
                ..draft("Avatar", "frontend")
            },
            &lead(),
            &roles(),
            3,
        )
        .unwrap()
        .task;
    assert_eq!(t.wait.as_ref().unwrap().kind, WaitKind::Goal);
    // Approved while goal 1 is open: no base yet, and its task waits for
    // goal 1 now.
    let approved = b
        .update_goal(2, to(GoalStatus::Active), &user(), &at("bbb"), 4)
        .unwrap();
    assert_eq!(approved.goal.base, None, "its work has not started");
    assert_eq!(
        b.order_words(&approved).as_deref(),
        Some("It comes after goal 1: its tasks start once that goal is done.")
    );
    let settled = b.settle(4);
    assert_eq!(settled[0].kinds, vec![ChangeKind::Blocked]);
    let w = settled[0].task.wait.clone().unwrap();
    assert_eq!((w.kind, w.on, w.ended), (WaitKind::After, vec![1], vec![]));
    let text = "Waits for goal 1 to be done: its goal comes after it.";
    assert_eq!(settled[0].task.blocked.as_deref(), Some(text));
    // Never handed out, claimed or unblocked by hand meanwhile.
    assert_eq!(b.next_for(&role_ref("frontend")), None);
    let w1 = worker("w1", "frontend");
    assert_eq!(
        b.claim(t.id, &w1, &roles(), 5).unwrap_err().code(),
        "conflict"
    );
    let unblock = TaskPatch {
        blocked: Some(String::new()),
        ..Default::default()
    };
    let err = b.update(t.id, unblock, &lead(), &roles(), 5).unwrap_err();
    assert_eq!(
        err.to_string(),
        format!(
            "Task {} waits for goal 1 to be done, as its goal comes after it, and starts once it \
             is; or change what its goal comes after (team_goal after).",
            t.id
        )
    );
    assert_eq!(b.goal_rows()[1].after, vec![1]);
    // Goal 1 closed: goal 2's work starts here, where the team's branch is
    // now, and its task with it.
    let done = b
        .update_goal(1, closed("Shipped."), &user(), &at("ccc"), 6)
        .unwrap();
    assert_eq!(
        b.order_words(&done).as_deref(),
        Some("The work of goal 2, which comes after it, may start now.")
    );
    let g2 = b.goal(2).unwrap();
    assert_eq!(g2.base.as_deref(), Some("ccc"));
    assert!(logged_goal(g2, "may start", "goal 1 is done"));
    let settled = b.settle(6);
    assert_eq!(settled[0].kinds, vec![ChangeKind::Unblocked]);
    assert_eq!(settled[0].task.blocked, None);
    assert_eq!(b.next_for(&role_ref("frontend")).map(|t| t.id), Some(t.id));
    // Opened again later: the base it started from stays.
    b.update_goal(1, to(GoalStatus::Active), &user(), &at("ddd"), 7)
        .unwrap();
    b.update_goal(1, closed("Again."), &user(), &at("eee"), 8)
        .unwrap();
    assert_eq!(b.goal(2).unwrap().base.as_deref(), Some("ccc"));
}

fn logged_goal(g: &Goal, action: &str, detail: &str) -> bool {
    g.history
        .iter()
        .any(|h| h.action == action && h.detail.as_deref() == Some(detail))
}

#[test]
fn what_a_goal_comes_after_is_checked_before_anything_changes() {
    let mut b = Board::new("/p");
    for title in ["One", "Two", "Three"] {
        b.create_goal(set(title), &lead(), &GoalRule::default(), 1)
            .unwrap();
    }
    let rule = GoalRule::default();
    let mut refused = |id: u64, ids: &[u64]| {
        let before = b.clone();
        let err = b
            .update_goal(id, after(ids), &lead(), &rule, 2)
            .unwrap_err();
        assert_eq!(b, before, "nothing changed");
        (err.code(), err.to_string())
    };
    assert_eq!(
        refused(1, &[1]),
        (
            "invalid_arguments",
            "Goal 1 cannot come after itself.".into()
        )
    );
    assert_eq!(
        refused(1, &[9]),
        (
            "invalid_arguments",
            "No goal 9 on this board: a goal comes after goals already set.".into()
        )
    );
    let many: Vec<u64> = (1..=MAX_AFTER as u64 + 1).collect();
    assert_eq!(
        refused(1, &many),
        (
            "invalid_arguments",
            "A goal comes after at most 8 others.".into()
        )
    );
    b.update_goal(2, after(&[1]), &lead(), &rule, 3).unwrap();
    b.update_goal(3, after(&[2]), &lead(), &rule, 3).unwrap();
    let err = b
        .update_goal(1, after(&[3]), &lead(), &rule, 4)
        .unwrap_err();
    assert_eq!(
        err.to_string(),
        "That would be a cycle, which never starts: goal 1 → goal 3 → goal 2 → goal 1 (each \
         comes after the next)."
    );
    // A cancelled goal is never one to come after.
    b.update_goal(1, to(GoalStatus::Cancelled), &lead(), &rule, 5)
        .unwrap();
    let err = b
        .update_goal(3, after(&[1, 2]), &lead(), &rule, 6)
        .unwrap_err();
    assert_eq!(
        (err.code(), err.to_string()),
        (
            "conflict",
            "Goal 1 was cancelled: a goal does not come after a cancelled one. Open it again \
             first, or leave it out."
                .into()
        )
    );
    // The same order again changes nothing; none takes it away.
    let same = b.update_goal(3, after(&[2]), &lead(), &rule, 7).unwrap();
    assert!(!same.is(GoalChangeKind::Ordered));
    let freed = b.update_goal(3, after(&[]), &lead(), &rule, 8).unwrap();
    assert!(freed.is(GoalChangeKind::Ordered));
    assert!(freed.goal.after.is_empty());
    assert!(logged_goal(&freed.goal, "comes after", "no other goal"));
}

#[test]
fn a_cancelled_goal_holds_the_goals_after_it_until_the_lead_decides() {
    let mut b = Board::new("/p");
    let active = |title: &str, after: Vec<u64>| GoalDraft {
        status: Some(GoalStatus::Active),
        after,
        ..set(title)
    };
    b.create_goal(active("Login", vec![]), &user(), &at("aaa"), 1)
        .unwrap();
    let second = b
        .create_goal(active("Profile", vec![1]), &user(), &at("aaa"), 1)
        .unwrap();
    assert_eq!(second.goal.base, None, "set active, it still waits");
    let t = b
        .create(
            TaskDraft {
                goal_id: Some(2),
                ..draft("Avatar", "frontend")
            },
            &lead(),
            &roles(),
            2,
        )
        .unwrap()
        .task;
    assert_eq!(t.wait.as_ref().unwrap().kind, WaitKind::After);
    // Goal 1 cancelled: the task cannot start, and only the goal's change
    // says so (never a task's notice per task).
    let cancelled = b
        .update_goal(
            1,
            to(GoalStatus::Cancelled),
            &user(),
            &GoalRule::default(),
            3,
        )
        .unwrap();
    assert_eq!(
        b.order_words(&cancelled).as_deref(),
        Some(
            "The work of goal 2, which comes after it, cannot start now: open goal 1 again, or \
             change what goal 2 comes after (team_goal {\"id\": 2, \"after\": […]})."
        )
    );
    let settled = b.settle(3);
    assert_eq!(settled[0].kinds, vec![ChangeKind::Blocked], "never stuck");
    let w = settled[0].task.wait.clone().unwrap();
    assert_eq!((w.on, w.ended), (vec![1], vec![1]));
    assert_eq!(
        settled[0].task.blocked.as_deref(),
        Some(
            "Cannot start: its goal comes after goal 1, which was cancelled (open it again, or \
             change what its goal comes after)."
        )
    );
    assert_eq!(
        b.order_line(b.goal(2).unwrap()).as_deref(),
        Some(
            "It comes after goal 1, which was cancelled: its work cannot start until goal 1 is \
             open again and done, or it no longer comes after it (team_goal {\"id\": 2, \
             \"after\": []})."
        )
    );
    // Opened again: the task waits for it as before.
    let reopened = b
        .update_goal(1, to(GoalStatus::Active), &user(), &at("bbb"), 4)
        .unwrap();
    assert_eq!(
        b.order_words(&reopened).as_deref(),
        Some(
            "The work of goal 2, which comes after it, waits for it again: what of it has not \
             started starts once goal 1 is done."
        )
    );
    let settled = b.settle(4);
    let w = settled[0].task.wait.clone().unwrap();
    assert_eq!((w.on, w.ended), (vec![1], vec![]));
    // The lead takes the order away: goal 2's work starts now, from here.
    let freed = b
        .update_goal(2, after(&[]), &lead(), &at("ccc"), 5)
        .unwrap();
    assert_eq!(freed.goal.base.as_deref(), Some("ccc"));
    assert_eq!(b.order_words(&freed), None, "it waits for nothing");
    assert_eq!(b.settle(5)[0].kinds, vec![ChangeKind::Unblocked]);
}

#[test]
fn an_older_build_reads_a_goal_order_by_its_blocked_text() {
    let mut b = Board::new("/p");
    b.create_goal(set("Login"), &user(), &GoalRule::default(), 1)
        .unwrap();
    let profile = GoalDraft {
        status: Some(GoalStatus::Active),
        after: vec![1],
        ..set("Profile")
    };
    b.create_goal(profile, &user(), &GoalRule::default(), 1)
        .unwrap();
    b.create(
        TaskDraft {
            goal_id: Some(2),
            ..draft("Avatar", "frontend")
        },
        &lead(),
        &roles(),
        2,
    )
    .unwrap();
    // A kind of its own, and the text an older build holds the task by.
    let v = serde_json::to_value(&b).unwrap();
    assert_eq!(v["goals"][1]["after"], serde_json::json!([1]));
    assert_eq!(
        v["tasks"][0]["wait"],
        serde_json::json!({ "kind": "after", "on": [1] })
    );
    assert_eq!(
        v["tasks"][0]["blocked"],
        "Waits for goal 1 to be done: its goal comes after it."
    );
    let read: Board = serde_json::from_value(v).unwrap();
    assert_eq!(read, b);
    // A goal an older build wrote comes after nothing, and is written as
    // before.
    let old: Goal = serde_json::from_value(serde_json::json!({
        "id": 7, "title": "Old", "status": "active", "createdBy": "lead", "createdAt": 1,
        "updatedAt": 1
    }))
    .unwrap();
    assert!(old.after.is_empty());
    assert!(serde_json::to_value(&old).unwrap().get("after").is_none());
}

#[test]
fn an_ended_goal_an_open_one_comes_after_is_kept() {
    let mut b = Board::new("/p");
    b.create_goal(set("First"), &user(), &GoalRule::default(), 1)
        .unwrap();
    b.update_goal(1, closed("Done."), &user(), &GoalRule::default(), 2)
        .unwrap();
    let next = GoalDraft {
        after: vec![1],
        ..set("Next")
    };
    b.create_goal(next, &user(), &GoalRule::default(), 3)
        .unwrap();
    // Older ended goals fill the board past what it keeps.
    for id in 3..(3 + MAX_GOALS as u64) {
        b.goals.push(Goal {
            id,
            title: format!("Goal {id}"),
            status: GoalStatus::Done,
            ended_at: Some(10 + id as i64),
            ..Default::default()
        });
    }
    b.prune_goals();
    assert_eq!(b.goals.len(), MAX_GOALS);
    assert!(b.goal(1).is_some(), "goal 2 comes after it");
}
