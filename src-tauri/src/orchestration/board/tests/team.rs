//! A task for a whole team, and the goal it becomes there.

use super::*;

fn pay() -> ForTeam {
    ForTeam {
        id: "tm_pay".into(),
        label: "shop-pay".into(),
        ..Default::default()
    }
}

fn for_pay(title: &str, on: Vec<u64>) -> TaskDraft {
    TaskDraft {
        title: title.into(),
        goal: "Pay by card.".into(),
        team: Some("shop-pay".into()),
        for_team: Some(pay()),
        depends_on: on,
        ..Default::default()
    }
}

#[test]
fn a_teams_task_waits_as_any_does_then_for_the_team() {
    let (mut b, roles) = (Board::default(), roles());
    let user = user();
    let contract = draft("The contract", "backend");
    b.create(contract, &lead(), &roles, 1).unwrap();
    let t = b
        .create(for_pay("Pay", vec![1]), &lead(), &roles, 2)
        .unwrap()
        .task;
    assert_eq!(t.for_whom().as_deref(), Some("the shop-pay team"));
    assert_eq!(t.wait.as_ref().unwrap().kind, WaitKind::Deps);
    assert!(b.taken_by_team(9, 1, 3).is_none());
    // Its turn: nobody of this team starts it.
    b.assign(1, "s1", &role_ref("backend"), 3).unwrap();
    let done = TaskPatch {
        status: Some(TaskStatus::Done),
        ..Default::default()
    };
    b.update(1, done.clone(), &user, &roles, 4).unwrap();
    b.settle(5);
    let t = b.get(2).unwrap().clone();
    assert_eq!(t.wait.as_ref().unwrap().kind, WaitKind::Team);
    assert_eq!(
        t.blocked.as_deref(),
        Some("Goes to the shop-pay team next.")
    );
    for r in &roles {
        assert!(!t.is_for(r) && b.next_for(r).is_none(), "{}", r.id);
    }
    let me = worker("s1", "backend");
    let e = b.claim(2, &me, &roles, 6).unwrap_err().to_string();
    assert_eq!(
        e,
        "Task 2 is for the shop-pay team, not for a role of this team."
    );
    // On its board: said once.
    let c = b.taken_by_team(2, 3, 7).expect("handed to it");
    assert!(c.kinds.is_empty());
    assert_eq!(
        c.task.blocked.as_deref(),
        Some("With the shop-pay team: its goal 3.")
    );
    assert_eq!(c.task.wait.as_ref().unwrap().on, [3]);
    assert!(b.taken_by_team(2, 3, 8).is_none());
    assert!(b.settle(9).is_empty(), "it waits on as it does");
    assert_eq!(b.team_tasks("tm_pay").len(), 1);
    assert!(b.team_tasks("tm_other").is_empty());

    // It is that team's: neither done, nor a role's, nor let go by hand.
    let refused = |b: &mut Board, p: TaskPatch| {
        let before = b.clone();
        let e = b.update(2, p, &user, &roles, 10).unwrap_err().to_string();
        assert_eq!(*b, before);
        e
    };
    assert!(refused(&mut b, done).starts_with("Task 2 is with the shop-pay team: it ends once"));
    let to_role = TaskPatch {
        role: Some("backend".into()),
        ..Default::default()
    };
    assert!(refused(&mut b, to_role).contains("cancel it, and write another for a role"));
    let unblock = TaskPatch {
        blocked: Some(String::new()),
        ..Default::default()
    };
    assert_eq!(
        refused(&mut b, unblock),
        "Task 2 is with the shop-pay team, and ends once that team hands its work over; cancel it \
         to take it back."
    );
    // Its packet may change, and it may be cancelled.
    let more = TaskPatch {
        goal: Some("Pay by card or invoice.".into()),
        ..Default::default()
    };
    b.update(2, more, &lead(), &roles, 11).unwrap();
    let cancel = TaskPatch {
        status: Some(TaskStatus::Cancelled),
        ..Default::default()
    };
    let c = b.update(2, cancel, &lead(), &roles, 12).unwrap();
    b.settle(13);
    assert!(b.get(2).unwrap().wait.is_none() && c.task.status.ended());
    assert!(b.team_tasks("tm_pay").is_empty());
}

#[test]
fn a_teams_task_says_only_what_a_goal_can() {
    let (mut b, roles) = (Board::default(), roles());
    b.create(draft("Mine", "backend"), &lead(), &roles, 1)
        .unwrap();
    b.assign(1, "s1", &role_ref("backend"), 3).unwrap();
    let refused = |b: &mut Board, d: TaskDraft, by: &Actor| {
        b.create(d, by, &roles, 2).unwrap_err().to_string()
    };
    let unknown = TaskDraft {
        for_team: None,
        ..for_pay("Pay", vec![])
    };
    assert_eq!(
        refused(&mut b, unknown, &lead()),
        "No team \"shop-pay\" works for this one."
    );
    let both = TaskDraft {
        role: Some("backend".into()),
        ..for_pay("Pay", vec![])
    };
    assert!(refused(&mut b, both, &lead()).contains("name one of them"));
    let files = TaskDraft {
        deliverables: vec!["docs/pay.md".into()],
        ..for_pay("Pay", vec![])
    };
    assert!(refused(&mut b, files, &lead()).contains("acceptance criteria"));
    let me = worker("s1", "backend");
    assert!(refused(&mut b, for_pay("Pay", vec![]), &me).starts_with("Only the lead"));
}

#[test]
fn a_task_of_the_leading_team_is_one_goal_here() {
    let mut b = Board::default();
    let shop = Actor::Leading("shop".into());
    let file = |b: &mut Board, task: u64, now: i64| {
        let from = GoalFrom {
            team: "tm_shop".into(),
            label: "shop".into(),
            task,
            packet: packet_sha("Pay", "Pay by card."),
            ..Default::default()
        };
        let draft = GoalDraft {
            title: "Pay".into(),
            brief: "Pay by card.".into(),
            from: Some(from),
            ..Default::default()
        };
        b.create_goal(draft, &shop, &GoalRule::default(), now)
    };
    let g = file(&mut b, 7, 1).unwrap().goal;
    assert_eq!(
        (g.status, g.created_by.as_str()),
        (GoalStatus::Planning, "the shop team")
    );
    assert!(!g.by_user());
    let e = file(&mut b, 7, 2).unwrap_err().to_string();
    assert_eq!(e, "Goal 1 is that task already.");
    assert_eq!(file(&mut b, 8, 3).unwrap().goal.id, 2);
    assert_eq!(b.goal_from("tm_shop", 7).unwrap().id, 1);
    assert!(b.goal_from("tm_other", 7).is_none());
    // It says something else now.
    let c = b
        .from_changed(1, "Pay", "Pay by invoice.", &shop, 4)
        .unwrap();
    assert!(c.is(GoalChangeKind::Edited));
    let from = b.goal(1).unwrap().from.clone().unwrap();
    assert_eq!(from.packet, packet_sha("Pay", "Pay by invoice."));
    assert_eq!((from.task, from.team.as_str()), (7, "tm_shop"));
    // Ended, it is still that task: none is made again.
    let cancel = GoalPatch {
        status: Some(GoalStatus::Cancelled),
        ..Default::default()
    };
    b.update_goal(1, cancel, &shop, &GoalRule::default(), 5)
        .unwrap();
    assert!(file(&mut b, 7, 6).is_err());
    assert_eq!(b.goals_from("tm_shop").len(), 1);
    // As a board keeps it.
    let text = serde_json::to_string(&b).unwrap();
    assert_eq!(serde_json::from_str::<Board>(&text).unwrap(), b);
}
