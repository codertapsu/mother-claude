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

/// A board whose task 1 is for the shop-pay team, on that team's board as
/// its goal 3.
fn with_pay() -> Board {
    let mut b = Board::new("/p");
    b.create(for_pay("Pay", vec![]), &lead(), &crew(), 1)
        .unwrap();
    b.settle(2);
    b.taken_by_team(1, 3, 3).unwrap();
    b
}

/// What that team hands over as its goal ended at `at`.
fn hand(at: i64) -> HandOver {
    HandOver {
        ended_at: at,
        report: TaskReport {
            summary: "Cards pay".into(),
            branch: Some("mother-claude/shop-pay-1".into()),
            ..Default::default()
        },
        work: Some(("a".repeat(40), "b".repeat(40))),
        ..Default::default()
    }
}

#[test]
fn what_a_team_hands_over_goes_through_this_teams_review() {
    let rule = staged(&[("check", "checker"), ("final", "lead")]);
    let mut b = with_pay();
    b.keep_merges(true, 4);
    assert_eq!(b.get(1).unwrap().to_merge(), None);
    let c = b.handed_over(1, hand(10), &rule, 11).unwrap();
    assert_eq!(c.kinds, [ChangeKind::Review]);
    let t = &c.task;
    assert_eq!((t.status, t.blocked.as_deref()), (TaskStatus::Review, None));
    assert_eq!((t.wait.as_ref(), t.gate.as_ref()), (None, None));
    assert!(logged(t, "status", "todo → review"));
    assert_eq!(
        t.history.iter().rev().nth(1).unwrap().by,
        "the shop-pay team"
    );
    let st = t.stage().unwrap();
    assert_eq!((st.stage.as_str(), st.round), ("check", 1));
    assert_eq!(t.team.as_ref().unwrap().taken_at, Some(10));
    assert!(b.reviews_handed_over());
    // Once for each time its goal ends.
    let e = b.handed_over(1, hand(10), &rule, 12).unwrap_err();
    assert_eq!(e.code(), "conflict");
    // Its review is a role's, as of any task.
    let opened = b.open_review(1, &rule, 13);
    assert_eq!(opened.len(), 2);
    assert!(opened[0].task.title.contains("Pay"));
    let me = worker("s-c", "checker");
    b.claim(2, &me, &crew(), 14).unwrap();
    let c = b
        .review(1, changes("important", "No refund"), &me, &rule, 15)
        .unwrap();
    assert!(c.iter().any(|c| c.is(ChangeKind::Reopened)));
    // Sent back: it waits for that team again, and what it ended with is
    // not taken twice.
    b.settle(16);
    let t = b.get(1).unwrap().clone();
    assert_eq!(t.status, TaskStatus::Todo);
    assert_eq!(t.wait.as_ref().unwrap().kind, WaitKind::Team);
    assert_eq!(
        t.blocked.as_deref(),
        Some("With the shop-pay team: its goal 3.")
    );
    assert!(b.handed_over(1, hand(10), &rule, 17).is_err());
    // Its fixes go on at that stage, a round later; accepted at last, its
    // work waits for the lead's merge.
    let t = b.handed_over(1, hand(20), &rule, 21).unwrap().task;
    let st = t.stage().unwrap();
    assert_eq!((st.stage.as_str(), st.round), ("check", 2));
    b.open_review(1, &rule, 21);
    b.claim(3, &me, &crew(), 22).unwrap();
    b.review(1, verdict("approve"), &me, &rule, 22).unwrap();
    b.review(1, verdict("approve"), &lead(), &rule, 23).unwrap();
    b.settle(24);
    assert!(!b.reviews_handed_over());
    let t = b.get(1).unwrap();
    assert_eq!(t.status, TaskStatus::Done);
    assert_eq!(t.unmerged(), Some("b".repeat(40).as_str()));
}

