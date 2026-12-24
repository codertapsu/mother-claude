//! The scheduler routes over real HTTP (docs/ROUTING.md): every route needs
//! a credential; reads take any signed-in principal; settings take the
//! desktop or a paired device (never the local-script token); the routing
//! policy is edited on the desktop only. Nothing here touches `~/.claude`,
//! the Keychain or a real Claude.

#[path = "support/kept.rs"]
mod kept;

use std::net::SocketAddr;

use mother_claude_lib::claude::ClaudeHome;
use mother_claude_lib::server::auth::Auth;
use mother_claude_lib::server::{self};
use mother_claude_lib::state::{AppState, Inner, ServerConfig};
use reqwest::StatusCode;
use serde_json::{json, Value};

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

async fn boot() -> (String, AppState) {
    let st = state();
    let app = server::router(st.clone());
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
    (format!("http://{addr}"), st)
}

const READS: [&str; 6] = [
    "/api/host",
    "/api/host/resources",
    "/api/capacity",
    "/api/routing/policy",
    "/api/routing/report",
    "/api/routing/report.csv",
];

#[tokio::test]
async fn every_scheduler_route_needs_the_right_principal() {
    let (base, st) = boot().await;
    let c = reqwest::Client::new();
    let desktop = st.auth.token.clone();
    let script = st.auth.script_token.clone();
    let hook = st.auth.hook_token.clone();

    // No credential: 401 everywhere, with the envelope.
    for path in READS {
        let r = c.get(format!("{base}{path}")).send().await.unwrap();
        assert_eq!(r.status(), StatusCode::UNAUTHORIZED, "{path}");
    }
    for (method, path) in [
        (reqwest::Method::PUT, "/api/capacity/settings"),
        (reqwest::Method::PUT, "/api/routing/policy"),
        (reqwest::Method::DELETE, "/api/routing/policy"),
        (reqwest::Method::POST, "/api/routing/classify"),
    ] {
        let r = c
            .request(method, format!("{base}{path}"))
            .json(&json!({}))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), StatusCode::UNAUTHORIZED, "{path}");
    }
    // The hook credential reaches none of them.
    let r = c
        .get(format!("{base}/api/capacity"))
        .bearer_auth(&hook)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::FORBIDDEN);

    // The desktop and a local script read everything.
    for token in [&desktop, &script] {
        for path in READS {
            let r = c
                .get(format!("{base}{path}"))
                .bearer_auth(token)
                .send()
                .await
                .unwrap();
            assert_eq!(r.status(), StatusCode::OK, "{path}");
        }
    }
    let v: Value = c
        .get(format!("{base}/api/capacity"))
        .bearer_auth(&desktop)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(v["caps"]["userCap"], 3);
    assert_eq!(v["canEditPolicy"], true);
    let csv = c
        .get(format!("{base}/api/routing/report.csv"))
        .bearer_auth(&script)
        .send()
        .await
        .unwrap();
    assert_eq!(
        csv.headers()["content-type"].to_str().unwrap(),
        "text/csv; charset=utf-8"
    );
    assert!(csv.text().await.unwrap().starts_with("class,model,effort,"));

    // A local script may not change settings or the policy.
    let r = c
        .put(format!("{base}/api/capacity/settings"))
        .bearer_auth(&script)
        .json(&json!({ "userCap": 4 }))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::FORBIDDEN);
    let r = c
        .delete(format!("{base}/api/routing/policy"))
        .bearer_auth(&script)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::FORBIDDEN);

    // The desktop may; a bad value is a 422 naming its field.
    let r = c
        .put(format!("{base}/api/capacity/settings"))
        .bearer_auth(&desktop)
        .json(&json!({ "userCap": 4 }))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    assert_eq!(st.scheduler.limits().user_cap, 4);
    let r = c
        .put(format!("{base}/api/capacity/settings"))
        .bearer_auth(&desktop)
        .json(&json!({ "budgets": { "nearPct": 120 } }))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let e: Value = r.json().await.unwrap();
    assert_eq!(e["error"]["field"], "budgets.nearPct");
    let r = c
        .delete(format!("{base}/api/routing/policy"))
        .bearer_auth(&desktop)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    let r = c
        .post(format!("{base}/api/routing/classify"))
        .bearer_auth(&script)
        .json(&json!({ "title": "Summarise the incidents" }))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    assert_eq!(r.json::<Value>().await.unwrap()["class"], "summarize");
}

#[tokio::test]
async fn the_desktop_token_does_not_work_through_a_tunnel() {
    let (base, st) = boot().await;
    let r = reqwest::Client::new()
        .put(format!("{base}/api/capacity/settings"))
        .bearer_auth(&st.auth.token)
        .header("x-forwarded-for", "203.0.113.9")
        .json(&json!({ "userCap": 9 }))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(st.scheduler.limits().user_cap, 3, "unchanged");
}

/// What this computer has: how much, how full and which versions — never
/// where something is or who somebody is.
#[tokio::test]
async fn what_this_computer_has_is_said_in_names_and_numbers() {
    use mother_claude_lib::claude::model::{PlanUsageSource, PlanWindow};
    use mother_claude_lib::machines::resources::Program;
    use mother_claude_lib::orchestration::host::{HostSample, GIB};

    let (base, st) = boot().await;
    let read = || async {
        reqwest::Client::new()
            .get(format!("{base}/api/host/resources"))
            .bearer_auth(&st.auth.token)
            .send()
            .await
            .unwrap()
            .json::<Value>()
            .await
            .unwrap()
    };
    // Before anything was measured it says so, and invents nothing.
    let v = read().await;
    assert_eq!(v["hardware"]["memory"], 0);
    assert!(v["room"].get("fits").is_none(), "{v}");
    assert_eq!(v["chatgpt"]["state"], "missing");
    assert_eq!(v["claude"], json!([{ "account": "Default" }]));

    st.scheduler.host.set(HostSample {
        sampled_at: 1,
        total_memory: 24 * GIB,
        available_memory: 5 * GIB,
        cpus: 12,
        busy: Some(31.5),
        ..Default::default()
    });
    st.machines.resources.use_programs(vec![Program {
        name: "docker".into(),
        label: "Docker".into(),
        version: Some("29.10.2".into()),
        running: Some(false),
    }]);
    let now = chrono::Utc::now().timestamp_millis();
    st.usage
        .set_data_for_test(mother_claude_lib::claude::usage::UsageData {
            windows: vec![PlanWindow {
                key: "five_hour".into(),
                label: "Current session".into(),
                pct: 42.0,
                resets_at: Some(now + 3_600_000),
                ..Default::default()
            }],
            extra_usage: None,
            fetched_at: now - 60_000,
            source: PlanUsageSource::Live,
        });
    let v = read().await;
    assert_eq!(v["hardware"]["cpus"], 12);
    assert_eq!(v["room"]["busy"], 31.5);
    // 5 GB free, 2 kept, 600 MB each.
    assert_eq!(v["room"]["fits"], 5);
    assert_eq!(
        v["programs"],
        json!([{ "name": "docker", "label": "Docker", "version": "29.10.2", "running": false }])
    );
    assert_eq!(v["claude"][0]["windows"][0]["pct"], 42.0);
    assert_eq!(v["claude"][0]["readAt"], now - 60_000);
}
