//! The usage guard (Settings › Usage limits, `claude::usage_guard`): its
//! routes, and a plan window at the threshold pausing its account — once per
//! reset, resumed by hand, never paused again before that reset — and a
//! session waiting on a scheduled run held, its run stopped when it fires.
//! No session runs and nothing touches `~/.claude`, the Keychain or the
//! user's ports.

#[path = "support/kept.rs"]
mod kept;

use std::net::SocketAddr;

use mother_claude_lib::claude::model::{
    ActivityKind, ControlChannel, SessionStatus, SessionSummary,
};
use mother_claude_lib::claude::usage::{self, StreamUpdate};
use mother_claude_lib::claude::usage_guard::{self, Ended, SettingsPatch};
use mother_claude_lib::claude::ClaudeHome;
use mother_claude_lib::server;
use mother_claude_lib::server::auth::Auth;
use mother_claude_lib::state::{AppState, Inner, ServerConfig};
use reqwest::StatusCode;
use serde_json::{json, Value};

const HOUR: i64 = 3_600_000;

fn state() -> AppState {
    let dir = kept::tempdir().unwrap();
    let base = dir.keep();
    Inner::new(
        ClaudeHome::with_base(&base),
        ServerConfig {
            host: "127.0.0.1".into(),
            port: 0,
        },
        Auth::ephemeral(),
    )
}

async fn serve(app: axum::Router) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap();
    });
    format!("http://{addr}")
}

fn now() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// The 5-hour window of the Default account at `pct`, resetting at `resets`
/// (what an owned session's `rate_limit_event` says).
fn five_hour_at(st: &AppState, pct: f64, resets: i64) {
    usage::merge_stream_for(
        st,
        "default",
        StreamUpdate {
            windows: vec![("five_hour".into(), pct, Some(resets))],
            rejected: false,
        },
    );
}

