//! A task set aside until a time: who may, what it keeps, and how it comes
//! back.

use super::*;

const MIN: i64 = 60_000;

/// A board whose task 1 the session `w1` of the frontend role holds.
fn held() -> (Board, Actor) {
    let mut b = Board::new("/p");
    let w = worker("w1", "frontend");
    b.create(draft("Film", "frontend"), &lead(), &roles(), 1)
        .unwrap();
    b.claim(1, &w, &roles(), 2).unwrap();
    (b, w)
}

fn later(time: &str, note: &str) -> TaskPatch {
    TaskPatch {
        later: Some(time.into()),
        note: Some(note.to_string()).filter(|n| !n.is_empty()),
        ..Default::default()
    }
}

/// `patch` on task 1 by `who` at `now`.
fn put(b: &mut Board, patch: TaskPatch, who: &Actor, now: i64) -> Result<Change, BoardError> {
    b.update(1, patch, who, &roles(), now)
}

#[test]
fn a_time_is_read_as_a_person_writes_one_and_nothing_else() {
    let ms = |t: &str| match Later::read(t) {
        Ok(Later::In(ms)) => Some(ms / MIN),
        _ => None,
    };
    assert_eq!(ms("30m"), Some(30));
    assert_eq!(ms(" 2H "), Some(120));
    assert_eq!(ms("1h30m"), Some(90));
    assert_eq!(ms("1h 30m"), Some(90));
    assert_eq!(ms("1d"), Some(24 * 60));
    assert_eq!(ms("7d"), Some(7 * 24 * 60));
    assert_eq!(Later::read("Now"), Ok(Later::Now));
    // Too soon, too far, no unit, a unit twice or out of order, no time.
    for no in [
        "",
        "4m",
        "0m",
        "7d1m",
        "8d",
        "30",
        "m",
        "30s",
        "1m1h",
        "5m5m",
        "-30m",
        "later",
        "14:30",
        "99999999999999999999m",
        "٣٠m",
    ] {
        let e = Later::read(no).unwrap_err();
        assert!(e.contains("from \"5m\" to \"7d\""), "{no}: {e}");
    }
}

#[test]
fn its_holder_sets_a_task_aside_and_gets_it_back_at_its_time() {
    let (mut b, w) = held();
    let c = put(&mut b, later("30m", "the user's sign-off"), &w, 10).unwrap();
    assert!(c.is(ChangeKind::Aside) && !c.is(ChangeKind::Blocked));
    let t = &c.task;
    let until = 10 + 30 * MIN;
    assert_eq!(t.status, TaskStatus::Claimed, "it stays its holder's");
    assert_eq!(t.claimed_by.as_deref(), Some("w1"));
    let wait = t.aside().expect("set aside");
    assert_eq!(
        (wait.until, wait.note.as_deref()),
        (Some(until), Some("the user's sign-off"))
    );
    let text = format!("Set aside until {}: the user's sign-off", clock(until));
    assert_eq!(t.blocked.as_deref(), Some(text.as_str()));
    assert!(logged(t, "set aside", &text));
    assert!(
        t.progress.is_empty(),
        "said with its time, not a note of its own"
    );

    // Meanwhile it waits: nothing the board settles ends that, its holder is
    // asked for nothing, and it is not due.
    assert!(b.settle(20).is_empty());
    assert_eq!(b.ask_result(1, "w1", 20).unwrap_err().code(), "conflict");
    assert!(b.looks_due(until - 1).is_empty());
    assert_eq!(b.looks_due(until), [1]);

    // Its time comes: back with its holder, with the note.
    let c = b.look_again(1, until).unwrap();
    assert_eq!(c.kinds, [ChangeKind::LooksAgain]);
    assert_eq!(
        (c.actor.clone(), c.held_by.as_deref()),
        (Actor::System, Some("w1"))
    );
    let t = &c.task;
    assert!(!t.waits() && t.aside().is_none());
    assert_eq!(t.status, TaskStatus::Claimed);
    let look = t.look.as_ref().expect("what it waited for");
    assert_eq!(
        (look.until, look.note.as_str(), look.by.as_deref()),
        (until, "the user's sign-off", None)
    );
    assert_eq!(b.look_again(1, until).unwrap_err().code(), "conflict");
    // It is asked anew should it say nothing, and what it says ends the look.
    assert!(b.ask_result(1, "w1", until + 1).is_ok());
    let c = put(&mut b, later("2h", "the second one"), &w, until + 2).unwrap();
    assert!(c.task.look.is_none() && c.task.aside().is_some());
}

