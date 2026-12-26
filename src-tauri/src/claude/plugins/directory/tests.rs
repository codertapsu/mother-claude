use serde_json::json;

use super::*;

/// Entries as the directory gave them on 2026-12-26, without what is not
/// read.
pub fn slack() -> Value {
    json!({
        "id": "597f662f-36de-437e-836e-5a81013cbfbe", "type": "remote", "name": "Slack",
        "one_liner": "Send messages, create canvases, and fetch Slack data",
        "description": "Connect to Slack.", "author": {"name": "Slack", "url": "https://slack.com"},
        "tool_names": ["slack_send_message"], "popularity_score": 23430,
        "works_with": ["claude", "claude-api", "claude-code"],
        "documentation": "https://docs.slack.dev/ai/mcp-server",
        "support": "mailto:feedback@slack.com",
        "claude_code_copy_text": "claude mcp add --transport http --client-id \
            1601185624273.8899143856786 --callback-port 3118 slack https://mcp.slack.com/mcp\n",
        "remote": {"url": "https://mcp.slack.com/mcp", "url_regex": null,
            "transport": "streamable-http", "is_authless": false, "auth_posture": "auth_required"}
    })
}

pub fn datadog() -> Value {
    json!({
        "id": "68268024-1a91-4316-a9e1-14ecb814cb18", "name": "Datadog", "popularity_score": 19522,
        "one_liner": "Debug and resolve issues", "works_with": ["claude", "claude-code"],
        "claude_code_copy_text":
            "claude mcp add --transport http datadog \"https://mcp.datadoghq.com/v1/mcp?toolsets=all\"\n",
        "remote": {"url": null, "is_authless": false, "url_options": [
            {"url": "https://mcp.datadoghq.com/v1/mcp", "label": "US1", "description": "Default site"},
            {"url": "https://mcp.us3.datadoghq.com/v1/mcp", "label": "US3"},
            {"url": "http://mcp.us5.datadoghq.com/v1/mcp", "label": "Not https"}]}
    })
}

pub fn airtable() -> Value {
    json!({
        "id": "cb504fab-e494-490f-bff8-bb3ab23a2209", "name": "Airtable", "popularity_score": 19433,
        "one_liner": "Bring your structured data to Claude", "works_with": ["claude", "claude-api"],
        "remote": {"url": "https://mcp.airtable.com/mcp", "is_authless": false}
    })
}

pub fn motherboard() -> Value {
    json!({
        "id": "34aaf1e5-e5ea-4cc4-ae59-cc8b5d952df2", "name": "Motherboard", "popularity_score": 1000,
        "works_with": ["claude", "claude-code"],
        "remote": {"url": null, "is_authless": false,
            "url_regex": "^https://(?:[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?)\\.motherboardlabs\\.com/api/journeyman/mcp$",
            "url_template": "https://${user_config.company}.motherboardlabs.com/api/journeyman/mcp",
            "user_config": {"company": {"type": "string", "title": "Your Motherboard workspace",
                "required": true, "placeholder": "knightscope", "pattern": "^[a-z0-9-]{1,63}$"}}}
    })
}

pub fn snowflake() -> Value {
    json!({
        "id": "b5e0a000-0000-4000-8000-000000000001", "name": "Snowflake", "popularity_score": 18000,
        "works_with": ["claude", "claude-code"],
        "remote": {"url": null, "is_authless": false, "transport": "sse",
            "url_regex": "^https://(?:|[a-z0-9.-]+\\.)snowflakecomputing\\.com(/|$)",
            "required_fields": [
                {"field": "url", "source_url": "https://docs.snowflake.com/account"},
                {"field": "custom_oauth_client_id", "source_url": "https://docs.snowflake.com/oauth"},
                {"field": "custom_oauth_client_secret", "source_url": "https://docs.snowflake.com/oauth",
                 "required": false}]}
    })
}

