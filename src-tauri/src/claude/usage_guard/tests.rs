use super::*;

const NOW: i64 = 1_800_000_000_000;
const HOUR: i64 = 3_600_000;

fn window(key: &str, label: &str, pct: f64, resets_in: Option<i64>) -> PlanWindow {
    PlanWindow {
        key: key.into(),
        label: label.into(),
        pct,
        resets_at: resets_in.map(|d| NOW + d),
        severity: None,
    }
}

fn model(id: &str, label: &str) -> ModelInfo {
    ModelInfo {
        id: id.into(),
        label: label.into(),
        context_window: None,
    }
}

#[test]
fn the_session_and_weekly_windows_pause_the_account_a_model_window_its_model() {
    assert_eq!(scope_of("five_hour"), Some(Scope::Account));
    assert_eq!(scope_of("seven_day"), Some(Scope::Account));
    assert_eq!(
        scope_of("seven_day_opus"),
        Some(Scope::Model("opus".into()))
    );
    assert_eq!(
        scope_of("seven_day_fable"),
        Some(Scope::Model("fable".into()))
    );
    // Extra usage and a scope it cannot tie to sessions: left alone.
    assert_eq!(scope_of("seven_day_overage_included"), None);
    assert_eq!(scope_of("seven_day_scoped"), None);
    assert_eq!(scope_of("overage"), None);
    assert_eq!(scope_of("seven_day_"), None);

    let opus = model("claude-opus-4-7", "Opus 4.7");
    let fable = model("claude-fable-5-2", "Fable 5.2");
    assert!(model_matches(None, Some(&opus)));
    assert!(model_matches(Some("opus"), Some(&opus)));
    assert!(!model_matches(Some("opus"), Some(&fable)));
    assert!(model_matches(Some("fable"), Some(&fable)));
    // The window's slug may carry the label's version.
    assert!(model_matches(Some("fable_5"), Some(&model("x", "Fable 5"))));
    // No model known: a per-model window cannot claim it.
    assert!(!model_matches(Some("opus"), None));
    // A word, not a part of one.
    assert!(!model_matches(Some("pus"), Some(&opus)));
}

#[test]
fn a_window_pauses_once_at_the_threshold_until_it_resets() {
    let s = GuardSettings::default();
    let w = window("five_hour", "Current session", 91.0, Some(HOUR));
    assert!(should_pause(&s, &w, "default", &[], &[], NOW));
    // Below the threshold, no reset known, a reset passed: no.
    assert!(!should_pause(
        &s,
        &window("five_hour", "", 89.9, Some(HOUR)),
        "default",
        &[],
        &[],
        NOW
    ));
    assert!(!should_pause(
        &s,
        &window("five_hour", "", 95.0, None),
        "default",
        &[],
        &[],
        NOW
    ));
    assert!(!should_pause(
        &s,
        &window("five_hour", "", 95.0, Some(-1)),
        "default",
        &[],
        &[],
        NOW
    ));
    // Off, or a window it does not watch: no.
    let off = GuardSettings {
        enabled: false,
        ..GuardSettings::default()
    };
    assert!(!should_pause(&off, &w, "default", &[], &[], NOW));
    assert!(!should_pause(
        &s,
        &window("overage", "", 100.0, Some(HOUR)),
        "default",
        &[],
        &[],
        NOW
    ));
    // The threshold is the setting's.
    let low = GuardSettings {
        threshold_pct: 80,
        ..GuardSettings::default()
    };
    assert!(should_pause(
        &low,
        &window("five_hour", "", 80.0, Some(HOUR)),
        "default",
        &[],
        &[],
        NOW
    ));

    // Paused already, or paused and resumed in this very window: once.
    let paused = Pause {
        id: "up_1".into(),
        account: "default".into(),
        window: "five_hour".into(),
        resets_at: NOW + HOUR,
        ..Default::default()
    };
    assert!(!should_pause(
        &s,
        &w,
        "default",
        std::slice::from_ref(&paused),
        &[],
        NOW
    ));
    let ended = Pause {
        ended: Some(Ended::Resumed),
        ..paused.clone()
    };
    assert!(!should_pause(
        &s,
        &w,
        "default",
        std::slice::from_ref(&ended),
        &[],
        NOW
    ));
    // The next window (a later reset) pauses again.
    let next = window("five_hour", "", 92.0, Some(6 * HOUR));
    assert!(should_pause(&s, &next, "default", &[ended], &[], NOW));
    // Another account, another window: its own.
    assert!(should_pause(
        &s,
        &w,
        "acc_2",
        std::slice::from_ref(&paused),
        &[],
        NOW
    ));
    assert!(should_pause(
        &s,
        &window("seven_day", "", 95.0, Some(24 * HOUR)),
        "default",
        &[paused],
        &[],
        NOW
    ));
    // Resumed by hand: not again before that window resets.
    let held = vec![("default".to_string(), "five_hour".to_string(), NOW + HOUR)];
    assert!(!should_pause(&s, &w, "default", &[], &held, NOW));
    assert!(should_pause(&s, &next, "default", &[], &held, NOW));
}

#[test]
fn near_the_threshold_usage_is_read_every_minute() {
    let s = GuardSettings::default();
    assert!(near(&s, &[window("five_hour", "", 80.0, Some(HOUR))], NOW));
    assert!(!near(&s, &[window("five_hour", "", 79.9, Some(HOUR))], NOW));
    assert!(!near(&s, &[window("five_hour", "", 85.0, Some(-1))], NOW));
    assert!(!near(&s, &[window("overage", "", 99.0, Some(HOUR))], NOW));
    let off = GuardSettings {
        enabled: false,
        ..GuardSettings::default()
    };
    assert!(!near(
        &off,
        &[window("five_hour", "", 95.0, Some(HOUR))],
        NOW
    ));
}

#[test]
fn a_window_reads_empty_once_it_has_reset() {
    assert_eq!(
        pct_now(&window("five_hour", "", 97.0, Some(HOUR)), NOW),
        97.0
    );
    assert_eq!(pct_now(&window("five_hour", "", 97.0, Some(0)), NOW), 0.0);
    assert_eq!(pct_now(&window("five_hour", "", 97.0, None), NOW), 97.0);
}

#[test]
fn times_and_windows_read_as_people_say_them() {
    assert_eq!(span_text(30_000), "in under a minute");
    assert_eq!(span_text(60_000), "in 1 min");
    assert_eq!(span_text(4 * 60_000 + 10), "in 5 min");
    assert_eq!(span_text(76 * 60_000), "in 1 h 16 min");
    assert_eq!(span_text(2 * HOUR), "in 2 h");
    assert_eq!(span_text(72 * HOUR), "in 3 days");
    assert_eq!(
        window_words("five_hour", "Current session"),
        "the 5-hour limit"
    );
    assert_eq!(
        window_words("seven_day", "Weekly · all models"),
        "the weekly limit"
    );
    assert_eq!(
        window_words("seven_day_opus", "Weekly · Opus"),
        "the weekly Opus limit"
    );
    assert_eq!(window_words("odd", "Something"), "the something limit");
}

