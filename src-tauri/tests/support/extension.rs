//! A fake Mother Claude extension: its socket, its pairing and hello, and
//! the frames it sends and reads (docs/BROWSER-PROTOCOL.md).
#![allow(dead_code)]

use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use mother_claude_lib::state::AppState;
use reqwest::StatusCode;
use serde_json::{json, Value};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};

pub const ORIGIN: &str = "chrome-extension://abcdefghijklmnopabcdefghijklmnop";

pub type Ws = WebSocketStream<MaybeTlsStream<TcpStream>>;

pub fn ws_url(base: &str) -> String {
    format!("{}/ws/browser", base.replacen("http", "ws", 1))
}

pub async fn try_connect(
    base: &str,
    headers: &[(&str, &str)],
) -> Result<Ws, tokio_tungstenite::tungstenite::Error> {
    let mut req = ws_url(base).as_str().into_client_request().unwrap();
    for (k, v) in headers {
        req.headers_mut().insert(
            axum::http::HeaderName::from_bytes(k.as_bytes()).unwrap(),
            v.parse().unwrap(),
        );
    }
    tokio_tungstenite::connect_async(req)
        .await
        .map(|(ws, _)| ws)
}

pub async fn connect(base: &str) -> Ws {
    try_connect(base, &[("origin", ORIGIN)]).await.unwrap()
}

pub async fn send(ws: &mut Ws, v: Value) {
    ws.send(Message::Text(v.to_string().into())).await.unwrap();
}

/// The next JSON frame, or `None` when the socket closed.
pub async fn next(ws: &mut Ws) -> Option<Value> {
    loop {
        let msg = tokio::time::timeout(Duration::from_secs(10), ws.next())
            .await
            .expect("a frame within 10 s")?;
        match msg.ok()? {
            Message::Text(t) => return serde_json::from_str(&t).ok(),
            Message::Close(_) => return None,
            _ => continue,
        }
    }
}

/// The next frame of `kind`, skipping the others (`state` frames come often).
pub async fn next_of(ws: &mut Ws, kind: &str) -> Value {
    loop {
        let v = next(ws)
            .await
            .unwrap_or_else(|| panic!("closed before {kind}"));
        if v["type"] == kind {
            return v;
        }
    }
}

pub async fn pair_code(base: &str, st: &AppState) -> String {
    let r = reqwest::Client::new()
        .post(format!("{base}/api/browser/pair"))
        .bearer_auth(&st.auth.token)
        .send()
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::CREATED);
    let v: Value = r.json().await.unwrap();
    v["display"].as_str().unwrap().to_string()
}

/// Pair and authenticate a fake extension: its socket (after `welcome` and
/// the first `state`), token and browser id.
pub async fn paired(base: &str, st: &AppState) -> (Ws, String, String) {
    let code = pair_code(base, st).await;
    let mut ws = connect(base).await;
    send(
        &mut ws,
        json!({"type": "pair", "id": "p1", "code": code, "name": "Chrome on Test",
               "browser": {"name": "Chrome", "version": "156.0"}, "extensionVersion": "0.1.0"}),
    )
    .await;
    let paired = next_of(&mut ws, "paired").await;
    let token = paired["token"].as_str().unwrap().to_string();
    let id = paired["browserId"].as_str().unwrap().to_string();
    send(
        &mut ws,
        json!({"type": "hello", "id": "h1", "token": token, "extensionVersion": "0.1.0",
               "browser": {"name": "Chrome", "version": "156.0"},
               "capabilities": {"debugger": true, "sidePanel": true, "tabGroups": true}}),
    )
    .await;
    let welcome = next_of(&mut ws, "welcome").await;
    assert_eq!(welcome["browserId"], id.as_str());
    let _ = next_of(&mut ws, "state").await;
    (ws, token, id)
}

pub async fn set_mode(st: &AppState, origin: &str, mode: &str) {
    st.extension
        .settings
        .update(|s| {
            let key = mother_claude_lib::extension::sites::normalize_key(origin).unwrap();
            let m = mother_claude_lib::extension::sites::SiteMode::parse(mode).unwrap();
            if key == "*" {
                s.default_mode = m;
            } else {
                s.sites.insert(key, m);
            }
            Ok(())
        })
        .unwrap();
}