#[tokio::test]
async fn the_routes_read_and_change_the_settings() {
    let st = state();
    let base = serve(server::router(st.clone())).await;
    let c = reqwest::Client::new();
    let token = st.auth.token.clone();

    let r = c
        .get(format!("{base}/api/usage-guard"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    let v: Value = r.json().await.unwrap();
    assert_eq!(
        v["settings"],
        json!({"enabled": true, "thresholdPct": 90, "autoResume": true, "bufferSecs": 60,
               "includeElsewhere": true})
    );
    assert_eq!(v["pauses"], json!([]));

    let put = |body: Value| {
        let (c, base, token) = (c.clone(), base.clone(), token.clone());
        async move {
            c.put(format!("{base}/api/usage-guard/settings"))
                .bearer_auth(token)
                .json(&body)
                .send()
                .await
                .unwrap()
        }
    };
    let r = put(json!({"thresholdPct": 85, "autoResume": false})).await;
    assert_eq!(r.status(), StatusCode::OK);
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["settings"]["thresholdPct"], 85);
    assert_eq!(v["settings"]["autoResume"], false);
    assert_eq!(v["settings"]["enabled"], true);
    // Out of range, or a field it does not know: refused, nothing changes.
    let r = put(json!({"thresholdPct": 120})).await;
    assert_eq!(r.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let e: Value = r.json().await.unwrap();
    assert_eq!(e["error"]["code"], "invalid_settings");
    assert_ne!(put(json!({"threshold": 80})).await.status(), StatusCode::OK);
    assert_eq!(usage_guard::view(&st).settings.threshold_pct, 85);

    // Nothing paused: nothing to resume, hold or dismiss.
    let r = c
        .post(format!("{base}/api/usage-guard/resume"))
        .bearer_auth(&token)
        .json(&json!({}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::NOT_FOUND);
    for path in ["up_0123456789ab", "nope"] {
        let r = c
            .delete(format!("{base}/api/usage-guard/pauses/{path}"))
            .bearer_auth(&token)
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), StatusCode::NOT_FOUND, "{path}");
    }
    // Without a token: no.
    let r = c
        .get(format!("{base}/api/usage-guard"))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn a_window_at_the_threshold_pauses_once_and_resumes_by_hand() {
    let st = state();
    let resets = now() + HOUR;
    five_hour_at(&st, 95.0, resets);
    usage_guard::tick(&st).await;
    let v = usage_guard::view(&st);
    assert_eq!(v.pauses.len(), 1);
    let p = &v.pauses[0];
    assert!(p.active());
    assert_eq!(
        (p.window.as_str(), p.pct, p.threshold_pct),
        ("five_hour", 95.0, 90)
    );
    assert_eq!(p.resets_at, resets);
    // The timer: the reset plus a minute.
    assert_eq!(p.resume_at, resets + 60_000);
    assert!(p.sessions.is_empty(), "no session ran");
    // Teams start nothing on that account meanwhile.
    let why = usage_guard::admission_reason(&st, "default", "opus", now()).unwrap();
    assert!(why.contains("95 % of the 5-hour limit"), "{why}");
    assert!(why.contains("it resumes in 1 h"), "{why}");
    assert!(usage_guard::admission_reason(&st, "acc_other", "opus", now()).is_none());

    // Another look: still the one pause.
    usage_guard::tick(&st).await;
    assert_eq!(usage_guard::active_count(&st), 1);

    // Don't resume, then Resume now: ended by hand, and the full window does
    // not pause again before it resets.
    let id = p.id.clone();
    usage_guard::set_hold(&st, &id, true).unwrap();
    assert!(usage_guard::view(&st).pauses[0].hold);
    usage_guard::resume_now(&st, Some(&id)).await.unwrap();
    let v = usage_guard::view(&st);
    assert_eq!(v.pauses[0].ended, Some(Ended::ResumedByHand));
    usage_guard::tick(&st).await;
    assert_eq!(usage_guard::active_count(&st), 0);
    assert!(usage_guard::admission_reason(&st, "default", "opus", now()).is_none());

    // The next window (a later reset) pauses again.
    five_hour_at(&st, 93.0, resets + 5 * HOUR);
    usage_guard::tick(&st).await;
    assert_eq!(usage_guard::active_count(&st), 1);
    // Dismissed: forgotten without resuming, and not paused again either.
    let id = usage_guard::view(&st).pauses[0].id.clone();
    usage_guard::dismiss(&st, &id).unwrap();
    usage_guard::tick(&st).await;
    assert_eq!(usage_guard::active_count(&st), 0);
}

#[tokio::test]
async fn below_the_threshold_or_off_nothing_pauses() {
    let st = state();
    five_hour_at(&st, 85.0, now() + HOUR);
    usage_guard::tick(&st).await;
    assert_eq!(usage_guard::active_count(&st), 0);
    // Off: not even at 99 %.
    usage_guard::set_settings(
        &st,
        &SettingsPatch {
            enabled: Some(false),
            ..Default::default()
        },
    )
    .unwrap();
    five_hour_at(&st, 99.0, now() + HOUR);
    usage_guard::tick(&st).await;
    assert_eq!(usage_guard::active_count(&st), 0);
    // A lower threshold, on again: 85 % pauses.
    usage_guard::set_settings(
        &st,
        &SettingsPatch {
            enabled: Some(true),
            threshold_pct: Some(80),
            ..Default::default()
        },
    )
    .unwrap();
    five_hour_at(&st, 85.0, now() + HOUR);
    usage_guard::tick(&st).await;
    assert_eq!(usage_guard::active_count(&st), 1);
}

/// A session started elsewhere (VS Code), reached through the plugin's
/// hooks, of the Default account.
fn elsewhere(
    id: &str,
    status: SessionStatus,
    kind: ActivityKind,
    resumes_at: Option<i64>,
) -> SessionSummary {
    let mut s = SessionSummary {
        id: id.into(),
        name: "deploy watch".into(),
        live: true,
        status,
        ..Default::default()
    };
    s.control.channel = ControlChannel::Hooks;
    s.activity.kind = kind;
    s.activity.resumes_at = resumes_at;
    if kind == ActivityKind::Scheduled {
        s.activity.detail = Some("Check the deploy".into());
    }
    s
}

async fn set_sessions(st: &AppState, sessions: Vec<SessionSummary>) {
    st.snapshot.write().await.sessions = sessions;
}

/// The report: a session "Scheduled to resume" in VS Code went on when its
/// wakeup fired although its account was paused. Now it is held while the
/// pause lasts, its run is stopped when it starts a turn, and the resume
/// tells it what stopped.
#[tokio::test]
async fn a_scheduled_run_elsewhere_is_held_and_stopped_when_it_fires() {
    const ID: &str = "0b9f3c1e-2d4a-4f6b-8c7d-9e0f1a2b3c4d";
    let st = state();
    let run_at = now() + 60_000;
    set_sessions(
        &st,
        vec![elsewhere(
            ID,
            SessionStatus::Background,
            ActivityKind::Scheduled,
            Some(run_at),
        )],
    )
    .await;
    five_hour_at(&st, 95.0, now() + HOUR);
    usage_guard::tick(&st).await;
    let v = usage_guard::view(&st);
    assert_eq!(v.pauses.len(), 1);
    let s = &v.pauses[0].sessions[0];
    assert_eq!(s.id, ID);
    assert!(s.held && !s.stopped && !s.released);
    assert_eq!(
        (s.run_at, s.run.as_deref()),
        (Some(run_at), Some("Check the deploy"))
    );
    // The page reads it as `held`, `runAt`, `run`.
    let json = serde_json::to_value(&v.pauses[0].sessions[0]).unwrap();
    assert_eq!(
        (json["held"].clone(), json["runAt"].clone()),
        (json!(true), json!(run_at))
    );

    // The wakeup fires: the turn it starts is stopped through the hooks.
    set_sessions(
        &st,
        vec![elsewhere(
            ID,
            SessionStatus::Working,
            ActivityKind::Thinking,
            None,
        )],
    )
    .await;
    usage_guard::tick(&st).await;
    let v = usage_guard::view(&st);
    let s = &v.pauses[0].sessions[0];
    assert!(s.stopped && !s.held, "{s:?}");
    assert_eq!(
        s.doing,
        vec![
            "the turn its scheduled run “Check the deploy” started while it was paused".to_string()
        ]
    );
    // Asked once, not again while the interrupt lands.
    usage_guard::tick(&st).await;
    assert_eq!(usage_guard::view(&st).pauses[0].sessions.len(), 1);

    // A session elsewhere that was neither working nor scheduled: a turn
    // typed there goes on.
    const TYPED: &str = "1c2d3e4f-5a6b-4c7d-8e9f-0a1b2c3d4e5f";
    set_sessions(
        &st,
        vec![
            elsewhere(ID, SessionStatus::Idle, ActivityKind::Idle, None),
            elsewhere(TYPED, SessionStatus::Working, ActivityKind::Tool, None),
        ],
    )
    .await;
    usage_guard::tick(&st).await;
    let v = usage_guard::view(&st);
    assert!(v.pauses[0].sessions.iter().all(|s| s.id != TYPED));
}

/// The report: on a paused session's page, *Resume now* resumed every
/// paused session. A session's own *Resume* takes only it out of the pause
/// (`POST /api/sessions/{id}/resume`); the others stay paused until the
/// pause resumes.
#[tokio::test]
async fn resuming_one_paused_session_leaves_the_others_paused() {
    const A: &str = "0b9f3c1e-2d4a-4f6b-8c7d-9e0f1a2b3c4d";
    const B: &str = "1c2d3e4f-5a6b-4c7d-8e9f-0a1b2c3d4e5f";
    let st = state();
    let base = serve(server::router(st.clone())).await;
    let c = reqwest::Client::new();
    let token = st.auth.token.clone();
    set_sessions(
        &st,
        vec![
            elsewhere(A, SessionStatus::Working, ActivityKind::Thinking, None),
            elsewhere(B, SessionStatus::Working, ActivityKind::Thinking, None),
        ],
    )
    .await;
    five_hour_at(&st, 95.0, now() + HOUR);
    usage_guard::tick(&st).await;
    let pause = usage_guard::view(&st).pauses[0].clone();
    assert_eq!(pause.sessions.len(), 2);
    for id in [A, B] {
        let s = usage_guard::paused_summary(&st, id).unwrap();
        assert_eq!((s.kind.as_str(), s.state.as_str()), ("limit", "stopped"));
        assert_eq!(s.resume_at, Some(pause.resume_at));
    }

    // Both stopped; A's turn ended. Resume A alone.
    set_sessions(
        &st,
        vec![
            elsewhere(A, SessionStatus::Idle, ActivityKind::Idle, None),
            elsewhere(B, SessionStatus::Idle, ActivityKind::Idle, None),
        ],
    )
    .await;
    let r = c
        .post(format!("{base}/api/sessions/{A}/resume"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["session"], A);
    assert_eq!(v["pauses"], json!([pause.id]));
    assert_eq!(v["told"], true, "{v}");

    // B is still paused, the pause still on; A no longer.
    assert!(usage_guard::paused_summary(&st, A).is_none());
    assert!(usage_guard::paused_summary(&st, B).is_some());
    let v = usage_guard::view(&st);
    assert!(v.pauses[0].active());
    let a = v.pauses[0].sessions.iter().find(|s| s.id == A).unwrap();
    assert!(a.resumed_at.is_some());
    // A works again (its resume): left alone, never stopped again.
    set_sessions(
        &st,
        vec![
            elsewhere(A, SessionStatus::Working, ActivityKind::Thinking, None),
            elsewhere(B, SessionStatus::Idle, ActivityKind::Idle, None),
        ],
    )
    .await;
    usage_guard::tick(&st).await;
    let v = usage_guard::view(&st);
    let a = v.pauses[0].sessions.iter().find(|s| s.id == A).unwrap();
    assert!(a.resumed_at.is_some() && a.resume_error.is_none(), "{a:?}");
    // Its scheduled prompts go again; B's still wait.
    let a_now = st.find_session(A).await.unwrap();
    let b_now = st.find_session(B).await.unwrap();
    assert!(st.usage_guard.holding(&a_now).is_none());
    assert!(st.usage_guard.holding(&b_now).is_some());

    // Resumed already: nothing to resume.
    let r = c
        .post(format!("{base}/api/sessions/{A}/resume"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::CONFLICT);
    let e: Value = r.json().await.unwrap();
    assert_eq!(e["error"]["code"], "not_paused");

    // The banner's *Resume all* resumes the rest.
    usage_guard::resume_now(&st, None).await.unwrap();
    assert!(usage_guard::paused_summary(&st, B).is_none());
}

/// Pausing a session started elsewhere by hand, through the routes: asked
/// to stop at its next tool call through its hooks; *Cancel* (its Resume)
/// calls that off.
#[tokio::test]
async fn a_session_elsewhere_pauses_at_its_next_tool_call_or_not_at_all() {
    const ID: &str = "2d3e4f5a-6b7c-4d8e-9f0a-1b2c3d4e5f6a";
    const NONE: &str = "3e4f5a6b-7c8d-4e9f-8a1b-2c3d4e5f6a7b";
    let st = state();
    let base = serve(server::router(st.clone())).await;
    let c = reqwest::Client::new();
    let token = st.auth.token.clone();
    let mut unreachable = elsewhere(NONE, SessionStatus::Working, ActivityKind::Thinking, None);
    unreachable.control.channel = ControlChannel::None;
    set_sessions(
        &st,
        vec![
            elsewhere(ID, SessionStatus::Working, ActivityKind::Thinking, None),
            unreachable,
        ],
    )
    .await;

    let r = c
        .get(format!("{base}/api/sessions/{ID}/pause"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    let v: Value = r.json().await.unwrap();
    assert_eq!(
        (v["can"].clone(), v["channel"].clone(), v["moment"].clone()),
        (json!(true), json!("hooks"), json!("nextTool"))
    );
    // Nothing important runs (no step known): no question.
    assert_eq!(v["confirm"], false);
    // Nothing reaches the other: it cannot be paused, and says why.
    let v: Value = c
        .get(format!("{base}/api/sessions/{NONE}/pause"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(v["can"], false);
    assert!(v["why"].as_str().unwrap().contains("can't reach"), "{v}");
    let r = c
        .post(format!("{base}/api/sessions/{NONE}/pause"))
        .bearer_auth(&token)
        .json(&json!({}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::CONFLICT);

    let r = c
        .post(format!("{base}/api/sessions/{ID}/pause"))
        .bearer_auth(&token)
        .json(&json!({}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["paused"]["state"], "pausing");
    assert_eq!(v["paused"]["nextTool"], true);
    assert!(server::hooks::interrupt_pending(&st, ID));
    // Its turn goes on meanwhile: not stopped again by the guard's looks.
    usage_guard::tick(&st).await;
    assert_eq!(
        usage_guard::paused_summary(&st, ID).map(|p| p.state),
        Some("pausing".into())
    );

    // Cancelled before it landed: the interrupt is called off, nothing told.
    let r = c
        .post(format!("{base}/api/sessions/{ID}/resume"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    let v: Value = r.json().await.unwrap();
    assert_eq!(v["told"], false);
    assert!(!server::hooks::interrupt_pending(&st, ID));
    assert!(usage_guard::paused_summary(&st, ID).is_none());

    // Paused again; its turn ends by itself: paused as it is.
    let r = c
        .post(format!("{base}/api/sessions/{ID}/pause"))
        .bearer_auth(&token)
        .json(&json!({}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    set_sessions(
        &st,
        vec![elsewhere(ID, SessionStatus::Idle, ActivityKind::Idle, None)],
    )
    .await;
    usage_guard::tick(&st).await;
    let s = usage_guard::paused_summary(&st, ID).unwrap();
    assert_eq!((s.kind.as_str(), s.state.as_str()), ("manual", "paused"));
    // A turn typed there: someone went on with it — the pause is over.
    set_sessions(
        &st,
        vec![elsewhere(
            ID,
            SessionStatus::Working,
            ActivityKind::Tool,
            None,
        )],
    )
    .await;
    usage_guard::tick(&st).await;
    assert!(usage_guard::paused_summary(&st, ID).is_none());
}
