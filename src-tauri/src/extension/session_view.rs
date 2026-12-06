//! One session's browser use, as the dashboard shows it (docs/BROWSER.md
//! "Which tabs a session has"): on its summary, the browser it works in now,
//! the other browsers it has tabs in, how many tabs (and how many of them in
//! private windows), whether that browser is connected, or that the user
//! stopped it (`SessionSummary::browser`, rebuilt with every summary); and,
//! for its page, its leases and tabs (`GET /api/sessions/{id}/browser`):
//! each tab's browser, title and address — its origin and path, never a
//! query string or a fragment, which can carry a token — whether it is in a
//! private window, and which one is active.

use serde_json::{json, Value};

use crate::claude::model::SessionBrowser;
use crate::state::AppState;

/// The longest title shown.
const TITLE_CHARS: usize = 200;

/// The browser's name (its id when it is not paired any more).
fn browser_name(state: &AppState, browser: &str) -> String {
    super::actions::browser_name(state, browser)
}

/// What the session list and the session's page say about its browser use:
/// `None` when it has no lease here and no Stop holds it.
pub fn summary(state: &AppState, session: &str) -> Option<SessionBrowser> {
    let ext = &state.extension;
    let leases = ext.leases.of_session(session);
    if let Some(lease) = leases.first() {
        let tabs = ext.leases.session_tabs(session);
        return Some(SessionBrowser {
            tabs: tabs.len() as u32,
            browser: browser_name(state, &lease.browser),
            color: lease.color.clone(),
            connected: ext.hub.get(&lease.browser).is_some(),
            stopped_until: None,
            others: leases[1..]
                .iter()
                .map(|l| browser_name(state, &l.browser))
                .collect(),
            private_tabs: tabs.iter().filter(|t| t.info.private).count() as u32,
        });
    }
    let stop = ext.leases.stopped(session)?;
    Some(SessionBrowser {
        tabs: 0,
        browser: browser_name(state, &stop.browser),
        color: String::new(),
        connected: ext.hub.get(&stop.browser).is_some(),
        stopped_until: Some(stop.until),
        ..Default::default()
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

/// `GET /api/sessions/{id}/browser`: its current lease (`lease`: the
/// browser, its colour, whether it is connected, when it opened and was last
/// used) and all of them (`leases`, the current one first), its tabs in
/// every browser (`tabId` as the session sees it, `browser`, `browserName`,
/// `title`, `url` as [`shown_url`] gives it, `active`, `private` when so)
/// and the Stop that holds it, each absent when there is none.
pub fn detail(state: &AppState, session: &str) -> Value {
    let ext = &state.extension;
    let leases = ext.leases.of_session(session);
    let tabs: Vec<Value> = ext
        .leases
        .session_tabs(session)
        .into_iter()
        .map(|t| {
            let url = t.info.url.as_deref().map(shown_url).unwrap_or_default();
            let title = t
                .info
                .title
                .as_deref()
                .map(|s| clip(s, TITLE_CHARS))
                .filter(|s| !s.is_empty());
            let mut out = json!({
                "tabId": t.id,
                "browser": t.browser,
                "browserName": browser_name(state, &t.browser),
                "title": title,
                "url": url,
                "active": t.active,
            });
            if t.info.private {
                out["private"] = json!(true);
            }
            out
        })
        .collect();
    let view: Vec<Value> = leases
        .iter()
        .map(|l| {
            json!({
                "browser": l.browser,
                "browserName": browser_name(state, &l.browser),
                "color": l.color,
                "connected": ext.hub.get(&l.browser).is_some(),
                "openedAt": l.opened_at,
                "lastUsed": l.last_used,
            })
        })
        .collect();
    let stop = ext.leases.stopped(session).map(|s| {
        json!({
            "browser": s.browser,
            "browserName": browser_name(state, &s.browser),
            "at": s.at,
            "until": s.until,
            "by": s.by,
        })
    });
    json!({
        "lease": view.first(),
        "leases": view,
        "tabs": tabs,
        "stop": stop,
    })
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

    fn lease(id: &str, browser: &str, color: &str) -> Lease {
        Lease {
            id: id.into(),
            session: S.into(),
            title: "Docs".into(),
            browser: browser.into(),
            color: color.into(),
            group_id: Some(7),
            opened_at: 1,
            last_used: 2,
            active_tab: None,
        }
    }

    #[test]
    fn a_session_shows_its_tabs_and_a_stop_shows_instead() {
        let st = state();
        assert!(summary(&st, S).is_none(), "never used the browser");
        let leases = &st.extension.leases;
        leases.insert(lease("l_1", "br_1", "blue"));
        // Learned before the active tab's id was known: it stands as that tab.
        leases.with_tab("l_1", crate::extension::page::ACTIVE, |t| {
            t.navigated(Some("https://a.example/x?q=1".into()), Some("A".into()))
        });
        leases.set_active("l_1", 41);
        leases.with_tab("l_1", 42, |t| {
            t.navigated(Some("https://b.example/".into()), Some("B\u{7}".into()))
        });
        // Nothing known about its page yet: not listed.
        leases.with_tab("l_1", 43, |_| ());
        let s = summary(&st, S).unwrap();
        assert_eq!(s.tabs, 2);
        assert_eq!(s.browser, "br_1", "an unpaired browser shows its id");
        assert_eq!(s.color, "blue");
        assert!(!s.connected && s.stopped_until.is_none());
        assert!(s.others.is_empty() && s.private_tabs == 0);
        let d = detail(&st, S);
        assert_eq!(d["lease"]["color"], "blue");
        assert_eq!(d["leases"].as_array().unwrap().len(), 1);
        let tabs = d["tabs"].as_array().unwrap();
        assert_eq!(tabs.len(), 2);
        assert_eq!(tabs[0]["tabId"], 41);
        assert_eq!(tabs[0]["browser"], "br_1");
        assert_eq!(tabs[0]["url"], "https://a.example/x");
        assert_eq!(tabs[0]["active"], true);
        assert!(tabs[0].get("private").is_none());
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
        assert!(d["leases"].as_array().unwrap().is_empty());
        assert_eq!(d["stop"]["by"], "desktop");
    }

    /// Two browsers, both with a tab 7, one in a private window: the summary
    /// names the current browser and the other, and counts the private tab;
    /// the page lists both tabs apart.
    #[test]
    fn a_session_in_two_browsers_shows_both() {
        let st = state();
        let leases = &st.extension.leases;
        leases.insert(lease("l_c", "br_chrome", "blue"));
        leases.with_tab("l_c", 7, |t| {
            t.navigated(Some("https://c.example/".into()), Some("C".into()))
        });
        leases.set_active("l_c", 7);
        leases.insert(lease("l_e", "br_edge", "green"));
        leases.with_tab("l_e", 7, |t| {
            t.navigated(Some("https://e.example/".into()), Some("E".into()));
            t.private = true;
        });
        leases.set_active("l_e", 7);
        let s = summary(&st, S).unwrap();
        assert_eq!(s.browser, "br_edge", "the newest is current");
        assert_eq!(s.others, vec!["br_chrome".to_string()]);
        assert_eq!((s.tabs, s.private_tabs), (2, 1));
        let d = detail(&st, S);
        assert_eq!(d["lease"]["browser"], "br_edge");
        assert_eq!(d["leases"][1]["browser"], "br_chrome");
        let tabs = d["tabs"].as_array().unwrap();
        assert_eq!(tabs[0]["browser"], "br_edge");
        assert_eq!(tabs[0]["private"], true);
        assert_eq!(tabs[0]["active"], true);
        assert_eq!(tabs[1]["browser"], "br_chrome");
        assert_eq!(tabs[1]["active"], false, "only the current lease's");
        assert_ne!(tabs[0]["tabId"], tabs[1]["tabId"], "ids stay apart");
    }
}
