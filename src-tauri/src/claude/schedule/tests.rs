use super::*;
use crate::claude::model::LivesOn;

const S: &str = "0f1e2d3c-4b5a-4968-8776-655443322110";
const OTHER: &str = "1a2b3c4d-5e6f-4a0b-8c1d-2e3f4a5b6c7d";
const H: i64 = 3600 * 1000;
const NOW: i64 = 1_800_000_000_000;

fn once(at: i64) -> Repeat {
    Repeat::Once { at }
}

fn daily(time: &str) -> Repeat {
    Repeat::Daily { time: time.into() }
}

/// A daily time that next comes `hours` after `NOW` wherever the tests run:
/// a fixed one (09:00) falls within the next hour in some time zone.
fn daily_after(hours: i64) -> Repeat {
    let at = chrono::DateTime::from_timestamp_millis(NOW + hours * H)
        .unwrap()
        .with_timezone(&chrono::Local);
    daily(&at.format("%H:%M").to_string())
}

fn sched(repeat: Repeat) -> Schedule {
    Schedule::new(S, "Check the build", repeat, "Mac", true, true, NOW).unwrap()
}

fn session(status: SessionStatus) -> SessionSummary {
    SessionSummary {
        id: S.into(),
        live: true,
        status,
        ..Default::default()
    }
}

fn state() -> AppState {
    crate::state::Inner::new(
        crate::claude::ClaudeHome::with_base(std::env::temp_dir()),
        crate::state::ServerConfig {
            host: "127.0.0.1".into(),
            port: 0,
        },
        crate::server::auth::Auth::ephemeral(),
    )
}

#[test]
fn a_schedule_is_checked_and_counts_its_next_time() {
    // Once: ahead, within five years; a minute's slack for the clock.
    assert!(once(NOW - 2 * 60_000).checked(NOW).is_err());
    assert_eq!(once(NOW - 30_000).checked(NOW).unwrap(), once(NOW));
    assert!(once(NOW + 6 * 366 * 24 * H).checked(NOW).is_err());
    let s = sched(once(NOW + 2 * H));
    assert_eq!(s.next_at, Some(NOW + 2 * H), "in two hours");
    assert_eq!(s.repeat.next_after(NOW + 2 * H), None, "then done");

    // Daily: written HH:MM, next within a day.
    assert_eq!(daily("9:5").checked(NOW).unwrap(), daily("09:05"));
    for bad in ["24:00", "9", "nine:00", "09:60"] {
        assert!(daily(bad).checked(NOW).is_err(), "{bad}");
    }
    let next = daily("09:00").next_after(NOW).unwrap();
    assert!(next > NOW && next - NOW <= 24 * H);

    // Weekly: days in order, once each; at least one.
    assert_eq!(
        Repeat::Weekly {
            days: vec![5, 1, 5],
            time: "18:30".into()
        }
        .checked(NOW)
        .unwrap(),
        Repeat::Weekly {
            days: vec![1, 5],
            time: "18:30".into()
        }
    );
    for days in [vec![], vec![7]] {
        assert!(Repeat::Weekly {
            days,
            time: "09:00".into()
        }
        .checked(NOW)
        .is_err());
    }
    let weekly = Repeat::Weekly {
        days: vec![1],
        time: "09:00".into(),
    };
    let next = weekly.next_after(NOW).unwrap();
    assert!(next > NOW && next - NOW <= 7 * 24 * H);

    // Cron: spaces folded; what is wrong is said; one that never runs.
    assert_eq!(
        Repeat::Cron {
            expr: "  */30   *  * * * ".into()
        }
        .checked(NOW)
        .unwrap(),
        Repeat::Cron {
            expr: "*/30 * * * *".into()
        }
    );
    let err = Repeat::Cron {
        expr: "0 9 * *".into(),
    }
    .checked(NOW)
    .unwrap_err();
    assert!(err.contains("five fields"), "{err}");
    let err = Repeat::Cron {
        expr: "0 0 30 2 *".into(),
    }
    .checked(NOW)
    .unwrap_err();
    assert!(err.contains("never runs"), "{err}");

    // The prompt: something to send, the composer's size at most.
    assert!(Schedule::new(S, "   ", once(NOW + H), "Mac", true, true, NOW).is_err());
    let long = "x".repeat(MAX_PROMPT + 1);
    assert!(Schedule::new(S, &long, once(NOW + H), "Mac", true, true, NOW).is_err());
    assert!(is_schedule_id(&s.id));
    assert!(!is_schedule_id("sch_xyz"));
}