#[test]
fn it_is_looked_at_before_its_time_when_somebody_says_so() {
    for (who, by) in [(lead(), "lead (lead)"), (user(), "user (")] {
        let (mut b, w) = held();
        put(&mut b, later("1d", "a render"), &w, 10).unwrap();
        let c = put(&mut b, later("now", ""), &who, 20).unwrap();
        assert!(c.is(ChangeKind::LooksAgain));
        assert_eq!(c.held_by.as_deref(), Some("w1"));
        let look = c.task.look.as_ref().unwrap();
        assert!(look.by.as_deref().unwrap().starts_with(by), "{look:?}");
        assert_eq!(look.user_did, None, "it asked nothing of them");
        assert!(!c.task.waits());
    }
    // Its holder goes on itself: there is nothing to tell it.
    let (mut b, w) = held();
    put(&mut b, later("1d", "a render"), &w, 10).unwrap();
    let c = put(&mut b, later("now", ""), &w, 20).unwrap();
    assert!(c.is(ChangeKind::LooksAgain) && c.task.look.is_none() && !c.task.waits());
    // Unblocked by hand (an older page's button): the same.
    put(&mut b, later("1d", "a render"), &w, 30).unwrap();
    let unblock = TaskPatch {
        blocked: Some(String::new()),
        ..Default::default()
    };
    let c = put(&mut b, unblock, &user(), 40).unwrap();
    assert!(c.is(ChangeKind::LooksAgain) && !c.task.waits() && c.task.look.is_some());
    // One that is not set aside has nothing to end.
    assert_eq!(
        put(&mut b, later("now", ""), &w, 50).unwrap_err().code(),
        "conflict"
    );
}

#[test]
fn only_what_somebody_works_on_is_set_aside_and_for_a_reason() {
    let (mut b, w) = held();
    let code = |b: &mut Board, p: TaskPatch, who: &Actor| {
        let before = b.clone();
        let e = put(b, p, who, 5).unwrap_err();
        assert_eq!(*b, before, "what is refused changes nothing: {e}");
        e.code()
    };
    // Without what it waits for; with a time nobody can read.
    assert_eq!(code(&mut b, later("30m", ""), &w), "invalid_arguments");
    assert_eq!(
        code(&mut b, later("soon", "a render"), &w),
        "invalid_arguments"
    );
    // With a question, a status or a role: one thing at a time.
    let with = |f: &dyn Fn(&mut TaskPatch)| {
        let mut p = later("30m", "a render");
        f(&mut p);
        p
    };
    for p in [
        with(&|p| p.blocked = Some("Which one?".into())),
        with(&|p| p.status = Some(TaskStatus::Todo)),
    ] {
        assert_eq!(code(&mut b, p, &w), "invalid_arguments");
    }
    // By somebody else's session.
    assert_eq!(
        code(&mut b, later("30m", "x"), &worker("w2", "backend")),
        "denied"
    );
    // Working on it is said along the way.
    let c = put(
        &mut b,
        with(&|p| p.status = Some(TaskStatus::InProgress)),
        &w,
        6,
    )
    .unwrap();
    assert_eq!(c.task.status, TaskStatus::InProgress);
    assert!(c.task.aside().is_some());
    // The time alone may change, for the same reason.
    let c = put(&mut b, later("3h", ""), &lead(), 7).unwrap();
    assert_eq!(c.task.aside().unwrap().note.as_deref(), Some("a render"));

    // One that waits for an answer is not set aside from it.
    let (mut b, w) = held();
    let asks = TaskPatch {
        blocked: Some("Which voice?".into()),
        need: Some("decision".into()),
        ..Default::default()
    };
    put(&mut b, asks, &w, 5).unwrap();
    assert_eq!(code(&mut b, later("30m", "a render"), &w), "conflict");
    // Nor one nobody holds.
    let (mut b, _) = held();
    b.release("w1", "gone", 5);
    assert_eq!(code(&mut b, later("30m", "a render"), &lead()), "conflict");
}