#[test]
fn a_team_that_did_not_get_it_through_is_ruled_on_and_no_new_session_starts() {
    let mut rule = staged(&[("check", "checker")]);
    rule.max_rounds = 1;
    let mut b = with_pay();
    let me = worker("s-c", "checker");
    let ask = |b: &mut Board, at: i64| {
        b.handed_over(1, hand(at), &rule, at).unwrap();
        let review = b.open_review(1, &rule, at)[0].task.id;
        b.claim(review, &me, &crew(), at).unwrap();
        let all = b.review(1, changes("important", "Again"), &me, &rule, at + 1);
        let of_work = |c: &Change| c.task.id == 1;
        all.unwrap().into_iter().find(of_work).unwrap()
    };
    // Its rounds count as a role's do, without a new session of a role.
    for at in [10, 20] {
        let c = ask(&mut b, at);
        assert!(
            c.is(ChangeKind::Reopened) && !c.is(ChangeKind::Fresh),
            "{at}"
        );
        assert!(!c.task.review.as_ref().unwrap().fresh);
        b.settle(at + 2);
    }
    let c = ask(&mut b, 30);
    assert!(c.is(ChangeKind::RulingDue));
    assert_eq!(c.task.status, TaskStatus::Review);
    assert!(c.task.stage().unwrap().needs_ruling);
}

#[test]
fn work_that_is_not_here_is_the_leads_to_accept_unless_it_read_it_there() {
    let rule = staged(&[("check", "checker")]);
    let elsewhere = |reviewed: bool| HandOver {
        work: None,
        reviewed,
        ..hand(10)
    };
    // Reviewed where it is: done, and nothing to merge.
    let mut b = with_pay();
    b.keep_merges(true, 4);
    let c = b.handed_over(1, elsewhere(true), &rule, 11).unwrap();
    assert_eq!(c.kinds, [ChangeKind::Done]);
    b.settle(12);
    assert!(b.get(1).unwrap().merge.is_none());
    // Closed there without that: nobody here can read it but by its report.
    let mut b = with_pay();
    let c = b.handed_over(1, elsewhere(false), &rule, 11).unwrap();
    assert_eq!(c.kinds, [ChangeKind::Review]);
    assert!(c.task.stage().is_none());
    b.update(1, status(TaskStatus::Done), &lead(), &crew(), 12)
        .unwrap();
    assert_eq!(b.get(1).unwrap().status, TaskStatus::Done);
    // Given up there: failed here, until the lead wants it after all.
    let mut b = with_pay();
    let gave_up = HandOver {
        failed: true,
        ..elsewhere(false)
    };
    let c = b.handed_over(1, gave_up, &rule, 11).unwrap();
    assert_eq!(c.kinds, [ChangeKind::Failed]);
    b.update(1, status(TaskStatus::Todo), &lead(), &crew(), 12)
        .unwrap();
    b.settle(13);
    let t = b.get(1).unwrap();
    assert_eq!(t.wait.as_ref().unwrap().kind, WaitKind::Team);
    assert_eq!(t.team.as_ref().unwrap().taken_at, Some(10));
}

/// A board with goal 1, the shop team's task 7 (`code`: the application's
/// commit in this team's copy), its plan approved and its one task done.
fn worked_on(code: Option<&str>) -> Board {
    let mut b = Board::new("/p");
    let shop = Actor::Leading("shop".into());
    let from = GoalFrom {
        team: "tm_shop".into(),
        label: "shop".into(),
        task: 7,
        packet: packet_sha("Pay", ""),
        code: code.map(str::to_string),
        ..Default::default()
    };
    let goal = GoalDraft {
        from: Some(from),
        ..set("Pay")
    };
    b.create_goal(goal, &shop, &GoalRule::default(), 1).unwrap();
    let rule = GoalRule {
        base: Some("base0".into()),
        ..Default::default()
    };
    b.update_goal(1, to(GoalStatus::Active), &shop, &rule, 2)
        .unwrap();
    work_on(&mut b, 1, 3);
    b
}

