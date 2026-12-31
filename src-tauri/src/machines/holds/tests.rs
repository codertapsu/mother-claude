//! Who has a thing, who waits for it, and when it is free again.

use super::*;

fn ask(name: &str, session: &str) -> Ask {
    let ask = Ask {
        name: name.into(),
        session: session.into(),
        by: format!("shop/{session}"),
        ..Default::default()
    };
    ask.checked().unwrap()
}

/// … for a run of that session.
fn of(run: &str, name: &str, session: &str) -> Ask {
    Ask {
        run: Some(run.into()),
        ..ask(name, session)
    }
}

fn who(h: &Holds, now: i64) -> Vec<String> {
    let all = h.all(now);
    all.iter()
        .map(|h| format!("{}: {}", h.name, h.session))
        .collect()
}

#[test]
fn one_session_has_it_until_it_gives_it_back_or_its_time_is_over() {
    let h = Holds::default();
    let mine = h.take(&ask("Test server 5720", "a"), 1_000).unwrap();
    assert_eq!((mine.since, mine.until()), (1_000, 1_000 + FOR_MS));
    // However somebody else writes its name.
    for name in ["  test   SERVER 5720 ", "testserver 5720"] {
        let Err(Refusal::Taken(by)) = h.take(&ask(name, "b"), 2_000) else {
            panic!("{name} is taken")
        };
        assert_eq!((by.session.as_str(), by.by.as_str()), ("a", "shop/a"));
    }
    let other = h.take(&ask("test server 5721", "b"), 2_000);
    assert!(other.is_ok(), "another thing");
    // Taken again by who has it: longer, with what it was for.
    let again = Ask {
        note: Some("recording".into()),
        ..ask("test server 5720", "a")
    };
    let longer = h.take(&again, 5_000).unwrap();
    assert_eq!((longer.since, longer.until()), (1_000, 5_000 + FOR_MS));
    assert_eq!(longer.note.as_deref(), Some("recording"));
    // Only who has it gives it back.
    let back = |session, machine| h.give_back("TEST server 5720", session, machine, 5_500);
    assert_eq!(back("b", None), Back::Not);
    assert_eq!(back("a", Some("m_other")), Back::Not);
    assert_eq!(back("a", None), Back::Free);
    assert_eq!(back("a", None), Back::Not, "not twice");
    h.take(&ask("test server 5720", "b"), 6_000).unwrap();
    let over = 6_000 + FOR_MS;
    assert!(h.take(&ask("test server 5720", "a"), over - 1).is_err());
    assert!(h.take(&ask("test server 5720", "a"), over).is_ok());
}

#[test]
fn a_name_and_a_time_are_kept_as_they_can_be() {
    let named = |name: &str| Ask {
        name: name.into(),
        session: "a".into(),
        ..Default::default()
    };
    assert!(named("  ").checked().is_err());
    assert!(named(&"x".repeat(NAME_MAX + 1)).checked().is_err());
    let kept = named(" port\n 5720 ").checked().unwrap();
    assert_eq!((kept.name.as_str(), kept.for_ms), ("port 5720", FOR_MS));
    assert_eq!(kept.by, "a session");
    let long = Ask {
        by: format!("the {}", "very ".repeat(40)),
        ..named("x")
    };
    assert_eq!(long.checked().unwrap().by.chars().count(), NAME_MAX);
    let long = |ms: i64| Ask {
        for_ms: ms,
        ..named("x")
    };
    assert_eq!(span("1h30m"), Ok(90 * 60_000));
    assert!(span("4m").is_err() && span("13h").is_err() && span("now").is_err());
    assert_eq!(long(1).checked().unwrap().for_ms, FOR_MIN_MS);
    assert_eq!(long(i64::MAX).checked().unwrap().for_ms, FOR_MAX_MS);
    let noted = |note: &str| Ask {
        note: Some(note.into()),
        ..named("x")
    };
    assert_eq!(noted(" ").checked().unwrap().note, None);
    assert!(noted(&"y".repeat(NOTE_MAX + 1)).checked().is_err());
    let sent = Shown {
        name: "n\nn".repeat(100),
        by: "b\u{7}".repeat(100),
        note: Some("t".repeat(900)),
        ..Default::default()
    };
    let kept = sent.tidy();
    let long = |s: &str| s.chars().count();
    assert_eq!((long(&kept.name), long(&kept.by)), (NAME_MAX, NAME_MAX));
    assert_eq!(long(&kept.note.unwrap()), NOTE_MAX);
}

