//! The browser extension's channel end to end, with a fake extension over a
//! real socket on an ephemeral port (docs/BROWSER-PROTOCOL.md): pairing,
//! who may connect, commands and their deadlines, Stop, approvals answered
//! from the side panel and from the API, site modes, and the `browser_*`
//! tools through `mcp::Registry::call`. Nothing here touches `~/.claude`,
//! the Keychain or the user's ports.

#[path = "support/extension.rs"]
mod extension;
#[path = "support/kept.rs"]
mod kept;

use std::net::SocketAddr;
use std::time::Duration;

use extension::{
    connect, next, next_of, pair_code, paired, send, set_mode, try_connect, Ws, ORIGIN,
};
use futures_util::{SinkExt, StreamExt};
use mother_claude_lib::claude::ClaudeHome;
use mother_claude_lib::mcp::{self, Caller, Content, ToolCtx, ToolOutput};
use mother_claude_lib::server::auth::Auth;
use mother_claude_lib::server::{self, Ingress};
use mother_claude_lib::state::{AppState, Inner, ServerConfig};
use reqwest::StatusCode;
use serde_json::{json, Value};
use tokio_tungstenite::tungstenite::Message;

const OTHER_ORIGIN: &str = "chrome-extension://ponmlkjihgfedcbaponmlkjihgfedcba";
const SESSION: &str = "11111111-2222-4333-8444-555555555555";
const OTHER_SESSION: &str = "66666666-7777-4888-9999-000000000000";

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

async fn boot() -> (String, AppState) {
    let st = state();
    let base = serve(server::router(st.clone())).await;
    (base, st)
}

/// The socket ends (after any frames still queued).
async fn closes(ws: &mut Ws) -> Vec<Value> {
    let mut seen = Vec::new();
    while let Some(v) = next(ws).await {
        seen.push(v);
    }
    seen
}

fn ctx(st: &AppState, session: &str) -> ToolCtx {
    ToolCtx {
        state: st.clone(),
        caller: Caller {
            session_id: Some(session.into()),
            ..Default::default()
        },
    }
}

/// Run a tool in the background (the test plays the extension meanwhile).
fn call(
    st: &AppState,
    session: &str,
    tool: &str,
    args: Value,
) -> tokio::task::JoinHandle<ToolOutput> {
    let (ctx, tool) = (ctx(st, session), tool.to_string());
    tokio::spawn(async move {
        mcp::registry()
            .call(&tool, ctx, args)
            .await
            .expect("a registered tool")
    })
}

