//! Letting sessions talk to each other without asking (docs/PERMISSIONS.md,
//! Settings › Sessions working together): `POST /api/permissions` makes the
//! one permission made without a card — every session here may read,
//! message, ask and start the others — and `PATCH … {ungated}` widens a
//! permission for talking to sessions to the ones that run without
//! permission prompts. Both need the dangerous right; taking them back is
//! any paired device's that may manage data, never the local-script
//! token's. Every client is told. Nothing touches `~/.claude`.

#[path = "support/kept.rs"]
mod kept;

use std::net::SocketAddr;

use mother_claude_lib::claude::ClaudeHome;
use mother_claude_lib::server;
use mother_claude_lib::server::auth::Auth;
use mother_claude_lib::server::ws::ServerEvent;
use mother_claude_lib::state::{AppState, Inner, ServerConfig};
use reqwest::{Method, StatusCode};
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

struct Api {
    base: String,
    c: reqwest::Client,
}

impl Api {
    async fn call(
        &self,
        token: &str,
        method: Method,
        path: &str,
        body: Value,
    ) -> (StatusCode, Value) {
        let mut req = self
            .c
            .request(method.clone(), format!("{}/api{path}", self.base))
            .bearer_auth(token);
        if method != Method::GET && method != Method::DELETE {
            req = req.json(&body);
        }
        let r = req.send().await.unwrap();
        let s = r.status();
        (s, r.json().await.unwrap_or(Value::Null))
    }
}

#[tokio::test]
async fn every_session_talks_to_the_others_once_someone_with_the_dangerous_right_says_so() {
    let st = state();
    let api = Api {
        base: serve(server::router(st.clone())).await,
        c: reqwest::Client::new(),
    };
    let desktop = st.auth.token.clone();
    let script = st.auth.script_token.clone();
    let (_, phone) = st.devices.issue(
        "Phone",
        "ios",
        None,
        server::Ingress::Loopback,
        "127.0.0.1".parse().unwrap(),
    );
    let mut bus = st.bus.subscribe();
    let mut told = move || {
        std::iter::from_fn(|| bus.try_recv().ok()).any(|e| matches!(*e, ServerEvent::Permissions))
    };
    let everywhere = json!({ "kind": "sessions", "scope": "computer" });

    // A phone without the dangerous right, and the local-script token, can't.
    let (s, v) = api
        .call(&phone, Method::POST, "/permissions", everywhere.clone())
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN, "{v}");
    assert_eq!(v["error"]["code"], "dangerous_blocked");
    let (s, _) = api
        .call(&script, Method::POST, "/permissions", everywhere.clone())
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert!(st.rules.list().0.is_empty() && !told());

    // Only this one is made without a card.
    for odd in [
        json!({ "kind": "tool", "scope": "computer" }),
        json!({ "kind": "sessions", "scope": "project" }),
        json!({ "kind": "sessions", "scope": "computer", "patterns": ["x"] }),
    ] {
        let (s, v) = api
            .call(&desktop, Method::POST, "/permissions", odd.clone())
            .await;
        assert!(
            s == StatusCode::UNPROCESSABLE_ENTITY || s == StatusCode::BAD_REQUEST,
            "{odd}: {s} {v}"
        );
    }

    // This computer: made, and every client told.
    let (s, rule) = api
        .call(&desktop, Method::POST, "/permissions", everywhere.clone())
        .await;
    assert_eq!(s, StatusCode::CREATED, "{rule}");
    assert_eq!(rule["kind"], "sessions");
    assert_eq!(rule["scope"], "computer");
    assert!(rule.get("ungated").is_none_or(Value::is_null));
    assert!(told());
    let id = rule["id"].as_str().unwrap().to_string();

    // Again, sessions without permission prompts included: the same one,
    // saying so.
    let (s, again) = api
        .call(
            &desktop,
            Method::POST,
            "/permissions",
            json!({ "kind": "sessions", "scope": "computer", "ungated": true }),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{again}");
    assert_eq!(again["id"], id.as_str());
    assert_eq!(again["ungated"], true);
    assert_eq!(st.rules.list().0.len(), 1);

    // Taking that back is anyone's who may manage data; saying it again is not.
    let path = format!("/permissions/{id}");
    let (s, v) = api
        .call(&phone, Method::PATCH, &path, json!({ "ungated": false }))
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert!(v.get("ungated").is_none_or(Value::is_null));
    let (s, v) = api
        .call(&phone, Method::PATCH, &path, json!({ "ungated": true }))
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN, "{v}");
    let (s, v) = api
        .call(&desktop, Method::PATCH, &path, json!({ "ungated": true }))
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["ungated"], true);

    // What goes between Claude and ChatGPT is its own word, given and taken
    // back by the same rules.
    assert!(v.get("crossing").is_none_or(Value::is_null));
    for (who, crossing, answer) in [
        (&phone, true, StatusCode::FORBIDDEN),
        (&desktop, true, StatusCode::OK),
        (&phone, false, StatusCode::OK),
    ] {
        let body = json!({ "crossing": crossing });
        let (s, v) = api.call(who, Method::PATCH, &path, body).await;
        assert_eq!(s, answer, "{v}");
        if s == StatusCode::OK {
            assert_eq!(v["crossing"].as_bool().unwrap_or(false), crossing, "{v}");
            assert_eq!(v["ungated"], true, "the rest stays");
        }
    }

    // Made once more without saying so: the one kept, still saying so.
    let same = st
        .rules
        .add(mother_claude_lib::pending::rules::sessions_everywhere(
            false, false, "Mac",
        ));
    assert_eq!(same.id, id, "kept once");
    assert!(same.ungated);

    // Removed by the phone: gone.
    let (s, _) = api.call(&script, Method::DELETE, &path, Value::Null).await;
    assert_eq!(s, StatusCode::FORBIDDEN, "never the local-script token");
    let (s, v) = api.call(&phone, Method::DELETE, &path, Value::Null).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert!(v["rules"].as_array().unwrap().is_empty());
}