/// Task `id` of goal 1, written and done by `impl-a`.
fn work_on(b: &mut Board, id: u64, at: i64) {
    let d = TaskDraft {
        goal_id: Some(1),
        ..draft("Cards", "impl-a")
    };
    assert_eq!(b.create(d, &lead(), &crew(), at).unwrap().task.id, id);
    let w = worker("s-a", "impl-a");
    b.claim(id, &w, &crew(), at).unwrap();
    let plain = ReviewRule::plain(false);
    b.finish_with(id, report(&[]), Outcome::Done, &plain, &w, at)
        .unwrap();
}

fn closing() -> GoalPatch {
    GoalPatch {
        status: Some(GoalStatus::Done),
        report: Some("Cards pay".into()),
        ..Default::default()
    }
}

#[test]
fn a_goal_handed_back_is_open_until_what_was_asked_is_done_or_ruled_on() {
    let rule = unstaged(true);
    let commit = "c".repeat(40);
    let mut b = worked_on(Some(&"a".repeat(40)));
    // A copy's goal ends with its own team's review.
    assert_eq!(rule.final_stages_for(b.goal(1).unwrap()).len(), 1);
    let over = GoalRule {
        final_review: true,
        finish: FinishStep::HandOver,
        ..Default::default()
    };
    let shop = Actor::Leading("shop".into());
    assert!(b.handed_back(1, "Again", &shop, 4).is_err(), "it is open");
    let approve = |b: &mut Board, at: i64| {
        b.open_final_review(1, &rule, Some(commit.clone()), at)
            .unwrap();
        b.review_goal(1, verdict("approve"), &lead(), &rule, None, at + 1)
            .unwrap();
    };
    approve(&mut b, 4);
    let c = b.update_goal(1, closing(), &lead(), &over, 6).unwrap();
    let f = c.goal.finish.as_ref().unwrap();
    assert_eq!(
        (f.step, f.commit.as_deref(), f.target.as_deref()),
        (FinishStep::HandOver, Some(commit.as_str()), None)
    );
    assert_eq!(
        c.goal.history.last().unwrap().detail.as_deref(),
        Some("its work at cccccccccccc goes to the team it is for, which reviews it")
    );
    // Back, with what is asked.
    let c = b.handed_back(1, "No refund yet.", &shop, 10).unwrap();
    assert!(c.is(GoalChangeKind::HandedBack) && c.is(GoalChangeKind::Status));
    let g = b.goal(1).unwrap();
    assert_eq!((g.status, g.ended_at), (GoalStatus::Active, None));
    assert!(g.finish.is_none());
    assert_eq!(g.asked_changes().unwrap().text, "No refund yet.");
    let e = b.update_goal(1, closing(), &lead(), &over, 11).unwrap_err();
    assert!(e.to_string().contains("asked for changes"), "{e}");
    // Nothing to change after all: the lead says why.
    let mut ruled = b.clone();
    let because = GoalPatch {
        ruling: Some(ruling("Refunds are another task")),
        ..closing()
    };
    let c = ruled.update_goal(1, because, &lead(), &over, 12).unwrap();
    assert!(c.goal.asked_changes().is_none());
    // Or it is done, and its own review reads it again.
    work_on(&mut b, 2, 12);
    let e = b.update_goal(1, closing(), &lead(), &over, 13).unwrap_err();
    assert!(e.to_string().contains("final review"), "{e}");
    approve(&mut b, 14);
    let g = b
        .update_goal(1, closing(), &lead(), &over, 16)
        .unwrap()
        .goal;
    assert!(g.asked_changes().is_none() && g.ended_at == Some(16));
    // As a board keeps it.
    b.handed_back(1, "Once more.", &shop, 20).unwrap();
    let text = serde_json::to_string(&b).unwrap();
    assert_eq!(serde_json::from_str::<Board>(&text).unwrap(), b);
}