#[test]
fn the_store_keeps_them_across_a_restart_and_reads_them_one_by_one() {
    let dir = tempfile::tempdir().unwrap();
    let store = Schedules::load(Some(dir.path()));
    let a = store.add(sched(once(NOW + 2 * H))).unwrap();
    let b = store.add(sched(daily_after(12))).unwrap();
    let other = store
        .add(Schedule::new(OTHER, "Hello", once(NOW + H), "Mac", true, true, NOW).unwrap())
        .unwrap();
    // The next to send first.
    let mine: Vec<String> = store.for_session(S).iter().map(|s| s.id.clone()).collect();
    assert_eq!(mine.len(), 2);
    assert_eq!(store.all().len(), 3);
    assert_eq!(store.all()[0].id, other.id);

    // Kept: a new run reads them; one this build can't read is skipped.
    let path = dir.path().join(FILE);
    let mut v: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    v["schedules"].as_array_mut().unwrap().push(
        json!({"id": "nope", "session": S, "prompt": "x", "repeat": {"kind": "once", "at": 1}}),
    );
    std::fs::write(&path, v.to_string()).unwrap();
    let again = Schedules::load(Some(dir.path()));
    assert_eq!(again.all().len(), 3);
    assert_eq!(again.get(&a.id).unwrap().prompt, "Check the build");

    // Changed and removed only through their session.
    assert_eq!(
        again
            .update(OTHER, &a.id, |s| {
                s.enabled = false;
                Ok(())
            })
            .unwrap_err(),
        ScheduleError::NotFound
    );
    let paused = again
        .update(S, &b.id, |s| {
            s.enabled = false;
            Ok(())
        })
        .unwrap();
    assert!(!paused.enabled);
    assert!(again.remove(OTHER, &b.id).is_none());
    assert!(again.remove(S, &b.id).is_some());
    assert_eq!(again.for_session(S).len(), 1);

    // A session's limit.
    let full = Schedules::load(None);
    for _ in 0..MAX_PER_SESSION {
        full.add(sched(once(NOW + H))).unwrap();
    }
    assert!(matches!(
        full.add(sched(once(NOW + H))),
        Err(ScheduleError::Invalid(_))
    ));
}