#[test]
fn a_question_takes_the_place_of_the_time_and_an_end_of_both() {
    let (mut b, w) = held();
    put(&mut b, later("1d", "a render"), &w, 10).unwrap();
    let asks = TaskPatch {
        blocked: Some("It failed: again?".into()),
        need: Some("decision".into()),
        ..Default::default()
    };
    let c = put(&mut b, asks, &w, 20).unwrap();
    assert_eq!(c.task.wait.as_ref().unwrap().kind, WaitKind::Need);
    assert!(
        b.looks_due(i64::MAX).is_empty(),
        "its time says nothing any more"
    );
    assert_eq!(
        b.get(1).unwrap().blocked.as_deref(),
        Some("It failed: again?")
    );

    let (mut b, w) = held();
    put(&mut b, later("1d", "a render"), &w, 10).unwrap();
    let c = b
        .finish(1, report(&[]), Outcome::Done, false, &w, 20)
        .unwrap();
    assert_eq!(c.task.status, TaskStatus::Done);
    assert!(!c.task.waits() && c.task.look.is_none());
    let (mut b, w) = held();
    put(&mut b, later("1d", "a render"), &w, 10).unwrap();
    let c = put(&mut b, status(TaskStatus::Cancelled), &lead(), 20).unwrap();
    assert!(!c.task.waits(), "{:?}", c.task.blocked);
    assert!(b.looks_due(i64::MAX).is_empty());
}

#[test]
fn a_task_whose_session_is_gone_waits_for_its_time_all_the_same() {
    let (mut b, w) = held();
    put(&mut b, later("1h", "a render"), &w, 10).unwrap();
    let freed = b.release("w1", "its session is gone", 20);
    assert_eq!(freed[0].task.status, TaskStatus::Todo);
    assert!(freed[0].task.aside().is_some());
    assert!(b.settle(30).is_empty());
    assert_eq!(b.next_for(&role_ref("frontend")), None);
    let c = b.look_again(1, 10 + 60 * MIN).unwrap();
    assert_eq!((c.held_by, c.task.waits()), (None, false));
    let next = b.next_for(&role_ref("frontend")).unwrap();
    assert_eq!(
        next.look.as_ref().unwrap().note,
        "a render",
        "whoever gets it hears why"
    );

    // Given to another role, or back to the board, it goes on at once.
    let (mut b, w) = held();
    put(&mut b, later("1h", "a render"), &w, 10).unwrap();
    let to = TaskPatch {
        role: Some("backend".into()),
        ..Default::default()
    };
    let c = put(&mut b, to, &lead(), 20).unwrap();
    assert!(!c.task.waits() && c.task.look.is_some());
    let (mut b, w) = held();
    put(&mut b, later("1h", "a render"), &w, 10).unwrap();
    let c = put(&mut b, status(TaskStatus::Todo), &w, 20).unwrap();
    assert!(!c.task.waits() && b.next_for(&role_ref("frontend")).is_some());
}

#[test]
fn an_older_version_that_unblocks_it_ends_it() {
    let (mut b, w) = held();
    put(&mut b, later("1h", "a render"), &w, 10).unwrap();
    let mut v = serde_json::to_value(&b).unwrap();
    assert_eq!(v["tasks"][0]["wait"]["kind"], "later");
    v["tasks"][0].as_object_mut().unwrap().remove("blocked");
    let mut b: Board = serde_json::from_value(v).unwrap();
    b.settle(20);
    assert!(!b.get(1).unwrap().waits());
}