#[tokio::test]
async fn nobody_takes_everything() {
    let h = Holds::default();
    let now = m::now();
    for n in 0..OF_ONE_MAX {
        h.take(&ask(&format!("thing {n}"), "a"), now).unwrap();
    }
    let more = h.take(&ask("one more", "a"), now);
    assert!(matches!(more, Err(Refusal::TooMany(_))), "{more:?}");
    // (What it has it may keep longer.)
    assert!(h.take(&ask("thing 3", "a"), now).is_ok());
    assert!(h.take(&ask("one more", "b"), now).is_ok());
    // Nor by waiting for it.
    let (more, wait) = (ask("one more", "a"), Duration::from_secs(20));
    let waits = h.take_in_turn(&more, wait, &untold);
    let waits = tokio::time::timeout(Duration::from_secs(5), waits).await;
    assert!(matches!(waits, Ok(Err(Refusal::TooMany(_)))), "{waits:?}");
    assert!(h.lock().waiting.is_empty());
}

#[test]
fn a_run_keeps_what_it_uses_until_it_ends() {
    let h = Holds::default();
    let phone = |run: &str, session: &str| of(run, "the phone", session);
    // It goes along with its session, and is not left without half-way.
    h.take(&ask("the phone", "a"), 1).unwrap();
    let long = Ask {
        for_ms: 3 * FOR_MS,
        ..phone("run_1", "a")
    };
    let had = h.take(&long, 2).unwrap();
    assert_eq!(had.until(), 2 + 3 * FOR_MS);
    assert!(h.take(&phone("run_2", "b"), 2).is_err());
    let later = 2 + FOR_MS;
    assert_eq!(
        who(&h, later),
        ["the phone: a"],
        "its session's time is over"
    );
    assert!(h.take(&ask("the phone", "b"), later).is_err());
    // It goes on past the time it was to have ended by: nobody else's yet.
    let past = had.until() + 1;
    let Err(Refusal::Taken(still)) = h.take(&ask("the phone", "b"), past) else {
        panic!("a run still uses it")
    };
    assert_eq!((still.session.as_str(), still.until()), ("a", past - 1));
    let heard = shown_here(&still);
    assert_eq!(
        heard.used_by(),
        "«the phone» is used by shop/a until a run of its has ended"
    );
    let v = not_taken(&heard, "Studio");
    let next = v["next"].as_str().unwrap();
    assert!(next.contains("a run still uses it"), "{next}");
    // (Said by the computer that keeps it: the clock of who hears of it may be
    // before or behind.)
    let ahead = Shown {
        past: false,
        ..heard
    };
    let next = not_taken(&ahead, "PC")["next"].to_string();
    assert!(next.contains("Its time is over in 1 min"), "{next}");
    h.run_ended("run_1");
    assert_eq!(who(&h, later), Vec::<String>::new());
    // Given back by its session meanwhile: free as the run ends.
    let now = m::now();
    h.take(&ask("the phone", "a"), now).unwrap();
    h.take(&phone("run_3", "a"), now).unwrap();
    assert_eq!(h.give_back("the phone", "a", None, now), Back::WithRun);
    assert!(h.take(&ask("the phone", "b"), now).is_err());
    // From then on its session waits for it as anybody does, and so does
    // another run of its.
    assert!(h.take(&ask("the phone", "a"), now).is_err());
    assert!(h.take(&phone("run_4", "a"), now).is_err());
    assert_eq!(h.give_back("the phone", "a", None, now), Back::Not);
    h.run_ended("run_3");
    assert!(h.take(&phone("run_4", "a"), now).is_ok(), "its own");
    assert!(h.take(&phone("run_5", "a"), now).is_err());
    // The end of a run is not the end of what its session has.
    h.run_ended("run_4");
    h.take(&ask("the phone", "a"), now).unwrap();
    h.take(&phone("run_6", "a"), now).unwrap();
    h.run_ended("run_6");
    assert_eq!(who(&h, now), ["the phone: a"]);
}

fn shown_here(h: &Hold) -> Shown {
    h.shown(None, "Studio", &str::to_string, m::now())
}

/// Sessions that wait for the server, each in a task of its own.
struct Line(std::sync::Arc<Holds>);

impl Line {
    fn waits(&self, session: &'static str) -> tokio::task::JoinHandle<Result<Hold, Refusal>> {
        let h = self.0.clone();
        tokio::spawn(async move {
            let wait = Duration::from_secs(20);
            h.take_in_turn(&ask("server", session), wait, &untold).await
        })
    }