#[test]
fn a_due_prompt_waits_for_a_busy_turn_up_to_an_hour_and_for_a_pause() {
    let mut s = sched(once(NOW + H));
    let due = NOW + H;
    // Idle, or between turns with background work: now.
    assert_eq!(
        decide(&s, Some(&session(SessionStatus::Idle)), None, due),
        Step::Send
    );
    assert_eq!(
        decide(&s, Some(&session(SessionStatus::Background)), None, due),
        Step::Send
    );
    // Ended: continued with it.
    let ended = SessionSummary {
        live: false,
        status: SessionStatus::Ended,
        ..session(SessionStatus::Ended)
    };
    assert_eq!(decide(&s, Some(&ended), None, due), Step::Send);
    // In the middle of a turn, or waiting for an answer: it waits…
    for busy in [
        SessionStatus::Working,
        SessionStatus::Starting,
        SessionStatus::Waiting,
    ] {
        assert_eq!(
            decide(&s, Some(&session(busy)), None, due),
            Step::Wait(WaitReason::Busy)
        );
    }
    // …an hour at most, then it goes anyway.
    s.waiting = Some(Waiting {
        since: due,
        why: WaitReason::Busy,
    });
    let working = session(SessionStatus::Working);
    assert_eq!(
        decide(&s, Some(&working), None, due + BUSY_WAIT_MS - 1),
        Step::Wait(WaitReason::Busy)
    );
    assert_eq!(
        decide(&s, Some(&working), None, due + BUSY_WAIT_MS),
        Step::Send
    );
    // Waiting never counts as missed, however long.
    assert_eq!(
        decide(
            &s,
            Some(&session(SessionStatus::Idle)),
            None,
            due + 3 * 24 * H
        ),
        Step::Send
    );
    // Held near a plan limit: it waits for the pause to end.
    assert_eq!(
        decide(
            &s,
            Some(&session(SessionStatus::Idle)),
            Some(WaitReason::Paused),
            due
        ),
        Step::Wait(WaitReason::Paused)
    );
    // Paused by hand: it waits for the resume, however long.
    assert_eq!(
        decide(
            &s,
            Some(&session(SessionStatus::Idle)),
            Some(WaitReason::Held),
            due
        ),
        Step::Wait(WaitReason::Held)
    );
    // A pause, then a busy turn: the hour counts from the turn.
    s.waiting = Some(Waiting {
        since: due,
        why: WaitReason::Paused,
    });
    assert_eq!(
        decide(&s, Some(&working), None, due + 2 * H),
        Step::Wait(WaitReason::Busy)
    );
}