/// What the user does elsewhere for it: theirs to see while it waits, and news
/// once — however often its role sets it aside, whatever it says or leaves out
/// — until it is done.
#[test]
fn what_the_user_does_elsewhere_stands_until_it_is_done() {
    let (mut b, w) = held();
    let sign_off = |time: &str, line: &str| TaskPatch {
        for_user: Some(line.into()),
        ..later(time, "waits for sign-off 1")
    };
    let line = "Sign off the script: http://pc.local:5720/films/a/pages/brief";
    let c = put(&mut b, sign_off("30m", line), &w, 10).unwrap();
    assert!(c.is(ChangeKind::Aside) && c.is(ChangeKind::ForUser));
    assert_eq!(c.task.for_user(false, 10), Some((line, 10)));
    // The time alone changes: it stands, and since when it does.
    let c = put(&mut b, later("2h", ""), &lead(), 20).unwrap();
    assert!(!c.is(ChangeKind::ForUser));
    assert_eq!(c.task.for_user(false, 20), Some((line, 10)));
    // Its role looks how that stands: still theirs to do, for a while.
    let at = 3 * 60 * MIN;
    b.look_again(1, at).unwrap();
    let shown = |b: &Board, works, now| b.get(1).unwrap().for_user(works, now).is_some();
    assert!(
        shown(&b, true, at + MIN),
        "as its role looks how that stands"
    );
    assert!(shown(&b, false, at + 600 * MIN), "nobody looked yet");
    assert_eq!(
        b.get(1).unwrap().for_user(true, at + 10 * MIN),
        None,
        "it works on"
    );
    // Set aside again without a word of it, or for the same: it stands, no
    // news — also after a note in between.
    let note = TaskPatch {
        note: Some("Asked the studio.".into()),
        ..Default::default()
    };
    put(&mut b, note, &w, at + 1).unwrap();
    let c = put(&mut b, later("20m", "still the sign-off"), &w, at + 2).unwrap();
    assert!(!c.is(ChangeKind::ForUser));
    assert_eq!(c.task.for_user(false, at + 2), Some((line, 10)));
    assert_eq!(c.task.aside().unwrap().for_user.as_deref(), Some(line));
    let c = put(&mut b, sign_off("30m", line), &w, at + 3).unwrap();
    assert!(!c.is(ChangeKind::ForUser));

    // A question in between hides it, and its answer does not end it.
    let asks = TaskPatch {
        blocked: Some("Which voice?".into()),
        ..Default::default()
    };
    let c = put(&mut b, asks, &w, at + 4).unwrap();
    assert!(c.task.for_user(false, at + 4).is_none());
    let answer = TaskPatch {
        blocked: Some(String::new()),
        ..Default::default()
    };
    put(&mut b, answer, &lead(), at + 5).unwrap();
    let c = put(&mut b, later("20m", "the sign-off"), &w, at + 6).unwrap();
    assert!(!c.is(ChangeKind::ForUser));
    assert_eq!(c.task.for_user(false, at + 6), Some((line, 10)));

    // Something else to do is news.
    let c = put(&mut b, sign_off("30m", "Sign off the film."), &w, 40).unwrap();
    assert!(c.is(ChangeKind::ForUser));
    assert_eq!(c.task.for_user(false, 40), Some(("Sign off the film.", 40)));
    // Its role says it is done, with a time or alone.
    let c = put(&mut b, sign_off("20m", ""), &w, 50).unwrap();
    assert!(!c.is(ChangeKind::ForUser) && c.task.for_user(false, 50).is_none());
    assert!(c.task.aside().unwrap().for_user.is_none());
    put(&mut b, sign_off("30m", line), &w, 60).unwrap();
    let done = TaskPatch {
        for_user: Some(String::new()),
        ..Default::default()
    };
    let c = put(&mut b, done, &w, 70).unwrap();
    assert!(c.task.aside().is_some() && c.task.for_user(false, 70).is_none());

    // The user says it is done — also while its role looks: it hears so, and
    // the same line is news again should it not have been.
    for looking in [false, true] {
        let (mut b, w) = held();
        put(&mut b, sign_off("30m", line), &w, 10).unwrap();
        if looking {
            b.look_again(1, 20).unwrap();
        }
        let c = put(&mut b, later("now", ""), &user(), 30).unwrap();
        assert!(c.is(ChangeKind::LooksAgain), "looking: {looking}");
        let look = c.task.look.as_ref().unwrap();
        assert!(look.by.is_some());
        assert_eq!(look.user_did.as_deref(), Some(line), "its role hears so");
        assert_eq!(c.task.for_user(false, 30), None);
        // Pressed again on another screen of theirs: nothing is left to end,
        // and what they said stays said.
        let e = put(&mut b, later("now", ""), &user(), 31).unwrap_err();
        assert_eq!(e.code(), "conflict", "{e}");
        let look = b.get(1).unwrap().look.as_ref().unwrap();
        assert_eq!(look.user_did.as_deref(), Some(line));
        let c = put(&mut b, sign_off("30m", line), &w, 40).unwrap();
        assert!(c.is(ChangeKind::ForUser));
        assert_eq!(c.task.for_user(false, 40), Some((line, 40)));
    }

    // The lead had its role look before: the user's word still reaches it.
    let (mut b, w) = held();
    put(&mut b, sign_off("30m", line), &w, 10).unwrap();
    put(&mut b, later("now", ""), &lead(), 20).unwrap();
    let c = put(&mut b, later("now", ""), &user(), 30).unwrap();
    assert!(c.is(ChangeKind::LooksAgain));
    let look = c.task.look.as_ref().unwrap();
    assert_eq!(look.user_did.as_deref(), Some(line));

    // *Done* on a screen that still shows what was asked before says nothing
    // of what is asked now.
    let (mut b, w) = held();
    put(&mut b, sign_off("30m", line), &w, 10).unwrap();
    put(&mut b, sign_off("30m", "Sign off the film."), &w, 20).unwrap();
    let done = |at: i64| TaskPatch {
        told_at: Some(at),
        ..later("now", "")
    };
    let e = put(&mut b, done(10), &user(), 30).unwrap_err();
    assert_eq!(e.code(), "conflict");
    assert!(e.to_string().contains("«Sign off the film.»"), "{e}");
    let c = put(&mut b, done(20), &user(), 30).unwrap();
    let look = c.task.look.as_ref().unwrap();
    assert_eq!(look.user_did.as_deref(), Some("Sign off the film."));

    // It goes with a time, never alone nor with "now".
    let alone = TaskPatch {
        for_user: Some(line.into()),
        ..Default::default()
    };
    for p in [alone, sign_off("now", line)] {
        assert_eq!(
            put(&mut b, p, &w, 60).unwrap_err().code(),
            "invalid_arguments"
        );
    }
}

