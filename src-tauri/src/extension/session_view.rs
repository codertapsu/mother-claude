//! One session's browser use, as the dashboard shows it (docs/BROWSER.md
//! "Which tabs a session has"): on its summary, the browser its lease is
//! in, how many tabs, whether that browser is connected, or that the user
//! stopped it (`SessionSummary::browser`, rebuilt with every summary); and,
//! for its page, the tabs themselves (`GET /api/sessions/{id}/browser`):
//! each one's title and address — its origin and path, never a query string
//! or a fragment, which can carry a token — and which one is active.

use serde_json::{json, Value};

use crate::claude::model::SessionBrowser;
use crate::state::AppState;

/// The longest title shown.
const TITLE_CHARS: usize = 200;

/// The browser's name (its id when it is not paired any more).
fn browser_name(state: &AppState, browser: &str) -> String {
    state
        .extension
        .browsers
        .get(browser)
        .map(|b| b.name)
        .filter(|n| !n.trim().is_empty())
        .unwrap_or_else(|| browser.to_string())
}

/// What the session list and the session's page say about its browser use:
/// `None` when it has no lease here and no Stop holds it.
pub fn summary(state: &AppState, session: &str) -> Option<SessionBrowser> {
    let ext = &state.extension;
    if let Some(lease) = ext.leases.get(session) {
        return Some(SessionBrowser {
            tabs: ext.leases.tabs_of(session).len() as u32,
            browser: browser_name(state, &lease.browser),
            color: lease.color,
            connected: ext.hub.get(&lease.browser).is_some(),
            stopped_until: None,
        });
    }
    let stop = ext.leases.stopped(session)?;
    Some(SessionBrowser {
        tabs: 0,
        browser: browser_name(state, &stop.browser),
        color: String::new(),
        connected: ext.hub.get(&stop.browser).is_some(),
        stopped_until: Some(stop.until),
    })
}

/// An address as the dashboard shows it: an `http(s)` page's origin and
/// path (never its query or fragment), another one's scheme and what
/// follows it up to a `?` or `#` (`about:blank`, `chrome://newtab/`).
pub fn shown_url(raw: &str) -> String {
    let raw = raw.trim();
    if let Ok(u) = url::Url::parse(raw) {
        if let Some(origin) = super::sites::origin_of(raw) {
            return format!("{origin}{}", u.path());
        }
    }
    raw.split(['?', '#']).next().unwrap_or_default().to_string()
}

fn clip(s: &str, n: usize) -> String {
    let s = crate::server::devices::sanitize_label(s, usize::MAX);
    if s.chars().count() <= n {
        s
    } else {
        format!("{}…", s.chars().take(n - 1).collect::<String>())
    }
}

/// `GET /api/sessions/{id}/browser`: its lease (the browser, its colour,
/// whether it is connected, when it opened and was last used), its tabs
/// (`tabId`, `title`, `url` as [`shown_url`] gives it, `active`) and the
/// Stop that holds it, each absent when there is none.
pub fn detail(state: &AppState, session: &str) -> Value {
    let ext = &state.extension;
    let lease = ext.leases.get(session);
    let active = lease.as_ref().and_then(|l| l.active_tab);
    let tabs: Vec<Value> = if lease.is_some() {
        ext.leases
            .tabs_of(session)
            .into_iter()
            .map(|(id, t)| {
                let url = t.url.as_deref().map(shown_url).unwrap_or_default();
                let title = t
                    .title
                    .as_deref()
                    .map(|s| clip(s, TITLE_CHARS))
                    .filter(|s| !s.is_empty());
                json!({
                    "tabId": id,
                    "title": title,
                    "url": url,
                    "active": active == Some(id),
                })
            })
            .collect()
    } else {
        Vec::new()
    };
    let lease = lease.map(|l| {
        json!({
            "browser": l.browser,
            "browserName": browser_name(state, &l.browser),
            "color": l.color,
            "connected": ext.hub.get(&l.browser).is_some(),
            "openedAt": l.opened_at,
            "lastUsed": l.last_used,
        })
    });
    let stop = ext.leases.stopped(session).map(|s| {
        json!({
            "browser": s.browser,
            "browserName": browser_name(state, &s.browser),
            "at": s.at,
            "until": s.until,
            "by": s.by,
        })
    });
    json!({ "lease": lease, "tabs": tabs, "stop": stop })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extension::leases::Lease;

    const S: &str = "0f1e2d3c-4b5a-4968-8776-655443322110";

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
    fn an_address_shows_its_origin_and_path_never_a_query() {
        assert_eq!(
            shown_url("https://example.com/reset?token=abc#frag"),
            "https://example.com/reset"
        );
        assert_eq!(
            shown_url("http://localhost:4200/#/settings"),
            "http://localhost:4200/"
        );
        assert_eq!(shown_url("about:blank"), "about:blank");
        assert_eq!(shown_url("chrome://newtab/?x=1"), "chrome://newtab/");
    }

    #[test]
    fn a_session_shows_its_tabs_and_a_stop_shows_instead() {
        let st = state();
        assert!(summary(&st, S).is_none(), "never used the browser");
        let leases = &st.extension.leases;
        leases.insert(Lease {
            id: "l_1".into(),
            session: S.into(),
            title: "Docs".into(),
            browser: "br_1".into(),
            color: "blue".into(),
            group_id: Some(7),
            opened_at: 1,
            last_used: 2,
            active_tab: None,
        });
        // Learned before the active tab's id was known: it stands as that tab.
        leases.with_tab(S, crate::extension::page::ACTIVE, |t| {
            t.navigated(Some("https://a.example/x?q=1".into()), Some("A".into()))
        });
        leases.set_active(S, 41);
        leases.with_tab(S, 42, |t| {
            t.navigated(Some("https://b.example/".into()), Some("B\u{7}".into()))
        });
        // Nothing known about its page yet: not listed.
        leases.with_tab(S, 43, |_| ());
        let s = summary(&st, S).unwrap();
        assert_eq!(s.tabs, 2);
        assert_eq!(s.browser, "br_1", "an unpaired browser shows its id");
        assert_eq!(s.color, "blue");
        assert!(!s.connected && s.stopped_until.is_none());
        let d = detail(&st, S);
        assert_eq!(d["lease"]["color"], "blue");
        let tabs = d["tabs"].as_array().unwrap();
        assert_eq!(tabs.len(), 2);
        assert_eq!(tabs[0]["tabId"], 41);
        assert_eq!(tabs[0]["url"], "https://a.example/x");
        assert_eq!(tabs[0]["active"], true);
        assert_eq!(tabs[1]["title"], "B", "control characters go");
        assert_eq!(tabs[1]["active"], false);
        assert!(d["stop"].is_null());

        // Stopped: the lease goes, the Stop shows.
        leases.stop(S, "br_1", Some("l_1"), "desktop");
        leases.remove(S);
        let s = summary(&st, S).unwrap();
        assert_eq!(s.tabs, 0);
        assert!(s.stopped_until.is_some());
        let d = detail(&st, S);
        assert!(d["lease"].is_null() && d["tabs"].as_array().unwrap().is_empty());
        assert_eq!(d["stop"]["by"], "desktop");
    }
}