#[test]
fn a_resumed_session_is_told_what_stopped() {
    let p = Pause {
        window: "five_hour".into(),
        label: "Current session".into(),
        pct: 91.4,
        ..Default::default()
    };
    let s = PausedSession {
        doing: vec![
            "the turn it was working on".into(),
            "Agent “audio timing + STT checks”".into(),
        ],
        todos: Some((3, 7)),
        ..Default::default()
    };
    let text = resume_message(&p, &s);
    assert!(text.starts_with("Mother Claude paused this session at 91 % of the 5-hour limit"));
    assert!(text.contains("Continue exactly where you left off."));
    assert!(text.contains("- Agent “audio timing + STT checks”"));
    assert!(text.contains("Start again what did not finish"));
    assert!(text.contains("3 of 7 done"));
    // Nothing more to say: just the first lines.
    let plain = resume_message(&p, &PausedSession::default());
    assert!(!plain.contains("stopped:"));
    assert!(!plain.contains("todo"));
}

#[test]
fn settings_take_only_what_makes_sense() {
    let s = GuardSettings::default();
    assert!(s.enabled && s.auto_resume && s.include_elsewhere);
    assert_eq!((s.threshold_pct, s.buffer_secs), (90, 60));
    let next = s
        .with(&SettingsPatch {
            threshold_pct: Some(85),
            auto_resume: Some(false),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(next.threshold_pct, 85);
    assert!(!next.auto_resume);
    assert!(next.enabled);
    for bad in [49, 100, 0] {
        let e = s
            .with(&SettingsPatch {
                threshold_pct: Some(bad),
                ..Default::default()
            })
            .unwrap_err();
        assert!(e.contains("50 to 99"), "{e}");
    }
    assert!(s
        .with(&SettingsPatch {
            buffer_secs: Some(MAX_BUFFER_SECS + 1),
            ..Default::default()
        })
        .is_err());
}

#[test]
fn the_state_survives_a_restart_and_keeps_a_short_history() {
    let dir = tempfile::tempdir().unwrap();
    let guard = UsageGuard::load(Some(dir.path()));
    assert!(guard.active().is_empty());
    {
        let mut s = guard.lock();
        s.settings.threshold_pct = 80;
        for i in 0..14 {
            s.pauses.push(Pause {
                id: format!("up_{i}"),
                account: "default".into(),
                window: "five_hour".into(),
                ended: (i < 13).then_some(Ended::Resumed),
                ..Default::default()
            });
        }
        s.held_off.push(HeldOff {
            account: "default".into(),
            window: "five_hour".into(),
            until: NOW - 1,
        });
        prune(&mut s, NOW);
        guard.save(&s);
    }
    let again = UsageGuard::load(Some(dir.path()));
    let view = again.view();
    assert_eq!(view.settings.threshold_pct, 80);
    // The active one first, then the last ten that ended.
    assert_eq!(view.pauses.len(), 1 + HISTORY);
    assert!(view.pauses[0].active());
    assert_eq!(view.pauses[0].id, "up_13");
    assert_eq!(again.active().len(), 1);
    // A hold-off whose window reset is gone.
    assert!(again.lock().held_off.is_empty());
    // A file with a threshold out of range is brought back into it.
    std::fs::write(
        dir.path().join(FILE),
        r#"{"settings":{"enabled":true,"thresholdPct":5,"bufferSecs":999999}}"#,
    )
    .unwrap();
    let odd = UsageGuard::load(Some(dir.path()));
    assert_eq!(odd.settings().threshold_pct, MIN_THRESHOLD);
    assert_eq!(odd.settings().buffer_secs, MAX_BUFFER_SECS);
}

#[test]
fn a_pause_covers_its_account_and_model() {
    use crate::claude::model::AccountRef;
    let p = Pause {
        account: "acc_2".into(),
        ..Default::default()
    };
    let mut s = SessionSummary::default();
    assert!(!p.covers(&s), "no account: the Default's");
    s.account = Some(AccountRef {
        id: "acc_2".into(),
        name: "Work".into(),
        color: String::new(),
        kind: crate::claude::accounts::AccountKind::Directory,
    });
    assert!(p.covers(&s));
    let opus_only = Pause {
        model: Some("opus".into()),
        ..p.clone()
    };
    assert!(!opus_only.covers(&s));
    s.model = Some(model("claude-opus-4-7", "Opus 4.7"));
    assert!(opus_only.covers(&s));
    let default = Pause {
        account: DEFAULT_ID.into(),
        ..Default::default()
    };
    assert!(default.covers(&SessionSummary::default()));
    // Claude's plan says nothing about ChatGPT's.
    let chatgpt = SessionSummary {
        assistant: Some(crate::claude::model::Assistant::ChatGpt),
        ..Default::default()
    };
    assert!(!default.covers(&chatgpt));
}

#[test]
fn a_message_leaves_a_session_alone_even_one_idle_when_it_paused() {
    let stopped = PausedSession {
        id: "s1".into(),
        stopped: true,
        ..Default::default()
    };
    let mut pauses = vec![
        Pause {
            id: "up_1".into(),
            account: DEFAULT_ID.into(),
            sessions: vec![stopped],
            ..Default::default()
        },
        Pause {
            id: "up_2".into(),
            account: "acc_2".into(),
            ..Default::default()
        },
        Pause {
            id: "up_3".into(),
            account: DEFAULT_ID.into(),
            ended: Some(Ended::Resumed),
            ..Default::default()
        },
    ];
    // On the list: released once.
    assert!(release(&mut pauses, "s1", None));
    assert!(pauses[0].sessions[0].released);
    assert!(!release(&mut pauses, "s1", None), "already");
    // Idle when it paused (not on the list): added, left alone, never
    // resumed (it is not one the pause stopped). Only the pauses that cover
    // it, and never an ended one.
    let idle = SessionSummary {
        id: "s2".into(),
        name: "docs".into(),
        ..Default::default()
    };
    assert!(release(&mut pauses, "s2", Some(&idle)));
    let added = pauses[0].sessions.iter().find(|s| s.id == "s2").unwrap();
    assert!(added.released && !added.stopped);
    assert_eq!(added.name, "docs");
    assert!(pauses[1].sessions.is_empty(), "another account's pause");
    assert!(pauses[2].sessions.is_empty(), "an ended pause");
    // Unknown to the session list: nothing to add.
    assert!(!release(&mut pauses, "s3", None));
}

#[test]
fn the_timer_wakes_at_the_resume_never_spinning_on_a_due_pause() {
    let on = GuardSettings::default();
    let pause = |resume_in: i64, hold: bool| Pause {
        id: "up_1".into(),
        resume_at: NOW + resume_in,
        hold,
        ..Default::default()
    };
    // Nothing paused, or far off: the tick.
    assert_eq!(wait_until_next(&on, &[], NOW), TICK);
    assert_eq!(wait_until_next(&on, &[pause(HOUR, false)], NOW), TICK);
    // Sooner than the tick: at the resume.
    assert_eq!(
        wait_until_next(&on, &[pause(5_000, false)], NOW),
        Duration::from_secs(5)
    );
    // Due (or overdue) but still active: the shortest wait, never zero.
    assert_eq!(
        wait_until_next(&on, &[pause(-60_000, false)], NOW),
        MIN_WAIT
    );
    // Held, or resuming by itself off: nothing to time.
    assert_eq!(wait_until_next(&on, &[pause(-60_000, true)], NOW), TICK);
    let off = GuardSettings {
        auto_resume: false,
        ..GuardSettings::default()
    };
    assert_eq!(wait_until_next(&off, &[pause(-60_000, false)], NOW), TICK);
}

#[test]
fn teams_wait_for_a_whole_account_pause_or_their_models() {
    let g = UsageGuard::load(None);
    g.lock().pauses.push(Pause {
        id: "up_1".into(),
        account: DEFAULT_ID.into(),
        window: "seven_day_opus".into(),
        label: "Weekly · Opus".into(),
        pct: 92.4,
        model: Some("opus".into()),
        resume_at: NOW + 72 * HOUR,
        ..Default::default()
    });
    // A model's window holds only that model, alias or full id.
    assert!(g.account_pause(DEFAULT_ID).is_none());
    let p = g.model_pause(DEFAULT_ID, "opus").unwrap();
    assert!(g.model_pause(DEFAULT_ID, "claude-opus-5-5").is_some());
    assert!(g.model_pause(DEFAULT_ID, "sonnet").is_none());
    assert!(g.model_pause(DEFAULT_ID, "").is_none());
    assert!(g.model_pause("acc_2", "opus").is_none());
    assert_eq!(
        pause_reason(&p, NOW),
        "Mother Claude paused this account's sessions on that model at 92 % of the weekly \
         Opus limit (it resumes in 3 days)"
    );
    let held = Pause {
        hold: true,
        model: None,
        window: "five_hour".into(),
        ..p
    };
    assert_eq!(
        pause_reason(&held, NOW),
        "Mother Claude paused this account's sessions at 92 % of the 5-hour limit (until \
         someone resumes it)"
    );
}

#[test]
fn a_session_two_limits_paused_resumes_with_the_last_one() {
    let from_five_hour = PausedSession {
        id: "s1".into(),
        name: "auth".into(),
        owned: true,
        cwd: "/w/auth".into(),
        stopped: true,
        doing: vec!["the turn it was working on".into(), "Agent “tests”".into()],
        todos: Some((2, 5)),
        model: Some("claude-opus-5-5".into()),
        resumed_at: Some(NOW),
        ..Default::default()
    };
    let mut pauses = vec![
        Pause {
            id: "up_week".into(),
            account: DEFAULT_ID.into(),
            window: "seven_day".into(),
            sessions: vec![PausedSession {
                id: "s1".into(),
                stopped: false,
                doing: vec!["the turn it was working on".into()],
                ..Default::default()
            }],
            ..Default::default()
        },
        Pause {
            id: "up_done".into(),
            ended: Some(Ended::Resumed),
            ..Default::default()
        },
    ];
    // Merged into the pause that still holds it: stopped, everything that
    // stopped named once, what it ran with kept.
    hand_over(&mut pauses, "up_week", &from_five_hour);
    let s = &pauses[0].sessions[0];
    assert!(s.stopped);
    assert_eq!(
        s.doing,
        vec![
            "the turn it was working on".to_string(),
            "Agent “tests”".to_string()
        ]
    );
    assert_eq!(s.todos, Some((2, 5)));
    assert_eq!(s.model.as_deref(), Some("claude-opus-5-5"));
    assert_eq!(s.cwd, "/w/auth");
    // Not on its list yet: added, never as resumed already.
    let other = PausedSession {
        id: "s2".into(),
        ..from_five_hour.clone()
    };
    hand_over(&mut pauses, "up_week", &other);
    let added = pauses[0].sessions.iter().find(|s| s.id == "s2").unwrap();
    assert!(added.stopped && added.resumed_at.is_none());
    // An ended pause takes nothing.
    hand_over(&mut pauses, "up_done", &other);
    assert!(pauses[1].sessions.is_empty());
}

const MIN: i64 = 60_000;

/// A live session of the Default account, `status` with activity `kind`.
fn live(
    id: &str,
    owned: bool,
    status: SessionStatus,
    kind: ActivityKind,
    resumes_at: Option<i64>,
) -> SessionSummary {
    let mut s = SessionSummary {
        id: id.into(),
        owned,
        live: true,
        status,
        ..Default::default()
    };
    // Started elsewhere: reached through the plugin's hooks.
    if !owned {
        s.control.channel = ControlChannel::Hooks;
    }
    s.activity.kind = kind;
    s.activity.resumes_at = resumes_at;
    if kind == ActivityKind::Scheduled {
        s.activity.detail = Some("Check the deploy".into());
    }
    s
}

#[test]
fn a_scheduled_run_is_held_and_stopped_when_it_starts_a_turn() {
    use ActivityKind::{Idle, Scheduled, Thinking, Tool};
    use SessionStatus::{Background, Working};
    let mut p = Pause {
        id: "up_1".into(),
        account: DEFAULT_ID.into(),
        paused_at: NOW - HOUR,
        resume_at: NOW + HOUR,
        ..Default::default()
    };
    // Waiting on a wakeup due before the resume: held, with what runs.
    let waiting = live("s1", false, Background, Scheduled, Some(NOW + 10 * MIN));
    let hold = Watch::Hold {
        at: Some(NOW + 10 * MIN),
        run: Some("Check the deploy".into()),
    };
    assert_eq!(watch_one(&p, &waiting, NOW, None, None), hold);
    // Due after the resume: it runs once work goes on anyway — unless the
    // pause waits for someone.
    let later = live("s9", false, Background, Scheduled, Some(NOW + 2 * HOUR));
    assert_eq!(watch_one(&p, &later, NOW, None, None), Watch::Leave);
    let waits = Pause {
        hold: true,
        ..p.clone()
    };
    assert!(matches!(
        watch_one(&waits, &later, NOW, None, None),
        Watch::Hold { .. }
    ));
    // A recurring job whose next run is unknown: held.
    let cron = live("s8", false, Background, Scheduled, None);
    assert!(matches!(
        watch_one(&p, &cron, NOW, None, None),
        Watch::Hold { at: None, .. }
    ));
    // Nothing reaches it (no hooks, no tmux pane): never shown as held.
    let mut unreachable = live("s7", false, Background, Scheduled, Some(NOW + 10 * MIN));
    unreachable.control.channel = ControlChannel::None;
    assert_eq!(watch_one(&p, &unreachable, NOW, None, None), Watch::Leave);
    // Noted once.
    p.sessions.push(held_entry(
        &waiting,
        Some(NOW + 10 * MIN),
        Some("Check the deploy".into()),
    ));
    assert_eq!(watch_one(&p, &waiting, NOW, None, None), Watch::Leave);

    // The run starts a turn (a session started elsewhere too): stopped, also
    // when it fires a little early.
    let fired = live("s1", false, Working, Thinking, None);
    assert_eq!(
        watch_one(&p, &fired, NOW + 10 * MIN, None, None),
        Watch::Stop { fired: true }
    );
    assert_eq!(
        watch_one(&p, &fired, NOW + 8 * MIN, None, None),
        Watch::Stop { fired: true }
    );
    // Typed there well before the run: someone's turn, which releases it.
    assert_eq!(watch_one(&p, &fired, NOW, None, None), Watch::Release);
    // Released: left alone, whatever starts its turns.
    p.sessions[0].released = true;
    assert_eq!(
        watch_one(&p, &fired, NOW + 10 * MIN, None, None),
        Watch::Leave
    );

    // Mother Claude's own: any turn nobody sent it is stopped again...
    let own = live("s2", true, Working, Tool, None);
    assert_eq!(
        watch_one(&p, &own, NOW, None, None),
        Watch::Stop { fired: false }
    );
    // ...but not one someone started or continued since the pause began.
    assert_eq!(
        watch_one(&p, &own, NOW, Some(NOW - MIN), None),
        Watch::Leave
    );
    assert_eq!(
        watch_one(&p, &own, NOW, Some(NOW - 2 * HOUR), None),
        Watch::Stop { fired: false }
    );
    // Started elsewhere and not held: a turn typed there goes on.
    let typed = live("s3", false, Working, Tool, None);
    assert_eq!(watch_one(&p, &typed, NOW, None, None), Watch::Leave);
    // Idle: nothing to do.
    let idle = live("s4", true, SessionStatus::Idle, Idle, None);
    assert_eq!(watch_one(&p, &idle, NOW, None, None), Watch::Leave);
}

#[test]
fn a_stopped_run_is_recorded_once_and_no_longer_held() {
    let waiting = live(
        "s1",
        false,
        SessionStatus::Background,
        ActivityKind::Scheduled,
        Some(NOW),
    );
    let mut p = Pause {
        id: "up_1".into(),
        sessions: vec![held_entry(
            &waiting,
            Some(NOW),
            Some("Check the deploy".into()),
        )],
        ..Default::default()
    };
    let turn = run_words(Some("Check the deploy"));
    assert_eq!(
        turn,
        "the turn its scheduled run “Check the deploy” started while it was paused"
    );
    let stopped = PausedSession {
        id: "s1".into(),
        stopped: true,
        doing: vec![turn.clone()],
        model: Some("claude-opus-5-5".into()),
        ..Default::default()
    };
    merge_stopped(&mut p, stopped.clone());
    merge_stopped(&mut p, stopped);
    let s = &p.sessions[0];
    assert!(s.stopped && !s.held && !s.released);
    assert_eq!(s.doing, vec![turn]);
    assert_eq!(s.run.as_deref(), Some("Check the deploy"));
    assert_eq!(s.model.as_deref(), Some("claude-opus-5-5"));
    // It is told what stopped when the pause resumes.
    let p = Pause {
        pct: 91.0,
        window: "five_hour".into(),
        ..p
    };
    let text = resume_message(&p, &p.sessions[0]);
    assert!(
        text.contains("- the turn its scheduled run “Check the deploy” started"),
        "{text}"
    );
    assert_eq!(
        run_words(None),
        "the turn a scheduled run (a wakeup or a cron job) started while it was paused"
    );
}

// ───────────────────────── paused by hand, resumed alone ─────────────────────

fn bash_step() -> StepView {
    StepView {
        tool: "Bash".into(),
        detail: Some("Run the tests".into()),
        since: Some(NOW - MIN),
        more: 0,
    }
}

#[test]
fn a_pause_by_hand_waits_for_the_step_and_never_cuts_one_off() {
    let asked = Pausing {
        since: NOW,
        ..Default::default()
    };
    let owned = |working: bool, waiting: bool, step: Option<StepView>| Facts {
        channel: ControlChannel::Owned,
        hooks: false,
        working,
        waiting,
        step,
    };
    // Nothing runs: paused as it is.
    assert_eq!(moment(&owned(false, false, None), &asked), Moment::Idle);
    // A step runs: it waits for it, saying which.
    assert_eq!(
        moment(&owned(true, false, Some(bash_step())), &asked),
        Moment::Wait {
            step: "Bash: Run the tests".into(),
            since: Some(NOW - MIN)
        }
    );
    // Between two steps (Claude writes): stopped now.
    assert_eq!(
        moment(&owned(true, false, None), &asked),
        Moment::Stop { cut: None }
    );
    // An answer it waits for is no step: stopped now, asked again later.
    assert_eq!(
        moment(&owned(true, true, Some(bash_step())), &asked),
        Moment::Stop { cut: None }
    );
    // Now: the step is cut off, and named.
    let now = Pausing {
        now: true,
        ..asked.clone()
    };
    assert_eq!(
        moment(&owned(true, false, Some(bash_step())), &now),
        Moment::Stop {
            cut: Some("Bash: Run the tests".into())
        }
    );

    // Started elsewhere, through its hooks: asked to stop at its next tool
    // call (never inside one), then its turn's end is awaited.
    let hooks = |step: Option<StepView>| Facts {
        channel: ControlChannel::Hooks,
        hooks: true,
        working: true,
        waiting: false,
        step,
    };
    assert_eq!(moment(&hooks(Some(bash_step())), &asked), Moment::Ask);
    let sent = Pausing {
        next_tool: true,
        ..asked.clone()
    };
    assert_eq!(moment(&hooks(None), &sent), Moment::Asked);
    // Through its hooks there is no "now": still its next tool call.
    assert_eq!(moment(&hooks(None), &now), Moment::Ask);
    // In tmux with hooks: the hooks — unless the person chose now (Escape).
    let tmux = |hooks: bool, step: Option<StepView>| Facts {
        channel: ControlChannel::Tmux,
        hooks,
        working: true,
        waiting: false,
        step,
    };
    assert_eq!(moment(&tmux(true, Some(bash_step())), &asked), Moment::Ask);
    assert_eq!(
        moment(&tmux(true, Some(bash_step())), &now),
        Moment::Stop {
            cut: Some("Bash: Run the tests".into())
        }
    );
    // Tmux alone: between two steps, as Mother Claude's own.
    assert!(matches!(
        moment(&tmux(false, Some(bash_step())), &asked),
        Moment::Wait { .. }
    ));
    assert_eq!(
        moment(&tmux(false, None), &asked),
        Moment::Stop { cut: None }
    );

    // Parallel calls are named as one step.
    let three = StepView {
        tool: "Read".into(),
        detail: Some("lib.rs".into()),
        since: None,
        more: 2,
    };
    assert_eq!(three.words(), "Read: lib.rs and 2 more");
}

fn manual_pause(session: &str) -> Pause {
    Pause {
        id: "up_hand".into(),
        kind: PauseKind::Manual,
        session: Some(session.into()),
        by: Some("Studio Mac".into()),
        account: DEFAULT_ID.into(),
        paused_at: NOW - MIN,
        hold: true,
        sessions: vec![PausedSession {
            id: session.into(),
            name: "Docs writer".into(),
            owned: true,
            cwd: "/tmp/docs".into(),
            ..Default::default()
        }],
        ..Default::default()
    }
}

#[test]
fn a_pause_by_hand_holds_its_one_session() {
    use ActivityKind::{Thinking, Tool};
    use SessionStatus::Working;
    let mut p = manual_pause("s1");
    let own = live("s1", true, Working, Tool, None);
    let other = live("s2", true, Working, Tool, None);
    assert!(p.covers(&own) && !p.covers(&other));
    assert!(p.holds("s1") && !p.holds("s2"));
    // Waiting for its moment: that turn goes on until then.
    p.pausing = Some(Pausing {
        since: NOW,
        ..Default::default()
    });
    assert_eq!(watch_one(&p, &own, NOW, None, None), Watch::Leave);
    p.pausing = None;
    // In place: a turn Mother Claude's own session starts by itself is
    // stopped; one typed in a session elsewhere means someone went on.
    assert_eq!(
        watch_one(&p, &own, NOW, None, None),
        Watch::Stop { fired: false }
    );
    let elsewhere = live("s1", false, Working, Thinking, None);
    assert_eq!(watch_one(&p, &elsewhere, NOW, None, None), Watch::Release);
    // Its hooks heard: a turn nobody typed since the pause (a background
    // task's result, a relay that woke it) is stopped as well; one typed
    // there after it is someone's.
    for typed in [0, p.paused_at - MIN] {
        assert_eq!(
            watch_one(&p, &elsewhere, NOW, None, Some(typed)),
            Watch::Stop { fired: false }
        );
    }
    assert_eq!(
        watch_one(&p, &elsewhere, NOW, None, Some(p.paused_at + 1)),
        Watch::Release
    );
    // It never keeps a limit from pausing the account.
    assert!(should_pause(
        &GuardSettings::default(),
        &window("five_hour", "5-hour", 95.0, Some(HOUR)),
        DEFAULT_ID,
        &[p.clone()],
        &[],
        NOW
    ));
    // A message someone sends it ends it.
    let mut pauses = vec![p];
    assert!(release(&mut pauses, "s1", None));
    assert_eq!(pauses[0].ended, Some(Ended::ResumedByHand));
    assert!(!pauses[0].holds("s1"));
}

#[test]
fn resuming_one_session_leaves_the_others_paused() {
    let stopped = |id: &str, doing: &str| PausedSession {
        id: id.into(),
        name: id.into(),
        owned: true,
        cwd: format!("/tmp/{id}"),
        stopped: true,
        doing: vec![doing.into()],
        model: Some("claude-opus-5-5".into()),
        ..Default::default()
    };
    let limit = Pause {
        id: "up_5h".into(),
        account: DEFAULT_ID.into(),
        window: "five_hour".into(),
        label: "5-hour".into(),
        pct: 92.0,
        paused_at: NOW - HOUR,
        resets_at: NOW + HOUR,
        resume_at: NOW + HOUR + MIN,
        sessions: vec![
            stopped("s1", "the turn it was working on"),
            stopped("s2", "the turn it was working on"),
        ],
        ..Default::default()
    };
    let mut hand = manual_pause("s1");
    hand.sessions[0].stopped = true;
    hand.sessions[0].doing = vec!["Agent “Explore the repo”".into()];
    let mut pauses = vec![limit, hand];

    let out = take_out(&mut pauses, "s1", None, NOW).unwrap();
    // Out of both; the limit's pause goes on for s2.
    assert_eq!(out.pauses, vec!["up_5h".to_string(), "up_hand".to_string()]);
    assert!(pauses[0].active());
    assert!(!pauses[0].holds("s1") && pauses[0].holds("s2"));
    assert_eq!(pauses[0].sessions[0].resumed_at, Some(NOW));
    assert_eq!(pauses[1].ended, Some(Ended::ResumedByHand));
    // Told everything that stopped, once, as paused by hand.
    assert!(out.entry.stopped);
    assert_eq!(
        out.entry.doing,
        vec![
            "the turn it was working on".to_string(),
            "Agent “Explore the repo”".to_string()
        ]
    );
    assert_eq!(out.entry.model.as_deref(), Some("claude-opus-5-5"));
    let text = told_what_stopped(out.intro.clone(), &out.entry);
    assert!(
        text.starts_with("The user paused this session in Mother Claude and resumes it now."),
        "{text}"
    );
    assert!(text.contains("- Agent “Explore the repo”"), "{text}");
    // Not held any more: nothing to take it out of.
    assert!(take_out(&mut pauses, "s1", None, NOW).is_none());

    // A limit's alone, before its reset: said so.
    let out = take_out(&mut pauses, "s2", None, NOW).unwrap();
    assert!(
        out.intro
            .contains("the user resumes it now, before the limit resets"),
        "{}",
        out.intro
    );
    assert!(
        out.intro.contains("92 % of the 5-hour limit"),
        "{}",
        out.intro
    );

    // Idle when the limit paused (not on its list), its new work held: taken
    // out too, with nothing to tell.
    let idle = SessionSummary {
        id: "s3".into(),
        name: "notes".into(),
        ..Default::default()
    };
    let out = take_out(&mut pauses, "s3", Some(&idle), NOW).unwrap();
    assert!(!out.entry.stopped && out.entry.doing.is_empty());
    let added = pauses[0].sessions.iter().find(|e| e.id == "s3").unwrap();
    assert_eq!(added.resumed_at, Some(NOW));
}

#[test]
fn the_summary_says_how_a_pause_holds_a_session() {
    let mut p = manual_pause("s1");
    p.pausing = Some(Pausing {
        since: NOW,
        step: Some("Bash: Run the tests".into()),
        step_since: Some(NOW - MIN),
        ..Default::default()
    });
    let s = summary_of(&p, "s1", true);
    assert_eq!((s.kind.as_str(), s.state.as_str()), ("manual", "pausing"));
    assert_eq!(s.step.as_deref(), Some("Bash: Run the tests"));
    assert_eq!(s.since, NOW);
    assert_eq!(
        s.resume_at, None,
        "paused by hand: until someone resumes it"
    );
    assert_eq!(s.background.as_deref(), Some("wait"));
    assert_eq!(s.by.as_deref(), Some("Studio Mac"));
    p.pausing = None;
    assert_eq!(summary_of(&p, "s1", true).state, "paused");
    p.sessions[0].stopped = true;
    assert_eq!(summary_of(&p, "s1", true).state, "stopped");

    let mut limit = Pause {
        id: "up_5h".into(),
        window: "five_hour".into(),
        label: "5-hour".into(),
        pct: 93.0,
        resume_at: NOW + HOUR,
        sessions: vec![PausedSession {
            id: "s2".into(),
            held: true,
            run_at: Some(NOW + MIN),
            run: Some("Check the deploy".into()),
            ..Default::default()
        }],
        ..Default::default()
    };
    let s = summary_of(&limit, "s2", true);
    assert_eq!((s.kind.as_str(), s.state.as_str()), ("limit", "held"));
    assert_eq!(s.resume_at, Some(NOW + HOUR));
    assert_eq!(
        (s.pct, s.window.as_deref()),
        (Some(93.0), Some("five_hour"))
    );
    assert_eq!(s.run.as_deref(), Some("Check the deploy"));
    assert_eq!(s.background, None);
    // Not resuming by itself: no time.
    assert_eq!(summary_of(&limit, "s2", false).resume_at, None);
    limit.hold = true;
    assert_eq!(summary_of(&limit, "s2", true).resume_at, None);
}

#[test]
fn a_message_instead_of_the_resume_says_what_stopped() {
    let mut p = manual_pause("s1");
    p.sessions[0].stopped = true;
    p.sessions[0].doing = vec!["the turn it was working on".into()];
    let pauses = vec![p];
    let doing = stopped_of(&pauses, "s1");
    assert_eq!(doing, vec!["the turn it was working on".to_string()]);
    assert_eq!(
        went_on_note(&doing, &[]),
        "(Mother Claude had paused this session. When it paused, this was stopped:\n- the turn \
         it was working on\nStart that again if it is still needed.)"
    );
    // Whoever reads the conversation knows by it that the work goes on, as by
    // each kind of resume; other messages say nothing of the kind.
    let with_messages = Some(GoesOn::WithMessages);
    assert_eq!(goes_on(&went_on_note(&doing, &[])), with_messages);
    let limit = Pause {
        window: "five_hour".into(),
        pct: 91.0,
        ..Default::default()
    };
    assert_eq!(limit.kind, PauseKind::Limit);
    let mut kept = limit.clone();
    (kept.kind, kept.kept) = (PauseKind::Manual, true);
    for (p, early) in [
        (&limit, false),
        (&limit, true),
        (&pauses[0], false),
        (&kept, false),
    ] {
        let mut entry = pauses[0].sessions[0].clone();
        let resume = told_what_stopped(resume_intro(p, early), &entry);
        assert_eq!(goes_on(&resume), Some(GoesOn::Resumed), "{resume}");
        // With what it held, and in what a role is told as it starts again.
        for more in ["Which colour?", "And the font?"] {
            entry.messages.push(more.into());
            let resume = told_what_stopped(resume_intro(p, early), &entry);
            assert_eq!(goes_on(&resume), with_messages, "{resume}");
        }
        let opening = format!("[Mother Claude · resumed] You were working on this.\n\n{resume}");
        assert_eq!(goes_on(&opening), with_messages);
    }
    for other in ["go on", &held_messages(&["Which colour?".into()])] {
        assert_eq!(goes_on(other), None, "{other}");
    }
    // Nothing stopped, or not held: nothing to say.
    assert!(stopped_of(&pauses, "s2").is_empty());
    let mut idle = manual_pause("s1");
    idle.sessions[0].stopped = false;
    assert!(stopped_of(&[idle], "s1").is_empty());
}

#[test]
fn messages_queued_behind_a_paused_turn_are_held_and_handed_over() {
    let held = vec!["Also update the changelog".to_string()];
    // One message, then several: each one whole, in order.
    assert_eq!(
        held_messages(&held),
        "This message was sent to you while you worked, before the session paused; Mother \
         Claude held it meanwhile. Read it now:\n\nAlso update the changelog"
    );
    let two = vec!["first".to_string(), "second".to_string()];
    let text = held_messages(&two);
    assert!(
        text.starts_with("These messages were sent to you"),
        "{text}"
    );
    assert!(
        text.ends_with("Read them now:\n\nfirst\n\nsecond"),
        "{text}"
    );

    // The resume says what stopped, then hands them over.
    let s = PausedSession {
        id: "s1".into(),
        stopped: true,
        doing: vec!["the turn it was working on".into()],
        messages: held.clone(),
        ..Default::default()
    };
    let text = told_what_stopped("Resumes now.".into(), &s);
    let stopped_at = text.find("When it paused, this was stopped:").unwrap();
    let held_at = text.find("Mother Claude held it meanwhile").unwrap();
    assert!(stopped_at < held_at, "{text}");
    assert!(
        text.ends_with("Read it now:\n\nAlso update the changelog"),
        "{text}"
    );

    // A message someone sends instead: the held ones first, then theirs.
    let note = went_on_note(&["the turn it was working on".into()], &held);
    assert!(
        note.starts_with("(Mother Claude had paused this session."),
        "{note}"
    );
    assert!(
        note.ends_with("Read it now:\n\nAlso update the changelog\n\nThen this new message:"),
        "{note}"
    );
    let only = went_on_note(&[], &held);
    assert!(only.starts_with("This message was sent to you"), "{only}");

    // Kept by the pauses that hold the session, in order; twins are two.
    let mut hand = manual_pause("s1");
    hand.sessions[0].messages = vec!["first".into()];
    let mut limit = Pause {
        id: "up_5h".into(),
        account: DEFAULT_ID.into(),
        window: "five_hour".into(),
        sessions: vec![PausedSession {
            id: "s1".into(),
            stopped: true,
            doing: vec!["the turn it was working on".into()],
            messages: vec!["second".into()],
            ..Default::default()
        }],
        ..Default::default()
    };
    merge_stopped(
        &mut limit,
        PausedSession {
            id: "s1".into(),
            stopped: true,
            messages: vec!["second".into()],
            ..Default::default()
        },
    );
    assert_eq!(limit.sessions[0].messages, vec!["second", "second"]);
    let mut pauses = vec![hand.clone(), limit.clone()];
    assert_eq!(
        messages_of(&pauses, "s1"),
        vec!["first", "second", "second"]
    );
    assert!(messages_of(&pauses, "s2").is_empty());
    assert_eq!(summary_of(&pauses[0], "s1", true).messages, 1);
    assert_eq!(summary_of(&pauses[1], "s1", true).messages, 2);
    // Someone went on with it: no pause holds them any more.
    pauses[1].sessions[0].released = true;
    assert_eq!(messages_of(&pauses, "s1"), vec!["first"]);

    // Resumed alone: every pause's messages go with it, once.
    let mut pauses = vec![hand.clone(), limit.clone()];
    let out = take_out(&mut pauses, "s1", None, NOW).unwrap();
    assert_eq!(out.entry.messages, vec!["first", "second", "second"]);
    assert!(messages_of(&pauses, "s1").is_empty());

    // Handed to the pause that still holds it.
    let mut week = Pause {
        id: "up_week".into(),
        account: DEFAULT_ID.into(),
        window: "seven_day".into(),
        ..Default::default()
    };
    week.sessions.push(PausedSession {
        id: "s1".into(),
        stopped: true,
        messages: vec!["first".into()],
        ..Default::default()
    });
    let mut pauses = vec![week];
    hand_over(&mut pauses, "up_week", &limit.sessions[0]);
    assert_eq!(
        pauses[0].sessions[0].messages,
        vec!["first", "second", "second"]
    );
}

/// *Dismiss pause* resumes nothing, but the messages it held still go: to
/// another pause that holds the session (it resumes with them), never the
/// dismissed pause's stopped work.
#[tokio::test]
async fn a_dismissed_pause_hands_its_messages_to_the_pause_still_holding_them() {
    let base = tempfile::tempdir().unwrap();
    let st = crate::state::Inner::new(
        crate::claude::ClaudeHome::with_base(base.path()),
        crate::state::ServerConfig {
            host: "127.0.0.1".into(),
            port: 0,
        },
        crate::server::auth::Auth::ephemeral(),
    );
    st.snapshot.write().await.sessions = vec![SessionSummary {
        id: "s1".into(),
        live: true,
        ..Default::default()
    }];
    {
        let mut s = st.usage_guard.lock();
        s.pauses.push(Pause {
            id: "up_5h".into(),
            account: DEFAULT_ID.into(),
            window: "five_hour".into(),
            sessions: vec![PausedSession {
                id: "s1".into(),
                stopped: true,
                doing: vec!["the turn it was working on".into()],
                messages: vec!["Also update the changelog".into()],
                ..Default::default()
            }],
            ..Default::default()
        });
        s.pauses.push(Pause {
            id: "up_week".into(),
            account: DEFAULT_ID.into(),
            window: "seven_day".into(),
            ..Default::default()
        });
    }
    dismiss(&st, "up_5h").unwrap();
    for _ in 0..100 {
        if !messages_of(&st.usage_guard.lock().pauses, "s1").is_empty() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    let s = st.usage_guard.lock();
    let week = s.pauses.iter().find(|p| p.id == "up_week").unwrap();
    let e = &week.sessions[0];
    assert_eq!(e.messages, vec!["Also update the changelog"]);
    assert!(e.stopped && e.doing.is_empty(), "{e:?}");
    assert!(week.holds("s1"));
    assert_eq!(
        s.pauses.iter().find(|p| p.id == "up_5h").unwrap().ended,
        Some(Ended::Dismissed)
    );
}

#[test]
fn held_messages_survive_a_restart_but_never_leave_in_the_view() {
    let dir = tempfile::tempdir().unwrap();
    let mut p = manual_pause("s1");
    p.sessions[0].stopped = true;
    p.sessions[0].messages = vec!["Also update the changelog".into()];
    {
        let g = UsageGuard::load(Some(dir.path()));
        let mut s = g.lock();
        s.pauses.push(p);
        g.save(&s);
    }
    let file = std::fs::read_to_string(dir.path().join(FILE)).unwrap();
    assert!(file.contains("Also update the changelog"));
    let g = UsageGuard::load(Some(dir.path()));
    assert_eq!(
        messages_of(&g.lock().pauses, "s1"),
        vec!["Also update the changelog"]
    );
    // Clients see how many (the view, the session's summary), never the text.
    let view = g.view();
    assert!(view.pauses[0].sessions[0].messages.is_empty());
    let json = serde_json::to_string(&view).unwrap();
    assert!(
        !json.contains("changelog") && !json.contains("\"messages\""),
        "{json}"
    );
    assert!(json.contains("\"messageCount\":1"), "{json}");
    assert_eq!(summary_of(&g.lock().pauses[0], "s1", true).messages, 1);
    // Saved: the text, never a count; an entry without any writes neither.
    assert!(!file.contains("messageCount"), "{file}");
    let plain = serde_json::to_value(PausedSession::default()).unwrap();
    assert!(plain.get("messages").is_none() && plain.get("messageCount").is_none());
}

#[test]
fn a_pause_holds_every_queued_message_or_none_of_them() {
    use crate::claude::control::QueuedContent;
    let text = |t: &str| QueuedContent {
        text: t.into(),
        images: Vec::new(),
    };
    let q = |items: Vec<(QueuedContent, bool)>| -> Vec<(String, QueuedContent, bool)> {
        items
            .into_iter()
            .enumerate()
            .map(|(i, (c, restricted))| (format!("m{i}"), c, restricted))
            .collect()
    };
    assert!(may_hold(
        &q(vec![(text("first"), false), (text("second"), false)]),
        0
    ));
    // One a caller without the dangerous right sent, or one with an image:
    // the queue stays as it is, so nothing changes its order.
    assert!(!may_hold(
        &q(vec![(text("first"), false), (text("second"), true)]),
        0
    ));
    let image = QueuedContent {
        text: "look".into(),
        images: vec![crate::claude::model::ImageInput {
            media_type: "image/png".into(),
            data: "AAAA".into(),
        }],
    };
    assert!(!may_hold(
        &q(vec![(text("first"), false), (image, false)]),
        0
    ));
    // Within the budget, counting what it holds already.
    let big = "x".repeat(HELD_BUDGET / 2);
    assert!(may_hold(&q(vec![(text(&big), false)]), HELD_BUDGET / 2));
    assert!(!may_hold(
        &q(vec![(text(&big), false)]),
        HELD_BUDGET / 2 + 1
    ));
}

#[test]
fn a_continue_without_a_message_leaves_a_pause_by_hand_holding_it() {
    let g = UsageGuard::load(None);
    assert_eq!(g.started_at("s1", false), None);
    g.started.lock().unwrap().insert("s1".into(), (NOW, false));
    // A limit's pause leaves it alone; one by hand still holds it.
    assert_eq!(g.started_at("s1", false), Some(NOW));
    assert_eq!(g.started_at("s1", true), None);
    let p = manual_pause("s1");
    let own = live(
        "s1",
        true,
        SessionStatus::Working,
        ActivityKind::Thinking,
        None,
    );
    assert_eq!(
        watch_one(&p, &own, NOW, g.started_at("s1", true), None),
        Watch::Stop { fired: false }
    );
    // With a message: someone went on with it.
    g.started.lock().unwrap().insert("s1".into(), (NOW, true));
    assert_eq!(g.started_at("s1", true), Some(NOW));
    assert_eq!(
        watch_one(&p, &own, NOW, g.started_at("s1", true), None),
        Watch::Leave
    );
}

#[test]
fn mother_claudes_own_session_is_asked_again_sooner() {
    let g = UsageGuard::load(None);
    assert!(g.ask_once("s1", NOW, ASK_AGAIN_OWNED_MS));
    assert!(!g.ask_once("s1", NOW + 5_000, ASK_AGAIN_OWNED_MS));
    assert!(g.ask_once("s1", NOW + 11_000, ASK_AGAIN_OWNED_MS));
    // Through the hooks: a minute.
    assert!(g.ask_once("s2", NOW, ASK_AGAIN_MS));
    assert!(!g.ask_once("s2", NOW + 30_000, ASK_AGAIN_MS));
    assert!(g.ask_once("s2", NOW + 61_000, ASK_AGAIN_MS));
}

#[test]
fn a_resume_that_reaches_nothing_leaves_it_paused_with_everything() {
    let mut by_hand = manual_pause("s1");
    by_hand.sessions[0].stopped = true;
    by_hand.sessions[0].doing = vec!["the turn it was working on".into()];
    by_hand.sessions[0].messages = vec!["first".into(), "second".into()];
    let limit = Pause {
        id: "up_week".into(),
        account: DEFAULT_ID.into(),
        window: "seven_day".into(),
        sessions: vec![PausedSession {
            id: "s1".into(),
            stopped: true,
            doing: vec!["Agent “tests”".into()],
            messages: vec!["third".into()],
            ..Default::default()
        }],
        ..Default::default()
    };
    let before = vec![by_hand, limit];
    let mut pauses = before.clone();
    let taken = take_out(&mut pauses, "s1", None, NOW).unwrap();
    assert_eq!(taken.entry.messages, ["first", "second", "third"]);
    assert!(pauses.iter().all(|p| !p.holds("s1")));

    // The first message went, the rest did not: both pauses hold it again,
    // the rest of the messages once, everything that stopped, and why.
    let rest = &taken.entry.messages[1..];
    assert!(hold_again(
        &mut pauses,
        &before,
        &taken,
        "s1",
        NOW,
        rest,
        "The folder is gone."
    ));
    assert!(pauses[0].active() && pauses[0].holds("s1") && pauses[1].holds("s1"));
    assert_eq!(messages_of(&pauses, "s1"), ["second", "third"]);
    assert_eq!(
        stopped_of(&pauses, "s1"),
        ["the turn it was working on", "Agent “tests”"]
    );
    assert!(pauses
        .iter()
        .flat_map(|p| &p.sessions)
        .all(|e| e.resume_error.as_deref() == Some("The folder is gone.")));

    // A pause that ended meanwhile some other way stays ended.
    let mut pauses = before.clone();
    let taken = take_out(&mut pauses, "s1", None, NOW).unwrap();
    pauses[0].ended_at = Some(NOW + 1);
    pauses[1].ended = Some(Ended::Resumed);
    let all = taken.entry.messages.clone();
    assert!(!hold_again(
        &mut pauses,
        &before,
        &taken,
        "s1",
        NOW,
        &all,
        "x"
    ));
    assert!(pauses.iter().all(|p| !p.active()));
}

#[test]
fn what_a_resume_could_not_hand_over_is_kept_by_a_pause_of_its_own() {
    let limit = Pause {
        id: "up_5h".into(),
        account: DEFAULT_ID.into(),
        account_name: "Studio".into(),
        window: "five_hour".into(),
        label: "5-hour limit".into(),
        pct: 95.0,
        threshold_pct: 90,
        resets_at: NOW - MIN,
        ended: Some(Ended::Resumed),
        ended_at: Some(NOW),
        ..Default::default()
    };
    let entry = PausedSession {
        id: "s1".into(),
        name: "Docs writer".into(),
        owned: true,
        cwd: "/tmp/docs".into(),
        stopped: true,
        doing: vec!["the turn it was working on".into()],
        messages: vec!["Also update the changelog".into()],
        resumed_at: Some(NOW),
        ..Default::default()
    };

    // Nothing holds it: a pause of its own, made by Mother Claude.
    let mut pauses = vec![limit.clone()];
    assert!(keep_unreached(
        &mut pauses,
        &limit,
        entry.clone(),
        "The folder is gone.",
        NOW
    ));
    let kept = &pauses[1];
    assert!(kept.manual() && kept.kept && kept.hold && kept.active() && kept.by.is_none());
    assert!(kept.holds("s1"));
    assert_eq!(
        (kept.window.as_str(), kept.pct, kept.account.as_str()),
        ("five_hour", 95.0, DEFAULT_ID)
    );
    assert_eq!(stopped_of(&pauses, "s1"), ["the turn it was working on"]);
    assert_eq!(messages_of(&pauses, "s1"), ["Also update the changelog"]);
    let e = &kept.sessions[0];
    assert_eq!(e.resume_error.as_deref(), Some("The folder is gone."));
    assert!(e.resumed_at.is_none() && !e.released);
    // Its resume names the limit it came from.
    assert!(resume_intro(kept, false)
        .starts_with("Mother Claude paused this session at 95 % of the 5-hour limit and could"));
    let s = summary_of(kept, "s1", true);
    assert!(s.kept && s.kind == "manual" && s.background.is_none());
    assert_eq!(s.error.as_deref(), Some("The folder is gone."));
    // Teams are not held up by it.
    assert!(pauses
        .iter()
        .all(|p| !(p.active() && !p.manual() && p.account == DEFAULT_ID)));

    // A pause that holds it already keeps it instead, everything once.
    let mut by_hand = manual_pause("s1");
    by_hand.sessions[0].stopped = true;
    by_hand.sessions[0].doing = vec!["Agent “tests”".into()];
    by_hand.sessions[0].messages = vec!["first".into()];
    let mut pauses = vec![limit.clone(), by_hand];
    assert!(!keep_unreached(
        &mut pauses,
        &limit,
        entry,
        "No session.",
        NOW
    ));
    assert_eq!(pauses.len(), 2);
    assert_eq!(
        messages_of(&pauses, "s1"),
        ["first", "Also update the changelog"]
    );
    assert_eq!(
        stopped_of(&pauses, "s1"),
        ["Agent “tests”", "the turn it was working on"]
    );
    assert_eq!(
        pauses[1].sessions[0].resume_error.as_deref(),
        Some("No session.")
    );
}