#[test]
fn what_was_handed_over_goes_on_only_with_the_task_it_is() {
    let over = GoalRule {
        finish: FinishStep::HandOver,
        ..Default::default()
    };
    let shop = Actor::Leading("shop".into());
    let again = || to(GoalStatus::Active);
    let mut b = worked_on(Some(&"a".repeat(40)));
    b.update_goal(1, closing(), &lead(), &over, 6).unwrap();
    // Until it is handed over, its own team may go on with it: then there
    // is nothing to hand over yet.
    let mut own = b.clone();
    assert_eq!(own.hand(1, 5), None, "it ended later");
    own.update_goal(1, again(), &user(), &over, 7).unwrap();
    assert_eq!(own.hand(1, 6), None);
    // Handed over, however often that is tried: it is the shop team's.
    assert_eq!((b.hand(1, 6), b.hand(1, 6)), (Some(()), Some(())));
    let refused = |b: &mut Board, who: &Actor| {
        let before = b.clone();
        let e = b.update_goal(1, again(), who, &over, 8).unwrap_err();
        assert_eq!((e.code(), &*b), ("conflict", &before));
        e.to_string()
    };
    assert_eq!(
        refused(&mut b, &lead()),
        "Goal 1 was handed over to the shop team, whose task 7 it is: it goes on once that task \
         is sent back. Write to its lead about it: team_send, to: \"shop/lead\"."
    );
    assert_eq!(
        refused(&mut b, &user()),
        "Goal 1 was handed over to the shop team, whose task 7 it is: it goes on once that task \
         is sent back on that team's board."
    );
    // Sent back, it is this team's again, as often as it takes.
    b.handed_back(1, "No refund yet.", &shop, 9).unwrap();
    let g = b.goal(1).unwrap();
    assert!(g.with_leader().is_none() && g.from.as_ref().unwrap().handed.is_none());
    work_on(&mut b, 2, 10);
    b.update_goal(1, closing(), &lead(), &over, 11).unwrap();
    assert!(b.goal(1).unwrap().with_leader().is_none(), "not taken yet");
    b.hand(1, 11).unwrap();
    // Given up, or cancelled with its task: the same.
    let mut up = worked_on(None);
    let why = GoalPatch {
        report: Some("No provider takes it.".into()),
        ..to(GoalStatus::Cancelled)
    };
    up.update_goal(1, why, &lead(), &over, 6).unwrap();
    up.hand(1, 6).unwrap();
    assert_eq!(
        refused(&mut up, &user()),
        "Goal 1 was given up, and task 7 of the shop team failed with it: it goes on once that \
         task is opened again on that team's board."
    );
    let mut dropped = worked_on(None);
    dropped.drop_goal(1, &shop, 6).unwrap();
    assert_eq!(
        refused(&mut dropped, &user()),
        "Goal 1 was cancelled with task 7 of the shop team: it goes on once that task is opened \
         again on that team's board."
    );
    // As a board keeps it; and once that team is gone it is as any goal.
    let text = serde_json::to_string(&b).unwrap();
    assert_eq!(serde_json::from_str::<Board>(&text).unwrap(), b);
    b.link_gone("tm_shop", None, 12);
    assert_eq!(b.goal(1).unwrap().status, GoalStatus::Done);
    b.update_goal(1, again(), &user(), &over, 13).unwrap();
}

#[test]
fn a_goal_nobody_waits_for_any_more_is_as_any_other() {
    let open = |b: &mut Board| {
        let d = TaskDraft {
            goal_id: Some(1),
            ..draft("Refunds", "impl-a")
        };
        b.create(d, &lead(), &crew(), 4).unwrap();
    };
    // The leading team was removed: it goes on here.
    let mut b = worked_on(None);
    open(&mut b);
    b.link_gone("tm_other", None, 5);
    assert_eq!(b.goals_from("tm_shop").len(), 1);
    b.link_gone("tm_shop", None, 5);
    let g = b.goal(1).unwrap();
    assert_eq!(g.status, GoalStatus::Active);
    assert_eq!(g.from.as_ref().unwrap().label, "shop", "whose it was stays");
    assert!(b.goals_from("tm_shop").is_empty() && b.goal_from("tm_shop", 7).is_none());
    assert_eq!(b.get(2).unwrap().status, TaskStatus::Todo);
    // This one was: nobody does it, nor is a later team here given it.
    let mut b = worked_on(None);
    open(&mut b);
    let why = "The shop-pay team was removed before it was done.";
    b.link_gone("tm_shop", Some(why), 5);
    let g = b.goal(1).unwrap();
    assert_eq!(
        (g.status, g.report.as_deref()),
        (GoalStatus::Cancelled, Some(why))
    );
    assert!(g.with_leader().is_none() && b.goal_from("tm_shop", 7).is_none());
    assert_eq!(b.get(2).unwrap().status, TaskStatus::Cancelled);
    // What had ended stays as it ended.
    let mut b = worked_on(None);
    b.update_goal(1, closing(), &lead(), &GoalRule::default(), 6)
        .unwrap();
    b.link_gone("tm_shop", Some(why), 7);
    let g = b.goal(1).unwrap();
    assert_eq!(
        (g.status, g.report.as_deref()),
        (GoalStatus::Done, Some("Cards pay"))
    );
}