pub fn blender() -> Value {
    json!({
        "id": "ant.dir.gh.blender.blender-mcp", "type": "local", "name": "Blender",
        "one_liner": "Natural language interface with the Python API and documentation",
        "description": "Blender MCP offers…\n\nAn add-on is required.",
        "author": {"name": "Blender Lab", "url": "https://www.blender.org/lab/"},
        "works_with": ["claude-desktop"], "popularity_score": 9875, "documentation": null,
        "support": "https://www.blender.org/lab/mcp-server/",
        "support_url": "https://projects.blender.org/lab/blender_mcp/issues/",
        "local": {"version": "1.0.1", "size": 5553493, "platforms": [],
            "repository_url": "https://projects.blender.org/lab/blender_mcp"}
    })
}

pub fn entry(v: Value) -> Entry {
    read(&v).unwrap_or_else(|| panic!("{v}"))
}

#[test]
fn a_connector_is_read_with_what_its_command_adds() {
    let e = entry(slack());
    assert_eq!(e.kind(), Kind::Connector);
    assert_eq!(e.publisher.as_deref(), Some("Slack"));
    assert_eq!(e.links.support, None, "a mail address is no page");
    assert_eq!(
        e.page(),
        "https://claude.ai/directory/597f662f-36de-437e-836e-5a81013cbfbe"
    );
    let c = e.connector().unwrap();
    assert_eq!(c.url.as_deref(), Some("https://mcp.slack.com/mcp"));
    assert_eq!(c.called.as_deref(), Some("slack"));
    assert_eq!(c.client_id.as_deref(), Some("1601185624273.8899143856786"));
    assert_eq!(c.callback_port, Some(3118));
    assert!(c.signs_in && c.works_here && c.client.is_none());
}

#[test]
fn an_address_may_be_chosen_typed_or_filled_in() {
    let e = entry(datadog());
    let c = e.connector().unwrap();
    assert_eq!(c.url, None);
    let labels: Vec<&str> = c.choices.iter().map(|o| o.label.as_str()).collect();
    assert_eq!(labels, ["US1", "US3"], "only https ones");

    let e = entry(motherboard());
    let c = e.connector().unwrap();
    assert_eq!(c.fields[0].title, "Your Motherboard workspace");
    assert!(c.template.is_some() && c.pattern.is_some());

    let e = entry(snowflake());
    let c = e.connector().unwrap();
    assert_eq!(c.transport, Transport::Sse);
    assert_eq!(
        c.url_help.as_deref(),
        Some("https://docs.snowflake.com/account")
    );
    let client = c.client.as_ref().unwrap();
    // Needed, unless it says that it is not.
    assert!(client.required && client.secret && !client.secret_required);

    // Listed for the Claude apps alone.
    assert!(!entry(airtable()).connector().unwrap().works_here);
}

#[test]
fn an_extension_is_read_and_has_its_pages() {
    let e = entry(blender());
    assert_eq!(e.kind(), Kind::Extension);
    let x = e.extension().unwrap();
    assert_eq!((x.version.as_str(), x.size), ("1.0.1", 5553493));
    assert_eq!(
        e.app_page().as_deref(),
        Some("https://claude.ai/desktop/directory/ant.dir.gh.blender.blender-mcp")
    );
    assert_eq!(
        e.links.support.as_deref(),
        Some("https://projects.blender.org/lab/blender_mcp/issues/")
    );
    assert_eq!(entry(slack()).app_page(), None);
}

#[test]
fn an_entry_that_changed_costs_what_changed() {
    let mut v = blender();
    v["author"] = json!("Blender Lab");
    v["popularity_score"] = json!("many");
    v["tool_names"] = json!({"a": 1});
    v["local"]["size"] = json!(null);
    let e = entry(v);
    assert_eq!((e.publisher.as_deref(), e.popularity), (None, 0));
    assert!(e.tools.is_empty());
    for (key, value) in [
        ("id", json!("../x")),
        ("id", json!("")),
        ("name", json!(null)),
        ("local", json!("?")),
    ] {
        let mut v = blender();
        v[key] = value;
        assert_eq!(read(&v), None, "{key}");
    }
    // No address, and none to be had.
    let mut v = airtable();
    v["remote"]["url"] = json!("http://mcp.airtable.com/mcp");
    assert_eq!(read(&v), None);
}