/// A task that ended leaves nothing for the user to do elsewhere, should it be
/// opened again.
#[test]
fn a_task_opened_again_asks_the_user_for_nothing() {
    let (mut b, w) = held();
    let sign_off = TaskPatch {
        for_user: Some("Sign it off.".into()),
        ..later("1h", "a sign-off")
    };
    put(&mut b, sign_off, &w, 10).unwrap();
    put(&mut b, status(TaskStatus::Cancelled), &user(), 20).unwrap();
    assert_eq!(b.get(1).unwrap().for_user(false, 20), None);
    put(&mut b, status(TaskStatus::Todo), &user(), 30).unwrap();
    b.claim(1, &w, &roles(), 40).unwrap();
    let c = put(&mut b, later("1h", "a render"), &w, 50).unwrap();
    assert_eq!(c.task.for_user(false, 50), None);
}

/// It keeps the task and takes no other, whoever hands it one.
#[test]
fn a_role_takes_no_other_task_while_it_keeps_one_aside() {
    let (mut b, w) = held();
    let draft = TaskDraft {
        title: "Another".into(),
        role: Some("frontend".into()),
        ..Default::default()
    };
    let other = b.create(draft, &lead(), &roles(), 5).unwrap().task.id;
    assert!(b.next_for(&role_ref("frontend")).is_some());
    put(&mut b, later("1h", "a render"), &w, 10).unwrap();
    assert_eq!(b.next_for(&role_ref("frontend")), None);
    let e = b.claim(other, &w, &roles(), 20).unwrap_err();
    assert!(
        e.code() == "conflict" && e.to_string().contains("task 1 set aside"),
        "{e}"
    );
    // The one it keeps is its own all the same; at its time it is free again.
    assert!(b.claim(1, &w, &roles(), 20).is_ok());
    put(&mut b, later("now", ""), &w, 30).unwrap();
    assert_eq!(b.next_for(&role_ref("frontend")).map(|t| t.id), Some(other));
}

/// A task looked at all day keeps what it went through before.
#[test]
fn a_day_of_looks_is_one_line_of_its_history() {
    let (mut b, w) = held();
    let before = b.get(1).unwrap().history.len();
    let mut at = 10;
    for i in 0..60 {
        put(&mut b, later("30m", &format!("look {i}")), &w, at).unwrap();
        at += 30 * MIN;
        b.look_again(1, at).unwrap();
        at += MIN;
    }
    let t = b.get(1).unwrap();
    assert_eq!(t.history.len(), before + 2);
    let aside = &t.history[before];
    assert_eq!((aside.at, aside.action.as_str()), (10, "set aside"));
    assert!(aside.detail.as_deref().unwrap().ends_with("look 59"));
    assert!(t.progress.is_empty());
    // Worked on for an hour in between, it waits anew: the hour was work.
    put(&mut b, later("1h", "a render"), &w, at).unwrap();
    b.look_again(1, at + 60 * MIN).unwrap();
    at += 120 * MIN;
    put(&mut b, later("1h", "another"), &w, at).unwrap();
    assert_eq!(b.get(1).unwrap().history.len(), before + 3);
    b.look_again(1, at + 60 * MIN).unwrap();
    at += 60 * MIN;
    // One somebody asked for is a line of its own.
    put(&mut b, later("1h", "a render"), &w, at).unwrap();
    put(&mut b, later("now", ""), &user(), at + 1).unwrap();
    put(&mut b, later("1h", "a render"), &w, at + 2).unwrap();
    assert_eq!(b.get(1).unwrap().history.len(), before + 5);
}

