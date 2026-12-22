//! Sessions a restart stopped (`claude::restarts`, `GET|PUT|DELETE
//! /api/restarts`, `DELETE /api/sessions/{id}/restart`): kept until
//! dismissed by default, for the days chosen otherwise (1–365, a desktop or
//! a paired device, never the local-script token), dismissed one by one or
//! all at once, the session list told at once. Nothing touches `~/.claude`
//! or the user's ports.

#[path = "support/kept.rs"]
mod kept;

use std::collections::HashSet;
use std::net::SocketAddr;

use mother_claude_lib::claude::model::{RestartCause, SessionSummary};
use mother_claude_lib::claude::restarts::{Look, Running};
use mother_claude_lib::claude::ClaudeHome;
use mother_claude_lib::server;
use mother_claude_lib::server::auth::Auth;
use mother_claude_lib::server::ws::ServerEvent;
use mother_claude_lib::state::{AppState, Inner, ServerConfig};
use reqwest::StatusCode;
use serde_json::{json, Value};

const A: &str = "0b9f3c1e-2d4a-4f6b-8c7d-9e0f1a2b3c4d";
const B: &str = "1c2d3e4f-5a6b-4c7d-8e9f-0a1b2c3d4e5f";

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

/// Mark `ids` as stopped: processes an earlier run left, gone now.
fn mark(st: &AppState, ids: &[&str]) {
    let live: HashSet<String> = ids.iter().map(|s| s.to_string()).collect();
    let none = HashSet::new();
    st.restarts.observe(
        now(),
        Look {
            live: &live,
            running: ids
                .iter()
                .map(|id| Running {
                    id: id.to_string(),
                    left_over: true,
                    permission_mode: Some("acceptEdits".into()),
                    ..Default::default()
                })
                .collect(),
            held: &none,
            known: None,
        },
    );
    let gone = st.restarts.observe(
        now(),
        Look {
            live: &none,
            running: Vec::new(),
            held: &none,
            known: None,
        },
    );
    assert_eq!(gone.len(), ids.len());
}

#[tokio::test]
async fn marks_are_kept_until_dismissed_or_for_the_days_chosen() {
    let st = state();
    mark(&st, &[A, B]);
    let stop = st.restarts.summary(A, now()).unwrap();
    assert_eq!(stop.cause, RestartCause::App);
    st.snapshot.write().await.sessions = [A, B]
        .iter()
        .map(|id| SessionSummary {
            id: id.to_string(),
            restart: st.restarts.summary(id, now()),
            ..Default::default()
        })
        .collect();
    let base = serve(server::router(st.clone())).await;
    let c = reqwest::Client::new();
    let token = st.auth.token.clone();
    let mut bus = st.bus.subscribe();
    let mut told = move || {
        std::iter::from_fn(|| bus.try_recv().ok()).any(|e| matches!(*e, ServerEvent::Restarts))
    };

    // Kept until dismissed by default.
    let v: Value = c
        .get(format!("{base}/api/restarts"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(v, json!({"keepDays": null, "maxKeepDays": 365, "count": 2}));

    // A number of days: 1–365, never the local-script token.
    for bad in [json!({"keepDays": 0}), json!({"keepDays": 366})] {
        let r = c
            .put(format!("{base}/api/restarts"))
            .bearer_auth(&token)
            .json(&bad)
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), StatusCode::UNPROCESSABLE_ENTITY, "{bad}");
        let e: Value = r.json().await.unwrap();
        assert_eq!(e["error"]["code"], "invalid_keep_days");
    }
    let r = c
        .put(format!("{base}/api/restarts"))
        .bearer_auth(&st.auth.script_token)
        .json(&json!({"keepDays": 30}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::FORBIDDEN);
    assert_eq!(st.restarts.keep_days(), None);
    assert!(!told());
    let v: Value = c
        .put(format!("{base}/api/restarts"))
        .bearer_auth(&token)
        .json(&json!({"keepDays": 30}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(v["keepDays"], 30);
    assert_eq!(v["count"], 2, "both are newer than 30 days");
    assert!(told(), "every client hears {{t:\"restarts\"}}");

    // One dismissed: its summary loses the mark at once.
    let dismiss = |id: &str| {
        let (c, token, url) = (
            c.clone(),
            token.clone(),
            format!("{base}/api/sessions/{id}/restart"),
        );
        async move {
            c.delete(url)
                .bearer_auth(token)
                .send()
                .await
                .unwrap()
                .json::<Value>()
                .await
                .unwrap()
        }
    };
    assert_eq!(dismiss(A).await, json!({"dismissed": true}));
    assert_eq!(dismiss(A).await, json!({"dismissed": false}));
    assert!(st.find_session(A).await.unwrap().restart.is_none());
    assert!(st.find_session(B).await.unwrap().restart.is_some());
    let r = c
        .delete(format!("{base}/api/sessions/s-auth/restart"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::BAD_REQUEST);

    // All dismissed.
    let v: Value = c
        .delete(format!("{base}/api/restarts"))
        .bearer_auth(&token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(v, json!({"dismissed": 1}));
    assert!(st.find_session(B).await.unwrap().restart.is_none());
    assert!(told());
    assert_eq!(st.restarts.view(now()).count, 0);

    // Back to until dismissed; without a token, nothing.
    let v: Value = c
        .put(format!("{base}/api/restarts"))
        .bearer_auth(&token)
        .json(&json!({"keepDays": null}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(v["keepDays"], Value::Null);
    let r = c.get(format!("{base}/api/restarts")).send().await.unwrap();
    assert_eq!(r.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn a_marked_session_is_in_the_active_list() {
    let st = state();
    mark(&st, &[A]);
    // Ended a month ago: only its mark keeps it in the list's frames.
    let month_ago = now() - 30 * 24 * 60 * 60 * 1000;
    let s = SessionSummary {
        id: A.into(),
        last_activity_at: Some(month_ago),
        restart: st.restarts.summary(A, now()),
        ..Default::default()
    };
    assert!(s.in_active_scope(now()));
    assert!(!SessionSummary {
        restart: None,
        ..s.clone()
    }
    .in_active_scope(now()));
    // On the wire: when, what, and how it ran.
    let v = serde_json::to_value(&s).unwrap();
    assert_eq!(v["restart"]["cause"], "app");
    assert_eq!(v["restart"]["permissionMode"], "acceptEdits");
    assert!(v["restart"]["at"].as_i64().unwrap() > month_ago);
}