#[test]
fn a_dropped_goal_comes_back_where_it_was() {
    let shop = Actor::Leading("shop".into());
    // Its plan was approved: its work goes on.
    let mut b = worked_on(None);
    let g = b.drop_goal(1, &shop, 5).unwrap().goal;
    assert_eq!(g.status, GoalStatus::Cancelled);
    assert!(g.from.as_ref().unwrap().dropped);
    let g = b
        .handed_back(1, "Wanted after all.", &shop, 6)
        .unwrap()
        .goal;
    assert_eq!(g.status, GoalStatus::Active);
    assert!(!g.from.as_ref().unwrap().dropped);
    // It was not: it is planned again.
    let mut b = Board::default();
    let from = GoalFrom {
        team: "tm_shop".into(),
        task: 7,
        ..Default::default()
    };
    let goal = GoalDraft {
        from: Some(from),
        ..set("Pay")
    };
    b.create_goal(goal, &shop, &GoalRule::default(), 1).unwrap();
    b.drop_goal(1, &shop, 2).unwrap();
    let g = b
        .handed_back(1, "Wanted after all.", &shop, 3)
        .unwrap()
        .goal;
    assert_eq!(g.status, GoalStatus::Planning);
    // A goal that is nobody's task is never handed back.
    b.create_goal(set("Mine"), &lead(), &GoalRule::default(), 4)
        .unwrap();
    b.drop_goal(2, &user(), 5).unwrap();
    assert!(b.handed_back(2, "No", &shop, 6).is_err());
}

#[test]
fn in_a_repository_of_its_own_the_leading_lead_reads_the_goal_last() {
    let rule = unstaged(true);
    let mut b = worked_on(None);
    let ids = |b: &Board| -> Vec<String> {
        let stages = rule.final_stages_for(b.goal(1).unwrap());
        stages.into_iter().map(|s| s.id).collect()
    };
    assert_eq!(ids(&b), ["lead", "leading team"]);
    // Also when the team itself reviews nothing.
    let none = unstaged(false).final_stages_for(b.goal(1).unwrap());
    assert_eq!(none.len(), 1);
    let shop = Actor::Leading("shop".into());
    let head = "c".repeat(40);
    b.open_final_review(1, &rule, Some(head.clone()), 4)
        .unwrap();
    // Its own lead first; then only the leading one, or the user.
    let e = b
        .review_goal(1, verdict("approve"), &shop, &rule, None, 5)
        .unwrap_err();
    assert_eq!(e.code(), "denied");
    let c = b
        .review_goal(1, verdict("approve"), &lead(), &rule, None, 5)
        .unwrap();
    let r = c.goal.review.as_ref().unwrap();
    assert_eq!(
        (r.state, r.at.reviewer),
        (FinalState::Open, Reviewer::Leading)
    );
    assert_eq!(r.at.who(), "the lead of the team it is for");
    let e = b
        .review_goal(1, verdict("approve"), &lead(), &rule, None, 6)
        .unwrap_err();
    assert!(e.to_string().contains("Mother Claude asked them"), "{e}");
    let read = VerdictDraft {
        head: Some("d".repeat(40)),
        ..verdict("approve")
    };
    let e = b.review_goal(1, read, &shop, &rule, None, 6).unwrap_err();
    assert!(e.to_string().contains("task_diff with its team"), "{e}");
    // What it asks for is not the lead's to overrule; its own to take back.
    let ask = changes("important", "No refund");
    b.review_goal(1, ask, &shop, &rule, None, 7).unwrap();
    let over = VerdictDraft {
        ruling: Some(ruling("It is fine")),
        ..verdict("approve")
    };
    let e = b.review_goal(1, over, &lead(), &rule, None, 8).unwrap_err();
    assert!(
        e.to_string()
            .starts_with("The lead of the team it is for asked for changes"),
        "{e}"
    );
    let mut taken_back = b.clone();
    let c = taken_back
        .review_goal(1, verdict("approve"), &shop, &rule, None, 8)
        .unwrap();
    assert!(c.is(GoalChangeKind::Approved));
    // Its fixes are read by the one that asked.
    work_on(&mut b, 2, 9);
    let c = b.open_final_review(1, &rule, Some(head), 10).unwrap();
    let at = &c.goal.review.as_ref().unwrap().at;
    assert_eq!((at.reviewer, at.round), (Reviewer::Leading, 2));
    let c = b
        .review_goal(1, verdict("approve"), &shop, &rule, None, 11)
        .unwrap();
    assert!(c.is(GoalChangeKind::Approved));
}