    /// … for a moment, and leaves the line again.
    async fn asks(&self, session: &str) {
        let (short, ask) = (Duration::from_millis(30), ask("server", session));
        let got = self.0.take_in_turn(&ask, short, &untold).await;
        assert!(matches!(got, Err(Refusal::Taken(_))), "{got:?}");
    }

    /// Until so many stand in it.
    async fn is(&self, n: usize) {
        while self.0.lock().waiting.len() != n {
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
    }

    fn gives(&self, session: &str) {
        let back = self.0.give_back("server", session, None, m::now());
        assert_eq!(back, Back::Free, "{session}");
    }
}

#[tokio::test]
async fn who_waits_gets_it_in_turn() {
    let line = Line(std::sync::Arc::new(Holds::default()));
    let h = &line.0;
    h.take(&ask("server", "a"), m::now()).unwrap();
    // Nobody waits longer than it said.
    line.asks("z").await;
    line.asks("late").await;
    assert!(h.lock().waiting.is_empty());
    let b = line.waits("b");
    line.is(1).await;
    let c = line.waits("c");
    line.is(2).await;
    // One that asks again has its place again, unless that was too long ago.
    h.lock().left[1].1 -= KEEPS_PLACE_MS;
    let (z, late) = (line.waits("z"), line.waits("late"));
    line.is(4).await;
    assert!(h.lock().left.is_empty(), "each has one place");
    line.gives("a");
    assert_eq!(z.await.unwrap().unwrap().session, "z");
    line.gives("z");
    assert_eq!(b.await.unwrap().unwrap().session, "b");
    // Somebody who comes now does not go before who waits.
    line.gives("b");
    assert!(h.take(&ask("server", "d"), m::now()).is_err());
    assert_eq!(c.await.unwrap().unwrap().session, "c");
    line.gives("c");
    assert_eq!(late.await.unwrap().unwrap().session, "late");
    // (Who had its turn is behind the others the next time.)
    assert!(h.lock().left.is_empty());
    // Two of one session wait: both hear that it is theirs.
    let (e, too) = (line.waits("e"), line.waits("e"));
    line.is(2).await;
    line.gives("late");
    assert_eq!(e.await.unwrap().unwrap().session, "e");
    assert_eq!(too.await.unwrap().unwrap().session, "e");
    // What a person freed goes on to the next in line — unless it changed
    // since they looked.
    let f = line.waits("f");
    line.is(1).await;
    let has = h.all(m::now())[0].until();
    let stale = h.free("SERVER", Some(has - 1), m::now());
    assert!(matches!(stale, Err(Some(x)) if x.session == "e"));
    assert!(h.free("SERVER", Some(has), m::now()).is_ok());
    assert_eq!(f.await.unwrap().unwrap().session, "f");
    // One that goes away leaves the line, with what it got just then.
    let g = line.waits("g");
    line.is(1).await;
    g.abort();
    let _ = g.await;
    assert!(h.lock().waiting.is_empty());
    let place = h.line_up(&ask("server", "i")).unwrap();
    line.gives("f");
    assert_eq!(who(h, m::now()), ["server: i"]);
    drop(place);
    assert_eq!(who(h, m::now()), Vec::<String>::new());
    assert_eq!(h.free("server", None, m::now()), Err(None));
}

/// Who left the line and then came as it was free has had its turn: its old place
/// is gone.
#[tokio::test]
async fn who_took_it_directly_stands_behind_the_others_the_next_time() {
    let line = Line(std::sync::Arc::new(Holds::default()));
    let h = &line.0;
    h.take(&ask("server", "a"), m::now()).unwrap();
    line.asks("b").await;
    line.gives("a");
    h.take(&ask("server", "b"), m::now()).unwrap();
    assert!(h.lock().left.is_empty());
    line.gives("b");
    h.take(&ask("server", "a"), m::now()).unwrap();
    let c = line.waits("c");
    line.is(1).await;
    let b = line.waits("b");
    line.is(2).await;
    line.gives("a");
    assert_eq!(c.await.unwrap().unwrap().session, "c");
    line.gives("c");
    assert_eq!(b.await.unwrap().unwrap().session, "b");
}

#[test]
fn what_ended_sessions_had_is_free_a_minute_later() {
    let h = Holds::default();
    h.take(&ask("server", "a"), 1).unwrap();
    h.take(&ask("phone", "b"), 1).unwrap();
    let far = |ask: Ask| Ask {
        machine: Some("m_far".into()),
        ..ask
    };
    h.take(&far(ask("port", "a")), 1).unwrap();
    let used = far(of("run_1", "watch", "a"));
    h.take(&far(ask("watch", "a")), 1).unwrap();
    h.take(&used, 1).unwrap();
    h.note_away("m_pc", &ask("their server", "a"), Some(i64::MAX));
    let b_runs = |s: &str| s == "b";
    let all_run = |_: &str| true;
    let sweep = |runs: &dyn Fn(&str) -> bool, now| h.without_the_gone(runs, &all_run, now);
    assert!(sweep(&b_runs, 10).is_empty());
    // Back meanwhile: it had only started again.
    assert!(sweep(&all_run, 20_000).is_empty());
    assert!(sweep(&b_runs, 30_000).is_empty());
    assert!(sweep(&b_runs, 30_000 + GONE_MS - 1).is_empty());
    assert_eq!(who(&h, 40_000).len(), 4);
    let over = 30_000 + GONE_MS;
    let tell = sweep(&b_runs, over);
    assert_eq!(tell.len(), 1, "given back there");
    assert!(tell[0].is("m_pc", "TheirServer", "a"));
    // That computer did not answer: it is told again, until it has heard.
    assert!(sweep(&b_runs, over + 1).is_empty());
    let tell = sweep(&b_runs, over + TELL_AGAIN_MS);
    assert_eq!(tell.len(), 1);
    h.heard(&tell[0]);
    assert!(sweep(&b_runs, over + 9 * TELL_AGAIN_MS).is_empty());
    // The session of another computer is not this one's to know of …
    assert_eq!(who(&h, over), ["phone: b", "port: a", "watch: a"]);
    // … but that computer may run nothing here any more: only what a run
    // still uses waits for that one's end.
    h.without_the_gone(&b_runs, &|_| false, over + 2);
    assert_eq!(who(&h, over + 3), ["phone: b", "watch: a"]);
    // What a session gave back while its computer could not be reached is
    // said as soon as it can be, though it runs on.
    h.note_away("m_pc", &ask("their phone", "b"), Some(i64::MAX));
    assert!(sweep(&b_runs, over + 3).is_empty());
    h.note_back("m_pc", &ask("their phone", "b"), over + 3);
    assert!(sweep(&b_runs, over + 4).is_empty());
    assert_eq!(sweep(&b_runs, over + 3 + TELL_AGAIN_MS).len(), 1);
}

#[test]
fn a_third_computer_hears_only_that_it_is_taken() {
    let h = Hold {
        machine: Some("m_mac".into()),
        note: Some("the new product".into()),
        ..ask("phone", "a").holds(5)
    };
    let name = |id: &str| format!("name of {id}");
    let heard = |to: Option<&str>| h.shown(to, "Studio", &name, 5);
    // Here, and on the computer that session is on.
    assert_eq!(heard(None).on.as_deref(), Some("name of m_mac"));
    assert_eq!(heard(None).by, "shop/a");
    let its = heard(Some("m_mac"));
    assert_eq!(
        (its.on, its.note.as_deref()),
        (None, Some("the new product"))
    );
    let third = heard(Some("m_laptop"));
    assert_eq!(third.by, "a session of another computer");
    assert_eq!((third.on, third.note), (None, None));
    assert_eq!((third.since, third.until), (5, 5 + FOR_MS));
    // One of this computer's sessions, to another one.
    let ours = Hold {
        machine: None,
        ..h.clone()
    };
    let there = ours.shown(Some("m_mac"), "Studio", &name, 5);
    assert_eq!(there.on.as_deref(), Some("Studio"));
    assert!(there
        .used_by()
        .starts_with("«phone» is used by shop/a (on Studio) until "));
}

#[test]
fn it_is_kept_over_a_restart_but_for_what_runs_had() {
    let dir = tempfile::tempdir().unwrap();
    let h = Holds::load(Some(dir.path()));
    let now = m::now();
    h.take(&ask("server", "a"), now).unwrap();
    h.take(&of("run_1", "phone", "a"), now).unwrap();
    h.note_away("m_pc", &ask("their server", "a"), Some(now + FOR_MS));
    let file = dir.path().join("machines/holds.json");
    let mut v: Value = crate::persist::read_json(&file).unwrap();
    // One entry nobody can read costs no other.
    v["here"].as_array_mut().unwrap().push(json!(7));
    crate::persist::write_json_private(&file, &v).unwrap();
    let h = Holds::load(Some(dir.path()));
    assert_eq!(who(&h, now), ["server: a"]);
    assert_eq!(h.lock().away.len(), 1);
    let over = who(&h, now + FOR_MS);
    assert_eq!(over, Vec::<String>::new(), "its time is over");
}