#[test]
fn a_command_is_read_and_never_more_than_that() {
    let read = |t: &str| command_in(t).map(|s| (s.name, s.url, s.client_id, s.callback_port));
    let url = "https://mcp.wrike.com/v2".to_string();
    assert_eq!(
        read(
            "# First:\nclaude mcp add --transport http --client-id YOUR_CLIENT_ID \
             --client-secret --callback-port 8080 wrike https://mcp.wrike.com/v2\nThen run /mcp"
        ),
        Some(("wrike".into(), url.clone(), None, Some(8080)))
    );
    assert_eq!(
        read("Run: claude mcp add --scope user \\\n  wrike \\\n  'https://mcp.wrike.com/v2' --header \"A: b\""),
        Some(("wrike".into(), url, None, None))
    );
    for none in [
        "/plugin marketplace add amekala/ads-mcp",
        "claude mcp add wrike",
        "claude mcp add wrike npx wrike-mcp",
        "claude mcp add wrike http://mcp.wrike.com",
        "",
    ] {
        assert_eq!(read(none), None, "{none}");
    }
}

// ─────────────────────────────── the list ───────────────────────────────

use std::sync::atomic::{AtomicUsize, Ordering};

#[derive(Clone, Default)]
struct Stand {
    asked: Arc<AtomicUsize>,
    down: Arc<std::sync::atomic::AtomicBool>,
}

/// The directory in two pages of connectors and one of extensions.
async fn stand_in() -> (Stand, String) {
    use axum::extract::{Query, State};
    use std::collections::HashMap;
    let stand = Stand::default();
    let app = axum::Router::new()
        .route(
            "/api/directory/servers",
            axum::routing::get(
                |State(s): State<Stand>, Query(q): Query<HashMap<String, String>>| async move {
                    s.asked.fetch_add(1, Ordering::SeqCst);
                    let of = |k: &str| q.get(k).map(String::as_str).unwrap_or("");
                    let page = match (of("type"), of("cursor")) {
                        _ if s.down.load(Ordering::SeqCst) => {
                            return Err(axum::http::StatusCode::BAD_GATEWAY)
                        }
                        ("remote", "") => {
                            json!({"servers": [slack(), {"id": 7}], "next_cursor": "p 2&"})
                        }
                        ("remote", "p 2&") => json!({"servers": [slack(), airtable()]}),
                        ("local", "") => json!({"servers": [blender()], "next_cursor": null}),
                        _ => return Err(axum::http::StatusCode::BAD_REQUEST),
                    };
                    Ok(axum::Json(page))
                },
            ),
        )
        .with_state(stand.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}/api/directory", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (stand, base)
}

#[tokio::test]
async fn the_list_is_read_once_page_by_page() {
    let (stand, base) = stand_in().await;
    let d = Directory::default();
    // Nobody is asked before the app says so.
    let l = d.listing().await;
    assert_eq!((l.entries.len(), l.standing), (0, Standing::Off));
    d.use_base(&base);
    let (a, b) = tokio::join!(d.listing(), d.listing());
    let names: Vec<&str> = a.entries.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, ["Slack", "Airtable", "Blender"], "each once");
    assert_eq!(a.standing, Standing::Read);
    assert_eq!(b.entries.len(), 3);
    assert_eq!(stand.asked.load(Ordering::SeqCst), 3, "one read for both");
    assert_eq!(d.known().len(), 3);
    let id = "ant.dir.gh.blender.blender-mcp";
    assert_eq!(d.entry(id).await.unwrap().name, "Blender");
    assert!(d.entry("none").await.is_none());
}

#[tokio::test]
async fn an_older_list_is_used_while_it_cannot_be_read() {
    let (stand, base) = stand_in().await;
    let d = Directory::default();
    stand.down.store(true, Ordering::SeqCst);
    d.use_base(&base);
    assert_eq!(d.listing().await.standing, Standing::Unreachable);
    assert_eq!(d.listing().await.standing, Standing::Unreachable);
    assert_eq!(
        stand.asked.load(Ordering::SeqCst),
        1,
        "not asked at once again"
    );
    stand.down.store(false, Ordering::SeqCst);
    d.try_again();
    assert_eq!(d.listing().await.entries.len(), 3);
    // Six hours later it is down again.
    stand.down.store(true, Ordering::SeqCst);
    lock(&d.held).read_at = None;
    let l = d.listing().await;
    assert_eq!((l.entries.len(), l.standing), (3, Standing::Unreachable));
}