#[test]
fn a_lead_says_why_it_gives_up_a_goal_another_team_waits_for() {
    let mut b = worked_on(None);
    let cancel = to(GoalStatus::Cancelled);
    let e = b
        .update_goal(1, cancel.clone(), &lead(), &GoalRule::default(), 5)
        .unwrap_err();
    assert!(
        e.to_string()
            .starts_with("Goal 1 is task 7 of the shop team, which waits for it"),
        "{e}"
    );
    let why = GoalPatch {
        report: Some("No card API".into()),
        ..cancel.clone()
    };
    let g = b.update_goal(1, why, &lead(), &GoalRule::default(), 6);
    assert_eq!(g.unwrap().goal.report.as_deref(), Some("No card API"));
    // The user need not, nor the lead of a goal of its own.
    let mut b = worked_on(None);
    b.update_goal(1, cancel.clone(), &user(), &GoalRule::default(), 6)
        .unwrap();
    b.create_goal(set("Mine"), &lead(), &GoalRule::default(), 7)
        .unwrap();
    b.update_goal(2, cancel, &lead(), &GoalRule::default(), 8)
        .unwrap();
}

#[test]
fn the_tasks_for_a_team_that_is_gone_fail() {
    let mut b = with_pay();
    b.create(for_pay("Refunds", vec![1]), &lead(), &crew(), 4)
        .unwrap();
    b.create(draft("Mine", "impl-a"), &lead(), &crew(), 4)
        .unwrap();
    let ours = std::collections::BTreeSet::from(["tm_pay".to_string()]);
    assert_eq!(b.teams_waited_for(), ours);
    assert!(b.team_gone("tm_other", 5).is_empty());
    let gone = b.team_gone("tm_pay", 6);
    assert_eq!(gone.len(), 2);
    for c in &gone {
        assert_eq!(c.kinds, [ChangeKind::Failed]);
        assert_eq!(
            (c.task.status, c.task.ended_at),
            (TaskStatus::Failed, Some(6))
        );
        assert!(c.task.wait.is_none() && c.task.blocked.is_none());
        assert_eq!(
            c.task.result.as_ref().unwrap().summary,
            "The shop-pay team is gone: it works for this one no more."
        );
    }
    assert!(b.teams_waited_for().is_empty());
    assert!(b.team_gone("tm_pay", 7).is_empty());
    assert_eq!(b.get(3).unwrap().status, TaskStatus::Todo);
    // Work it had handed over is here: it stays in review.
    let mut b = with_pay();
    b.handed_over(1, hand(10), &unstaged(true), 11).unwrap();
    assert!(b.team_gone("tm_pay", 12).is_empty());
}