#[test]
fn a_time_missed_while_nothing_ran_still_goes_a_little_late() {
    let s = sched(once(NOW + H));
    let idle = session(SessionStatus::Idle);
    let due = NOW + H;
    // A one-time prompt: within a day.
    assert_eq!(decide(&s, Some(&idle), None, due + 23 * H), Step::Send);
    assert_eq!(decide(&s, Some(&idle), None, due + 25 * H), Step::Missed);
    // A repeating one: within 15 minutes.
    let mut r = sched(daily("09:00"));
    let at = r.next_at.unwrap();
    r.next_at = Some(at);
    assert_eq!(decide(&r, Some(&idle), None, at + 14 * 60_000), Step::Send);
    assert_eq!(
        decide(&r, Some(&idle), None, at + 16 * 60_000),
        Step::Missed
    );
    // A session Mother Claude doesn't know, or one that moved: it says so.
    assert!(matches!(decide(&s, None, None, due), Step::Fail(_)));
    let moved = SessionSummary {
        lives_on: Some(LivesOn {
            machine: "m".into(),
            name: "DESKTOP-PC".into(),
            since: 1,
            epoch: 1,
        }),
        ..idle.clone()
    };
    match decide(&s, Some(&moved), None, due) {
        Step::Fail(why) => assert!(why.contains("DESKTOP-PC"), "{why}"),
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn the_timer_records_what_it_could_not_send_and_moves_a_repeating_one_on() {
    let st = state();
    // Missed by days: recorded, done.
    let late = st.schedules.add(sched(once(NOW + H))).unwrap();
    // A repeating one, missed: recorded, its next time after now.
    let mut rep = sched(daily("09:00"));
    let first = rep.next_at.unwrap();
    rep.next_at = Some(first);
    let rep = st.schedules.add(rep).unwrap();
    let now = first.max(NOW + H) + 3 * 24 * H;
    let mut bus = st.bus.subscribe();
    assert_eq!(tick(&st, now).await, 0);
    let late = st.schedules.get(&late.id).unwrap();
    assert_eq!(late.last.as_ref().unwrap().outcome, Outcome::Missed);
    assert_eq!(late.next_at, None, "done");
    let rep = st.schedules.get(&rep.id).unwrap();
    assert_eq!(rep.last.as_ref().unwrap().outcome, Outcome::Missed);
    assert!(rep.next_at.unwrap() > now, "goes on");
    assert_eq!(rep.runs, 0);
    // Every client is told: the list changed, and what was not sent.
    let events: Vec<_> = std::iter::from_fn(|| bus.try_recv().ok()).collect();
    let told = events.iter().any(
        |e| matches!(&**e, crate::server::ws::ServerEvent::Schedules { session } if session == S),
    );
    assert!(told);
    let notices: Vec<&str> = events
        .iter()
        .filter_map(|e| match &**e {
            crate::server::ws::ServerEvent::Notice {
                text,
                session: Some(s),
                ..
            } if s == S => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(notices.len(), 2, "{notices:?}");
    assert!(notices.iter().all(|t| t.contains("was not sent")));
    assert!(
        notices.iter().any(|t| t.contains("sends again")),
        "a repeating one goes on: {notices:?}"
    );

    // On time, but its session is not known here: it fails, saying why.
    let st = state();
    let s = st.schedules.add(sched(once(NOW + H))).unwrap();
    tick(&st, NOW + H).await;
    let s = st.schedules.get(&s.id).unwrap();
    assert_eq!(s.last.as_ref().unwrap().outcome, Outcome::Failed);
    assert!(s.last.as_ref().unwrap().detail.is_some());
    assert_eq!(s.next_at, None);

    // Not due yet, or paused: left alone.
    let st = state();
    let a = st.schedules.add(sched(once(NOW + 2 * H))).unwrap();
    let b = st
        .schedules
        .update(
            S,
            &st.schedules.add(sched(once(NOW + H))).unwrap().id,
            |s| {
                s.enabled = false;
                Ok(())
            },
        )
        .unwrap();
    tick(&st, NOW + H + 1).await;
    assert!(st.schedules.get(&a.id).unwrap().last.is_none());
    assert!(st.schedules.get(&b.id).unwrap().last.is_none());
}

#[test]
fn a_sessions_summary_counts_the_ones_that_will_send_and_done_ones_go_after_a_week() {
    let store = Schedules::load(None);
    assert!(store.summary(S).is_none());
    let a = store.add(sched(once(NOW + 2 * H))).unwrap();
    store.add(sched(once(NOW + H))).unwrap();
    let paused = store.add(sched(once(NOW + 30 * 60_000))).unwrap();
    store
        .update(S, &paused.id, |s| {
            s.enabled = false;
            Ok(())
        })
        .unwrap();
    let sum = store.summary(S).unwrap();
    assert_eq!(sum.count, 2, "a paused one doesn't count");
    assert_eq!(sum.paused, 1, "but it is told apart");
    assert_eq!(sum.next_at, Some(NOW + H));
    assert!(!sum.waiting);
    store.set_waiting(&a.id, WaitReason::Busy, NOW + 2 * H);
    assert!(store.summary(S).unwrap().waiting);

    // Only paused ones: still in the summary, so they can be found.
    let other = Schedules::load(None);
    let p = other.add(sched(once(NOW + H))).unwrap();
    other
        .update(S, &p.id, |s| {
            s.enabled = false;
            Ok(())
        })
        .unwrap();
    let sum = other.summary(S).unwrap();
    assert_eq!((sum.count, sum.paused, sum.next_at), (0, 1, None));

    // Ran: done, and forgotten a week later.
    store.claim(&a.id, None);
    store.finish(
        &a.id,
        LastRun {
            at: NOW + 2 * H,
            due: NOW + 2 * H,
            outcome: Outcome::Sent,
            detail: None,
        },
        None,
    );
    assert_eq!(store.get(&a.id).unwrap().runs, 1);
    store.prune(NOW + 2 * H + KEEP_DONE_MS - 1);
    assert!(store.get(&a.id).is_some());
    store.prune(NOW + 2 * H + KEEP_DONE_MS + 1);
    assert!(store.get(&a.id).is_none());
}