/// A question asked without saying what it needs is one all the same.
#[test]
fn a_plain_question_is_not_set_aside_either() {
    let (mut b, w) = held();
    let asks = TaskPatch {
        blocked: Some("Which voice?".into()),
        ..Default::default()
    };
    put(&mut b, asks, &w, 5).unwrap();
    let e = put(&mut b, later("30m", "a render"), &w, 6).unwrap_err();
    assert!(e.to_string().contains("Which voice?"), "{e}");
}

/// Its role takes others meanwhile, when it says that it can: the one it is at
/// is the one it works on, and it is free for the next while there is none.
#[test]
fn its_role_takes_others_meanwhile_when_it_says_so() {
    let (mut b, w) = held();
    for title in ["Post", "Banner"] {
        b.create(draft(title, "frontend"), &lead(), &roles(), 3)
            .unwrap();
    }
    let next = |b: &Board| b.next_for(&role_ref("frontend")).map(|t| t.id);
    let takes = |time: &str, on: Option<bool>| TaskPatch {
        take_next: on,
        ..later(time, "a render")
    };
    put(&mut b, takes("30m", None), &w, 10).unwrap();
    assert_eq!(next(&b), None, "it says nothing: it takes no other");
    assert_eq!(b.held_by("w1").map(|t| t.id), Some(1));
    let c = put(&mut b, takes("30m", Some(true)), &w, 11).unwrap();
    assert!(c.task.aside().unwrap().take_next);
    assert!(b.held_by("w1").is_none() && next(&b) == Some(2));
    // It takes the next one, and that is the one it is at …
    b.claim(2, &w, &roles(), 12).unwrap();
    assert_eq!(b.held_by("w1").map(|t| t.id), Some(2));
    let found = b.create(draft("A bug on the way", "backend"), &w, &roles(), 13);
    assert_eq!(found.unwrap().task.parent, Some(2), "what it is at");
    // … also as the first comes back, less urgent or not: both are its own.
    let until = 11 + 30 * MIN;
    assert_eq!(b.looks_due(until), [1]);
    let c = b.look_again(1, until).unwrap();
    assert_eq!(c.held_by.as_deref(), Some("w1"));
    let ids = |b: &Board| -> Vec<u64> {
        let these = works_on(&b.tasks, "w1");
        these.iter().map(|t| t.id).collect()
    };
    assert_eq!(ids(&b), [1, 2]);
    // Set aside again without a word of it: as before, whatever else it said of
    // the task in between; and not any more.
    let note = TaskPatch {
        note: Some("80 of 100".into()),
        ..Default::default()
    };
    put(&mut b, note, &w, until + 1).unwrap();
    let c = put(&mut b, takes("1h", None), &w, until + 1).unwrap();
    assert!(c.task.aside().unwrap().take_next);
    assert_eq!(ids(&b), [2]);
    // What waits for an answer hides none it can work on.
    let asks = TaskPatch {
        blocked: Some("Which voice?".into()),
        ..Default::default()
    };
    put(&mut b, later("now", ""), &w, until + 1).unwrap();
    put(&mut b, asks, &w, until + 1).unwrap();
    assert_eq!(b.held_by("w1").map(|t| t.id), Some(2), "task 1 asks");
    assert_eq!(ids(&b), [2]);
    let answer = TaskPatch {
        blocked: Some(String::new()),
        ..Default::default()
    };
    put(&mut b, answer, &lead(), until + 1).unwrap();
    let c = put(&mut b, takes("1h", Some(false)), &w, until + 2).unwrap();
    assert!(!c.task.aside().unwrap().take_next);
    assert_eq!(b.held_by("w1").map(|t| t.id), Some(2), "what it works on");
    b.finish(2, report(&[]), Outcome::Done, false, &w, until + 3)
        .unwrap();
    assert_eq!(next(&b), None);
    assert_eq!(b.held_by("w1").map(|t| t.id), Some(1));
    let e = b.claim(3, &w, &roles(), until + 4).unwrap_err();
    assert!(e.to_string().contains("You keep task 1 set aside"), "{e}");
    // Kept as it is over a restart; a board from before says nothing of it.
    put(&mut b, takes("1h", Some(true)), &w, until + 5).unwrap();
    let mut v = serde_json::to_value(&b).unwrap();
    assert_eq!(v["tasks"][0]["wait"]["takeNext"], true);
    assert_eq!(serde_json::from_value::<Board>(v.clone()).unwrap(), b);
    v["tasks"][0]["wait"]
        .as_object_mut()
        .unwrap()
        .remove("takeNext");
    let old: Board = serde_json::from_value(v).unwrap();
    assert_eq!(next(&old), None);
}