fn text_of(out: &ToolOutput) -> String {
    out.content
        .iter()
        .filter_map(|c| match c {
            Content::Text { text } => Some(text.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Answer the `lease.open` of a first call, then a `tabs.list` with one tab.
async fn open_lease_with_tab(ws: &mut Ws, url: &str) -> String {
    let open = next_of(ws, "lease.open").await;
    let lease = open["lease"].as_str().unwrap().to_string();
    assert_eq!(open["session"]["id"], SESSION);
    assert!(open["color"].is_string());
    send(
        ws,
        json!({"type": "lease.opened", "id": open["id"], "lease": lease, "groupId": 5}),
    )
    .await;
    let list = next_of(ws, "command").await;
    assert_eq!(list["action"], "tabs.list");
    assert_eq!(list["lease"], lease.as_str());
    send(
        ws,
        json!({"type": "result", "id": list["id"], "ok": true, "data": {"tabs": [
            {"tabId": 7, "url": url, "title": "Example", "active": true, "inLease": true}
        ]}}),
    )
    .await;
    lease
}

// ───────────────────────────────────────────────────────── pairing

#[tokio::test]
async fn a_browser_pairs_with_a_code_and_says_hello() {
    let (base, st) = boot().await;
    // A ping before `hello` is answered (keepalive while the user pairs).
    let mut ws = connect(&base).await;
    send(&mut ws, json!({"type": "ping", "id": "k1"})).await;
    assert_eq!(next(&mut ws).await.unwrap()["type"], "pong");
    // A wrong code, then the right one, once.
    send(
        &mut ws,
        json!({"type": "pair", "id": "p0", "code": "ZZZZ-ZZZZ"}),
    )
    .await;
    let e = next(&mut ws).await.unwrap();
    assert_eq!(
        (e["type"].as_str(), e["code"].as_str()),
        (Some("error"), Some("bad_code"))
    );
    assert_eq!(e["id"], "p0");
    let code = pair_code(&base, &st).await;
    assert_eq!(code.len(), 9, "ABCD-EFGH");
    send(
        &mut ws,
        json!({"type": "pair", "id": "p1", "code": code.to_lowercase(), "name": "Chrome on Test",
               "browser": {"name": "Chrome", "version": "156.0"}, "extensionVersion": "0.1.0"}),
    )
    .await;
    let paired = next(&mut ws).await.unwrap();
    assert_eq!(paired["type"], "paired");
    assert_eq!(paired["id"], "p1");
    let token = paired["token"].as_str().unwrap().to_string();
    assert!(token.starts_with("mcx_"));
    let id = paired["browserId"].as_str().unwrap().to_string();
    assert!(id.starts_with("brw_"));
    send(&mut ws, json!({"type": "pair", "id": "p2", "code": code})).await;
    assert_eq!(next(&mut ws).await.unwrap()["code"], "expired_code");

    // hello → welcome, then state.
    send(
        &mut ws,
        json!({"type": "hello", "id": "h1", "token": token, "extensionVersion": "0.1.0",
               "browser": {"name": "Chrome", "version": "156.0"},
               "capabilities": {"debugger": true}}),
    )
    .await;
    let w = next(&mut ws).await.unwrap();
    assert_eq!(w["type"], "welcome");
    assert_eq!(w["id"], "h1");
    assert_eq!(w["browserId"], id.as_str());
    assert_eq!(w["protocol"], 1);
    assert!(w["appVersion"].is_string());
    assert_eq!(w["siteModes"]["*"], "off");
    assert_eq!(w["settings"]["screenshots"], true);
    let s = next(&mut ws).await.unwrap();
    assert_eq!(s["type"], "state");
    assert!(s["leases"].as_array().unwrap().is_empty());
    assert!(s["pending"].as_array().unwrap().is_empty());
    // Unknown frames are answered, the connection stays.
    send(&mut ws, json!({"type": "fromTheFuture", "id": "f1"})).await;
    let e = next(&mut ws).await.unwrap();
    assert_eq!(
        (e["code"].as_str(), e["id"].as_str()),
        (Some("unknown_frame"), Some("f1"))
    );
    send(&mut ws, json!({"type": "ping"})).await;
    assert_eq!(next_of(&mut ws, "pong").await["type"], "pong");

    // The page sees it connected; the token is never shown again.
    let overview: Value = reqwest::Client::new()
        .get(format!("{base}/api/browser"))
        .bearer_auth(&st.auth.token)
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(overview["browsers"][0]["id"], id.as_str());
    assert_eq!(overview["browsers"][0]["connected"], true);
    assert_eq!(overview["browsers"][0]["origin"], ORIGIN);
    assert!(!overview.to_string().contains(&token));
    // The audit has the pairing, never the token.
    let audit = serde_json::to_string(&st.devices.audit.recent(50)).unwrap();
    assert!(audit.contains("browser.paired"));
    assert!(!audit.contains(&token));
}

// ───────────────────────────────────────────────────────── who may connect

#[tokio::test]
async fn only_the_paired_extension_on_this_machine_gets_in() {
    let (base, st) = boot().await;
    // The upgrade itself: an extension Origin, from this machine, no proxy.
    for headers in [
        vec![],
        vec![("origin", "http://localhost:6725")],
        vec![("origin", "https://evil.example")],
        vec![("origin", "moz-extension://abcdefghijklmnopabcdefghijklmnop")],
        vec![("origin", "chrome-extension://short")],
        vec![("origin", ORIGIN), ("x-forwarded-for", "203.0.113.9")],
        vec![("origin", ORIGIN), ("cf-connecting-ip", "198.51.100.4")],
        vec![("origin", ORIGIN), ("host", "abc.ngrok-free.app")],
    ] {
        assert!(
            try_connect(&base, &headers).await.is_err(),
            "{headers:?} must be refused"
        );
    }
    // The LAN listener does not serve it at all.
    let lan = serve(server::router_for(st.clone(), Ingress::Lan)).await;
    assert!(try_connect(&lan, &[("origin", ORIGIN)]).await.is_err());

    // Anything but pair/ping/hello first: unauthenticated, closed.
    let mut ws = connect(&base).await;
    send(
        &mut ws,
        json!({"type": "setSiteMode", "id": "x", "origin": "*", "mode": "act"}),
    )
    .await;
    let seen = closes(&mut ws).await;
    assert_eq!(seen[0]["code"], "unauthenticated");
    // A bad token: unauthenticated, closed.
    let mut ws = connect(&base).await;
    send(
        &mut ws,
        json!({"type": "hello", "id": "h", "token": "mcx_nope"}),
    )
    .await;
    assert_eq!(closes(&mut ws).await[0]["code"], "unauthenticated");

    // A real token from another extension id: unauthenticated (pinned).
    let (mut first, token, id) = paired(&base, &st).await;
    let mut other = try_connect(&base, &[("origin", OTHER_ORIGIN)])
        .await
        .unwrap();
    send(
        &mut other,
        json!({"type": "hello", "id": "h", "token": token}),
    )
    .await;
    assert_eq!(closes(&mut other).await[0]["code"], "unauthenticated");

    // A second connection of the same browser replaces the first.
    let mut second = connect(&base).await;
    send(
        &mut second,
        json!({"type": "hello", "id": "h2", "token": token}),
    )
    .await;
    assert_eq!(
        next_of(&mut second, "welcome").await["browserId"],
        id.as_str()
    );
    let seen = closes(&mut first).await;
    assert!(seen.iter().any(|f| f["code"] == "replaced"), "{seen:?}");

    // Revoked while connected: told `revoked`, closed; later hellos too.
    let r = reqwest::Client::new()
        .delete(format!("{base}/api/browser/browsers/{id}"))
        .bearer_auth(&st.auth.token)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::NO_CONTENT);
    let seen = closes(&mut second).await;
    assert!(seen.iter().any(|f| f["code"] == "revoked"), "{seen:?}");
    let mut again = connect(&base).await;
    send(
        &mut again,
        json!({"type": "hello", "id": "h3", "token": token}),
    )
    .await;
    assert_eq!(closes(&mut again).await[0]["code"], "revoked");
}

#[tokio::test]
async fn pairing_and_revoking_need_the_desktop() {
    let (base, st) = boot().await;
    let c = reqwest::Client::new();
    // The local-script token never pairs or revokes.
    let r = c
        .post(format!("{base}/api/browser/pair"))
        .bearer_auth(&st.auth.script_token)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::FORBIDDEN);
    // A paired phone without the dangerous grant reads, but cannot pair or
    // raise a sensitive site to act; it may set an ordinary site's mode.
    let (_info, phone) = st.devices.issue(
        "Phone",
        "ios",
        None,
        Ingress::Lan,
        "192.168.1.50".parse().unwrap(),
    );
    let r = c
        .get(format!("{base}/api/browser"))
        .bearer_auth(&phone)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    let r = c
        .post(format!("{base}/api/browser/pair"))
        .bearer_auth(&phone)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::FORBIDDEN);
    for (origin, mode, want) in [
        ("https://www.paypal.com", "act", StatusCode::FORBIDDEN),
        ("*", "act", StatusCode::FORBIDDEN),
        ("https://*.example.com", "act", StatusCode::FORBIDDEN),
        ("https://github.com", "act", StatusCode::OK),
        ("https://www.paypal.com", "read", StatusCode::OK),
    ] {
        let r = c
            .put(format!("{base}/api/browser/sites"))
            .bearer_auth(&phone)
            .json(&json!({"origin": origin, "mode": mode}))
            .send()
            .await
            .unwrap();
        assert_eq!(r.status(), want, "{origin} {mode}");
    }
    // The desktop may.
    let r = c
        .put(format!("{base}/api/browser/sites"))
        .bearer_auth(&st.auth.token)
        .json(&json!({"origin": "https://www.paypal.com", "mode": "act"}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    let v: Value = r.json().await.unwrap();
    let paypal = v["sites"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["origin"] == "https://www.paypal.com")
        .unwrap();
    assert_eq!(paypal["mode"], "act");
    assert_eq!(paypal["sensitive"], "payment");
    // Standing grants need the right; removing one does not.
    let r = c
        .post(format!("{base}/api/browser/grants"))
        .bearer_auth(&phone)
        .json(&json!({"action": "eval", "origin": "http://localhost:3000"}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::FORBIDDEN);
    let r = c
        .post(format!("{base}/api/browser/grants"))
        .bearer_auth(&st.auth.token)
        .json(&json!({"action": "eval", "origin": "http://localhost:3000/x"}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::CREATED);
    let gid = r.json::<Value>().await.unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let r = c
        .delete(format!("{base}/api/browser/grants/{gid}"))
        .bearer_auth(&phone)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::NO_CONTENT);
    let audit = serde_json::to_string(&st.devices.audit.recent(100)).unwrap();
    assert!(audit.contains("browser.site_mode") && audit.contains("browser.grant.add"));
}

// ───────────────────────────────────────────────────────── commands

#[tokio::test]
async fn a_snapshot_round_trips_and_is_redacted() {
    let (base, st) = boot().await;
    let (mut ws, _, _) = paired(&base, &st).await;
    set_mode(&st, "https://example.test", "read").await;
    let task = call(
        &st,
        SESSION,
        "browser_snapshot",
        json!({"interactiveOnly": true}),
    );
    let lease = open_lease_with_tab(&mut ws, "https://example.test/a?token=zzz").await;
    let cmd = next_of(&mut ws, "command").await;
    assert_eq!(cmd["action"], "snapshot");
    assert_eq!(cmd["lease"], lease.as_str());
    assert_eq!(cmd["params"]["interactiveOnly"], true);
    assert_eq!(cmd["params"]["maxNodes"], 1500);
    assert_eq!(cmd["timeoutMs"], 30000);
    send(
        &mut ws,
        json!({"type": "result", "id": cmd["id"], "ok": true, "data": {
            "snapshot": "- main\n  - link \"Home\" [ref=e1]\n  - textbox \"Password\" [ref=e2] value=\"hunter2\"\n  - textbox \"Key\" [ref=e3] value=\"ghp_abcdefghijklmnopqrstuvwxyz0123456789\"",
            "url": "https://example.test/a?token=zzz", "title": "Example", "truncated": false, "nodes": 3
        }}),
    )
    .await;
    let out = task.await.unwrap();
    let text = text_of(&out);
    assert!(!out.is_error, "{text}");
    assert!(text.contains("[ref=e1]"));
    assert!(!text.contains("hunter2"));
    assert!(!text.contains("ghp_"));
    assert!(text.contains("«redacted»"));
    // The text is the whole result: Claude Code gives the model only the
    // structured part when there is one, which would hide the tree.
    assert!(out.structured_content.is_none());
    // The activity and the audit name the action, never values or the query.
    let entries = st.extension.activity.recent(Some(SESSION), 10);
    let snap = entries
        .iter()
        .find(|e| e.tool == "browser_snapshot")
        .unwrap();
    assert_eq!(snap.outcome, "ok");
    assert_eq!(snap.origin.as_deref(), Some("https://example.test"));
    assert_eq!(snap.page.as_deref(), Some("https://example.test/a"));
    let audit = serde_json::to_string(&st.devices.audit.recent(100)).unwrap();
    assert!(audit.contains("browser.action"));
    assert!(!audit.contains("hunter2") && !audit.contains("zzz"));
    // The lease shows in the state frame and on the page.
    let browser = st.extension.hub.connected()[0].browser.clone();
    let s = mother_claude_lib::extension::state_frame(&st, &browser);
    assert_eq!(s["leases"][0]["lease"], lease.as_str());
    assert_eq!(s["leases"][0]["groupId"], 5);
    let overview = mother_claude_lib::extension::routes::overview(&st);
    assert_eq!(overview["leases"][0]["session"], SESSION);
}

#[tokio::test]
async fn a_sessions_tabs_show_on_its_page_without_their_queries() {
    let (base, st) = boot().await;
    let (mut ws, _, _) = paired(&base, &st).await;
    set_mode(&st, "https://example.test", "read").await;
    let task = call(&st, SESSION, "browser_snapshot", json!({}));
    let lease = open_lease_with_tab(&mut ws, "https://example.test/a?token=zzz").await;
    let cmd = next_of(&mut ws, "command").await;
    send(
        &mut ws,
        json!({"type": "result", "id": cmd["id"], "ok": true, "data": {
            "snapshot": "- main", "url": "https://example.test/a?token=zzz",
            "title": "Example", "truncated": false, "nodes": 1
        }}),
    )
    .await;
    assert!(!task.await.unwrap().is_error);

    // Its summary says how many tabs, in which browser.
    let s = mother_claude_lib::extension::session_view::summary(&st, SESSION).unwrap();
    assert_eq!(s.tabs, 1);
    assert!(s.connected && s.stopped_until.is_none());
    assert!(!s.color.is_empty());
    assert!(mother_claude_lib::extension::session_view::summary(&st, OTHER_SESSION).is_none());

    // Its page reads the tabs: the origin and path, never the query.
    let c = reqwest::Client::new();
    let get = |id: &'static str| {
        let (c, base, token) = (c.clone(), base.clone(), st.auth.token.clone());
        async move {
            let r = c
                .get(format!("{base}/api/sessions/{id}/browser"))
                .bearer_auth(token)
                .send()
                .await
                .unwrap();
            (r.status(), r.json::<Value>().await.unwrap_or(Value::Null))
        }
    };
    let (status, v) = get(SESSION).await;
    assert_eq!(status, StatusCode::OK, "{v}");
    assert_eq!(v["lease"]["connected"], true);
    assert_eq!(v["tabs"][0]["tabId"], 7);
    assert_eq!(v["tabs"][0]["url"], "https://example.test/a");
    assert_eq!(v["tabs"][0]["title"], "Example");
    assert_eq!(v["tabs"][0]["active"], true);
    assert!(!v.to_string().contains("zzz"));
    let (status, v) = get(OTHER_SESSION).await;
    assert_eq!(status, StatusCode::OK);
    assert!(v["lease"].is_null() && v["tabs"].as_array().unwrap().is_empty());
    let r = c
        .get(format!("{base}/api/sessions/not-a-session/browser"))
        .bearer_auth(&st.auth.token)
        .send()
        .await
        .unwrap();
    assert!(r.status().is_client_error());

    // A tab the user adds to its group shows, and every client is told.
    let mut bus = st.bus.subscribe();
    send(
        &mut ws,
        json!({"type": "event", "event": "tab.updated", "tabId": 8, "lease": lease,
               "url": "https://example.test/b#top", "title": "Second", "status": "complete"}),
    )
    .await;
    let mut told = false;
    for _ in 0..400 {
        if std::iter::from_fn(|| bus.try_recv().ok()).any(|e| {
            matches!(
                &*e,
                mother_claude_lib::server::ws::ServerEvent::Browser { .. }
            )
        }) {
            told = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(told, "a browser frame tells the session's page");
    let (_, v) = get(SESSION).await;
    assert_eq!(v["tabs"].as_array().unwrap().len(), 2);
    assert_eq!(v["tabs"][1]["url"], "https://example.test/b");
    // Closed: gone again.
    send(
        &mut ws,
        json!({"type": "event", "event": "tab.closed", "tabId": 8, "lease": lease}),
    )
    .await;
    for _ in 0..800 {
        if mother_claude_lib::extension::session_view::summary(&st, SESSION)
            .is_some_and(|s| s.tabs == 1)
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    let (_, v) = get(SESSION).await;
    assert_eq!(v["tabs"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn site_modes_are_enforced_before_anything_is_sent() {
    let (base, st) = boot().await;
    let (mut ws, _, _) = paired(&base, &st).await;
    // Off by default: refused after learning the tab, no snapshot sent.
    let task = call(&st, SESSION, "browser_snapshot", json!({}));
    open_lease_with_tab(&mut ws, "https://blocked.test/").await;
    let out = task.await.unwrap();
    let text = text_of(&out);
    assert!(out.is_error && text.contains("site_off") && text.contains("https://blocked.test"));
    // Read-only: reading works, acting does not.
    set_mode(&st, "https://blocked.test", "read").await;
    let out = call(&st, SESSION, "browser_click", json!({"ref": "e1"}))
        .await
        .unwrap();
    assert!(
        text_of(&out).contains("site_read_only"),
        "{}",
        text_of(&out)
    );
    // Navigating to an off site is refused before it is sent.
    let out = call(
        &st,
        SESSION,
        "browser_navigate",
        json!({"url": "https://elsewhere.test/"}),
    )
    .await
    .unwrap();
    assert!(text_of(&out).contains("site_off"));
    let out = call(
        &st,
        SESSION,
        "browser_navigate",
        json!({"url": "javascript:alert(1)"}),
    )
    .await
    .unwrap();
    assert!(text_of(&out).contains("invalid_arguments"));
    // Nothing reached the extension in the meantime.
    tokio::time::sleep(Duration::from_millis(100)).await;
    let pending = tokio::time::timeout(Duration::from_millis(200), ws.next()).await;
    if let Ok(Some(Ok(Message::Text(t)))) = pending {
        let v: Value = serde_json::from_str(&t).unwrap();
        assert_ne!(v["type"], "command", "{v}");
    }
}

#[tokio::test]
async fn an_action_shows_what_changed_only_from_a_site_it_may_read() {
    let (base, st) = boot().await;
    let (mut ws, _, _) = paired(&base, &st).await;
    set_mode(&st, "https://example.test", "act").await;
    let cases = [
        // No `url`: where the snapshot came from is unknown.
        (
            json!({"snapshot": "- dialog \"Mystery\" [ref=e9]"}),
            "Mystery",
            false,
        ),
        (
            json!({"snapshot": "- button \"Next\" [ref=e10]", "url": "https://example.test/next"}),
            "Next",
            true,
        ),
        // It navigated to a site the session may not see.
        (
            json!({"snapshot": "- heading \"Balance\" [ref=e11]", "url": "https://bank.test/"}),
            "Balance",
            false,
        ),
    ];
    for (i, (data, word, shown)) in cases.into_iter().enumerate() {
        let task = call(&st, SESSION, "browser_click", json!({"ref": "e1"}));
        if i == 0 {
            open_lease_with_tab(&mut ws, "https://example.test/").await;
        }
        let cmd = next_of(&mut ws, "command").await;
        assert_eq!(cmd["action"], "click");
        send(
            &mut ws,
            json!({"type": "result", "id": cmd["id"], "ok": true, "data": data}),
        )
        .await;
        let out = task.await.unwrap();
        let text = text_of(&out);
        assert!(!out.is_error, "{text}");
        assert_eq!(text.contains(word), shown, "{text}");
    }
    // The tab is on that site now: the next action is refused before it is sent.
    let out = call(&st, SESSION, "browser_click", json!({"ref": "e11"}))
        .await
        .unwrap();
    assert!(text_of(&out).contains("(site_off)"), "{}", text_of(&out));
}

#[tokio::test]
async fn an_action_result_says_no_more_than_the_session_may_see() {
    let (base, st) = boot().await;
    let (mut ws, _, _) = paired(&base, &st).await;
    set_mode(&st, "https://example.test", "act").await;
    let task = call(&st, SESSION, "browser_click", json!({"ref": "e1"}));
    open_lease_with_tab(&mut ws, "https://example.test/").await;
    let cmd = next_of(&mut ws, "command").await;
    // It navigated to a site it may not see, and opened a tab on another.
    send(
        &mut ws,
        json!({"type": "result", "id": cmd["id"], "ok": true, "data": {
            "url": "https://bank.test/accounts?id=7", "title": "Your accounts", "navigated": true,
            "dialog": {"kind": "alert", "message": "Balance: 1000"},
            "newTab": {"tabId": 99, "url": "https://other.test/private?x=1", "title": "Private"}
        }}),
    )
    .await;
    let out = task.await.unwrap();
    let all = serde_json::to_string(&out).unwrap();
    assert!(!out.is_error, "{all}");
    for secret in [
        "Your accounts",
        "Balance",
        "/accounts",
        "id=7",
        "Private",
        "/private",
    ] {
        assert!(!all.contains(secret), "{secret} leaked: {all}");
    }
    // Said in the text, the origins only.
    let text = text_of(&out);
    assert!(
        text.contains("The page changed: now https://bank.test."),
        "{text}"
    );
    assert!(
        text.contains(
            "It opened https://other.test in a new tab of this session's group (tabId 99)."
        ),
        "{text}"
    );
    let tab = st.extension.leases.session_tab(SESSION, 99).unwrap();
    assert_eq!(tab.url.as_deref(), Some("https://other.test"));

    // On a site it may read, a dialog the action opened is said.
    set_mode(&st, "https://bank.test", "act").await;
    let task = call(&st, SESSION, "browser_press", json!({"key": "Enter"}));
    let cmd = next_of(&mut ws, "command").await;
    assert_eq!(cmd["action"], "press");
    assert_eq!(
        cmd["params"]["refuseSecret"], true,
        "the focused field may be a secret one"
    );
    send(
        &mut ws,
        json!({"type": "result", "id": cmd["id"], "ok": true, "data": {
            "url": "https://bank.test/accounts", "title": "Accounts",
            "dialog": {"kind": "confirm", "message": "Really leave?"}
        }}),
    )
    .await;
    let text = text_of(&task.await.unwrap());
    assert!(
        text.contains("confirm dialog") && text.contains("Really leave?"),
        "{text}"
    );
    // Console levels as the extension names them.
    let task = call(&st, SESSION, "browser_console", json!({"level": "warn"}));
    let cmd = next_of(&mut ws, "command").await;
    assert_eq!(cmd["params"]["level"], "warning");
    send(
        &mut ws,
        json!({"type": "result", "id": cmd["id"], "ok": true, "data": {"messages": []}}),
    )
    .await;
    assert!(!task.await.unwrap().is_error);
}

#[tokio::test]
async fn the_side_panel_resumes_a_stopped_session() {
    let (base, st) = boot().await;
    let (mut ws, _, _) = paired(&base, &st).await;
    set_mode(&st, "https://example.test", "read").await;
    let task = call(&st, SESSION, "browser_snapshot", json!({}));
    let lease = open_lease_with_tab(&mut ws, "https://example.test/").await;
    let cmd = next_of(&mut ws, "command").await;
    send(
        &mut ws,
        json!({"type": "event", "event": "lease.revoked", "lease": lease, "by": "user"}),
    )
    .await;
    assert!(text_of(&task.await.unwrap()).contains("(stopped)"));
    let _ = cmd;
    // Resume pressed in the side panel within the minute: it may act again.
    send(
        &mut ws,
        json!({"type": "event", "event": "lease.resumed", "lease": lease, "by": "user"}),
    )
    .await;
    for _ in 0..1000 {
        if st.extension.leases.stopped(SESSION).is_none() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(st.extension.leases.stopped(SESSION).is_none());
    let audit = serde_json::to_string(&st.devices.audit.recent(100)).unwrap();
    assert!(audit.contains("browser.resume"));
    // Another browser's (or an unknown) lease resumes nothing.
    send(
        &mut ws,
        json!({"type": "event", "event": "lease.resumed", "lease": "l_nope", "by": "user"}),
    )
    .await;
    send(&mut ws, json!({"type": "ping"})).await;
    assert_eq!(next_of(&mut ws, "pong").await["type"], "pong");
}

#[tokio::test]
async fn a_command_without_a_result_times_out() {
    let (base, st) = boot().await;
    let (mut ws, _, _) = paired(&base, &st).await;
    set_mode(&st, "https://example.test", "read").await;
    let started = std::time::Instant::now();
    let task = call(
        &st,
        SESSION,
        "browser_navigate",
        json!({"url": "https://example.test/slow", "timeoutMs": 1000}),
    );
    let open = next_of(&mut ws, "lease.open").await;
    send(
        &mut ws,
        json!({"type": "lease.opened", "id": open["id"], "lease": open["lease"], "groupId": 1}),
    )
    .await;
    let cmd = next_of(&mut ws, "command").await;
    assert_eq!(cmd["action"], "navigate");
    assert_eq!(cmd["timeoutMs"], 1000);
    // …and the extension never answers.
    let out = task.await.unwrap();
    assert!(text_of(&out).contains("(timeout)"), "{}", text_of(&out));
    assert!(started.elapsed() < Duration::from_secs(6));
    // A late result is ignored.
    send(
        &mut ws,
        json!({"type": "result", "id": cmd["id"], "ok": true, "data": {}}),
    )
    .await;
    send(&mut ws, json!({"type": "ping"})).await;
    assert_eq!(next_of(&mut ws, "pong").await["type"], "pong");
}

// ───────────────────────────────────────── how long a lease lasts

/// Say hello again on a new socket, as the extension does after a reconnect
/// (`fresh`: after the browser was closed); the socket after `welcome`, and
/// the first `state`.
async fn hello_again(base: &str, token: &str, fresh: bool) -> (Ws, Value) {
    let mut ws = connect(base).await;
    let mut hello = json!({"type": "hello", "id": "h2", "token": token,
        "extensionVersion": "0.1.2", "browser": {"name": "Chrome", "version": "156.0"},
        "capabilities": {"tabGroups": true}});
    if fresh {
        hello["freshBrowser"] = json!(true);
    }
    send(&mut ws, hello).await;
    let _ = next_of(&mut ws, "welcome").await;
    let state = next_of(&mut ws, "state").await;
    (ws, state)
}

/// Until the desktop has seen `browser`'s socket go.
async fn gone(st: &AppState, browser: &str) {
    for _ in 0..400 {
        if st.extension.hub.get(browser).is_none() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("the browser's connection never closed");
}

/// A session stays connected to its browser: through a reconnect (a command
/// waits for the extension to come back and keeps the tab group, with no new
/// `lease.open`) and however long it goes quiet. Only a browser that was
/// closed and started again (`freshBrowser`) ends the leases from before.
/// Before, a command right after a reconnect opened a new group elsewhere,
/// and ten idle minutes ended the lease.
#[tokio::test]
async fn a_lease_lasts_until_its_browser_is_closed() {
    let (base, st) = boot().await;
    let (mut ws, token, browser) = paired(&base, &st).await;
    set_mode(&st, "https://example.test", "read").await;
    let nav = |path: &str| {
        call(
            &st,
            SESSION,
            "browser_navigate",
            json!({"url": format!("https://example.test/{path}"), "timeoutMs": 1000}),
        )
    };
    // The first command opens the lease; nobody answers it (it times out).
    let task = nav("a");
    let open = next_of(&mut ws, "lease.open").await;
    let lease = open["lease"].as_str().unwrap().to_string();
    send(
        &mut ws,
        json!({"type": "lease.opened", "id": open["id"], "lease": lease, "groupId": 1}),
    )
    .await;
    let _ = next_of(&mut ws, "command").await;
    let _ = task.await.unwrap();

    // The extension reconnects (its service worker restarted) while a
    // command waits for it.
    drop(ws);
    gone(&st, &browser).await;
    let task = nav("b");
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert!(!task.is_finished(), "the command waits for the browser");
    let (mut ws, state) = hello_again(&base, &token, false).await;
    assert_eq!(state["leases"][0]["lease"], lease.as_str(), "kept");
    let cmd = loop {
        let f = next(&mut ws).await.expect("a frame");
        assert_ne!(f["type"], "lease.open", "no new group");
        if f["type"] == "command" {
            break f;
        }
    };
    assert_eq!(cmd["lease"], lease.as_str());
    send(
        &mut ws,
        json!({"type": "result", "id": cmd["id"], "ok": false,
               "error": {"code": "internal", "message": "test"}}),
    )
    .await;
    let _ = task.await.unwrap();
    assert_eq!(st.extension.leases.get(SESSION).unwrap().id, lease);

    // The browser was closed and started again: the lease from before ends.
    drop(ws);
    gone(&st, &browser).await;
    let (_ws, state) = hello_again(&base, &token, true).await;
    assert_eq!(state["leases"], json!([]), "nothing from before");
    assert!(st.extension.leases.get(SESSION).is_none());
    let log = st.extension.activity.recent(Some(SESSION), 10);
    assert!(
        log.iter()
            .any(|e| e.tool == "lease.close" && e.outcome == "browser closed"),
        "{log:?}"
    );
}

#[tokio::test]
async fn stop_fails_the_command_and_refuses_new_ones_until_resumed() {
    let (base, st) = boot().await;
    let (mut ws, _, _) = paired(&base, &st).await;
    set_mode(&st, "https://example.test", "act").await;
    let task = call(&st, SESSION, "browser_click", json!({"ref": "e1"}));
    let lease = open_lease_with_tab(&mut ws, "https://example.test/").await;
    let cmd = next_of(&mut ws, "command").await;
    assert_eq!(cmd["action"], "click");
    // The user presses Stop instead of the click finishing.
    send(
        &mut ws,
        json!({"type": "event", "event": "lease.revoked", "lease": lease, "by": "user"}),
    )
    .await;
    let out = task.await.unwrap();
    assert!(text_of(&out).contains("(stopped)"), "{}", text_of(&out));
    // New calls are refused at once, nothing is sent.
    let out = call(&st, SESSION, "browser_snapshot", json!({}))
        .await
        .unwrap();
    assert!(text_of(&out).contains("(stopped)") && text_of(&out).contains("resume"));
    // Another session in this browser now needs an approval to act.
    assert!(st
        .extension
        .leases
        .after_stop(&st.extension.hub.connected()[0].browser, OTHER_SESSION));
    // The desktop resumes it.
    let r = reqwest::Client::new()
        .post(format!("{base}/api/browser/sessions/{SESSION}/resume"))
        .bearer_auth(&st.auth.token)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::NO_CONTENT);
    let task = call(&st, SESSION, "browser_tabs", json!({}));
    let open = next_of(&mut ws, "lease.open").await;
    send(
        &mut ws,
        json!({"type": "lease.opened", "id": open["id"], "lease": open["lease"], "groupId": 2}),
    )
    .await;
    let list = next_of(&mut ws, "command").await;
    send(
        &mut ws,
        json!({"type": "result", "id": list["id"], "ok": true, "data": {"tabs": [
            {"tabId": 9, "url": "https://example.test/x", "title": "X", "active": true, "inLease": true},
            {"tabId": 10, "url": "https://secret.test/inbox", "title": "Inbox (3)", "active": false, "inLease": true}
        ]}}),
    )
    .await;
    let out = task.await.unwrap();
    let text = text_of(&out);
    assert!(!out.is_error, "{text}");
    assert!(text.contains("https://example.test/x"));
    // A tab on a site the session may not see: no title, no path.
    assert!(
        !text.contains("Inbox") && !text.contains("/inbox"),
        "{text}"
    );
}

// ───────────────────────────────────────────────────────── approvals

/// Wait until a browser approval is pending; its id.
#[tokio::test]
async fn resume_in_the_side_panel_lifts_its_browsers_stop() {
    let (base, st) = boot().await;
    let (mut ws, _, _) = paired(&base, &st).await;
    set_mode(&st, "https://example.test", "act").await;
    let task = call(&st, SESSION, "browser_click", json!({"ref": "e1"}));
    let lease = open_lease_with_tab(&mut ws, "https://example.test/").await;
    let _cmd = next_of(&mut ws, "command").await;
    send(
        &mut ws,
        json!({"type": "event", "event": "lease.revoked", "lease": lease, "by": "user"}),
    )
    .await;
    assert!(text_of(&task.await.unwrap()).contains("(stopped)"));
    let stopped = || st.extension.leases.stopped(SESSION).is_some();
    for _ in 0..1000 {
        if stopped() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert!(stopped());
    // A lease this browser never had: nothing changes.
    send(
        &mut ws,
        json!({"type": "event", "event": "lease.resumed", "lease": "l_other", "by": "user"}),
    )
    .await;
    send(&mut ws, json!({"type": "ping", "id": "after-other"})).await;
    let _ = next_of(&mut ws, "pong").await;
    assert!(stopped(), "only the stopped lease resumes");
    // Resume in the side panel names the stopped lease: the Stop is lifted.
    send(
        &mut ws,
        json!({"type": "event", "event": "lease.resumed", "lease": lease, "by": "user"}),
    )
    .await;
    send(&mut ws, json!({"type": "ping", "id": "after-resume"})).await;
    let _ = next_of(&mut ws, "pong").await;
    assert!(
        !stopped(),
        "the side panel's Resume lifts the desktop's Stop"
    );
}

async fn pending_approval(st: &AppState) -> String {
    for _ in 0..1000 {
        if let Some(a) = st.extension.approvals_for(None).first() {
            return a.id.clone();
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("no approval appeared");
}

#[tokio::test]
async fn eval_waits_for_the_side_panel() {
    let (base, st) = boot().await;
    let (mut ws, _, _) = paired(&base, &st).await;
    set_mode(&st, "https://example.test", "act").await;
    let task = call(
        &st,
        SESSION,
        "browser_eval",
        json!({"expression": "document.title"}),
    );
    open_lease_with_tab(&mut ws, "https://example.test/").await;
    let id = pending_approval(&st).await;
    // The card: a browser item, dangerous, saying why; the side panel sees it.
    let item = st.pending.get(&id).unwrap();
    assert_eq!(serde_json::to_value(item.source).unwrap(), json!("browser"));
    assert!(item.dangerous);
    assert_eq!(item.tool_name.as_deref(), Some("browser_eval"));
    assert_eq!(item.input.as_ref().unwrap()["expression"], "document.title");
    assert_eq!(item.suggestions.len(), 1, "always allow scripts here");
    let s = loop {
        let s = next_of(&mut ws, "state").await;
        if !s["pending"].as_array().unwrap().is_empty() {
            break s;
        }
    };
    assert_eq!(s["pending"][0]["id"], id.as_str());
    assert_eq!(s["pending"][0]["session"], SESSION);
    assert_eq!(s["pending"][0]["dangerous"], true);
    // The side panel allows it; a second answer is too late.
    send(
        &mut ws,
        json!({"type": "answer", "id": "a1", "pending": id, "allow": true}),
    )
    .await;
    let ok = next_of(&mut ws, "ok").await;
    assert_eq!(ok["id"], "a1");
    let cmd = next_of(&mut ws, "command").await;
    assert_eq!(cmd["action"], "eval");
    send(
        &mut ws,
        json!({"type": "result", "id": cmd["id"], "ok": true, "data": {"value": {"title": "Example", "token": "abc"}}}),
    )
    .await;
    let out = task.await.unwrap();
    let text = text_of(&out);
    assert!(!out.is_error, "{text}");
    assert!(text.contains("Example") && !text.contains("abc"), "{text}");
    send(
        &mut ws,
        json!({"type": "answer", "id": "a2", "pending": id, "allow": true}),
    )
    .await;
    let e = next_of(&mut ws, "error").await;
    assert_eq!(e["code"], "already_answered");
    let r = st.pending.resolution(&id).unwrap();
    assert!(r.text.unwrap_or_default().contains("side panel"));
    let entry = st
        .extension
        .activity
        .recent(Some(SESSION), 10)
        .into_iter()
        .find(|e| e.tool == "browser_eval")
        .unwrap();
    assert!(entry.approved);
}

#[tokio::test]
async fn a_caller_that_gives_up_leaves_no_approval_behind() {
    let (base, st) = boot().await;
    let (mut ws, _, _) = paired(&base, &st).await;
    set_mode(&st, "https://example.test", "act").await;
    let task = call(&st, SESSION, "browser_eval", json!({"expression": "1"}));
    open_lease_with_tab(&mut ws, "https://example.test/").await;
    let id = pending_approval(&st).await;
    // The MCP client went away: its call is dropped mid-approval.
    task.abort();
    let _ = task.await;
    for _ in 0..1000 {
        if st.extension.approvals_for(None).is_empty() && st.pending.get(&id).is_none() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(st.extension.approvals_for(None).is_empty(), "untracked");
    assert!(st.pending.get(&id).is_none(), "withdrawn");
    // The side panel hears it is gone.
    let s = loop {
        let s = next_of(&mut ws, "state").await;
        if s["pending"].as_array().unwrap().is_empty() {
            break s;
        }
    };
    assert!(s["leases"].as_array().unwrap().len() == 1);
}

#[tokio::test]
async fn approvals_are_answered_from_the_api_too() {
    let (base, st) = boot().await;
    let (mut ws, _, _) = paired(&base, &st).await;
    set_mode(&st, "https://example.test", "act").await;
    let c = reqwest::Client::new();
    let respond = |token: String, id: String, decision: &'static str| {
        let c = c.clone();
        let base = base.clone();
        async move {
            c.post(format!("{base}/api/sessions/{SESSION}/respond"))
                .bearer_auth(token)
                .json(&json!({"requestId": id, "decision": decision}))
                .send()
                .await
                .unwrap()
        }
    };
    // A phone without the dangerous grant cannot allow it, only deny.
    let (_info, phone) = st.devices.issue(
        "Phone",
        "ios",
        None,
        Ingress::Lan,
        "192.168.1.50".parse().unwrap(),
    );
    let task = call(&st, SESSION, "browser_eval", json!({"expression": "1+1"}));
    open_lease_with_tab(&mut ws, "https://example.test/").await;
    let id = pending_approval(&st).await;
    let r = respond(phone.clone(), id.clone(), "allow").await;
    assert_eq!(r.status(), StatusCode::FORBIDDEN);
    let r = respond(st.auth.token.clone(), id.clone(), "deny").await;
    assert_eq!(r.status(), StatusCode::OK);
    let out = task.await.unwrap();
    assert!(text_of(&out).contains("(denied)"), "{}", text_of(&out));
    assert!(st.extension.approvals_for(None).is_empty());
    // Settled approvals are audited, whoever answered.
    let audit = st.devices.audit.recent(100);
    let line = audit
        .iter()
        .find(|e| e.action == "browser.approval")
        .expect("an audit line");
    let detail = line.detail.as_ref().unwrap();
    assert_eq!(detail["outcome"], "denied");
    assert_eq!(detail["session"], SESSION);
    assert_eq!(detail["by"]["kind"], "desktop");
    assert!(!detail.to_string().contains("1+1"), "never the script");

    // The desktop allows the next one, with "always allow": the third runs
    // without asking.
    let task = call(&st, SESSION, "browser_eval", json!({"expression": "2+2"}));
    let id = pending_approval(&st).await;
    let r = c
        .post(format!("{base}/api/sessions/{SESSION}/respond"))
        .bearer_auth(&st.auth.token)
        .json(&json!({"requestId": id, "decision": "allow", "suggestion": 0}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    let cmd = next_of(&mut ws, "command").await;
    assert_eq!(cmd["action"], "eval");
    send(
        &mut ws,
        json!({"type": "result", "id": cmd["id"], "ok": true, "data": {"value": 4}}),
    )
    .await;
    assert!(!task.await.unwrap().is_error);
    let settings = st.extension.settings.get();
    assert_eq!(settings.grants.len(), 1);
    assert_eq!(settings.grants[0].origin, "https://example.test");
    let task = call(&st, SESSION, "browser_eval", json!({"expression": "3+3"}));
    let cmd = next_of(&mut ws, "command").await;
    assert_eq!(cmd["action"], "eval", "no approval this time");
    send(
        &mut ws,
        json!({"type": "result", "id": cmd["id"], "ok": true, "data": {"value": 6}}),
    )
    .await;
    assert!(!task.await.unwrap().is_error);
    assert!(st.extension.approvals_for(None).is_empty());
}

#[tokio::test]
async fn secret_fields_are_refused_and_their_forms_need_approval() {
    let (base, st) = boot().await;
    let (mut ws, _, _) = paired(&base, &st).await;
    set_mode(&st, "https://login.test", "act").await;
    let task = call(&st, SESSION, "browser_snapshot", json!({}));
    open_lease_with_tab(&mut ws, "https://login.test/").await;
    let cmd = next_of(&mut ws, "command").await;
    send(
        &mut ws,
        json!({"type": "result", "id": cmd["id"], "ok": true, "data": {
            "snapshot": "- main\n  - textbox \"Username\" [ref=e1] value=\"\"\n  - textbox \"Password\" [ref=e2] value=«redacted»\n  - button \"Sign in\" [ref=e3]",
            "url": "https://login.test/", "title": "Sign in"
        }}),
    )
    .await;
    assert!(!task.await.unwrap().is_error);
    // Typing into the password field: refused outright, nothing sent.
    let out = call(
        &st,
        SESSION,
        "browser_type",
        json!({"ref": "e2", "text": "hunter2"}),
    )
    .await
    .unwrap();
    assert!(
        text_of(&out).contains("(secret_field)"),
        "{}",
        text_of(&out)
    );
    // Filling the username of that form asks first; the extension is told
    // to refuse secret fields too.
    let task = call(
        &st,
        SESSION,
        "browser_fill_form",
        json!({"fields": [{"ref": "e1", "value": "marcus"}], "submit": true}),
    );
    let id = pending_approval(&st).await;
    let item = st.pending.get(&id).unwrap();
    assert!(item.title.contains("Fill a form"), "{}", item.title);
    assert!(item.detail.unwrap().contains("password"));
    send(
        &mut ws,
        json!({"type": "answer", "id": "a", "pending": id, "allow": true}),
    )
    .await;
    let cmd = next_of(&mut ws, "command").await;
    assert_eq!(cmd["action"], "fill");
    assert_eq!(cmd["params"]["refuseSecret"], true);
    send(
        &mut ws,
        json!({"type": "result", "id": cmd["id"], "ok": true, "data": {"filled": 1}}),
    )
    .await;
    assert!(!task.await.unwrap().is_error);
    // Nothing typed reached the audit.
    let audit = serde_json::to_string(&st.devices.audit.recent(100)).unwrap();
    assert!(!audit.contains("marcus") && !audit.contains("hunter2"));
}

#[tokio::test]
async fn typing_says_what_an_editor_made_of_the_text() {
    let (base, st) = boot().await;
    let (mut ws, _, _) = paired(&base, &st).await;
    set_mode(&st, "https://example.test", "act").await;
    let typed = |more: Value| {
        let mut args = json!({"ref": "e1", "text": "One\nTwo"});
        for (k, v) in more.as_object().unwrap() {
            args[k] = v.clone();
        }
        call(&st, SESSION, "browser_type", args)
    };
    let task = typed(json!({"trusted": true, "submit": true}));
    open_lease_with_tab(&mut ws, "https://example.test/").await;
    let cmd = answer(&mut ws, json!({"holds": "One Two"})).await;
    assert_eq!(cmd["action"], "type");
    assert_eq!(cmd["params"]["trusted"], true, "real key presses");
    let text = text_of(&task.await.unwrap());
    assert!(
        text.contains("it now holds “One Two”") && text.contains("nothing was submitted"),
        "{text}"
    );
    // One that took it as it is says nothing more.
    let task = typed(json!({}));
    let cmd = answer(&mut ws, json!({})).await;
    assert_eq!(cmd["params"].get("trusted"), None);
    assert_eq!(text_of(&task.await.unwrap()), "Typed into e1.");
}

#[tokio::test]
async fn the_side_panel_sets_site_modes_within_limits() {
    let (base, st) = boot().await;
    let (mut ws, _, _) = paired(&base, &st).await;
    send(
        &mut ws,
        json!({"type": "setSiteMode", "id": "s1", "origin": "https://GitHub.com/issues", "mode": "read"}),
    )
    .await;
    assert_eq!(next_of(&mut ws, "ok").await["id"], "s1");
    let s = next_of(&mut ws, "state").await;
    assert_eq!(s["siteModes"]["https://github.com"], "read");
    for (origin, id) in [
        ("https://www.paypal.com", "s2"),
        ("*", "s3"),
        ("https://*.github.com", "s4"),
    ] {
        send(
            &mut ws,
            json!({"type": "setSiteMode", "id": id, "origin": origin, "mode": "act"}),
        )
        .await;
        let e = next_of(&mut ws, "error").await;
        assert_eq!(
            (e["id"].as_str(), e["code"].as_str()),
            (Some(id), Some("needs_desktop"))
        );
    }
    send(
        &mut ws,
        json!({"type": "setSiteMode", "id": "s5", "origin": "not a site", "mode": "read"}),
    )
    .await;
    assert_eq!(next_of(&mut ws, "error").await["code"], "invalid");
    // `null` removes the site's own mode.
    send(
        &mut ws,
        json!({"type": "setSiteMode", "id": "s6", "origin": "https://github.com", "mode": null}),
    )
    .await;
    assert_eq!(next_of(&mut ws, "ok").await["id"], "s6");
    assert!(st.extension.settings.get().sites.is_empty());
    let audit = serde_json::to_string(&st.devices.audit.recent(50)).unwrap();
    assert!(audit.contains("browser.site_mode") && audit.contains("\"principal\":\"extension\""));
}

#[tokio::test]
async fn oversized_frames_are_refused_and_fail_their_request() {
    let (base, st) = boot().await;
    let (mut ws, _, _) = paired(&base, &st).await;
    set_mode(&st, "https://example.test", "read").await;
    let task = call(&st, SESSION, "browser_screenshot", json!({}));
    open_lease_with_tab(&mut ws, "https://example.test/").await;
    let cmd = next_of(&mut ws, "command").await;
    assert_eq!(cmd["action"], "screenshot");
    let big = format!(
        r#"{{"type":"result","id":{},"ok":true,"data":{{"data":"{}","mimeType":"image/png"}}}}"#,
        cmd["id"],
        "A".repeat(8 * 1024 * 1024 + 10)
    );
    ws.send(Message::Text(big.into())).await.unwrap();
    let e = next_of(&mut ws, "error").await;
    assert_eq!(e["code"], "frame_too_large");
    let out = task.await.unwrap();
    assert!(
        text_of(&out).contains("frame_too_large"),
        "{}",
        text_of(&out)
    );
}

// ───────────────────────────────────────────────────────── dashboards

/// The next dashboard frame (`/ws`) `pick` accepts.
async fn dash_frame(ws: &mut Ws, pick: impl Fn(&Value) -> bool) -> Value {
    loop {
        let msg = tokio::time::timeout(Duration::from_secs(10), ws.next())
            .await
            .expect("a dashboard frame within 10 s")
            .expect("open")
            .expect("a frame");
        if let Message::Text(t) = msg {
            let v: Value = serde_json::from_str(&t).unwrap();
            if pick(&v) {
                return v;
            }
        }
    }
}

#[tokio::test]
async fn dashboards_hear_of_changes_over_the_realtime_socket() {
    let (base, st) = boot().await;
    let url = format!(
        "{}/ws?token={}",
        base.replacen("http", "ws", 1),
        st.auth.token
    );
    let mut dash = tokio_tungstenite::connect_async(url).await.unwrap().0;
    dash_frame(&mut dash, |v| v["t"] == "hello").await;
    let is = |what: &'static str| move |v: &Value| v["t"] == "browser" && v["what"] == what;

    // A site mode set on the page.
    let r = reqwest::Client::new()
        .put(format!("{base}/api/browser/sites"))
        .bearer_auth(&st.auth.token)
        .json(&json!({"origin": "https://example.test", "mode": "act"}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    dash_frame(&mut dash, is("sites")).await;

    // A browser connects; an approval is raised, then answered.
    let (mut ws, _, _) = paired(&base, &st).await;
    dash_frame(&mut dash, is("browsers")).await;
    let task = call(&st, SESSION, "browser_eval", json!({"expression": "1"}));
    open_lease_with_tab(&mut ws, "https://example.test/").await;
    dash_frame(&mut dash, is("leases")).await;
    let id = pending_approval(&st).await;
    dash_frame(&mut dash, is("approvals")).await;
    let r = reqwest::Client::new()
        .post(format!("{base}/api/sessions/{SESSION}/respond"))
        .bearer_auth(&st.auth.token)
        .json(&json!({"requestId": id, "decision": "deny"}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    assert!(text_of(&task.await.unwrap()).contains("(denied)"));
    dash_frame(&mut dash, is("approvals")).await;
    // Every action shows in the activity, soon after.
    dash_frame(&mut dash, is("activity")).await;
}

// ─────────────────────────────────── connecting a session from the side panel

/// A live foreign session in VS Code, on the hooks channel (its SessionStart
/// came from this process, as a session's hook would).
async fn hooked_session(base: &str, st: &AppState, id: &str, mode: Option<&str>) {
    use mother_claude_lib::claude::model::{SessionStatus, SessionSummary, Surface};
    mother_claude_lib::server::ws::upsert_session(
        st,
        SessionSummary {
            id: id.into(),
            name: "Polish the docs site".into(),
            project_name: "docs".into(),
            cwd: "/tmp/docs".into(),
            surface: Surface::Vscode,
            entrypoint: Some("claude-vscode".into()),
            live: true,
            status: SessionStatus::Idle,
            permission_mode: mode.map(str::to_string),
            last_activity_at: Some(mother_claude_lib::claude::registry::now_ms()),
            ..Default::default()
        },
    )
    .await;
    let r = reqwest::Client::new()
        .post(format!("{base}/hooks/event"))
        .bearer_auth(&st.auth.hook_token)
        .header("x-mc-pid", std::process::id().to_string())
        .json(&json!({"hook_event_name": "SessionStart", "session_id": id, "source": "startup"}))
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::OK);
}

/// `session.connect` for `session`, answering the `lease.open` it causes.
async fn connect_session(ws: &mut Ws, session: &str, id: &str) -> (Value, Value) {
    send(
        ws,
        json!({"type": "session.connect", "id": id, "session": session,
               "tab": {"tabId": 7, "url": "https://example.test/a"}}),
    )
    .await;
    let open = next_of(ws, "lease.open").await;
    send(
        ws,
        json!({"type": "lease.opened", "id": open["id"], "lease": open["lease"], "groupId": 3}),
    )
    .await;
    (open, next_of(ws, "ok").await)
}

fn row<'a>(list: &'a Value, session: &str) -> &'a Value {
    list["data"]["sessions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == session)
        .expect("the session is listed")
}

#[tokio::test]
async fn the_side_panel_connects_a_running_session_and_tells_it_what_to_do() {
    let (base, st) = boot().await;
    let (mut ws, _, _) = paired(&base, &st).await;
    hooked_session(&base, &st, SESSION, None).await;
    // The list: reachable through the hooks, no tools seen yet, not here.
    send(&mut ws, json!({"type": "sessions", "id": "s1"})).await;
    let list = next_of(&mut ws, "ok").await;
    assert_eq!(list["id"], "s1");
    let r = row(&list, SESSION);
    assert_eq!(r["surface"], "VS Code");
    assert_eq!(r["canTell"], true);
    assert_eq!(r["tellHow"], "relay");
    assert_eq!(r["hasTools"], false);
    assert!(r["lease"].is_null());
    // Telling it before it is connected here: refused.
    send(
        &mut ws,
        json!({"type": "session.tell", "id": "t0", "session": SESSION, "message": "hi"}),
    )
    .await;
    assert_eq!(next_of(&mut ws, "error").await["code"], "not_connected");
    // Connect: its lease opens in this browser before the answer.
    let (open, ok) = connect_session(&mut ws, SESSION, "c1").await;
    assert_eq!(open["session"]["id"], SESSION);
    assert_eq!(ok["id"], "c1");
    assert_eq!(ok["data"]["lease"], open["lease"]);
    assert_eq!(
        st.extension.leases.get(SESSION).map(|l| l.id),
        open["lease"].as_str().map(str::to_string)
    );
    // Tell: relayed through the hooks with the user's words and the site's
    // origin, never the page's path or query.
    send(
        &mut ws,
        json!({"type": "session.tell", "id": "t1", "session": SESSION,
               "message": "List the plans.",
               "tab": {"tabId": 7, "url": "https://example.test/pricing?token=zzz"}}),
    )
    .await;
    let told = next_of(&mut ws, "ok").await;
    assert_eq!(told["id"], "t1");
    assert_eq!(told["data"]["delivery"], "queued");
    let queued = mother_claude_lib::server::hooks::queued(&st, SESSION);
    assert_eq!(queued.len(), 1);
    let text = &queued[0].text;
    assert!(text.contains("List the plans."), "{text}");
    assert!(text.contains("on https://example.test,"), "{text}");
    assert!(
        !text.contains("/pricing") && !text.contains("token=zzz"),
        "{text}"
    );
    // The list now says it works in this browser.
    send(&mut ws, json!({"type": "sessions", "id": "s2"})).await;
    let list = next_of(&mut ws, "ok").await;
    assert_eq!(row(&list, SESSION)["lease"], open["lease"]);
    // Neither connecting nor telling is ever about a session that is not running.
    send(
        &mut ws,
        json!({"type": "session.connect", "id": "c2", "session": OTHER_SESSION}),
    )
    .await;
    assert_eq!(next_of(&mut ws, "error").await["code"], "not_found");
}

#[tokio::test]
async fn a_session_without_permission_prompts_is_told_what_to_do_on_the_desktop_only() {
    let (base, st) = boot().await;
    let (mut ws, _, _) = paired(&base, &st).await;
    hooked_session(&base, &st, SESSION, Some("bypassPermissions")).await;
    send(&mut ws, json!({"type": "sessions", "id": "s1"})).await;
    let list = next_of(&mut ws, "ok").await;
    let r = row(&list, SESSION);
    assert_eq!(r["canTell"], false);
    assert!(r["whyNot"].as_str().unwrap().contains("permission prompts"));
    // It may still get the tab; its own approvals guard what it does there.
    let (_, ok) = connect_session(&mut ws, SESSION, "c1").await;
    assert_eq!(ok["id"], "c1");
    send(
        &mut ws,
        json!({"type": "session.tell", "id": "t1", "session": SESSION, "message": "go"}),
    )
    .await;
    assert_eq!(next_of(&mut ws, "error").await["code"], "needs_desktop");
    assert!(mother_claude_lib::server::hooks::queued(&st, SESSION).is_empty());
}

// ───────────────────────────────────────── cookie exports and large uploads

#[tokio::test]
async fn cookies_export_to_a_file_the_model_never_reads() {
    let (base, st) = boot().await;
    let exports = kept::tempdir().unwrap();
    st.extension
        .exports
        .set_dir(Some(exports.path().join("exports")));
    let (mut ws, _, _) = paired(&base, &st).await;
    set_mode(&st, "https://www.example.test", "read").await;
    let task = call(
        &st,
        SESSION,
        "browser_cookies",
        json!({"action": "export", "names": ["SESSDATA", "buvid3", "DedeUserID"]}),
    );
    open_lease_with_tab(&mut ws, "https://www.example.test/").await;
    // Values into a file ask first (on a read-only site too), and the card
    // says where they go and which.
    let id = pending_approval(&st).await;
    let item = st.pending.get(&id).unwrap();
    assert!(item.dangerous);
    let input = item.input.clone().unwrap();
    assert_eq!(input["export"], true);
    assert_eq!(input["names"], json!(["SESSDATA", "buvid3", "DedeUserID"]));
    assert!(
        input["reasons"][0].as_str().unwrap().contains("to a file"),
        "{input}"
    );
    send(
        &mut ws,
        json!({"type": "answer", "id": "a1", "pending": id, "allow": true}),
    )
    .await;
    let cmd = next_of(&mut ws, "command").await;
    assert_eq!(cmd["action"], "cookies");
    assert_eq!(cmd["params"]["values"], true);
    send(
        &mut ws,
        json!({"type": "result", "id": cmd["id"], "ok": true, "data": {
        "url": "https://www.example.test/",
        "cookies": [
            {"name": "SESSDATA", "value": "s3cr3t%2Cvalue", "domain": ".example.test",
             "path": "/", "httpOnly": true, "secure": true, "expires": 1790000000},
            {"name": "buvid3", "value": "device-1", "domain": ".example.test",
             "path": "/", "httpOnly": false, "secure": false, "session": true},
            {"name": "other", "value": "not-asked", "domain": ".example.test",
             "path": "/", "httpOnly": false, "secure": false, "session": true}
        ]}}),
    )
    .await;
    let out = task.await.unwrap();
    let text = text_of(&out);
    assert!(!out.is_error, "{text}");
    for value in ["s3cr3t", "device-1", "not-asked"] {
        assert!(!text.contains(value), "no value reaches the model: {text}");
    }
    let v: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(v["missing"], json!(["DedeUserID"]));
    assert_eq!(v["format"], "netscape");
    assert_eq!(v["cookies"].as_array().unwrap().len(), 2);
    assert_eq!(v["cookies"][0]["name"], "SESSDATA");
    assert_eq!(v["cookies"][0]["httpOnly"], true);
    let file = std::path::PathBuf::from(v["file"].as_str().unwrap());
    assert!(file.starts_with(exports.path()), "{}", file.display());
    let body = std::fs::read_to_string(&file).unwrap();
    assert!(
        body.contains(
            "#HttpOnly_.example.test\tTRUE\t/\tTRUE\t1790000000\tSESSDATA\ts3cr3t%2Cvalue"
        ),
        "{body}"
    );
    assert!(body.contains(".example.test\tTRUE\t/\tFALSE\t0\tbuvid3\tdevice-1"));
    assert!(!body.contains("not-asked"), "only the cookies asked for");
    // The records name what happened, never a value.
    let audit = format!("{:?}", st.devices.audit.recent(100));
    assert!(!audit.contains("s3cr3t") && !audit.contains("device-1"));
    let activity = format!("{:?}", st.extension.activity.recent(Some(SESSION), 10));
    assert!(!activity.contains("s3cr3t"));
    // A startup sweep removes what a reader left behind.
    assert_eq!(st.extension.exports.sweep(Duration::ZERO), 1);
    assert!(!file.exists());
}

/// A tool call from a session working in `cwd`.
fn call_in(
    st: &AppState,
    cwd: &std::path::Path,
    tool: &str,
    args: Value,
) -> tokio::task::JoinHandle<ToolOutput> {
    let ctx = ToolCtx {
        state: st.clone(),
        caller: Caller {
            session_id: Some(SESSION.into()),
            cwd: Some(cwd.to_string_lossy().into_owned()),
            ..Default::default()
        },
    };
    let tool = tool.to_string();
    tokio::spawn(async move {
        mcp::registry()
            .call(&tool, ctx, args)
            .await
            .expect("a registered tool")
    })
}

#[tokio::test]
async fn a_large_upload_goes_by_path_only_to_an_extension_that_can() {
    let (base, st) = boot().await;
    let (mut ws, _, browser) = paired(&base, &st).await;
    set_mode(&st, "https://example.test", "act").await;
    let project = kept::tempdir().unwrap();
    // Sparse: 6 MiB on paper.
    std::fs::File::create(project.path().join("part-1.mp4"))
        .unwrap()
        .set_len(6 * 1024 * 1024)
        .unwrap();
    let args = json!({"ref": "e3", "paths": ["part-1.mp4"]});

    // An extension older than 0.1.5 (no `uploadPaths`): refused before anyone
    // is asked.
    let task = call_in(&st, project.path(), "browser_upload", args.clone());
    open_lease_with_tab(&mut ws, "https://example.test/").await;
    let out = task.await.unwrap();
    assert!(out.is_error);
    let text = text_of(&out);
    assert!(text.contains("0.1.5"), "{text}");
    assert!(st.extension.approvals_for(None).is_empty());

    let conn = st.extension.hub.get(&browser).unwrap();
    // Able, but Chrome's file access is off: said before anyone is asked.
    *conn.capabilities.lock().unwrap() = json!({"uploadPaths": true, "fileAccess": false});
    let out = call_in(&st, project.path(), "browser_upload", args.clone())
        .await
        .unwrap();
    assert!(out.is_error);
    assert!(
        text_of(&out).contains("Allow access to file URLs"),
        "{}",
        text_of(&out)
    );
    assert!(st.extension.approvals_for(None).is_empty());

    // Able and allowed: the card says how much, the command carries paths,
    // never bytes.
    *conn.capabilities.lock().unwrap() = json!({"uploadPaths": true, "fileAccess": true});
    let task = call_in(&st, project.path(), "browser_upload", args);
    let id = pending_approval(&st).await;
    let item = st.pending.get(&id).unwrap();
    assert!(item.dangerous);
    let input = item.input.clone().unwrap();
    assert_eq!(input["files"][0]["name"], "part-1.mp4");
    assert_eq!(input["files"][0]["size"], 6 * 1024 * 1024);
    send(
        &mut ws,
        json!({"type": "answer", "id": "a1", "pending": id, "allow": true}),
    )
    .await;
    // (The element was highlighted for whoever approves.)
    let cmd = loop {
        let c = next_of(&mut ws, "command").await;
        if c["action"] != "highlight" {
            break c;
        }
    };
    assert_eq!(cmd["action"], "upload");
    assert!(cmd["params"].get("files").is_none(), "no bytes: {cmd}");
    let sent = &cmd["params"]["paths"][0];
    assert_eq!(sent["name"], "part-1.mp4");
    assert_eq!(sent["mimeType"], "video/mp4");
    assert_eq!(sent["size"], 6 * 1024 * 1024);
    let path = std::path::PathBuf::from(sent["path"].as_str().unwrap());
    assert!(path.is_absolute() && path.ends_with("part-1.mp4"));
    send(
        &mut ws,
        json!({"type": "result", "id": cmd["id"], "ok": true, "data": {"files": 1, "byPath": true}}),
    )
    .await;
    let out = task.await.unwrap();
    let text = text_of(&out);
    assert!(!out.is_error, "{text}");
    assert!(
        text.contains("by path") && text.contains("progress"),
        "{text}"
    );
}

// ───────────────────────────────────────────────────────── several browsers

/// Capabilities of an extension (0.1.6+) whose leases span windows.
fn spanning(private: bool) -> Value {
    json!({"tabGroups": true, "windows": true, "privateWindows": private})
}

/// Pair and authenticate a fake extension under `name` with `caps`: its
/// socket, token and browser id.
async fn paired_as(base: &str, st: &AppState, name: &str, caps: Value) -> (Ws, String, String) {
    let code = pair_code(base, st).await;
    let mut ws = connect(base).await;
    send(
        &mut ws,
        json!({"type": "pair", "id": "p1", "code": code, "name": name,
               "browser": {"name": "Chrome", "version": "158.0"}, "extensionVersion": "0.1.6"}),
    )
    .await;
    let paired = next_of(&mut ws, "paired").await;
    let token = paired["token"].as_str().unwrap().to_string();
    let id = paired["browserId"].as_str().unwrap().to_string();
    let ws = hello_with(base, &token, caps).await;
    (ws, token, id)
}

/// Say hello again with these capabilities (the extension restarted with a
/// switch changed).
async fn hello_with(base: &str, token: &str, caps: Value) -> Ws {
    let mut ws = connect(base).await;
    send(
        &mut ws,
        json!({"type": "hello", "id": "h1", "token": token, "extensionVersion": "0.1.6",
               "browser": {"name": "Chrome", "version": "158.0"}, "capabilities": caps}),
    )
    .await;
    let _ = next_of(&mut ws, "welcome").await;
    let _ = next_of(&mut ws, "state").await;
    ws
}

/// Answer the next `lease.open` (with a group, or none: a private window's
/// first page makes it). Its lease id and the frame.
async fn answer_open(ws: &mut Ws, group: Option<i64>) -> (String, Value) {
    let open = next_of(ws, "lease.open").await;
    let lease = open["lease"].as_str().unwrap().to_string();
    let mut reply = json!({"type": "lease.opened", "id": open["id"], "lease": lease});
    if let Some(g) = group {
        reply["groupId"] = json!(g);
    }
    send(ws, reply).await;
    (lease, open)
}

/// Answer the next command with `data`; the command.
async fn answer(ws: &mut Ws, data: Value) -> Value {
    let cmd = next_of(ws, "command").await;
    send(
        ws,
        json!({"type": "result", "id": cmd["id"], "ok": true, "data": data}),
    )
    .await;
    cmd
}

/// A session works in Chrome and Edge at once: a lease in each, the tab
/// both browsers call 7 told apart, every command in the browser of its
/// tab, the list showing both, a restart of one leaving the other, and the
/// desktop's Stop ending it everywhere.
#[tokio::test]
async fn a_session_works_in_two_browsers_and_their_tab_ids_stay_apart() {
    let (base, st) = boot().await;
    let (mut chrome, _, chrome_id) = paired_as(&base, &st, "Chrome on Test", spanning(true)).await;
    let (mut edge, edge_token, edge_id) =
        paired_as(&base, &st, "Edge on Test", spanning(false)).await;
    set_mode(&st, "https://c.test", "act").await;
    set_mode(&st, "https://e.test", "act").await;
    let leases = &st.extension.leases;

    // A tab in Chrome, named in full.
    let task = call(
        &st,
        SESSION,
        "browser_tabs",
        json!({"action": "open", "url": "https://c.test/", "browser": "Chrome on Test"}),
    );
    let (chrome_lease, _) = answer_open(&mut chrome, Some(5)).await;
    let cmd = answer(
        &mut chrome,
        json!({"tabId": 7, "url": "https://c.test/", "title": "C", "private": false}),
    )
    .await;
    assert_eq!(cmd["action"], "tabs.open");
    assert_eq!(cmd["lease"], chrome_lease.as_str());
    let text = text_of(&task.await.unwrap());
    assert!(text.contains("(tabId 7)"), "{text}");

    // Another in Edge, by a word of its name: Edge's own tab 7 gets another id.
    let task = call(
        &st,
        SESSION,
        "browser_tabs",
        json!({"action": "open", "url": "https://e.test/", "browser": "edge"}),
    );
    let (edge_lease, _) = answer_open(&mut edge, Some(8)).await;
    let cmd = answer(
        &mut edge,
        json!({"tabId": 7, "url": "https://e.test/", "title": "E", "private": false}),
    )
    .await;
    assert_eq!(cmd["lease"], edge_lease.as_str());
    let text = text_of(&task.await.unwrap());
    let edge_tab = leases.handle(&edge_id, 7);
    assert_ne!(edge_tab, 7);
    assert!(text.contains(&format!("(tabId {edge_tab})")), "{text}");
    assert_eq!(leases.of_session(SESSION).len(), 2, "both leases kept");

    // Each id reaches its own browser, as that browser's own id.
    let snap = |title: &str| {
        json!({"url": format!("https://{}.test/", title.to_lowercase()), "title": title,
               "snapshot": format!("- heading \"{title}\" [level=1]")})
    };
    let task = call(&st, SESSION, "browser_snapshot", json!({"tabId": edge_tab}));
    let cmd = answer(&mut edge, snap("E")).await;
    assert_eq!(
        (cmd["action"].as_str(), cmd["tabId"].as_i64()),
        (Some("snapshot"), Some(7))
    );
    assert!(!task.await.unwrap().is_error);
    let task = call(&st, SESSION, "browser_snapshot", json!({"tabId": 7}));
    let cmd = answer(&mut chrome, snap("C")).await;
    assert_eq!(cmd["tabId"], 7);
    assert_eq!(cmd["lease"], chrome_lease.as_str());
    assert!(!task.await.unwrap().is_error);

    // Without a tabId: the tab opened last, in Edge.
    let task = call(&st, SESSION, "browser_snapshot", json!({}));
    let cmd = answer(&mut edge, snap("E")).await;
    assert!(cmd.get("tabId").is_none(), "{cmd}");
    assert!(!task.await.unwrap().is_error);

    // The list: both browsers' tabs by the session's ids, and the browsers.
    let task = call(&st, SESSION, "browser_tabs", json!({}));
    answer(
        &mut edge,
        json!({"tabs": [{"tabId": 7, "url": "https://e.test/", "title": "E", "active": true,
                         "inLease": true, "private": false}]}),
    )
    .await;
    answer(
        &mut chrome,
        json!({"tabs": [{"tabId": 7, "url": "https://c.test/", "title": "C", "active": true,
                         "inLease": true, "private": false}]}),
    )
    .await;
    let out = task.await.unwrap();
    let v: Value = serde_json::from_str(&text_of(&out)).unwrap();
    let tabs = v["tabs"].as_array().unwrap();
    assert_eq!(tabs.len(), 2, "{v}");
    assert_eq!(
        (&tabs[0]["tabId"], &tabs[0]["browser"], &tabs[0]["active"]),
        (&json!(edge_tab), &json!("Edge on Test"), &json!(true))
    );
    assert_eq!(
        (&tabs[1]["tabId"], &tabs[1]["browser"], &tabs[1]["active"]),
        (&json!(7), &json!("Chrome on Test"), &json!(false)),
        "only the active tab of the browser it works in now"
    );
    let browsers = v["browsers"].as_array().unwrap();
    assert_eq!(browsers.len(), 2);
    let edge_row = browsers
        .iter()
        .find(|b| b["id"] == edge_id.as_str())
        .unwrap();
    assert_eq!(edge_row["current"], true);
    assert_eq!(edge_row["privateWindows"], false);
    let chrome_row = browsers
        .iter()
        .find(|b| b["id"] == chrome_id.as_str())
        .unwrap();
    assert_eq!(chrome_row["inUse"], true);
    assert_eq!(chrome_row["privateWindows"], true);

    // Selecting Chrome's tab makes Chrome where commands without a tab go.
    let task = call(
        &st,
        SESSION,
        "browser_tabs",
        json!({"action": "select", "tabId": 7}),
    );
    let cmd = answer(&mut chrome, json!({})).await;
    assert_eq!(cmd["action"], "tabs.select");
    assert_eq!(cmd["params"]["tabId"], 7);
    let _ = task.await.unwrap();
    assert_eq!(leases.get(SESSION).unwrap().browser, chrome_id);

    // The summary names both browsers.
    let s = mother_claude_lib::extension::session_view::summary(&st, SESSION).unwrap();
    assert_eq!(s.browser, "Chrome on Test");
    assert_eq!(s.others, vec!["Edge on Test".to_string()]);
    assert_eq!(s.tabs, 2);

    // Edge's extension restarts (the browser stays open): nothing ends.
    drop(edge);
    gone(&st, &edge_id).await;
    let edge = hello_with(&base, &edge_token, spanning(false)).await;
    assert_eq!(leases.of_session(SESSION).len(), 2);
    assert_eq!(leases.resolve(edge_tab), Some((edge_id.clone(), 7)));

    // Edge is closed and started again: its lease and ids end, Chrome's stay.
    drop(edge);
    let mut edge = {
        gone(&st, &edge_id).await;
        let mut ws = connect(&base).await;
        send(
            &mut ws,
            json!({"type": "hello", "id": "h3", "token": edge_token, "extensionVersion": "0.1.6",
                   "browser": {"name": "Chrome", "version": "158.0"},
                   "capabilities": spanning(false), "freshBrowser": true}),
        )
        .await;
        let _ = next_of(&mut ws, "welcome").await;
        let state = next_of(&mut ws, "state").await;
        assert_eq!(state["leases"], json!([]), "nothing from before");
        ws
    };
    assert_eq!(leases.of_session(SESSION).len(), 1);
    assert_eq!(leases.get(SESSION).unwrap().id, chrome_lease);
    assert!(leases.resolve(edge_tab).is_none());

    // The desktop's Stop ends it in every browser it works in.
    let task = call(
        &st,
        SESSION,
        "browser_tabs",
        json!({"action": "open", "url": "https://e.test/", "browser": "Edge on Test"}),
    );
    let (edge_lease, _) = answer_open(&mut edge, Some(9)).await;
    answer(
        &mut edge,
        json!({"tabId": 3, "url": "https://e.test/", "title": "E"}),
    )
    .await;
    let _ = task.await.unwrap();
    let r = reqwest::Client::new()
        .post(format!("{base}/api/browser/sessions/{SESSION}/stop"))
        .bearer_auth(&st.auth.token)
        .send()
        .await
        .unwrap();
    assert!(r.status().is_success());
    assert_eq!(
        next_of(&mut chrome, "lease.close").await["lease"],
        chrome_lease.as_str()
    );
    assert_eq!(
        next_of(&mut edge, "lease.close").await["lease"],
        edge_lease.as_str()
    );
    assert!(leases.of_session(SESSION).is_empty());
    assert!(leases.stopped(SESSION).is_some());
    assert!(leases.after_stop(&chrome_id, OTHER_SESSION));
    assert!(leases.after_stop(&edge_id, OTHER_SESSION));
}

/// A private window: refused where the extension predates it or the user
/// did not allow it (saying how), else the lease starts in one, the tab is
/// known as private, and an approval card says so.
#[tokio::test]
async fn a_private_window_opens_only_where_the_user_allowed_it() {
    let (base, st) = boot().await;
    set_mode(&st, "https://p.test", "act").await;
    let open_private = json!({"action": "open", "url": "https://p.test/", "private": true});

    // An extension older than 0.1.6: refused, nothing sent.
    let (ws, token, id) = paired_as(&base, &st, "Chrome on Test", json!({"tabGroups": true})).await;
    let out = call(&st, SESSION, "browser_tabs", open_private.clone())
        .await
        .unwrap();
    let text = text_of(&out);
    assert!(
        out.is_error && text.contains("(extension_outdated)") && text.contains("0.1.6"),
        "{text}"
    );

    // Not allowed in private windows: the user's switch, in both browsers' words.
    drop(ws);
    gone(&st, &id).await;
    let ws = hello_with(&base, &token, spanning(false)).await;
    let out = call(&st, SESSION, "browser_tabs", open_private.clone())
        .await
        .unwrap();
    let text = text_of(&out);
    assert!(
        out.is_error && text.contains("(private_not_allowed)"),
        "{text}"
    );
    assert!(
        text.contains("Allow in Incognito") && text.contains("Allow in InPrivate"),
        "{text}"
    );
    assert!(
        st.extension.leases.get(SESSION).is_none(),
        "no lease opened"
    );

    // Allowed: the lease starts in a private window, with the tab.
    drop(ws);
    gone(&st, &id).await;
    let mut ws = hello_with(&base, &token, spanning(true)).await;
    let task = call(&st, SESSION, "browser_tabs", open_private.clone());
    let (_, open) = answer_open(&mut ws, None).await;
    assert_eq!(open["private"], true);
    let cmd = answer(
        &mut ws,
        json!({"tabId": 3, "url": "https://p.test/", "title": "P", "private": true}),
    )
    .await;
    assert_eq!(cmd["action"], "tabs.open");
    assert_eq!(cmd["params"]["private"], true);
    let text = text_of(&task.await.unwrap());
    assert!(text.contains("in a private window (tabId 3)"), "{text}");
    assert!(st.extension.leases.session_tab(SESSION, 3).unwrap().private);
    let s = mother_claude_lib::extension::session_view::summary(&st, SESSION).unwrap();
    assert_eq!(s.private_tabs, 1);

    // A card for that tab says the window is private.
    let task = call(
        &st,
        SESSION,
        "browser_eval",
        json!({"expression": "document.title"}),
    );
    let pending = pending_approval(&st).await;
    let item = st.pending.get(&pending).unwrap();
    assert_eq!(item.input.as_ref().unwrap()["private"], true);
    send(
        &mut ws,
        json!({"type": "answer", "id": "a1", "pending": pending, "allow": false}),
    )
    .await;
    assert!(text_of(&task.await.unwrap()).contains("(denied)"));
}

// ───────────────────────────────────────── speaking in the person's name

const SUITE: &str = "https://business.facebook.com/latest/composer";

/// What `inspect` answers: a press lands on this button, this is written.
fn seen(button: &str, text: &str) -> Value {
    json!({
        "on": { "role": "button", "name": button },
        "editors": [{ "text": text }], "lang": "en", "url": SUITE
    })
}

/// A session at work on Business Suite, where it may act, in a browser whose
/// extension tells what a press lands on.
async fn on_facebook(st: &AppState, base: &str) -> Ws {
    let caps = json!({"tabGroups": true, "debugger": true, "inspect": true});
    let (mut ws, _, _) = paired_as(base, st, "Chrome", caps).await;
    set_mode(st, "https://business.facebook.com", "act").await;
    let task = call(st, SESSION, "browser_scroll", json!({}));
    open_lease_with_tab(&mut ws, SUITE).await;
    let look = next_of(&mut ws, "command").await;
    assert_eq!(look["action"], "scroll", "nothing to ask about");
    send(
        &mut ws,
        json!({"type": "result", "id": look["id"], "ok": true, "data": {}}),
    )
    .await;
    assert!(!task.await.unwrap().is_error);
    ws
}

/// The next command but the highlight before an approval.
async fn next_command(ws: &mut Ws) -> Value {
    loop {
        let cmd = next_of(ws, "command").await;
        if cmd["action"] != "highlight" {
            return cmd;
        }
    }
}

/// The call waits for a person, who says no.
async fn refused(st: &AppState, ws: &mut Ws, task: tokio::task::JoinHandle<ToolOutput>) {
    let id = pending_approval(st).await;
    let no = json!({"type": "answer", "id": "a", "pending": id, "allow": false});
    send(ws, no).await;
    assert!(text_of(&task.await.unwrap()).contains("(denied)"));
}

async fn tell(ws: &mut Ws, action: &str, data: Value) {
    let cmd = next_command(ws).await;
    assert_eq!(cmd["action"], action);
    send(
        ws,
        json!({"type": "result", "id": cmd["id"], "ok": true, "data": data}),
    )
    .await;
}

#[tokio::test]
async fn publishing_on_a_social_site_asks_with_what_is_written() {
    let (base, st) = boot().await;
    let mut ws = on_facebook(&st, &base).await;
    let press = || call(&st, SESSION, "browser_click", json!({"ref": "e1"}));
    let allow = |id: String| json!({"type": "answer", "id": "a", "pending": id, "allow": true});

    let task = press();
    tell(&mut ws, "inspect", seen("Publish", "Tasks in colour!")).await;
    let id = pending_approval(&st).await;
    let item = st.pending.get(&id).unwrap();
    assert!(item.dangerous && item.detail.unwrap().contains("in your name"));
    let written = json!([{ "text": "Tasks in colour!" }]);
    assert_eq!(item.input.unwrap()["written"], written);
    let label = &item.suggestions[0].label;
    assert!(label.contains("publish and send in your name"), "{label}");
    // Allowed: looked at once more, then pressed.
    send(&mut ws, allow(id)).await;
    tell(&mut ws, "inspect", seen("Publish", "Tasks in colour!")).await;
    tell(&mut ws, "click", json!({})).await;
    assert!(!task.await.unwrap().is_error);

    // What was read is what goes out: not another text.
    let task = press();
    tell(&mut ws, "inspect", seen("Publish", "Tasks in colour!")).await;
    send(&mut ws, allow(pending_approval(&st).await)).await;
    tell(&mut ws, "inspect", seen("Publish", "Half price!")).await;
    let text = text_of(&task.await.unwrap());
    assert!(text.contains("(page_changed)"), "{text}");

    // Writing, adding a picture and looking around ask nobody.
    let task = press();
    tell(
        &mut ws,
        "inspect",
        seen("Add photo/video", "Tasks in colour!"),
    )
    .await;
    tell(&mut ws, "click", json!({})).await;
    assert!(!task.await.unwrap().is_error);
    assert!(st.pending.all().is_empty());
    // The audit has none of it.
    let audit = serde_json::to_string(&st.devices.audit.recent(100)).unwrap();
    assert!(!audit.contains("in colour"), "{audit}");
}

#[tokio::test]
async fn the_card_shows_all_that_would_go_out_or_how_much_is_missing() {
    let (base, st) = boot().await;
    let mut ws = on_facebook(&st, &base).await;
    let task = call(&st, SESSION, "browser_click", json!({"ref": "e1"}));
    let mut editors = vec![
        json!({ "name": "Title", "text": "Colours", "one": true }),
        json!({ "name": "Post", "text": "x".repeat(4100), "focused": true }),
    ];
    let more = (0..9).map(|n| json!({ "name": format!("Card {n}"), "text": "Hi" }));
    editors.extend(more);
    let page = json!({
        "on": { "role": "button", "name": "Publish" }, "editors": editors, "lang": "en",
        "url": SUITE
    });
    tell(&mut ws, "inspect", page).await;
    let id = pending_approval(&st).await;
    let input = st.pending.get(&id).unwrap().input.unwrap();
    let written = input["written"].as_array().unwrap();
    assert_eq!((written.len(), &input["writtenMore"]), (8, &json!(3)));
    assert_eq!(written[0]["name"], "Post", "what is being written first");
    let text = written[0]["text"].as_str().unwrap();
    assert!(text.ends_with("x… (+100 characters)"), "{}", &text[3990..]);
    refused(&st, &mut ws, task).await;
}

#[tokio::test]
async fn a_picture_alone_is_an_answer_too() {
    let (base, st) = boot().await;
    let mut ws = on_facebook(&st, &base).await;
    let project = kept::tempdir().unwrap();
    std::fs::write(project.path().join("cat.png"), b"\x89PNG\r\n\x1a\n").unwrap();
    let reply = || call(&st, SESSION, "browser_click", json!({"ref": "e1"}));
    let page =
        || json!({ "on": { "role": "button", "name": "Reply" }, "lang": "en", "url": SUITE });
    // Nothing is there: it opens the field for one.
    let task = reply();
    tell(&mut ws, "inspect", page()).await;
    tell(&mut ws, "click", json!({})).await;
    assert!(!task.await.unwrap().is_error);
    let args = json!({"ref": "e2", "paths": ["cat.png"]});
    let task = call_in(&st, project.path(), "browser_upload", args);
    tell(&mut ws, "inspect", seen("Add photo/video", "")).await;
    let yes = pending_approval(&st).await;
    send(
        &mut ws,
        json!({"type": "answer", "id": "a", "pending": yes, "allow": true}),
    )
    .await;
    tell(&mut ws, "upload", json!({"files": 1})).await;
    assert!(!task.await.unwrap().is_error);
    let task = reply();
    tell(&mut ws, "inspect", page()).await;
    refused(&st, &mut ws, task).await;
}

#[tokio::test]
async fn a_drag_and_keys_that_press_ask_too() {
    let (base, st) = boot().await;
    let mut ws = on_facebook(&st, &base).await;
    // A line break is no name of a key: it would be an *Enter* nobody sees.
    let task = call(&st, SESSION, "browser_press", json!({"key": "+\n"}));
    assert!(text_of(&task.await.unwrap()).contains("(invalid_arguments)"));
    for (tool, args, page) in [
        (
            "browser_drag",
            json!({"ref": "e1", "toRef": "e1", "trusted": true}),
            seen("Publish", ""),
        ),
        (
            "browser_press",
            json!({"key": "Enter"}),
            json!({ "focus": { "role": "textbox", "name": "Title", "editable": true,
                    "submits": { "role": "button", "name": "Post" } }, "lang": "en",
                    "url": SUITE }),
        ),
        (
            "browser_type",
            json!({"ref": "e9", "text": " ", "trusted": true}),
            json!({ "on": { "role": "heading", "name": "News" }, "lang": "en", "url": SUITE }),
        ),
    ] {
        let task = call(&st, SESSION, tool, args);
        tell(&mut ws, "inspect", page).await;
        refused(&st, &mut ws, task).await;
    }
}

#[tokio::test]
async fn publishing_may_be_allowed_on_a_site_for_good() {
    let (base, st) = boot().await;
    let mut ws = on_facebook(&st, &base).await;
    let c = reqwest::Client::new();
    let grant = json!({"action": "publish", "origin": "https://business.facebook.com"});
    let r = c
        .post(format!("{base}/api/browser/grants"))
        .bearer_auth(&st.auth.token)
        .json(&grant)
        .send()
        .await
        .unwrap();
    assert!(r.status().is_success(), "{}", r.status());
    let task = call(&st, SESSION, "browser_click", json!({"ref": "e1"}));
    tell(&mut ws, "click", json!({})).await;
    assert!(!task.await.unwrap().is_error);
    assert!(st.pending.all().is_empty());
}

#[tokio::test]
async fn an_older_extension_is_judged_by_the_last_snapshot() {
    let (base, st) = boot().await;
    let (mut ws, _, _) = paired(&base, &st).await;
    for site in ["https://business.facebook.com", "https://example.test"] {
        set_mode(&st, site, "act").await;
    }
    let task = call(&st, SESSION, "browser_snapshot", json!({}));
    open_lease_with_tab(&mut ws, SUITE).await;
    let shown = |url: &str| {
        json!({
            "url": url, "title": "A page",
            "snapshot": "- main\n  - button \"Publish\" [ref=e1]\n  - button \"Menu\" [ref=e2]"
        })
    };
    tell(&mut ws, "snapshot", shown(SUITE)).await;
    assert!(!task.await.unwrap().is_error);
    let click = |r: &str| call(&st, SESSION, "browser_click", json!({ "ref": r }));
    let task = click("e2");
    tell(&mut ws, "click", json!({})).await;
    assert!(!task.await.unwrap().is_error);
    refused(&st, &mut ws, click("e1")).await;
    let space = json!({"key": "Space"});
    refused(&st, &mut ws, call(&st, SESSION, "browser_press", space)).await;
    // Once the session wrote something there, no button is known to be safe.
    let write = json!({"ref": "e3", "text": "Hello"});
    let task = call(&st, SESSION, "browser_type", write);
    tell(&mut ws, "type", json!({})).await;
    assert!(!task.await.unwrap().is_error);
    refused(&st, &mut ws, click("e2")).await;
    // Elsewhere the same button is just a button.
    let task = call(&st, SESSION, "browser_snapshot", json!({}));
    tell(&mut ws, "snapshot", shown("https://example.test/")).await;
    assert!(!task.await.unwrap().is_error);
    let task = click("e1");
    tell(&mut ws, "click", json!({})).await;
    assert!(!task.await.unwrap().is_error);
}