#[test]
fn a_role_takes_no_other_where_that_would_go_wrong() {
    let takes = || TaskPatch {
        take_next: Some(true),
        ..later("30m", "a render")
    };
    // In a checkout of its own the next task would mix with this one.
    let (mut b, w) = held();
    let mut alone = roles();
    for r in &mut alone {
        r.own_checkout = r.id == "frontend";
    }
    let before = b.clone();
    for who in [&w, &lead()] {
        let e = b.update(1, takes(), who, &alone, 10).unwrap_err();
        assert_eq!(e.code(), "conflict");
        assert!(e.to_string().contains("a checkout of its own"), "{e}");
    }
    // Without a time it says nothing.
    let bare = TaskPatch {
        take_next: Some(true),
        ..Default::default()
    };
    for p in [
        bare,
        TaskPatch {
            take_next: Some(true),
            ..later("now", "")
        },
    ] {
        let e = put(&mut b, p, &w, 10).unwrap_err();
        assert_eq!(e.code(), "invalid_arguments", "{e}");
    }
    assert_eq!(b, before);
    // It begins only so many before it ends one.
    let most = ASIDE_MAX as u64;
    for id in 1..=most + 1 {
        if id > 1 {
            b.create(draft("Film", "frontend"), &lead(), &roles(), 11)
                .unwrap();
            b.claim(id, &w, &roles(), 12).unwrap();
        }
        let set = b.update(id, takes(), &w, &roles(), 13);
        match id > most {
            true => {
                let e = set.unwrap_err();
                assert!(e.to_string().contains("5 tasks set aside already"), "{e}");
            }
            false => assert!(set.is_ok(), "{id}: {set:?}"),
        }
    }
    // One of those says again how long: it is none more.
    assert!(b.update(1, takes(), &w, &roles(), 14).is_ok());
    // What it said before holds no longer where it may not: one more than that,
    // or in a checkout of its own by now. Nothing is refused for it.
    let again = |b: &mut Board, id: u64, roles: &[RoleRef]| {
        let patch = later("1h", "a render");
        let c = b.update(id, patch, &w, roles, 15).unwrap();
        c.task.aside().unwrap().take_next
    };
    b.tasks[most as usize].takes_next = true;
    assert!(!again(&mut b, most + 1, &roles()));
    assert!(again(&mut b, 1, &roles()));
    assert!(!again(&mut b, 1, &alone));
    assert!(again(&mut b, 1, &roles()), "its word stands");
    // Another role has said nothing.
    let given = TaskPatch {
        role: Some("backend".into()),
        ..Default::default()
    };
    let c = b.update(1, given, &lead(), &roles(), 16).unwrap();
    assert!(!c.task.takes_next && c.task.aside().is_none());
}

/// A hand-out that failed gives back that task alone: what else its session
/// keeps stays its own.
#[test]
fn one_task_is_given_back_alone() {
    let (mut b, w) = held();
    let takes = TaskPatch {
        take_next: Some(true),
        ..later("30m", "a render")
    };
    put(&mut b, takes, &w, 10).unwrap();
    b.create(draft("Post", "frontend"), &lead(), &roles(), 11)
        .unwrap();
    b.assign(2, "w1", &role_ref("frontend"), 12).unwrap();
    assert!(b.release_one(2, "w2", "not its own", 13).is_empty());
    let back = b.release_one(2, "w1", "it could not take it", 13);
    assert_eq!(back.iter().map(|c| c.task.id).collect::<Vec<_>>(), [2]);
    assert_eq!(b.get(2).unwrap().status, TaskStatus::Todo);
    assert!(b.get(1).unwrap().held_by("w1") && b.get(1).unwrap().aside().is_some());
    assert_eq!(b.release("w1", "it is gone", 14).len(), 1);
}
